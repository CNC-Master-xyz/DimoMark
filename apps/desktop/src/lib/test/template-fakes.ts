/**
 * Fakes for the spreadsheet template store and card (FR-EXP-05, A.24). Used by tests only.
 */

import type {
  Problem,
  TemplateExportRequest,
  TemplateExported,
  TemplateInfo,
  TemplateOpened,
} from "$lib/ipc/bindings";
import type { TemplateApi } from "$lib/stores/spreadsheet-template.svelte";
import { ok } from "./fakes";

/** A template with two known placeholders, one unknown one and one row block. */
export function templateInfo(overrides: Partial<TemplateInfo> = {}): TemplateInfo {
  const where = { sheet: "Check", cell: "A1" };
  return {
    name: "check.xlsx",
    sheets: ["Check"],
    placeholders: [
      { name: "part_number", known: true, count: 2, first: where },
      { name: "c.number", known: true, count: 1, first: { sheet: "Check", cell: "A5" } },
      { name: "nonsense", known: false, count: 1, first: { sheet: "Check", cell: "C2" } },
    ],
    blocks: [{ sheet: "Check", first_row: 5, rows: 2 }],
    problems: [
      { problem: "unknown_placeholder", name: "nonsense", at: { sheet: "Check", cell: "C2" } },
    ],
    blocked: false,
    ...overrides,
  };
}

/** A problem that stops the export. */
export const BLOCKING: Problem = { problem: "unsupported", sheet: "Check", feature: "table" };

/** What the fake commands were asked, and the answers they give next. */
export interface TemplateFake {
  api: TemplateApi;
  calls: { opened: number; exported: TemplateExportRequest[]; closed: number };
  next: { open: TemplateOpened; export: TemplateExported };
}

export function fakeTemplateApi(): TemplateFake {
  const fake: TemplateFake = {
    calls: { opened: 0, exported: [], closed: 0 },
    next: {
      open: { result: "opened", info: templateInfo() },
      export: { result: "done", file_name: "p_check.xlsx", open_error: null },
    },
    api: {
      openSpreadsheetTemplate: () => {
        fake.calls.opened += 1;
        return ok(fake.next.open);
      },
      exportSpreadsheetTemplate: (request) => {
        fake.calls.exported.push(request);
        return ok(fake.next.export);
      },
      closeSpreadsheetTemplate: () => {
        fake.calls.closed += 1;
        return ok(null);
      },
    },
  };
  return fake;
}
