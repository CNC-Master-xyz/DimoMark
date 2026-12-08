/**
 * Spreadsheet templates with placeholders (FR-EXP-05, A.24). Rust opens the file dialog, reads
 * the workbook, lists its placeholders, repeated rows and problems, and later fills a copy with
 * the values of the project. This store holds what the Export card shows: the chosen template as
 * Rust described it, why a file was refused, and the outcome of the last export (rule 2:
 * nothing here reads a workbook or decides what a placeholder is).
 *
 * The file is chosen in a native dialog opened by Rust, so the webview never names a path
 * (NFR-SEC-01).
 */

import {
  commands,
  type CommandError,
  type TemplateExportRequest,
  type TemplateExported,
  type TemplateInfo,
  type TemplateOpened,
  type SpreadsheetTemplateReason,
} from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import { settingsStore } from "./settings.svelte";

/** The commands the store calls. The generated `commands` in the app, fakes in tests. */
export interface TemplateApi {
  openSpreadsheetTemplate(): Promise<Result<TemplateOpened>>;
  exportSpreadsheetTemplate(request: TemplateExportRequest): Promise<Result<TemplateExported>>;
  closeSpreadsheetTemplate(): Promise<Result<null>>;
}

/** A refusal: the reason and Rust's diagnostic text. */
export interface TemplateRefusal {
  reason: SpreadsheetTemplateReason;
  message: string;
}

/** What the last export did. */
export interface TemplateDone {
  fileName: string;
  openError: CommandError | null;
}

/** The export settings the store reads when it exports. */
export interface TemplateSettings {
  readonly language: "en" | "de";
  readonly open_after_export: boolean;
}

export class SpreadsheetTemplateStore {
  /** The chosen template; `null` before a choice. */
  info = $state.raw<TemplateInfo | null>(null);
  /** Why the file that was chosen last was refused. */
  refusal = $state.raw<TemplateRefusal | null>(null);
  /** Why the last export did not happen. */
  exportRefusal = $state.raw<TemplateRefusal | null>(null);
  /** Why the last call failed, `null` if it worked. */
  error = $state.raw<CommandError | null>(null);
  /** What the last export did, `null` before the first or after another choice. */
  done = $state.raw<TemplateDone | null>(null);
  /** True while the file dialog is open or a call runs. */
  busy = $state(false);

  readonly #api: TemplateApi;
  readonly #settings: () => TemplateSettings;

  constructor(
    api: TemplateApi = commands,
    settings: () => TemplateSettings = () => settingsStore.current.export,
  ) {
    this.#api = api;
    this.#settings = settings;
  }

  /** True if a template is chosen and nothing in it stops the export. */
  get canExport(): boolean {
    return this.info !== null && !this.info.blocked && !this.busy;
  }

  /**
   * Lets the user choose a template (Rust opens the dialog). A cancelled dialog changes
   * nothing; a refused file is reported and the template chosen before stays.
   */
  async choose(): Promise<void> {
    if (this.busy) {
      return;
    }
    this.busy = true;
    try {
      const result = await callCommand(() => this.#api.openSpreadsheetTemplate());
      if (result.status === "error") {
        this.error = result.error;
        return;
      }
      this.error = null;
      const opened = result.data;
      if (opened.result === "refused") {
        // The template chosen before stays, in Rust and here.
        this.refusal = { reason: opened.reason, message: opened.message };
      } else if (opened.result === "opened") {
        this.#reset();
        this.info = opened.info;
      }
    } finally {
      this.busy = false;
    }
  }

  /** Asks for the target file and writes the filled copy. */
  async export(): Promise<void> {
    if (!this.canExport) {
      return;
    }
    this.busy = true;
    this.done = null;
    this.exportRefusal = null;
    try {
      const prefs = this.#settings();
      const result = await callCommand(() =>
        this.#api.exportSpreadsheetTemplate({
          language: prefs.language,
          open_after: prefs.open_after_export,
        }),
      );
      if (result.status === "error") {
        this.error = result.error;
        return;
      }
      this.error = null;
      const outcome = result.data;
      if (outcome.result === "refused") {
        this.exportRefusal = { reason: outcome.reason, message: outcome.message };
      } else if (outcome.result === "done") {
        this.done = { fileName: outcome.file_name, openError: outcome.open_error };
      }
    } finally {
      this.busy = false;
    }
  }

  /** Forgets the template, here and in Rust. */
  async clear(): Promise<void> {
    this.#reset();
    this.error = null;
    await callCommand(() => this.#api.closeSpreadsheetTemplate());
  }

  #reset(): void {
    this.info = null;
    this.refusal = null;
    this.exportRefusal = null;
    this.done = null;
  }
}

export const templateStore = new SpreadsheetTemplateStore();
