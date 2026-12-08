/**
 * Report templates of the user (A.22, FR-EXP-07, FR-EXP-08): the list of bundled and installed
 * template sets, the choice for the Report tab, import and export of template packs and
 * removing a set. Rust reads the template folder, checks every set and says which one a choice
 * stands for (`report_templates`); this store mirrors that and keeps the view state of the
 * card on the Report tab. It decides nothing about what a usable template is (rule 2).
 *
 * The choice is `exportStore.template`: the id of an installed set, `null` for the bundled one.
 * The user's choice is remembered in the settings (`export.report_template`); a customer
 * profile that names a template changes the choice for this session only.
 */

import { untrack } from "svelte";
import {
  commands,
  type CommandError,
  type ProfileTemplate,
  type ReportTemplates,
  type SkippedTemplate,
  type TemplatesExport,
  type TemplatesImport,
} from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import { exportStore, type ExportStore } from "$lib/stores/export.svelte";
import { Followed } from "$lib/stores/follow.svelte";
import { projectStore, type ProjectStore } from "$lib/stores/project.svelte";
import { settingsStore, type SettingsStore } from "$lib/stores/settings.svelte";

/** The template commands. The generated `commands` in the app, fakes in tests. */
export interface ReportTemplateApi {
  reportTemplates(requested: string | null): Promise<Result<ReportTemplates>>;
  importReportTemplates(): Promise<Result<TemplatesImport>>;
  exportReportTemplate(id: string): Promise<Result<TemplatesExport>>;
  removeReportTemplate(folder: string): Promise<Result<null>>;
  profileReportTemplate(): Promise<Result<ProfileTemplate | null>>;
}

const tauriApi: ReportTemplateApi = {
  reportTemplates: (requested) => commands.reportTemplates(requested),
  importReportTemplates: () => commands.importReportTemplates(),
  exportReportTemplate: (id) => commands.exportReportTemplate(id),
  removeReportTemplate: (folder) => commands.removeReportTemplate(folder),
  profileReportTemplate: () => commands.profileReportTemplate(),
};

/** A line of confirmation after an action of the card. */
export type TemplateNotice =
  | { kind: "imported"; imported: string[]; skipped: SkippedTemplate[] }
  | { kind: "exported"; file: string }
  | { kind: "removed"; name: string };

/** What the store needs of the other stores, replaceable in tests. */
export interface ReportTemplateDeps {
  settings: Pick<SettingsStore, "current" | "update">;
  exports: Pick<ExportStore, "template" | "document">;
  project: Pick<ProjectStore, "project" | "session">;
}

export class ReportTemplateStore {
  /** The templates and what the choice stands for, `null` before the first answer. */
  templates = $state.raw<ReportTemplates | null>(null);
  /** Why the last action failed. */
  error = $state.raw<CommandError | null>(null);
  /** The last action that worked. */
  notice = $state.raw<TemplateNotice | null>(null);
  /** The template the customer profile of the project names but that is not installed. */
  profileMissing = $state<string | null>(null);
  /** True while an import, export or removal runs. */
  busy = $state(false);

  readonly #api: ReportTemplateApi;
  readonly #deps: ReportTemplateDeps;
  #turn = 0;
  #listFailed = false;

  constructor(
    api: ReportTemplateApi = tauriApi,
    deps: ReportTemplateDeps = {
      settings: settingsStore,
      exports: exportStore,
      project: projectStore,
    },
  ) {
    this.#api = api;
    this.#deps = deps;
  }

  /** The choice: the id of an installed set, `null` for the bundled one. */
  get chosen(): string | null {
    return this.#deps.exports.template;
  }

  /** Asks Rust for the list and what the current choice stands for. */
  async load(): Promise<void> {
    const turn = ++this.#turn;
    const result = await callCommand(() => this.#api.reportTemplates(this.chosen));
    if (turn !== this.#turn) {
      return;
    }
    if (result.status === "ok") {
      this.templates = result.data;
      if (this.#listFailed) {
        // Only an error of the list itself is cleared; the error of an action stays.
        this.error = null;
        this.#listFailed = false;
      }
    } else {
      this.error = result.error;
      this.#listFailed = true;
    }
  }

  /**
   * The user chooses a template (`null`: the bundled one). Remembered in the settings, and the
   * preview and exports follow at once.
   */
  async choose(id: string | null): Promise<void> {
    this.#deps.exports.template = id;
    this.profileMissing = null;
    await this.#deps.settings.update({
      export: { ...this.#deps.settings.current.export, report_template: id },
    });
    await this.load();
  }

  /** Lets the user pick a pack file and installs its sets. */
  async importPack(): Promise<void> {
    await this.#act(async () => {
      const result = await callCommand(() => this.#api.importReportTemplates());
      if (result.status === "error") {
        return result.error;
      }
      if (result.data.result === "imported") {
        this.notice = {
          kind: "imported",
          imported: result.data.imported,
          skipped: result.data.skipped,
        };
      }
      return null;
    });
  }

  /** Lets the user save the set `id` as a pack file. */
  async exportPack(id: string): Promise<void> {
    await this.#act(async () => {
      const result = await callCommand(() => this.#api.exportReportTemplate(id));
      if (result.status === "error") {
        return result.error;
      }
      if (result.data.result === "exported") {
        this.notice = { kind: "exported", file: result.data.file_name };
      }
      return null;
    });
  }

  /** Deletes the template folder `folder`; `name` is shown in the confirmation. */
  async remove(folder: string, name: string): Promise<void> {
    await this.#act(async () => {
      const result = await callCommand(() => this.#api.removeReportTemplate(folder));
      if (result.status === "error") {
        return result.error;
      }
      this.notice = { kind: "removed", name };
      return null;
    });
  }

  async #act(work: () => Promise<CommandError | null>): Promise<void> {
    if (this.busy) {
      return;
    }
    this.busy = true;
    this.notice = null;
    try {
      this.error = await work();
    } finally {
      this.busy = false;
    }
    await this.load();
  }

  /** Asks Rust which template the profile of the open project names. */
  followProfile(): Followed<string, ProfileTemplate | null> {
    // A derived text: it changes only when the project or its list of templates changes, so an
    // edit of the project does not choose the template again.
    const key = $derived.by(() => {
      const profile = this.#deps.project.project?.profile;
      return profile
        ? `${String(this.#deps.project.session)}|${profile.export.templates.join(",")}`
        : null;
    });
    return new Followed<string, ProfileTemplate | null>({
      key: () => key,
      load: async () => {
        const result = await callCommand(() => this.#api.profileReportTemplate());
        return result.status === "ok" ? result.data : null;
      },
      deliver: (answer) => {
        this.profileMissing = answer?.missing ?? null;
        if (answer !== null) {
          // For this session only: the remembered choice of the user is not changed.
          this.#deps.exports.template = answer.template;
          this.#deps.exports.document = answer.document;
          void this.load();
        }
      },
    });
  }

  /**
   * Keeps the choice in step with the remembered setting and with the profile of the open
   * project. Call it once during setup of the app window.
   */
  follow(): void {
    const remembered = $derived(this.#deps.settings.current.export.report_template);
    $effect(() => {
      const id = remembered;
      untrack(() => {
        this.#deps.exports.template = id;
      });
    });
    this.followProfile().follow();
  }
}

export const reportTemplates = new ReportTemplateStore();
