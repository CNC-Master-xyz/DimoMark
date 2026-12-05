import {
  commands,
  events,
  type Balloon,
  type Characteristic,
  type Command,
  type CommandError,
  type DocumentInfo,
  type ImageEdit,
  type OpenNotice,
  type Patch,
  type Project,
  type ProjectLoaded,
  type ProjectPatched,
  type ProjectStatus,
  type ProjectStatusChanged,
  type Sheet,
} from "$lib/ipc/bindings";
import { asCommandError } from "$lib/errors";
import { documentStore } from "./document.svelte";
import { PatchMismatch, applyChanges, balloonsBySheet, characteristicsById } from "./patch";
import { unsavedPrompt } from "./prompt.svelte";
import { callCommand, type Result } from "$lib/ipc/result";

/** The project commands the store calls. The generated `commands` in the app, fakes in tests. */
export interface ProjectCommands {
  projectState(): Promise<Result<ProjectLoaded>>;
  newProject(discard: boolean): Promise<Result<boolean>>;
  openProject(discard: boolean): Promise<Result<boolean>>;
  saveProject(): Promise<Result<boolean>>;
  saveProjectAs(): Promise<Result<boolean>>;
  confirmClose(discard: boolean): Promise<Result<null>>;
  closeProject(discard: boolean): Promise<Result<null>>;
  openRecentProject(path: string, discard: boolean): Promise<Result<boolean>>;
  openDemoDrawing(discard: boolean): Promise<Result<null>>;
  openSampleProject(discard: boolean): Promise<Result<null>>;
  execute(command: Command): Promise<Result<ProjectPatched>>;
  undo(): Promise<Result<ProjectPatched>>;
  redo(): Promise<Result<ProjectPatched>>;
}

type Unlisten = () => void;
interface Listenable<T> {
  listen(handler: (event: { payload: T }) => void): Promise<Unlisten>;
}

/** The project events the store listens to. The generated `events` in the app. */
export interface ProjectEvents {
  projectLoaded: Listenable<ProjectLoaded>;
  projectPatched: Listenable<ProjectPatched>;
  projectStatusChanged: Listenable<ProjectStatusChanged>;
  closeRequested: Listenable<null>;
}

/** Answer to "the project has unsaved changes". */
export type UnsavedChoice = "save" | "discard" | "cancel";

const NO_BALLOONS: readonly Balloon[] = [];

export { asCommandError };

/**
 * The open project as the frontend sees it (T1.5). Rust owns the document (ADR 0001): this store
 * only mirrors it. It is the one place where Rust's snapshots and patches are applied
 * ({@link ProjectStore.load}, {@link ProjectStore.applyPatched}); components read from it and
 * change the project only through {@link ProjectStore.execute}, undo and redo.
 *
 * `project` is replaced, never mutated: a patch gives new objects only to the lists and items it
 * changed, so unchanged characteristics and balloons keep their identity.
 */
export class ProjectStore {
  /** Session of the last applied state; `-1` before the first one. */
  session = $state(-1);
  /** Revision of the last applied patch within the session. */
  revision = $state(0);
  project = $state.raw<Project | null>(null);
  /** The drawing of the current revision, for the viewport (tiles keyed by content hash). */
  drawing = $state.raw<DocumentInfo | null>(null);
  status = $state.raw<ProjectStatus | null>(null);
  /** Shown once after opening, for example after crash recovery. */
  notice = $state.raw<OpenNotice | null>(null);
  error = $state.raw<CommandError | null>(null);
  /** True while a file dialog or file operation runs. */
  busy = $state(false);
  /**
   * Session of the last project created from a drawing with {@link ProjectStore.newProject} in
   * this window, `-1` before one. The setup pane opens for it (M3 decision 23); projects opened
   * from a file never match.
   */
  createdSession = $state(-1);

  /** Characteristics by ID. */
  readonly characteristicById = $derived(characteristicsById(this.project));

  /** Balloons by sheet ID, in placement order. */
  readonly balloonsBySheet = $derived(balloonsBySheet(this.project));

  readonly #api: ProjectCommands;
  readonly #ask: () => Promise<UnsavedChoice>;
  readonly #onDrawing: (drawing: DocumentInfo | null) => void;
  readonly #onRedraw: (drawing: DocumentInfo) => void;

  /**
   * @param api project commands
   * @param ask asks the user what to do with unsaved changes
   * @param onDrawing called when the shown drawing changes (new project, open, close)
   * @param onRedraw called when a patch draws the same drawing anew (image edit, R.20)
   */
  constructor(
    api: ProjectCommands = commands,
    ask: () => Promise<UnsavedChoice> = () => Promise.resolve("cancel"),
    onDrawing: (drawing: DocumentInfo | null) => void = () => undefined,
    onRedraw: (drawing: DocumentInfo) => void = onDrawing,
  ) {
    this.#api = api;
    this.#ask = ask;
    this.#onDrawing = onDrawing;
    this.#onRedraw = onRedraw;
  }

