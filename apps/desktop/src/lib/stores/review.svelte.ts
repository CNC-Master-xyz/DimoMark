/**
 * The review queue and the coverage view (A.10, FR-REV-01 to FR-REV-07, spec 08 stage 10,
 * ADR 0006). View state only (rule 2): Rust builds the queue in its order, counts what is
 * uncovered and builds the batch commands; this store keeps the filter, the active entry, the
 * batch threshold and whether the coverage is shown, and sends every change as one undoable
 * document command through the project store (MF D.7).
 *
 * Queue, explanation and coverage follow the project (MF D.8): every change, undo and redo
 * asks again, so a review action never has to refresh anything by hand.
 */

import {
  commands,
  DEFAULT_ACCEPT_THRESHOLD,
  type CharacteristicStatus,
  type Command,
  type CommandError,
  type CoverageCount,
  type FieldValue,
  type IgnoredRegion,
  type Language,
  type OrientedBox,
  type Patch,
  type Permille,
  type Project,
  type ProjectPatched,
  type ReviewBatch,
  type ReviewBatchSizes,
  type ReviewEntry,
  type ReviewFilter,
  type ReviewItem,
  type ReviewQueue,
  type ReviewStateFilter,
  type Sheet,
  type SheetCoverage,
  type SheetId,
  type UncoveredText,
} from "$lib/ipc/bindings";
import { callCommand, type Result } from "$lib/ipc/result";
import { explainLanguage } from "./box-select.svelte";
import { documentStore } from "./document.svelte";
import { Followed } from "./follow.svelte";
import { projectStore } from "./project.svelte";
import { view } from "./view.svelte";

/** The review commands. The generated `commands` in the app, a fake in tests. */
export interface ReviewApi {
  reviewQueue(filter: ReviewFilter): Promise<Result<ReviewQueue>>;
  reviewExplanation(item: ReviewItem, language: Language): Promise<Result<string | null>>;
  reviewBatch(batch: ReviewBatch): Promise<Result<ProjectPatched>>;
  reviewBatchSizes(
    threshold: Permille,
    sheet: SheetId | null,
    rejectSheet: SheetId | null,
  ): Promise<Result<ReviewBatchSizes>>;
  sheetCoverageOf(sheet: SheetId): Promise<Result<SheetCoverage>>;
  coverageCounts(): Promise<Result<CoverageCount[]>>;
}

/** What the store needs of the project: its state and the one edit path (MF D.7). */
export interface ReviewProject {
  readonly project: Project | null;
  readonly revision: number;
  readonly session: number;
  readonly sheets: readonly Sheet[];
  execute(command: Command): Promise<Patch | undefined>;
  editWith<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
  ): Promise<T | undefined>;
}

/** Where the store is shown, so it asks Rust only while someone looks. */
export interface ReviewContext {
  /** True while the Review area is on screen. */
  shown: () => boolean;
  /** The sheet shown in the viewport, `undefined` without one. */
  shownSheet: () => SheetId | undefined;
}

/** State filters in the order the picker lists them. */
export const STATE_FILTERS: readonly ReviewStateFilter[] = [
  "open",
  "proposed",
  "accepted",
  "verified",
  "rejected",
  "all",
];

/** Stable key of a queue entry, for lists and the active entry. */
export function itemKey(item: ReviewItem): string {
  return `${item.type}:${item.id}`;
}

/** The text of an uncovered run as the coverage list shows it. */
function uncoveredKey(u: UncoveredText): string {
  const c = u.region.center;
  return `${(c.x ?? 0).toFixed(2)},${(c.y ?? 0).toFixed(2)}:${u.text}`;
}

/** A request to show a region in the viewport; `seq` grows with every request. */
export interface RevealRequest {
  sheet: SheetId;
  region: OrientedBox;
  seq: number;
}

