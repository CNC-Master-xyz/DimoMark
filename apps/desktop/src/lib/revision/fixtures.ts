/**
 * Revision import data and a fake of the revision commands for tests (A.20). Shapes as Rust
 * sends them; values are arbitrary. Used by tests only.
 */
import type {
  JobProgress,
  RevisionComparison,
  RevisionImportFinished,
  RevisionImportView,
} from "$lib/ipc/bindings";
import type { RevisionApi } from "$lib/stores/revisions.svelte";
import { REVISION_ID, SHEET_ID } from "$lib/stores/fixtures";
import { ok, unused } from "$lib/test/fakes";

export const NEW_REVISION = "00000000-0000-4000-8000-0000000000b2";

export function importView(job = 7, oldIndex: number | null = 0): RevisionImportView {
  return {
    job,
    file_name: "part-b.pdf",
    old_sheet_count: 2,
    plan: {
      old_revision: REVISION_ID,
      new_revision: NEW_REVISION,
      pairs: [
        {
          new_sheet: SHEET_ID,
          new_index: 0,
          old_sheet: oldIndex === null ? null : SHEET_ID,
          old_index: oldIndex,
          size_match: true,
          text_similarity: 925,
          alignment: {
            scale: 1,
            dx: 0,
            dy: 0,
            method: "identity",
            matched: 10,
            residual: 0,
          },
          changed_regions: [],
        },
      ],
      carried: [],
      removed: [],
      new: [],
      uncovered: [],
      discarded_proposals: [],
      counts: {
        unchanged: 18,
        moved: 1,
        position_only: 0,
        changed: 2,
        removed: 1,
        new: 3,
        uncovered: 0,
        discarded_proposals: 0,
      },
    },
  };
}

export const COMPARISON: RevisionComparison = {
  old_revision: REVISION_ID,
  new_revision: NEW_REVISION,
  old_drawing: { doc: "old", name: "part.pdf", sheets: [] },
  pairs: [],
};

/** A fake of the revision commands that records what it was asked. */
export function fakeRevisionApi(overrides: Partial<RevisionApi> = {}) {
  const calls: string[] = [];
  let progress: ((p: JobProgress) => void) | null = null;
  let finished: ((f: RevisionImportFinished) => void) | null = null;
  const api: RevisionApi = {
    startRevisionImport: () => {
      calls.push("start");
      return ok(7);
    },
    pairRevisionSheets: (job, pairing) => {
      calls.push(`pair ${job} ${JSON.stringify(pairing)}`);
      return ok(importView(job, pairing[0] ?? null));
    },
    applyRevisionImport: (job, label) => {
      calls.push(`apply ${job} ${label}`);
      return ok(true);
    },
    discardRevisionImport: (job) => {
      calls.push(`discard ${job}`);
      return ok(null);
    },
    revisionComparison: () => {
      calls.push("comparison");
      return ok(COMPARISON);
    },
    closeRevisionComparison: () => {
      calls.push("close comparison");
      return ok(null);
    },
    resolveRevisionChange: (id, accept) => {
      calls.push(`resolve ${id} ${accept}`);
      return unused();
    },
    cancelJob: (id) => {
      calls.push(`cancel ${id}`);
      return Promise.resolve(true);
    },
    onProgress: (handler) => {
      progress = handler;
      return Promise.resolve(() => {
        progress = null;
      });
    },
    onFinished: (handler) => {
      finished = handler;
      return Promise.resolve(() => {
        finished = null;
      });
    },
    ...overrides,
  };
  return {
    api,
    calls,
    progress: (p: JobProgress) => progress?.(p),
    finish: (f: RevisionImportFinished) => finished?.(f),
  };
}
