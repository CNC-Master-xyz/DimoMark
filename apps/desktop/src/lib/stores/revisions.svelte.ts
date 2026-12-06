/**
 * Drawing revisions in the window (A.20, FR-RVC-01 to FR-RVC-03): the import dialog with the
 * plan Rust builds as a job, and the comparison of the current revision with the one before it.
 * Rust compares, plans and imports (`revision.rs`); this store keeps what is shown and sends the
 * user's choices. Every change of the project is a Rust command, so undo takes it back.
 */

import {
  commands,
  events,
  type CharId,
  type CommandError,
  type JobId,
  type JobProgress,
  type ProjectPatched,
  type RevisionComparison,
  type RevisionImportFinished,
  type RevisionImportView,
} from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import type { StateFilter } from "$lib/revision/items";
import { projectStore, type ProjectStore } from "./project.svelte";

/** What the store needs from Rust, replaceable in tests. */
export interface RevisionApi {
  startRevisionImport(): Promise<Result<JobId | null>>;
  pairRevisionSheets(job: JobId, pairing: (number | null)[]): Promise<Result<RevisionImportView>>;
  applyRevisionImport(job: JobId, label: string): Promise<Result<boolean>>;
  discardRevisionImport(job: JobId): Promise<Result<null>>;
  revisionComparison(): Promise<Result<RevisionComparison | null>>;
  closeRevisionComparison(): Promise<Result<null>>;
  resolveRevisionChange(id: CharId, accept: boolean): Promise<Result<ProjectPatched>>;
  cancelJob(id: JobId): Promise<boolean>;
  onProgress(handler: (p: JobProgress) => void): Promise<() => void>;
  onFinished(handler: (f: RevisionImportFinished) => void): Promise<() => void>;
}

const tauriApi: RevisionApi = {
  startRevisionImport: () => commands.startRevisionImport(),
  pairRevisionSheets: (job, pairing) => commands.pairRevisionSheets(job, pairing),
  applyRevisionImport: (job, label) => commands.applyRevisionImport(job, label),
  discardRevisionImport: (job) => commands.discardRevisionImport(job),
  revisionComparison: () => commands.revisionComparison(),
  closeRevisionComparison: () => commands.closeRevisionComparison(),
  resolveRevisionChange: (id, accept) => commands.resolveRevisionChange(id, accept),
  cancelJob: (id) => commands.cancelJob(id),
  onProgress: (handler) => events.jobProgress.listen((e) => handler(e.payload)),
  onFinished: (handler) => events.revisionImportFinished.listen((e) => handler(e.payload)),
};

/** The import dialog: open while a comparison job runs or its plan waits. */
export type ImportState =
  | { state: "closed" }
  | { state: "running"; job: JobId; fraction: number }
  | { state: "ready"; view: RevisionImportView; busy: boolean }
  | { state: "failed"; error: CommandError };

export class RevisionStore {
  import = $state.raw<ImportState>({ state: "closed" });
  /** Label of the new revision, typed in the dialog. */
  label = $state("");
  /** The open comparison, `null` while none is shown. */
  comparison = $state.raw<RevisionComparison | null>(null);
  /** Revision state the characteristic table shows; view state only (A.20). */
  tableFilter = $state<StateFilter>("all");
  /** Why the last action failed, shown in the dialog or the comparison. */
  error = $state.raw<CommandError | null>(null);
  readonly #api: RevisionApi;
  readonly #project: ProjectStore;
  /** The end of a job that came before `start` knew its ID. */
  #early: RevisionImportFinished | null = null;

  constructor(api: RevisionApi = tauriApi, project: ProjectStore = projectStore) {
    this.#api = api;
    this.#project = project;
  }

