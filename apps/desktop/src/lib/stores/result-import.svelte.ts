/**
 * Result import from CSV and spreadsheet files (FR-MEA-04, A.4). Rust reads the file, suggests a
 * mapping from its header row, plans the import and applies it as one undo step; this store
 * holds what the dialog shows: the file, the mapping being edited, the policy for cells that
 * hold a result already, the preview Rust last returned and the saved mappings of the user
 * (rule 2: nothing here parses a value or decides a match).
 *
 * The file is chosen in a native dialog opened by Rust (`open_result_file`), so the webview
 * never names a path (NFR-SEC-01). Every change of the mapping asks for a new preview; a late
 * answer of an older request is dropped.
 */

import {
  commands,
  type CommandError,
  type ConflictPolicy,
  type ImportMapping,
  type ImportPreview,
  type ImportProfile,
  type ProjectPatched,
  type ResultFileInfo,
  type ResultFileOpened,
  type ResultFileReason,
  type ResultImportApplied,
} from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import { projectStore } from "./project.svelte";

/** The commands the store calls. The generated `commands` in the app, fakes in tests. */
export interface ResultImportApi {
  openResultFile(): Promise<Result<ResultFileOpened>>;
  previewResultImport(
    mapping: ImportMapping,
    policy: ConflictPolicy,
  ): Promise<Result<ImportPreview>>;
  applyResultImport(
    mapping: ImportMapping,
    policy: ConflictPolicy,
  ): Promise<Result<ResultImportApplied>>;
  closeResultImport(): Promise<Result<null>>;
  resultImportProfiles(): Promise<Result<ImportProfile[]>>;
  saveResultImportProfile(name: string, mapping: ImportMapping): Promise<Result<ImportProfile[]>>;
  deleteResultImportProfile(name: string): Promise<Result<ImportProfile[]>>;
}

/** What the project store offers: edits that Rust builds, in turn with the other edits. */
export interface ResultImportProject {
  readonly isOpen: boolean;
  attemptWith<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
  ): Promise<Result<T>>;
}

/** A refused file: the reason and Rust's diagnostic text. */
export interface FileRefusal {
  reason: ResultFileReason;
  message: string;
}

/** What the last import did, for the confirmation line. */
export interface ImportDone {
  results: number;
  newParts: number;
  fileName: string;
}

export class ResultImportStore {
  /** The file the dialog works on; `null` while the dialog shows nothing or a refusal. */
  file = $state.raw<ResultFileInfo | null>(null);
  /** Why the chosen file was refused; shown in the dialog instead of the mapping. */
  refusal = $state.raw<FileRefusal | null>(null);
  /** The mapping being edited. */
  mapping = $state.raw<ImportMapping | null>(null);
  /** What happens to a cell that holds a different result. Default: keep it. */
  policy = $state<ConflictPolicy>("skip");
  /** What Rust says the import would do; `null` until the first answer. */
  preview = $state.raw<ImportPreview | null>(null);
  /** The saved mappings of the user. */
  profiles = $state.raw<readonly ImportProfile[]>([]);
  /** Name of the saved mapping in use, empty for the suggested or an edited one. */
  profile = $state("");
  /** Why the last call failed, `null` if it worked. */
  error = $state.raw<CommandError | null>(null);
  /** True while a call runs. */
  busy = $state(false);
  /** What the last import did, `null` before the first. */
  done = $state.raw<ImportDone | null>(null);

  readonly #api: ResultImportApi;
  readonly #project: ResultImportProject;
  #seq = 0;

  constructor(api: ResultImportApi = commands, project: ResultImportProject = projectStore) {
    this.#api = api;
    this.#project = project;
  }

  /** True while the dialog is on screen: with a file or with a refusal. */
  get open(): boolean {
    return this.file !== null || this.refusal !== null;
  }

  /** The suggested mapping of the file, to go back to. */
  get suggested(): ImportMapping | null {
    return this.file?.suggested ?? null;
  }

