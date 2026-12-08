/**
 * Test fakes of auto detect (A.12): the Rust commands and events of a detection job and the
 * summaries it ends with.
 */

import type {
  DetectionFinished,
  DetectionSummary,
  GeneralOffer,
  JobProgress,
  SheetResult,
  TitleBlockOffer,
} from "$lib/ipc/bindings";
import type { DetectionApi, GeneralOfferSink } from "$lib/stores/detection.svelte";
import { emptyPatch, ok } from "$lib/test/fakes";

/** One sheet of a run with text: `added` new proposals. */
export function sheetResult(number: number, added: number): SheetResult {
  return {
    sheet: `sheet-${number}`,
    number,
    added,
    skipped_existing: 2,
    uncovered: 3,
    truncated: false,
    has_text: true,
    ocr: false,
  };
}

/** A title block offer with the part number and a general tolerance this build understands. */
export function titleBlockOffer(): TitleBlockOffer {
  const field = (key: "part_number" | "general_tolerance", text: string) => ({
    key,
    text,
    region: null,
    confidence: 900,
  });
  return {
    blocks: [
      {
        sheet: "sheet-1",
        title_block: {
          region: null,
          fields: [field("part_number", "A-100"), field("general_tolerance", "ISO 2768-mK")],
        },
      },
    ],
    fields: [field("part_number", "A-100"), field("general_tolerance", "ISO 2768-mK")],
    settings: [
      { setting: "part_number", text: "A-100", current: "", available: true },
      { setting: "general_tolerance", text: "ISO 2768-mK", current: "", available: true },
      { setting: "part_name", text: "Shaft", current: "Bolt", available: false },
    ],
  };
}

/** A run over `sheets` that added their proposals and read no title block. */
export function summary(
  sheets: SheetResult[] = [sheetResult(1, 4)],
  title_block: TitleBlockOffer | null = null,
): DetectionSummary {
  return {
    added: sheets.reduce((sum, s) => sum + s.added, 0),
    links: 1,
    unmatched_flags: 0,
    sheets,
    title_block,
  };
}

/**
 * The detection commands and events. `calls` records what was sent, `progress` and `finish`
 * send the job events, job IDs start at 7.
 */
export function fakeDetectionApi(
  overrides: Partial<DetectionApi> = {},
  generalOffer: GeneralOffer | null = null,
) {
  const calls: string[] = [];
  const progressHandlers: ((p: JobProgress) => void)[] = [];
  const finishHandlers: ((f: DetectionFinished) => void)[] = [];
  const api: DetectionApi = {
    startDetection: (scope) => {
      calls.push(scope.scope === "sheet" ? `start sheet ${scope.sheet}` : "start all");
      return ok(7);
    },
    takeOverTitleBlock: (blocks, chosen) => {
      calls.push(`take over ${String(blocks.length)} [${chosen.join(",")}]`);
      return ok({ patched: emptyPatch(1, 1), general_offer: generalOffer });
    },
    cancelJob: (id) => {
      calls.push(`cancel ${String(id)}`);
      return Promise.resolve(true);
    },
    onProgress: (handler) => {
      progressHandlers.push(handler);
      return Promise.resolve(() => undefined);
    },
    onFinished: (handler) => {
      finishHandlers.push(handler);
      return Promise.resolve(() => undefined);
    },
    ...overrides,
  };
  const offers: (GeneralOffer | null)[] = [];
  const tolerance: GeneralOfferSink = {
    offerGeneral: (offer) => {
      offers.push(offer);
    },
  };
  return {
    api,
    calls,
    offers,
    tolerance,
    progress: (p: JobProgress) => {
      for (const handler of progressHandlers) {
        handler(p);
      }
    },
    finish: (f: DetectionFinished) => {
      for (const handler of finishHandlers) {
        handler(f);
      }
    },
  };
}