  get isOpen(): boolean {
    return this.project !== null;
  }

  get characteristics(): readonly Characteristic[] {
    return this.project?.characteristics ?? [];
  }

  /** Sheets of the current drawing revision, in page order. */
  get sheets(): readonly Sheet[] {
    const project = this.project;
    return project?.revisions.find((r) => r.id === project.current_revision)?.sheets ?? [];
  }

  /**
   * Edit settings of every page when the current revision is a photo or scan (R.19, R.20),
   * `null` for a PDF or without a project.
   */
  get imagePages(): readonly ImageEdit[] | null {
    const project = this.project;
    const source = project?.revisions.find((r) => r.id === project.current_revision)?.source;
    return source?.type === "image" ? source.pages : null;
  }

  /** Balloons on one sheet, in placement order. */
  balloonsOnSheet(sheet: string): readonly Balloon[] {
    return this.balloonsBySheet.get(sheet) ?? NO_BALLOONS;
  }

  get canUndo(): boolean {
    return this.status?.can_undo ?? false;
  }

  get canRedo(): boolean {
    return this.status?.can_redo ?? false;
  }

  get modified(): boolean {
    return this.status?.modified ?? false;
  }

  /**
   * Starts listening to the project events, then fetches the current state. Call once at
   * startup; returns a function that stops listening.
   */
  async connect(source: ProjectEvents = events): Promise<Unlisten> {
    const stops = await Promise.all([
      source.projectLoaded.listen((e) => {
        this.load(e.payload);
      }),
      source.projectPatched.listen((e) => {
        this.applyPatched(e.payload);
      }),
      source.projectStatusChanged.listen((e) => {
        this.applyStatus(e.payload);
      }),
      source.closeRequested.listen(() => {
        void this.requestClose();
      }),
    ]);
    await this.resync(false);
    return () => {
      for (const stop of stops) {
        stop();
      }
    };
  }

  /**
   * Applies a full state from Rust. States of older sessions are ignored, and within the same
   * session states that are not newer, unless `force` is set (after a patch did not fit).
   */
  load(loaded: ProjectLoaded, force = false): void {
    if (loaded.session < this.session) {
      return;
    }
    if (loaded.notice) {
      this.notice = loaded.notice;
    }
    const snapshot = loaded.snapshot;
    if (
      !force &&
      loaded.session === this.session &&
      (snapshot?.revision ?? 0) <= this.revision &&
      (snapshot === null) === (this.project === null)
    ) {
      return;
    }
    const showDrawing =
      loaded.session !== this.session || snapshot?.drawing.doc !== this.drawing?.doc;
    this.session = loaded.session;
    this.revision = snapshot?.revision ?? 0;
    this.project = snapshot?.project ?? null;
    this.drawing = snapshot?.drawing ?? null;
    this.status = snapshot?.status ?? null;
    if (showDrawing) {
      this.#onDrawing(this.drawing);
    }
  }

  /** Applies a patch event. A gap in revisions or a patch that does not fit triggers a resync. */
  applyPatched(event: ProjectPatched): void {
    if (event.session < this.session) {
      return;
    }
    if (event.session > this.session || event.revision > this.revision + 1) {
      void this.resync(true);
      return;
    }
    if (event.revision <= this.revision) {
      return;
    }
    if (this.project === null) {
      void this.resync(true);
      return;
    }
    try {
      this.project = applyChanges(this.project, event.patch.changes);
    } catch (e) {
      if (e instanceof PatchMismatch) {
        void this.resync(true);
        return;
      }
      throw e;
    }
    this.revision = event.revision;
    this.status = event.status;
    if (event.drawing !== null) {
      this.drawing = event.drawing;
      this.#onRedraw(event.drawing);
    }
  }

  /** Applies a status event (save, autosave). */
  applyStatus(event: ProjectStatusChanged): void {
    if (event.session === this.session && this.project !== null) {
      this.status = event.status;
    }
  }

  /** Fetches the full state from Rust. */
  async resync(force: boolean): Promise<void> {
    try {
      const result = await this.#api.projectState();
      if (result.status === "ok") {
        this.load(result.data, force);
      } else {
        this.error = result.error;
      }
    } catch {
      // Outside Tauri, for example in a plain browser: no project.
    }
  }