export class ReviewStore {
  /** Sheet filter of the queue, `null` for every sheet. */
  sheet = $state<SheetId | null>(null);
  /** State filter of the queue. */
  state = $state<ReviewStateFilter>("open");
  /** The queue as Rust sorted it, for the filter; `null` before the first answer. */
  queue = $state.raw<ReviewQueue | null>(null);
  /** Key of the active entry ({@link itemKey}). */
  activeKey = $state<string | null>(null);
  /** Batch accept threshold in permille (D-* has none; 900 by default, decision of A.10). */
  threshold = $state<number>(DEFAULT_ACCEPT_THRESHOLD);
  /** Explanation of the active entry's limits in the UI language. */
  explanation = $state.raw<string | null>(null);
  /** Shows uncovered drawing text on the drawing and in the pane (FR-REV-05). */
  coverageOn = $state(false);
  /** Coverage of the shown sheet while {@link coverageOn}. */
  coverage = $state.raw<SheetCoverage | null>(null);
  /** Uncovered text per sheet while {@link coverageOn}, for the badges of the sheet tabs. */
  counts = $state.raw<readonly CoverageCount[]>([]);
  /** What the batch steps would act on, from Rust; `null` before the first answer. */
  sizes = $state.raw<ReviewBatchSizes | null>(null);
  /** The uncovered run picked in the coverage list. */
  pickedText = $state<string | null>(null);
  /** The last request to show a region in the viewport. */
  reveal = $state.raw<RevealRequest | null>(null);
  /** Raised to move the keyboard focus into the first field of the card (E). */
  editRequest = $state(0);
  error = $state.raw<CommandError | null>(null);

  readonly #api: ReviewApi;
  readonly #project: ReviewProject;
  readonly #context: ReviewContext;
  #revealSeq = 0;
  readonly #followers: Followed<unknown, unknown>[];

  constructor(
    api: ReviewApi = commands,
    project: ReviewProject = projectStore,
    context: ReviewContext = {
      shown: () => view.current === "review",
      shownSheet: () => projectStore.sheets[documentStore.sheet]?.id,
    },
  ) {
    this.#api = api;
    this.#project = project;
    this.#context = context;
    const queue = new Followed<ReviewFilter, Result<ReviewQueue>>({
      key: () => {
        void project.revision;
        void project.session;
        if (project.project === null || !context.shown()) {
          return null;
        }
        return { sheet: this.sheet, state: this.state };
      },
      load: (filter) => callCommand(() => api.reviewQueue(filter)),
      deliver: (result) => {
        if (result === null) {
          return;
        }
        if (result.status === "ok") {
          this.queue = result.data;
          this.error = null;
          this.#keepActive();
        } else {
          this.error = result.error;
        }
      },
    });
    const explanation = new Followed<
      { item: ReviewItem; language: Language },
      Result<string | null>
    >({
      key: () => {
        void project.revision;
        const entry = this.active;
        return entry === null || !context.shown()
          ? null
          : { item: entry.item, language: explainLanguage() };
      },
      load: (k) => callCommand(() => api.reviewExplanation(k.item, k.language)),
      deliver: (result) => {
        this.explanation = result?.status === "ok" ? result.data : null;
      },
    });
    const coverage = new Followed<SheetId, Result<SheetCoverage>>({
      key: () => {
        void project.revision;
        void project.session;
        const sheet = context.shownSheet();
        return !this.coverageOn || project.project === null || sheet === undefined ? null : sheet;
      },
      load: (sheet) => callCommand(() => api.sheetCoverageOf(sheet)),
      deliver: (result) => {
        this.coverage = result?.status === "ok" ? result.data : null;
        if (result?.status === "error") {
          this.error = result.error;
        }
      },
    });
    const counts = new Followed<number, Result<CoverageCount[]>>({
      key: () => {
        void project.session;
        return !this.coverageOn || project.project === null ? null : project.revision;
      },
      load: () => callCommand(() => api.coverageCounts()),
      deliver: (result) => {
        this.counts = result?.status === "ok" ? result.data : [];
      },
    });
    const sizes = new Followed<
      { threshold: Permille; sheet: SheetId | null; reject: SheetId | null; revision: number },
      Result<ReviewBatchSizes>
    >({
      key: () => {
        void project.session;
        if (project.project === null || !context.shown()) {
          return null;
        }
        return {
          threshold: this.threshold,
          sheet: this.sheet,
          reject: this.rejectTarget ?? null,
          revision: project.revision,
        };
      },
      load: (k) => callCommand(() => api.reviewBatchSizes(k.threshold, k.sheet, k.reject)),
      deliver: (result) => {
        this.sizes = result?.status === "ok" ? result.data : null;
      },
    });
    this.#followers = [queue, explanation, coverage, counts, sizes] as Followed<unknown, unknown>[];
  }

