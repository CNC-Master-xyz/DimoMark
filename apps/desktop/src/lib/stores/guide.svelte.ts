/**
 * The guided example (R.8, NFR-UX-02): six steps on the demo drawing, shown in a pane on the
 * right. Whether the pane is shown is a setting of the user (`guide_open`, stored by Rust), so
 * Skip is remembered and Help or the File page open it again. Which steps are done is asked
 * from Rust (`guide_progress`), which reads it from the open project; nothing here decides a
 * step (rule 2). The answer follows the project (MF D.8).
 */

import { commands, type AppSettings, type GuideProgress, type Project } from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import { Followed } from "./follow.svelte";
import { projectStore } from "./project.svelte";
import { settingsStore } from "./settings.svelte";

/** The command the store asks. The generated `commands` in the app, a fake in tests. */
export interface GuideApi {
  guideProgress(): Promise<Result<GuideProgress>>;
}

/** What the store needs of the project: what makes the progress stale, and the demo drawing. */
export interface GuideProject {
  readonly project: Project | null;
  readonly session: number;
  readonly busy: boolean;
  openDemo(): Promise<boolean>;
}

/** What the store needs of the settings. */
export interface GuideSettings {
  readonly current: AppSettings;
  readonly firstRunPending: boolean;
  update(change: Partial<AppSettings>): Promise<boolean>;
}

export class GuideStore {
  /** The steps with their state as Rust last answered, `null` before the first answer. */
  progress = $state.raw<GuideProgress | null>(null);
  readonly #project: GuideProject;
  readonly #settings: GuideSettings;
  readonly #progressOf: Followed<true, Result<GuideProgress>>;
  #stop: (() => void) | null = null;

  constructor(
    api: GuideApi = commands,
    project: GuideProject = projectStore,
    settings: GuideSettings = settingsStore,
  ) {
    this.#project = project;
    this.#settings = settings;
    this.#progressOf = new Followed({
      // Every change of the project can finish a step; nothing is asked while the pane is
      // closed.
      key: () => {
        void project.project;
        void project.session;
        return this.visible ? true : null;
      },
      load: () => callCommand(() => api.guideProgress()),
      deliver: (result) => {
        if (result?.status === "ok") {
          this.progress = result.data;
        } else if (result === null) {
          this.progress = null;
        }
        // A refused question keeps the last answer: the next project change asks again.
      },
    });
  }

  /** Whether the pane is shown. Never under the first run dialog. */
  get visible(): boolean {
    return this.#settings.current.guide_open && !this.#settings.firstRunPending;
  }

  /** Whether the demo drawing can be opened now. */
  get busy(): boolean {
    return this.#project.busy;
  }

  /** Shows the pane (Help, the File page). */
  async open(): Promise<void> {
    if (!this.#settings.current.guide_open) {
      await this.#settings.update({ guide_open: true });
    }
  }

  /** Closes the pane (Skip, Close). It stays closed until it is opened again. */
  async close(): Promise<void> {
    if (this.#settings.current.guide_open) {
      await this.#settings.update({ guide_open: false });
    }
  }

  /** Opens the demo drawing as a new project and shows the pane: the first step. */
  async openDemo(): Promise<void> {
    if (await this.#project.openDemo()) {
      await this.open();
    }
  }

  /** Asks Rust now; for tests and callers that do not follow. */
  refresh(): Promise<void> {
    return this.#progressOf.refresh();
  }

  /**
   * Keeps the progress in step with the project for as long as the app runs, until
   * {@link stopFollowing}. The store of the app window follows from the start.
   */
  follow(): void {
    this.#stop ??= this.#progressOf.followAlways();
  }

  /** Ends {@link follow}, for tests. */
  stopFollowing(): void {
    this.#stop?.();
    this.#stop = null;
  }
}

/** The guided example of the app window. It follows the project from the start (MF D.8). */
export const guideStore = new GuideStore();
guideStore.follow();