  /**
   * Lets the user choose a file (Rust opens the dialog), then shows the dialog with the mapping
   * Rust suggests and its preview. A cancelled dialog changes nothing.
   */
  async start(): Promise<void> {
    if (this.busy || !this.#project.isOpen) {
      return;
    }
    this.busy = true;
    try {
      const result = await callCommand(() => this.#api.openResultFile());
      if (result.status === "error") {
        this.error = result.error;
        return;
      }
      this.error = null;
      const opened = result.data;
      if (opened.result === "refused") {
        this.#reset();
        this.refusal = { reason: opened.reason, message: opened.message };
      } else if (opened.result === "opened") {
        this.#reset();
        this.file = opened.file;
        this.mapping = opened.file.suggested;
        this.profiles = opened.file.profiles;
        await this.refreshPreview();
      }
    } finally {
      this.busy = false;
    }
  }

  #reset(): void {
    this.#seq++;
    this.file = null;
    this.refusal = null;
    this.mapping = null;
    this.preview = null;
    this.policy = "skip";
    this.profile = "";
    this.error = null;
  }

  /** Changes parts of the mapping and asks for a new preview. */
  async setMapping(change: Partial<ImportMapping>): Promise<void> {
    if (this.mapping === null) {
      return;
    }
    this.mapping = { ...this.mapping, ...change };
    this.profile = "";
    await this.refreshPreview();
  }

  /** Chooses what happens to a cell that holds a different result, and asks again. */
  async setPolicy(policy: ConflictPolicy): Promise<void> {
    this.policy = policy;
    await this.refreshPreview();
  }

  /** Uses the saved mapping `name`; an empty name goes back to the suggested mapping. */
  async chooseProfile(name: string): Promise<void> {
    const saved = this.profiles.find((p) => p.name === name);
    const mapping = saved?.mapping ?? this.suggested;
    if (mapping === null) {
      return;
    }
    this.mapping = mapping;
    this.profile = saved === undefined ? "" : name;
    await this.refreshPreview();
  }

  /** Asks Rust what the import would do now; an older answer arriving late is dropped. */
  async refreshPreview(): Promise<void> {
    const mapping = this.mapping;
    if (mapping === null) {
      return;
    }
    const seq = ++this.#seq;
    const result = await callCommand(() => this.#api.previewResultImport(mapping, this.policy));
    if (seq !== this.#seq) {
      return;
    }
    if (result.status === "ok") {
      this.preview = result.data;
      this.error = null;
    } else {
      this.error = result.error;
    }
  }

  /** True if the import can run: a mapping that fits and at least one value to write. */
  get canImport(): boolean {
    const p = this.preview;
    return !this.busy && p !== null && p.problem === null && p.results > 0;
  }

  /**
   * Imports as one undo step. On success the dialog closes and `done` says what was written;
   * a refusal stays in `error` with the dialog open.
   */
  async apply(): Promise<boolean> {
    const mapping = this.mapping;
    if (mapping === null || !this.canImport) {
      return false;
    }
    this.busy = true;
    const seq = ++this.#seq;
    try {
      const fileName = this.file?.name ?? "";
      const result = await this.#project.attemptWith(
        () => this.#api.applyResultImport(mapping, this.policy),
        (applied) => applied.patched,
      );
      if (result.status === "error") {
        this.error = result.error;
        return false;
      }
      if (seq !== this.#seq) {
        return false;
      }
      this.done = {
        results: result.data.results,
        newParts: result.data.new_parts,
        fileName,
      };
      await this.close();
      return true;
    } finally {
      this.busy = false;
    }
  }

  /** Saves the mapping being edited under `name` (replaces a mapping of that name). */
  async saveProfile(name: string): Promise<boolean> {
    const mapping = this.mapping;
    if (mapping === null) {
      return false;
    }
    const result = await callCommand(() => this.#api.saveResultImportProfile(name, mapping));
    if (result.status === "error") {
      this.error = result.error;
      return false;
    }
    this.error = null;
    this.profiles = result.data;
    this.profile = result.data.find((p) => p.name === name.trim())?.name ?? "";
    return true;
  }

  /** Deletes the saved mapping `name`. */
  async deleteProfile(name: string): Promise<void> {
    const result = await callCommand(() => this.#api.deleteResultImportProfile(name));
    if (result.status === "error") {
      this.error = result.error;
      return;
    }
    this.error = null;
    this.profiles = result.data;
    if (this.profile === name) {
      this.profile = "";
    }
  }

  /** Closes the dialog and lets Rust forget the file. */
  async close(): Promise<void> {
    this.#reset();
    await callCommand(() => this.#api.closeResultImport());
  }
}

export const resultImport = new ResultImportStore();