  #stop: (() => void) | null = null;

  /** Follows the project for as long as the app runs (the store of the app window). */
  follow(): void {
    this.#stop ??= $effect.root(() => {
      for (const f of this.#followers) {
        f.follow();
      }
    });
  }

  /** Ends {@link follow} (tests). */
  stopFollowing(): void {
    this.#stop?.();
    this.#stop = null;
  }

  /** Asks Rust again for everything shown, for tests that drive the store by hand. */
  async refresh(): Promise<void> {
    await Promise.all(this.#followers.map((f) => f.refresh()));
  }

  get entries(): readonly ReviewEntry[] {
    return this.queue?.entries ?? [];
  }

  /** Index of the active entry in {@link entries}, `-1` without one. */
  readonly activeIndex = $derived.by(() => {
    const key = this.activeKey;
    return key === null ? -1 : this.entries.findIndex((e) => itemKey(e.item) === key);
  });

  /** The active entry, `null` when none is active. */
  get active(): ReviewEntry | null {
    return this.entries[this.activeIndex] ?? null;
  }

  /** The uncovered text of the shown sheet, empty while the coverage is off. */
  get uncovered(): readonly UncoveredText[] {
    return this.coverage?.uncovered ?? [];
  }

  /** Uncovered runs of a sheet for its badge, `null` while the coverage is off or unknown. */
  uncoveredOn(sheet: SheetId): number | null {
    const count = this.counts.find((c) => c.sheet === sheet);
    return !this.coverageOn || count === undefined || !count.has_text ? null : count.uncovered;
  }

  /** The active entry left the queue (accepted under another filter, undo): keep a neighbour. */
  #keepActive(): void {
    if (this.activeKey !== null && this.activeIndex >= 0) {
      return;
    }
    const first = this.entries[0];
    this.activeKey = first === undefined ? null : itemKey(first.item);
  }

  /** Makes entry `index` active and shows its source region in the viewport. */
  select(index: number): void {
    const entry = this.entries[index];
    if (entry === undefined) {
      return;
    }
    this.activeKey = itemKey(entry.item);
    this.showEntry(entry);
  }

  /** Shows the source region of `entry` in the viewport (FR-REV-03). */
  showEntry(entry: ReviewEntry): void {
    if (entry.sheet !== null && entry.region !== null) {
      this.showRegion(entry.sheet, entry.region);
    }
  }

  showRegion(sheet: SheetId, region: OrientedBox): void {
    this.reveal = { sheet, region, seq: ++this.#revealSeq };
  }

  next(): void {
    this.select(Math.min(this.entries.length - 1, this.activeIndex + 1));
  }

  previous(): void {
    this.select(Math.max(0, this.activeIndex - 1));
  }

  setSheet(sheet: SheetId | null): void {
    this.sheet = sheet;
  }

  setState(state: ReviewStateFilter): void {
    this.state = state;
  }

  setThreshold(permille: number): void {
    if (Number.isFinite(permille)) {
      this.threshold = Math.min(1000, Math.max(0, Math.round(permille)));
    }
  }

  setCoverage(on: boolean): void {
    this.coverageOn = on;
    if (!on) {
      this.coverage = null;
      this.counts = [];
      this.pickedText = null;
    }
  }

  /**
   * The entry that becomes active after `entry` is handled: the next one, else the one before.
   * Chosen before the command runs, so the card moves on at once (FR-REV-04).
   */
  #after(entry: ReviewEntry): string | null {
    const i = this.entries.findIndex((e) => itemKey(e.item) === itemKey(entry.item));
    const next = this.entries[i + 1] ?? this.entries[i - 1];
    return next === undefined ? null : itemKey(next.item);
  }

  /** Runs `command` for the active entry and moves to the next one if it was accepted. */
  async #act(command: Command | null, moveOn: boolean): Promise<boolean> {
    const entry = this.active;
    if (entry === null || command === null) {
      return false;
    }
    // Move on before Rust answers, so a key held down or pressed again at once acts on the next
    // entry and never sends the same decision twice. A refused command comes back to the entry.
    const before = itemKey(entry.item);
    if (moveOn) {
      this.activeKey = this.#after(entry);
      const shown = this.active;
      if (shown !== null) {
        this.showEntry(shown);
      }
    }
    const patch = await this.#project.execute(command);
    if (patch === undefined) {
      if (moveOn) {
        this.activeKey = before;
      }
      return false;
    }
    return true;
  }

  /**
   * Accepts the active entry and moves on (Enter or A). A proposal becomes an accepted
   * characteristic with its balloon (ADR 0006); a proposed or rejected characteristic becomes
   * accepted. An accepted one only moves on.
   */
  async accept(): Promise<boolean> {
    const entry = this.active;
    if (entry === null) {
      return false;
    }
    if (entry.item.type === "proposal") {
      return this.#act({ type: "accept_pending", ids: [entry.item.id], insert_after: null }, true);
    }
    if (entry.state === "accepted" || entry.state === "verified") {
      this.next();
      return true;
    }
    return this.#act(statusCommand(entry.item.id, "accepted"), true);
  }

  /** Rejects the active entry and moves on (R or Delete). Nothing is deleted. */
  async reject(): Promise<boolean> {
    const entry = this.active;
    if (entry === null || entry.state === "rejected") {
      return false;
    }
    return this.#act(
      entry.item.type === "proposal"
        ? { type: "set_proposals_rejected", ids: [entry.item.id], rejected: true }
        : statusCommand(entry.item.id, "rejected"),
      true,
    );
  }

  /** Why the active entry cannot be marked verified, `null` when it can. */
  get verifyBlocked(): "nothing" | "proposal" | null {
    const entry = this.active;
    if (entry === null) {
      return "nothing";
    }
    return entry.item.type === "proposal" ? "proposal" : null;
  }

  /**
   * Marks the active characteristic as verified, the second look after accepting (V). A
   * verified one goes back to accepted. Pending proposals are accepted first.
   */
  async verify(): Promise<boolean> {
    const entry = this.active;
    if (entry === null || entry.item.type !== "characteristic") {
      return false;
    }
    const verified = entry.state === "verified";
    return this.#act(statusCommand(entry.item.id, verified ? "accepted" : "verified"), !verified);
  }

  /** Why the active entry cannot be ignored, `null` when it can. */
  get ignoreBlocked(): "nothing" | "characteristic" | null {
    const entry = this.active;
    if (entry === null || entry.sheet === null || entry.region === null) {
      return "nothing";
    }
    return entry.item.type === "characteristic" ? "characteristic" : null;
  }

  /**
   * Ignores the source text of the active proposal (I): the proposal is discarded and its
   * region is marked as text that needs no characteristic, in one undo step (FR-REV-05).
   */
  async ignore(): Promise<boolean> {
    const entry = this.active;
    if (this.ignoreBlocked !== null || entry === null || entry.item.type !== "proposal") {
      return false;
    }
    const sheet = entry.sheet;
    const region = entry.region;
    if (sheet === null || region === null) {
      return false;
    }
    return this.#act(
      {
        type: "batch",
        commands: [
          { type: "discard_proposals", ids: [entry.item.id] },
          {
            type: "ignore_regions",
            sheet,
            regions: [{ region, text: entry.requirement_text }],
          },
        ],
      },
      true,
    );
  }

  /** Changes one field of the active entry (card editors), one undo step. */
  async edit(value: FieldValue): Promise<boolean> {
    const entry = this.active;
    if (entry === null) {
      return false;
    }
    const command: Command =
      entry.item.type === "proposal"
        ? {
            type: "update_proposal",
            id: entry.item.id,
            values: [value],
            source: null,
            placement: null,
          }
        : { type: "update_fields", ids: [entry.item.id], values: [value] };
    return (await this.#project.execute(command)) !== undefined;
  }

  /** Asks the card to put the keyboard focus into its first field (E). */
  startEdit(): boolean {
    if (this.active === null) {
      return false;
    }
    this.editRequest += 1;
    return true;
  }

  /** Runs a batch Rust builds from the project as one undo step. */
  async #batch(batch: ReviewBatch): Promise<boolean> {
    const done = await this.#project.editWith(
      () => callCommand(() => this.#api.reviewBatch(batch)),
      (patched) => patched,
    );
    return done !== undefined && done.patch.changes.length > 0;
  }

  /** Accepts every pending proposal at or above {@link threshold} on the filtered sheet. */
  acceptAbove(): Promise<boolean> {
    return this.#batch({ type: "accept_above", threshold: this.threshold, sheet: this.sheet });
  }

  /** Rejects every pending proposal of `sheet`. */
  rejectSheet(sheet: SheetId): Promise<boolean> {
    return this.#batch({ type: "reject_sheet", sheet });
  }

  /** Removes the rejected proposals of the filtered sheet from the project. */
  discardRejected(): Promise<boolean> {
    return this.#batch({ type: "discard_rejected", sheet: this.sheet });
  }

  /**
   * How many proposals the batch accept takes (Rust counts with the batch's own rule), to name
   * it on the button and to disable it when there are none.
   */
  get aboveThreshold(): number {
    return this.sizes?.accept_above ?? 0;
  }

  /** Rejected proposals on the filtered sheet: what "Discard rejected" removes. */
  get rejectedCount(): number {
    return this.sizes?.discard_rejected ?? 0;
  }

  /** Open proposals on {@link rejectTarget}: what "Reject sheet" rejects. */
  get rejectableCount(): number {
    return this.sizes?.reject_sheet ?? 0;
  }

  /** The sheet "Reject sheet" acts on: the filtered one, else the shown one. */
  get rejectTarget(): SheetId | undefined {
    return this.sheet ?? this.#context.shownSheet();
  }

  /** Marks an uncovered run as text that needs no characteristic (I in the coverage list). */
  async ignoreText(text: UncoveredText): Promise<boolean> {
    const sheet = this.coverage?.sheet;
    if (sheet === undefined) {
      return false;
    }
    return (
      (await this.#project.execute({
        type: "ignore_regions",
        sheet,
        regions: [{ region: text.region, text: text.text }],
      })) !== undefined
    );
  }

  /** Takes the ignore mark of a region back; `region` as the sheet stores it. */
  async unignore(sheet: SheetId, region: IgnoredRegion): Promise<boolean> {
    return (
      (await this.#project.execute({ type: "unignore_regions", sheet, regions: [region] })) !==
      undefined
    );
  }

  /** Picks an uncovered run in the list and shows it on the drawing. */
  pickText(text: UncoveredText): void {
    const sheet = this.coverage?.sheet;
    this.pickedText = uncoveredKey(text);
    if (sheet !== undefined) {
      this.showRegion(sheet, text.region);
    }
  }

  isPicked(text: UncoveredText): boolean {
    return this.pickedText === uncoveredKey(text);
  }

  /** The ignored regions of the shown sheet, for the list under the uncovered text. */
  get ignoredOnShownSheet(): Sheet["ignored_regions"] {
    const id = this.#context.shownSheet();
    return this.#project.sheets.find((s) => s.id === id)?.ignored_regions ?? [];
  }
}

/** Verified and rejected characteristics are reviewed; the rest is open (FR-REV-07). */
export function isReviewed(state: CharacteristicStatus): boolean {
  return state === "verified" || state === "rejected";
}

function statusCommand(id: string, status: CharacteristicStatus): Command {
  return { type: "set_status", ids: [id], status };
}

/** The review store of the app window. */
export const reviewStore = new ReviewStore();
reviewStore.follow();
