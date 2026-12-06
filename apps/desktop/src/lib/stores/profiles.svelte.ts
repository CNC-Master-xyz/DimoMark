/**
 * Customer profiles (FR-SET-01, FR-SET-02). Rust keeps the library in the app data folder, reads
 * and checks the files, resolves the general tolerance of a profile against its tables and
 * applies a profile to the open project as one undoable command (ADR 0001). This store mirrors
 * the library, sends the commands and keeps the view state of the profile editor and of the
 * dialog that applies a profile. It decides nothing about what a profile sets.
 */

import {
  commands,
  type CommandError,
  type GeneralOffer,
  type Profile,
  type ProfileApplied,
  type ProfileChoices,
  type ProfileEntry,
  type ProfileFileExport,
  type ProfileImport,
  type ProfilePreview,
  type ProfileSaved,
  type ProjectPatched,
  type ReportDocument,
} from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import { Followed } from "./follow.svelte";
import { projectStore, type ProjectStore } from "./project.svelte";
import { toleranceStore } from "./tolerance.svelte";

/** The profile commands. The generated `commands` in the app, fakes in tests. */
export interface ProfileApi {
  profileLibrary(): Promise<Result<ProfileEntry[]>>;
  profileChoices(): Promise<Result<ProfileChoices>>;
  saveProfile(id: string | null, profile: Profile): Promise<Result<ProfileSaved>>;
  renameProfile(id: string, name: string): Promise<Result<ProfileSaved>>;
  deleteProfile(id: string): Promise<Result<ProfileEntry[]>>;
  importProfile(): Promise<Result<ProfileImport>>;
  exportProfile(id: string): Promise<Result<ProfileFileExport>>;
  saveProjectAsProfile(name: string, report: ReportDocument): Promise<Result<ProfileSaved>>;
  previewProfile(id: string): Promise<Result<ProfilePreview>>;
  applyProfile(id: string): Promise<Result<ProfileApplied>>;
  profileReport(): Promise<Result<ReportDocument | null>>;
}

/** What the store needs of the tolerance store: the offer after the general tolerance changed. */
export interface OfferTarget {
  offerGeneral(offer: GeneralOffer | null): void;
}

/** What the store needs of the project. */
export type ProfileProject = Pick<
  ProjectStore,
  "project" | "session" | "attemptWith" | "execute" | "revision"
>;

/** A line of confirmation after a library action, for the pane to show. */
export type ProfileNotice =
  | { kind: "saved"; name: string; skipped: ProfileSaved["skipped"] }
  | { kind: "imported"; name: string }
  | { kind: "exported"; file: string }
  | { kind: "deleted"; name: string }
  | { kind: "applied"; name: string; skipped: ProfilePreview["skipped"] };

/** The profile open in the editor: `id` is `null` for a profile that is not stored yet. */
export interface EditorState {
  id: string | null;
  profile: Profile;
}

/** A profile with the defaults of a new project (D-21 to D-26), named by the caller. */
export function newProfile(name: string): Profile {
  return {
    profile: { name },
    numbering: {
      strategy: "sheet_zone",
      multi_instance: "quantity",
      lock_on_issue: true,
      insert_when_locked: "next_free",
    },
    balloon: { shape: "circle", size_mm: 7, color: "#0057B8", leader: true },
    tolerance: { default_general: "", decimal_rules: [] },
    classification: { critical_markers: [] },
    export: { templates: [] },
  };
}

export class ProfileStore {
  /** The library, profiles by name, then the files that cannot be used. */
  entries = $state.raw<readonly ProfileEntry[]>([]);
  /** What the editor chooses from; `null` until Rust answered. */
  choices = $state.raw<ProfileChoices | null>(null);
  /** The last refusal of a library action, `null` after a good one. */
  error = $state.raw<CommandError | null>(null);
  /** What the last library action did, for a confirmation line. */
  notice = $state.raw<ProfileNotice | null>(null);
  busy = $state(false);
  /** The profile in the editor dialog, `null` while it is closed. */
  editing = $state.raw<EditorState | null>(null);
  /** Whether the dialog that applies a profile is open. */
  applyOpen = $state(false);
  /** The profile the apply dialog starts with, `null` for none chosen. */
  applyId = $state<string | null>(null);

  readonly #api: ProfileApi;
  readonly #project: ProfileProject;
  readonly #offer: OfferTarget;

  constructor(
    api: ProfileApi = commands,
    project: ProfileProject = projectStore,
    offer: OfferTarget = toleranceStore,
  ) {
    this.#api = api;
    this.#project = project;
    this.#offer = offer;
  }

  /** The profiles that can be applied, by name. */
  get usable(): readonly ProfileEntry[] {
    return this.entries.filter((e) => e.profile !== null);
  }

  /** The entry with this ID. */
  entry(id: string): ProfileEntry | undefined {
    return this.entries.find((e) => e.id === id);
  }

