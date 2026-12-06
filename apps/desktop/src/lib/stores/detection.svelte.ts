/**
 * Auto detect in the window (A.12, FR-REC-03, FR-DOC-08, ADR 0006): the Detect dialog with the
 * choice of sheets, the progress of the job, the result and the offer of the title block. Rust
 * detects, adds the proposals as one undo step and builds the offer (`detection.rs`); this
 * store keeps what the dialog shows and sends the user's choices. The proposals arrive in the
 * review queue as a `project-patched` event, like every other change.
 */

import {
  commands,
  events,
  type CommandError,
  type DetectionFinished,
  type DetectionScope,
  type DetectionSummary,
  type DetectedTitleBlock,
  type GeneralOffer,
  type JobId,
  type JobProgress,
  type ProjectPatched,
  type SheetId,
  type TakeOver,
  type TitleBlockTaken,
} from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import { projectStore } from "./project.svelte";
import { toleranceStore } from "./tolerance.svelte";

/** What the store needs from Rust, replaceable in tests. */
export interface DetectionApi {
  startDetection(scope: DetectionScope): Promise<Result<JobId>>;
  takeOverTitleBlock(
    blocks: DetectedTitleBlock[],
    chosen: TakeOver[],
  ): Promise<Result<TitleBlockTaken>>;
  cancelJob(id: JobId): Promise<boolean>;
  onProgress(handler: (p: JobProgress) => void): Promise<() => void>;
  onFinished(handler: (f: DetectionFinished) => void): Promise<() => void>;
}

const tauriApi: DetectionApi = {
  startDetection: (scope) => commands.startDetection(scope),
  takeOverTitleBlock: (blocks, chosen) => commands.takeOverTitleBlock(blocks, chosen),
  cancelJob: (id) => commands.cancelJob(id),
  onProgress: (handler) => events.jobProgress.listen((e) => handler(e.payload)),
  onFinished: (handler) => events.detectionFinished.listen((e) => handler(e.payload)),
};

/** What the store needs of the project: the one edit path for the take over (MF D.7). */
export interface DetectionProject {
  readonly isOpen: boolean;
  attemptWith<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
  ): Promise<Result<T>>;
}

/** Where the offer to update characteristics goes after a new general tolerance. */
export interface GeneralOfferSink {
  offerGeneral(offer: GeneralOffer | null): void;
}

/** Which sheets the user chose. */
export type ScopeChoice = "sheet" | "all";

/** The Detect dialog. */
export type DetectState =
  | { state: "closed" }
  | { state: "choose" }
  | { state: "starting" }
  | { state: "running"; job: JobId; fraction: number; cancelling: boolean }
  | { state: "done"; summary: DetectionSummary }
  | { state: "cancelled" }
  | { state: "project_changed" }
  | { state: "failed"; error: CommandError };

/** The take over of the title block offer. */
export type TakeOverState =
  | { state: "idle" }
  | { state: "busy" }
  | { state: "taken" }
  | { state: "failed"; error: CommandError };

export class DetectionStore {
  current = $state.raw<DetectState>({ state: "closed" });
  /** The sheets the next run looks at. View state only. */
  scope = $state<ScopeChoice>("all");
  /** The settings of the offer the user ticked. */
  chosen = $state.raw<readonly TakeOver[]>([]);
  takeOver = $state.raw<TakeOverState>({ state: "idle" });
  readonly #api: DetectionApi;
  readonly #project: DetectionProject;
  readonly #tolerance: GeneralOfferSink;
  /** The end of a job that came before `start` knew its ID. */
  #early: DetectionFinished | null = null;
  /** Cancel was asked for before `start` knew the job ID. */
  #cancelOnStart = false;

  constructor(
    api: DetectionApi = tauriApi,
    project: DetectionProject = projectStore,
    tolerance: GeneralOfferSink = toleranceStore,
  ) {
    this.#api = api;
    this.#project = project;
    this.#tolerance = tolerance;
  }

  /** True while a job runs or is being started. */
  get running(): boolean {
    const s = this.current.state;
    return s === "starting" || s === "running";
  }

