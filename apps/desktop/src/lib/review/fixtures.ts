/**
 * Test data of the review queue (A.10): queue entries, pending proposals and a fake of the
 * review commands. Used by the store, component and keyboard tests.
 */

import type {
  CharacteristicStatus,
  Command,
  ConfidenceField,
  CoverageCount,
  OrientedBox,
  PendingProposal,
  Project,
  ProjectPatched,
  Proposal,
  ReviewBatch,
  ReviewBatchSizes,
  ReviewCounts,
  ReviewEntry,
  ReviewFilter,
  ReviewQueue,
  SheetCoverage,
  SheetId,
} from "$lib/ipc/bindings";
import type { Result } from "$lib/ipc/result";
import { SHEET_ID, emptyProject, status } from "$lib/stores/fixtures";
import type { ReviewApi, ReviewContext, ReviewProject } from "$lib/stores/review.svelte";

export const BOX: OrientedBox = {
  center: { x: 120, y: 80 },
  size: { width: 30, height: 6 },
  angle: 0,
};

/** One queue entry: `p<i>` for a proposal, `c<i>` for a characteristic. */
export function entry(
  i: number,
  type: "proposal" | "characteristic",
  state: CharacteristicStatus,
  overall: number | null,
  low: ConfidenceField[] = [],
): ReviewEntry {
  const id = `${type === "proposal" ? "p" : "c"}${String(i)}`;
  return {
    item: type === "proposal" ? { type, id } : { type, id },
    state,
    sheet: SHEET_ID,
    region: { ...BOX, center: { x: 100 + i * 10, y: 80 } },
    number: type === "characteristic" ? String(i) : null,
    kind: "linear",
    requirement_text: `${String(i)}.5`,
    confidence:
      overall === null
        ? null
        : { overall, fields: low.map((field) => ({ field, value: Math.max(0, overall - 100) })) },
    low_fields: low,
    parse_error: null,
    parse_hints: [],
  };
}

/** The proposal a pending proposal of the queue holds. */
export function proposal(text: string, overall: number | null): Proposal {
  return {
    kind: "linear",
    requirement_text: text,
    nominal: text,
    unit: "mm",
    upper_dev: "0.1",
    lower_dev: "-0.1",
    upper_limit: null,
    lower_limit: null,
    fit: null,
    derivation: null,
    quantity: 1,
    inspect: true,
    source: { sheet: SHEET_ID, region: BOX, text_source: { type: "pdf_text" }, raw_text: text },
    origin: "auto_detect",
    placement: { position: { x: 150, y: 60 }, anchor: { x: 135, y: 77 } },
    parse_error: null,
    parse_hints: [],
    role: "normal",
    classification: "none",
    geometric: null,
    parent: null,
    flag_note: null,
    confidence: overall === null ? null : { overall, fields: [] },
  };
}

export function pending(id: string, overall: number | null, rejected = false): PendingProposal {
  return { id, rejected, proposal: proposal(`${id}.5`, overall) };
}

function countsOf(entries: readonly ReviewEntry[]): ReviewCounts {
  const n = (state: CharacteristicStatus) => entries.filter((e) => e.state === state).length;
  return {
    proposed: n("proposed"),
    accepted: n("accepted"),
    verified: n("verified"),
    rejected: n("rejected"),
  };
}

export function queueOf(entries: ReviewEntry[]): ReviewQueue {
  return { entries, counts: countsOf(entries), total: countsOf(entries) };
}

/** Rust's side of the review: records requests and answers with what the test sets. */
export function fakeReview(queue: ReviewQueue = queueOf([])) {
  const filters: ReviewFilter[] = [];
  const batches: ReviewBatch[] = [];
  /** The arguments of every batch size question: threshold, sheet filter, reject sheet. */
  const sizeAsks: [number, SheetId | null, SheetId | null][] = [];
  const state = {
    queue,
    coverage: null as SheetCoverage | null,
    explanation: "explained",
    sizes: { accept_above: 2, reject_sheet: 3, discard_rejected: 1 } as ReviewBatchSizes,
  };
  const patched = (): ProjectPatched => ({
    session: 1,
    revision: 1,
    patch: { changes: [] },
    status: status(),
    drawing: null,
  });
  const ok = <T>(data: T): Promise<Result<T>> => Promise.resolve({ status: "ok", data });
  const api: ReviewApi = {
    reviewQueue: (filter) => {
      filters.push(filter);
      return ok(state.queue);
    },
    reviewExplanation: () => ok(state.explanation),
    reviewBatch: (batch) => {
      batches.push(batch);
      return ok(patched());
    },
    sheetCoverageOf: () =>
      ok(state.coverage ?? { sheet: SHEET_ID, has_text: true, runs: 0, uncovered: [] }),
    coverageCounts: () => ok<CoverageCount[]>([{ sheet: SHEET_ID, has_text: true, uncovered: 3 }]),
    reviewBatchSizes: (threshold, sheet, rejectSheet) => {
      sizeAsks.push([threshold, sheet, rejectSheet]);
      return ok(state.sizes);
    },
  };
  return { api, state, filters, batches, sizeAsks };
}

/** The project side: records commands, holds a project with `proposals`. */
export function fakeProject(proposals: PendingProposal[] = []) {
  const commands: Command[] = [];
  const project: Project = { ...emptyProject(), proposals };
  const side: ReviewProject = {
    project,
    revision: 1,
    session: 1,
    get sheets() {
      return project.revisions[0]?.sheets ?? [];
    },
    execute: (command) => {
      commands.push(command);
      return Promise.resolve({ changes: [] });
    },
    editWith: async (send, patchedOf) => {
      const result = await send();
      if (result.status === "error") {
        return undefined;
      }
      patchedOf(result.data);
      return result.data;
    },
  };
  const context: ReviewContext = { shown: () => true, shownSheet: () => SHEET_ID };
  return { side, commands, context };
}