  /** Listens to the job events. Returns the function that stops listening. */
  async connect(): Promise<() => void> {
    const stops = await Promise.all([
      this.#api.onProgress((p) => {
        const current = this.import;
        if (current.state === "running" && current.job === p.id) {
          this.import = { ...current, fraction: p.fraction ?? current.fraction };
        }
      }),
      this.#api.onFinished((f) => {
        this.finished(f);
      }),
    ]);
    return () => {
      for (const stop of stops) {
        stop();
      }
    };
  }

  /** Applies the end of a comparison job. Events of other jobs are ignored. */
  finished(f: RevisionImportFinished): void {
    const current = this.import;
    if (current.state !== "running" || current.job !== f.id) {
      this.#early = f;
      return;
    }
    switch (f.outcome.state) {
      case "ready":
        this.import = { state: "ready", view: f.outcome.import, busy: false };
        break;
      case "failed":
        this.import = { state: "failed", error: f.outcome.error };
        break;
      case "cancelled":
        this.import = { state: "closed" };
        break;
    }
  }

  /** Asks Rust for the file of a new revision and starts comparing it. */
  async start(): Promise<void> {
    if (this.import.state === "running") {
      return;
    }
    this.error = null;
    const result = await callCommand(() => this.#api.startRevisionImport());
    if (result.status === "error") {
      this.import = { state: "failed", error: result.error };
      return;
    }
    if (result.data === null) {
      return; // The dialog was cancelled.
    }
    this.label = "";
    this.import = { state: "running", job: result.data, fraction: 0 };
    // The job may have ended before the command answered.
    const early = this.#early;
    this.#early = null;
    if (early?.id === result.data) {
      this.finished(early);
    }
  }

  /** Stops the running comparison job. */
  async cancel(): Promise<void> {
    const current = this.import;
    if (current.state === "running") {
      await this.#api.cancelJob(current.job);
    }
  }

  /** Compares new sheet `index` with old sheet `old` (`null`: none) and plans again. */
  async pair(index: number, old: number | null): Promise<void> {
    const current = this.import;
    if (current.state !== "ready" || current.busy) {
      return;
    }
    const pairing = current.view.plan.pairs.map((p) => p.old_index);
    pairing[index] = old;
    this.import = { ...current, busy: true };
    const result = await callCommand(() => this.#api.pairRevisionSheets(current.view.job, pairing));
    if (result.status === "error") {
      this.error = result.error;
      this.import = { ...current, busy: false };
      return;
    }
    this.error = null;
    this.import = { state: "ready", view: result.data, busy: false };
  }

  /**
   * Imports the planned revision as one undo step and saves the project; then the comparison
   * opens. A refusal (the project changed meanwhile) stays in the dialog.
   */
  async apply(): Promise<boolean> {
    const current = this.import;
    if (current.state !== "ready" || current.busy) {
      return false;
    }
    this.import = { ...current, busy: true };
    const label = this.label;
    // In turn with the other edits; the patch arrives as `project-patched`.
    const result = await this.#project.attemptWith(
      () => this.#api.applyRevisionImport(current.view.job, label),
      () => null,
    );
    if (result.status === "error") {
      this.error = result.error;
      this.import = { ...current, busy: false };
      return false;
    }
    this.error = null;
    this.import = { state: "closed" };
    await this.openComparison();
    return true;
  }

  /** Closes the dialog; a waiting plan is dropped, a running job cancelled. */
  async close(): Promise<void> {
    const current = this.import;
    this.import = { state: "closed" };
    this.error = null;
    if (current.state === "running") {
      await this.#api.cancelJob(current.job);
    } else if (current.state === "ready") {
      await callCommand(() => this.#api.discardRevisionImport(current.view.job));
    }
  }

  /** Opens the comparison of the current revision with the one before it. */
  async openComparison(): Promise<void> {
    const result = await callCommand(() => this.#api.revisionComparison());
    if (result.status === "error") {
      this.#project.report(result.error);
      return;
    }
    this.comparison = result.data;
  }

  /** Closes the comparison. */
  async closeComparison(): Promise<void> {
    if (this.comparison === null) {
      return;
    }
    this.comparison = null;
    await callCommand(() => this.#api.closeRevisionComparison());
  }

  /** Accepts the new reading of changed characteristic `id`, or keeps its old values. */
  async resolve(id: CharId, accept: boolean): Promise<boolean> {
    const result = await this.#project.attemptWith(
      () => this.#api.resolveRevisionChange(id, accept),
      (patched) => patched,
    );
    if (result.status === "error") {
      this.error = result.error;
      return false;
    }
    this.error = null;
    return true;
  }
}

/** The revisions of the app window. */
export const revisionStore = new RevisionStore();