  async #call<T>(action: () => Promise<Result<T>>): Promise<T | undefined> {
    const result = await callCommand(action);
    if (result.status === "error") {
      this.error = result.error;
      return undefined;
    }
    this.error = null;
    return result.data;
  }

  async #busy<T>(work: () => Promise<T>): Promise<T | undefined> {
    if (this.busy) {
      return undefined;
    }
    this.busy = true;
    try {
      return await work();
    } finally {
      this.busy = false;
    }
  }

  /**
   * Asks what to do with unsaved changes. Returns whether to go on and whether the changes
   * may be dropped. "Save" saves first and goes on only if the save happened.
   */
  async #settleUnsaved(): Promise<{ proceed: boolean; discard: boolean }> {
    if (!this.modified) {
      return { proceed: true, discard: false };
    }
    const choice = await this.#ask();
    if (choice === "discard") {
      return { proceed: true, discard: true };
    }
    if (choice === "save") {
      const saved = (await this.#call(() => this.#api.saveProject())) === true;
      return { proceed: saved, discard: false };
    }
    return { proceed: false, discard: false };
  }

  /**
   * New project from a drawing chosen in the file dialog (Rust). Resolves to whether a project
   * was created; then the store already shows it and `createdSession` names its session.
   */
  async newProject(): Promise<boolean> {
    const created = await this.#busy(async () => {
      const { proceed, discard } = await this.#settleUnsaved();
      if (!proceed || (await this.#call(() => this.#api.newProject(discard))) !== true) {
        return false;
      }
      // The `project-loaded` event and the command result arrive in any order: fetch the state,
      // so the new session is applied before it is recorded.
      await this.resync(false);
      this.createdSession = this.session;
      return true;
    });
    return created === true;
  }

  /** Opens a project chosen in the file dialog (Rust). */
  async open(): Promise<void> {
    await this.#busy(async () => {
      const { proceed, discard } = await this.#settleUnsaved();
      if (proceed) {
        await this.#call(() => this.#api.openProject(discard));
      }
    });
  }

  /**
   * New project from a copy of the demo drawing shipped with the app (R.7). No file dialog;
   * resolves to whether the project was created. The setup pane stays closed: the guided
   * example leads through this drawing.
   */
  async openDemo(): Promise<boolean> {
    const opened = await this.#busy(async () => {
      const { proceed, discard } = await this.#settleUnsaved();
      if (!proceed) {
        return false;
      }
      return (await this.#call(() => this.#api.openDemoDrawing(discard))) !== undefined;
    });
    return opened === true;
  }

  /** Opens the sample project shipped with the app as an unsaved copy (R.7). */
  async openSample(): Promise<void> {
    await this.#busy(async () => {
      const { proceed, discard } = await this.#settleUnsaved();
      if (proceed) {
        await this.#call(() => this.#api.openSampleProject(discard));
      }
    });
  }

  /** Opens a project of the recent list (T3.16); Rust opens only paths on its list. */
  async openRecent(path: string): Promise<void> {
    await this.#busy(async () => {
      const { proceed, discard } = await this.#settleUnsaved();
      if (proceed) {
        await this.#call(() => this.#api.openRecentProject(path, discard));
      }
    });
  }

  /** Closes the project and keeps the window open (File > Close project, T3.16). */
  async close(): Promise<void> {
    if (!this.isOpen) {
      return;
    }
    await this.#busy(async () => {
      const { proceed, discard } = await this.#settleUnsaved();
      if (proceed) {
        await this.#call(() => this.#api.closeProject(discard));
      }
    });
  }

  /** Saves; a project without a file asks for one. Resolves to whether it was saved. */
  async save(): Promise<boolean> {
    if (!this.isOpen) {
      return false;
    }
    return (await this.#busy(() => this.#call(() => this.#api.saveProject()))) === true;
  }

  /** Saves under a file chosen in the dialog. Resolves to whether it was saved. */
  async saveAs(): Promise<boolean> {
    if (!this.isOpen) {
      return false;
    }
    return (await this.#busy(() => this.#call(() => this.#api.saveProjectAs()))) === true;
  }

  /** The window is closing with unsaved changes: ask, then let Rust close it. */
  async requestClose(): Promise<void> {
    if (this.busy) {
      return;
    }
    const { proceed, discard } = await this.#settleUnsaved();
    if (proceed) {
      await this.#call(() => this.#api.confirmClose(discard));
    }
  }

  /**
   * The one path every edit of the project takes (MF D.7): edits run one after another in call
   * order, so fast input (typing, undo then redo) reaches Rust in the order the user gave it.
   * The patch of each answer (`patchedOf`) is applied like the matching `project-patched`
   * event; whichever comes first wins, the other is ignored by revision.
   *
   * A refusal is part of the result. Who shows it is the caller's choice: by default the
   * store does (`error`, the window wide line); with `quiet` the store's `error` is left as
   * it is and the caller shows the refusal where the input was made. A successful edit clears
   * `error` either way.
   */
  #run<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
    quiet: boolean,
  ): Promise<Result<T>> {
    const run = this.#edits.then(async () => {
      const result = await callCommand(send);
      if (result.status === "error") {
        if (!quiet) {
          this.error = result.error;
        }
        return result;
      }
      this.error = null;
      const patched = patchedOf(result.data);
      if (patched !== null && patched.patch.changes.length > 0) {
        this.applyPatched(patched);
      }
      return result;
    });
    this.#edits = run.catch(() => undefined);
    return run;
  }

  /** {@link #run} for a document command, the store showing a refusal. */
  async #edit(send: () => Promise<Result<ProjectPatched>>): Promise<Patch | undefined> {
    const result = await this.#run(send, (patched) => patched, false);
    return result.status === "ok" ? result.data.patch : undefined;
  }

  #edits: Promise<unknown> = Promise.resolve();

  /**
   * Executes a document command. When the promise resolves, the store already shows the change;
   * the returned patch tells the caller what was created (for example the ID of a new
   * characteristic to select). Refused commands set `error` and return `undefined`.
   */
  execute(command: Command): Promise<Patch | undefined> {
    return this.#edit(() => this.#api.execute(command));
  }

  /**
   * {@link execute} for input that shows a refusal itself, next to where it was typed (a
   * table cell, a grid cell, a field): the refusal comes back in the result and the store's
   * `error` is not set, so the window wide error line does not repeat it.
   */
  async attempt(command: Command): Promise<Result<Patch>> {
    const result = await this.#run(
      () => this.#api.execute(command),
      (patched) => patched,
      true,
    );
    return result.status === "ok" ? { status: "ok", data: result.data.patch } : result;
  }

  /**
   * Executes the document command `build` makes from the project as it is when the command's
   * turn comes, after every earlier edit is applied. Only forms whose command still replaces a
   * whole record for one changed field use it (numbering settings, default balloon style), so
   * two fast edits of two fields both survive instead of the second sending the first field's
   * old value (T3.18). Project info, report header, sheets, samples and tolerance settings have
   * field level commands and use {@link execute} (MF F4).
   * `build` returns `null` when there is nothing to send any more.
   */
  executeWith(build: (project: Project) => Command | null): Promise<Patch | undefined> {
    return this.#edit(() => {
      const project = this.project;
      const command = project === null ? null : build(project);
      return command === null
        ? Promise.resolve({ status: "ok", data: this.#unchanged() })
        : this.#api.execute(command);
    });
  }

  /**
   * Runs an edit whose command Rust builds itself, for example the apply of the image editor
   * (R.20), in turn with the other edits. `patchedOf` picks the patch out of the answer, or
   * `null` when the answer changed nothing. Refused calls set `error` and return `undefined`.
   * Stores never apply such a patch themselves: outside this queue it could overtake an edit
   * that was sent earlier.
   */
  async editWith<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
  ): Promise<T | undefined> {
    const result = await this.#run(send, patchedOf, false);
    return result.status === "ok" ? result.data : undefined;
  }

  /**
   * {@link editWith} for a store that shows a refusal itself (the tolerance store with its
   * own status lines): the refusal comes back in the result, the store's `error` is not set.
   */
  attemptWith<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
  ): Promise<Result<T>> {
    return this.#run(send, patchedOf, true);
  }

  /** Undoes the last command, if there is one when its turn comes. */
  async undo(): Promise<void> {
    await this.#edit(() =>
      this.canUndo ? this.#api.undo() : Promise.resolve({ status: "ok", data: this.#unchanged() }),
    );
  }

  /** Redoes the last undone command, if there is one when its turn comes. */
  async redo(): Promise<void> {
    await this.#edit(() =>
      this.canRedo ? this.#api.redo() : Promise.resolve({ status: "ok", data: this.#unchanged() }),
    );
  }

  /** An empty patch result, for undo or redo without a step. */
  #unchanged(): ProjectPatched {
    return {
      session: this.session,
      revision: this.revision,
      patch: { changes: [] },
      drawing: null,
      status: this.status ?? {
        file_name: null,
        modified: false,
        can_undo: false,
        can_redo: false,
        autosave: { state: "clean" },
      },
    };
  }

  dismissNotice(): void {
    this.notice = null;
  }

  dismissError(): void {
    this.error = null;
  }

  /**
   * Shows `error` in the window wide error line: for a refused question to Rust that belongs
   * to an edit (the check before a deletion). Edits report through their own result.
   */
  report(error: CommandError): void {
    this.error = error;
  }
}

/** The project of the app window. */
export const projectStore = new ProjectStore(
  commands,
  () => unsavedPrompt.ask(),
  (drawing) => {
    documentStore.show(drawing);
  },
  (drawing) => {
    documentStore.redraw(drawing);
  },
);