  /** Reads the library and the editor choices. Keeps the old list when Rust cannot answer. */
  async load(): Promise<void> {
    const [library, choices] = await Promise.all([
      callCommand(() => this.#api.profileLibrary()),
      this.choices === null ? callCommand(() => this.#api.profileChoices()) : Promise.resolve(null),
    ]);
    if (library.status === "ok") {
      this.entries = library.data;
    } else {
      this.error = library.error;
    }
    if (choices?.status === "ok") {
      this.choices = choices.data;
    }
  }

  async #library<T>(
    call: () => Promise<Result<T>>,
    done: (data: T) => ProfileNotice | null,
    take: (data: T) => readonly ProfileEntry[] | null,
  ): Promise<T | undefined> {
    if (this.busy) {
      return undefined;
    }
    this.busy = true;
    try {
      const result = await callCommand(call);
      if (result.status === "error") {
        this.error = result.error;
        this.notice = null;
        return undefined;
      }
      this.error = null;
      const entries = take(result.data);
      if (entries !== null) {
        this.entries = entries;
      }
      this.notice = done(result.data);
      return result.data;
    } finally {
      this.busy = false;
    }
  }

  /** Stores a profile in the library: a new one for `id` `null`, else a replacement. */
  save(id: string | null, profile: Profile): Promise<ProfileSaved | undefined> {
    return this.#library(
      () => this.#api.saveProfile(id, profile),
      () => null,
      (saved) => saved.entries,
    );
  }

  /** Gives a library profile another name. */
  rename(id: string, name: string): Promise<ProfileSaved | undefined> {
    return this.#library(
      () => this.#api.renameProfile(id, name),
      () => null,
      (saved) => saved.entries,
    );
  }

  /** Removes a profile file; projects keep the copy they were given. */
  async remove(id: string): Promise<boolean> {
    const name = this.entry(id)?.profile?.profile.name ?? id;
    const entries = await this.#library(
      () => this.#api.deleteProfile(id),
      () => ({ kind: "deleted", name }),
      (list) => list,
    );
    return entries !== undefined;
  }

  /** Lets the user pick a profile file (Rust opens the dialog) and adds it to the library. */
  async importFile(): Promise<void> {
    await this.#library(
      () => this.#api.importProfile(),
      (imported) => {
        if (imported.result === "cancelled") {
          return null;
        }
        const name = imported.entries.find((e) => e.id === imported.id)?.profile?.profile.name;
        return { kind: "imported", name: name ?? imported.id };
      },
      (imported) => (imported.result === "imported" ? imported.entries : null),
    );
  }

  /** Lets the user choose where to write a profile file. */
  async exportFile(id: string): Promise<void> {
    await this.#library(
      () => this.#api.exportProfile(id),
      (exported) =>
        exported.result === "exported" ? { kind: "exported", file: exported.file_name } : null,
      () => null,
    );
  }

  /** Saves the settings of the open project as a new profile (FR-SET-01). */
  async saveCurrent(name: string, report: ReportDocument): Promise<ProfileSaved | undefined> {
    return this.#library(
      () => this.#api.saveProjectAsProfile(name, report),
      (saved) => ({ kind: "saved", name, skipped: saved.skipped }),
      (saved) => saved.entries,
    );
  }

  /** What applying the profile would change and leave out; changes nothing. */
  preview(id: string): Promise<Result<ProfilePreview>> {
    return callCommand(() => this.#api.previewProfile(id));
  }

  /**
   * Applies a library profile to the open project as one undo step. The refusal comes back in
   * the result, for the dialog that asked. After a change of the general tolerance the offer
   * to update characteristics is set (M3 decision 22).
   */
  async apply(id: string): Promise<Result<ProfileApplied>> {
    const name = this.entry(id)?.profile?.profile.name ?? id;
    this.#offer.offerGeneral(null);
    const result = await this.#project.attemptWith(
      () => this.#api.applyProfile(id),
      (applied): ProjectPatched => applied.patched,
    );
    if (result.status === "ok") {
      this.#offer.offerGeneral(result.data.general_offer);
      this.notice = { kind: "applied", name, skipped: result.data.preview.skipped };
    }
    return result;
  }

  /** Removes the profile from the project; settings stay as they are. One undo step. */
  async clear(): Promise<void> {
    await this.#project.execute({ type: "clear_profile" });
  }

  /** Opens the editor for a new profile or for a library profile. */
  edit(id: string | null): void {
    const profile = id === null ? newProfile("") : this.entry(id)?.profile;
    if (profile) {
      this.editing = { id, profile: structuredClone($state.snapshot(profile)) };
    }
  }

  /** Opens the editor for a profile that is not stored yet, with the given values. */
  editNew(profile: Profile): void {
    this.editing = { id: null, profile: structuredClone(profile) };
  }

  closeEditor(): void {
    this.editing = null;
  }

  /** Opens the dialog that applies a profile, with `id` chosen if given. */
  openApply(id: string | null = null): void {
    this.applyId = id;
    this.applyOpen = true;
  }

  closeApply(): void {
    this.applyOpen = false;
  }

  /**
   * The report the profile of the open project preselects on the Report tab, asked from Rust
   * whenever the project's profile changes (MF D.8). `deliver` gets the report, or `null`.
   */
  followReport(
    deliver: (kind: ReportDocument | null) => void,
  ): Followed<string, ReportDocument | null> {
    const followed = new Followed<string, ReportDocument | null>({
      // A text, so an edit that leaves the templates alone does not choose the report again.
      key: () => {
        const profile = this.#project.project?.profile;
        return profile
          ? `${String(this.#project.session)}|${profile.export.templates.join(",")}`
          : null;
      },
      load: async () => {
        const result = await callCommand(() => this.#api.profileReport());
        return result.status === "ok" ? result.data : null;
      },
      deliver: (kind) => {
        deliver(kind);
      },
    });
    return followed;
  }
}

/** The profiles of the app window. */
export const profileStore = new ProfileStore();