  /** Listens to the job events. Returns the function that stops listening. */
  async connect(): Promise<() => void> {
    const stops = await Promise.all([
      this.#api.onProgress((p) => {
        const current = this.current;
        if (current.state === "running" && current.job === p.id) {
          this.current = { ...current, fraction: Math.max(current.fraction, p.fraction ?? 0) };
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

  /** Opens the dialog with the choice of sheets; a running job stays shown. */
  open(): void {
    if (!this.running) {
      this.current = { state: "choose" };
      this.takeOver = { state: "idle" };
    }
  }

  /** Applies the end of a detection job. Events of other jobs are kept for `start`. */
  finished(f: DetectionFinished): void {
    const current = this.current;
    if (current.state !== "running" || current.job !== f.id) {
      this.#early = f;
      return;
    }
    switch (f.outcome.state) {
      case "done": {
        const offer = f.outcome.summary.title_block;
        this.chosen = offer?.settings.filter((s) => s.available).map((s) => s.setting) ?? [];
        this.takeOver = { state: "idle" };
        this.current = { state: "done", summary: f.outcome.summary };
        break;
      }
      case "project_changed":
        this.current = { state: "project_changed" };
        break;
      case "cancelled":
        this.current = { state: "cancelled" };
        break;
      case "failed":
        this.current = { state: "failed", error: f.outcome.error };
        break;
    }
  }

  /** Starts a run on the chosen sheets; `sheet` is the sheet on screen. */
  async start(sheet: SheetId | undefined): Promise<void> {
    if (this.running || !this.#project.isOpen) {
      return;
    }
    const scope: DetectionScope =
      this.scope === "sheet" && sheet !== undefined
        ? { scope: "sheet", sheet }
        : { scope: "all_sheets" };
    this.current = { state: "starting" };
    this.#cancelOnStart = false;
    const result = await callCommand(() => this.#api.startDetection(scope));
    if (result.status === "error") {
      this.current = { state: "failed", error: result.error };
      return;
    }
    this.current = { state: "running", job: result.data, fraction: 0, cancelling: false };
    // The job may have ended before the command answered.
    const early = this.#early;
    this.#early = null;
    if (early?.id === result.data) {
      this.finished(early);
    } else if (this.#cancelOnStart) {
      await this.cancel();
    }
  }

  /** Asks the running job to stop; it ends as cancelled and adds nothing. */
  async cancel(): Promise<void> {
    const current = this.current;
    if (current.state === "running" && !current.cancelling) {
      this.current = { ...current, cancelling: true };
      await this.#api.cancelJob(current.job);
    }
  }

  /**
   * Closes the dialog. A running job is cancelled instead, and the dialog stays open until the
   * job says it ended, so the user sees that nothing was added.
   */
  async close(): Promise<void> {
    const current = this.current;
    if (current.state === "running") {
      await this.cancel();
      return;
    }
    if (current.state === "starting") {
      this.#cancelOnStart = true; // Cancelled as soon as the job ID is known.
      return;
    }
    this.current = { state: "closed" };
    this.takeOver = { state: "idle" };
  }

  /** Ticks or unticks one setting of the offer. */
  toggle(setting: TakeOver, on: boolean): void {
    const rest = this.chosen.filter((s) => s !== setting);
    this.chosen = on ? [...rest, setting] : rest;
  }

  /**
   * Takes over the title block of the last run with the ticked settings as one undo step. A
   * new general tolerance leads to the offer to update the characteristics (M3 decision 22).
   */
  async takeOverTitleBlock(): Promise<boolean> {
    const current = this.current;
    const offer = current.state === "done" ? current.summary.title_block : null;
    if (offer === null || this.takeOver.state === "busy") {
      return false;
    }
    this.takeOver = { state: "busy" };
    const result = await this.#project.attemptWith(
      () => this.#api.takeOverTitleBlock(offer.blocks, [...this.chosen]),
      (taken) => taken.patched,
    );
    if (result.status === "error") {
      this.takeOver = { state: "failed", error: result.error };
      return false;
    }
    this.takeOver = { state: "taken" };
    this.#tolerance.offerGeneral(result.data.general_offer);
    return true;
  }
}

/** Auto detect of the app window. */
export const detectionStore = new DetectionStore();
