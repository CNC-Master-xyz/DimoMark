import { describe, expect, it } from "vitest";
import { contains, formatReport, type SmokeReport } from "./report";

/** A project right after the start: nothing placed, nothing open. */
function empty(): SmokeReport {
  return {
    measure: { samples: 0, results: 0, verdicts: [], overall: null, commits: null },
    card: { proposals: [], region: null },
    import: {
      open: false,
      file: null,
      profile: "",
      policy: "skip",
      problem: null,
      matched: 0,
      unmatched: 0,
      invalid: 0,
      conflicts: 0,
      unchanged: 0,
      results: 0,
      new_parts: [],
      done: null,
    },
    view: {
      current: "drawing",
      theme: "light",
      lang: "en",
      visibility: "visible",
      rotation: 0,
      sheet: { width: 1584, height: 1224 },
    },
    exports: [
      { format: "ballooned_pdf", state: "none" },
      { format: "csv", state: "none" },
      { format: "xlsx", state: "none" },
    ],
    project: { locked: null, undo: false, restored: false },
    profile: {
      name: null,
      lock_on_issue: true,
      markers: [],
      templates: [],
      strategy: "sheet_zone",
      multi_instance: "quantity",
      insert_when_locked: "next_free",
      balloon_shape: "circle",
      balloon_size: 7,
      general: null,
      decimal_rules: 0,
      report: "inspection_report",
      library: [],
    },
    guide: { first_run: false, shown: false, done: [], complete: false },
    balloons: [],
    selection: { count: 0, numbers: [], rows: [] },
    focus: null,
    editor: { open: false, editing: null },
    numbering: { strategy: "sheet_zone", ghosts: [], zones: null, views: 0 },
    tools: { tool: "select", on: [] },
    limits: [],
    review: {
      counts: null,
      entries: 0,
      first: [],
      active: null,
      pending: 0,
      rejected: 0,
      ignored: 0,
      coverage: null,
    },
    ribbon: { groups: [], more: false, tall: [], width: 1280 },
    report_templates: {
      chosen: null,
      listed: [],
      selected: null,
      missing: null,
      profile_missing: null,
      notice: null,
      error: null,
      preview_pages: null,
      preview_error: null,
    },
    revisions: {
      count: 1,
      current: null,
      import: "closed",
      comparison: false,
      items: [],
      states: [],
    },
    template: {
      file: null,
      placeholders: [],
      unknown: [],
      blocks: [],
      problems: [],
      blocked: false,
      refused: null,
      done: null,
      error: null,
      busy: false,
    },
    detect: {
      state: "closed",
      added: null,
      sheets: [],
      title_block: [],
      offered: [],
      take_over: "idle",
    },
  };
}

describe("smoke report (MF D.9)", () => {
  it("writes the text line the smoke checks read, word for word", () => {
    // A line the app wrote before the report was structured (tolerance flow, 2026-11-26).
    const report: SmokeReport = {
      ...empty(),
      card: {
        proposals: [
          { text: "50", upper: "50.3", lower: "49.7", rule: "general", leg: null },
          { text: "30°", upper: null, lower: null, rule: null, leg: "25" },
        ],
        region: { x: 212, y: 304, width: 22, height: 20 },
      },
      project: { locked: null, undo: true, restored: false },
      balloons: [{ number: "1", shape: "default", x: 433.4, y: 139.2, text: "Ø8" }],
      selection: { count: 1, numbers: ["1"], rows: ["1"] },
      focus: { tag: "input", id: "", x: 276, y: 307 },
      tools: { tool: "place", on: [] },
      limits: [{ number: "1", upper: null, lower: null, rule: "no_tolerance_defined" }],
      ribbon: {
        groups: [
          { name: "tools", width: 188 },
          { name: "balloon", width: 153 },
        ],
        more: false,
        tall: [],
        width: 1280,
      },
    };
    expect(formatReport("proposed with general", report)).toBe(
      'proposed with general: samples 0 results 0 verdicts [] overall - commits -, card ["50" 50.3/49.7 general; "30°" -/- none leg 25] region 212.0,304.0 22.0x20.0, view drawing, theme light, lang en, exports [ballooned_pdf -, csv -, xlsx -], locked no, 1 balloons [#1 default at 433.4,139.2 "Ø8"], selected 1 [1], table rows [1], rotation 0, sheet 1584.0x1224.0, undo true, restored false, focus input# at 276,307, editor false -, visible, numbering sheet_zone ghosts [] zones none views 0, tool place on [], limits [#1 -/- no_tolerance_defined], ribbon 2 groups more no tall [] width 1280 [tools:188 balloon:153], first run done, guide hidden []',
    );
  });

  it("writes exports, measurement, numbering and missing values as before", () => {
    const report: SmokeReport = {
      ...empty(),
      measure: {
        samples: 3,
        results: 15,
        verdicts: [
          { number: "1", cells: "pf-" },
          { number: "2", cells: "nnn" },
        ],
        overall: "fail",
        commits: { count: 2, mean: 3.25, max: 4 },
      },
      view: { ...empty().view, rotation: 90, sheet: null },
      exports: [
        { format: "ballooned_pdf", state: "done", file: "smoke_ballooned.pdf" },
        { format: "csv", state: "running", fraction: 0.2 },
        { format: "xlsx", state: "failed", error: "export" },
        { format: "inspection_report_pdf", state: "done", file: "r.pdf", issued: "recorded" },
        { format: "check_sheet_pdf", state: "cancelled" },
      ],
      project: { locked: "issued_report", undo: true, restored: true },
      balloons: [{ number: "?", shape: "flag", x: null, y: null, text: "" }],
      editor: { open: true, editing: "c1" },
      numbering: {
        strategy: null,
        ghosts: [
          { from: "5", to: "1" },
          { from: "3", to: "2" },
        ],
        zones: { columns: 8, rows: 6 },
        views: 2,
      },
      tools: { tool: "select", on: ["Place balloon", "Preview numbers"] },
      ribbon: { groups: [], more: true, tall: ["Long label"], width: 900 },
    };
    const line = formatReport("x", report);
    expect(line).toContain("samples 3 results 15 verdicts [1:pf- 2:nnn] overall fail");
    expect(line).toContain("commits 2 mean 3.3 ms max 4.0 ms");
    expect(line).toContain(
      "exports [ballooned_pdf done smoke_ballooned.pdf, csv running 0.2, xlsx failed export, inspection_report_pdf done r.pdf issued recorded, check_sheet_pdf cancelled]",
    );
    expect(line).toContain('locked issued_report, 1 balloons [#? flag at ?,? ""]');
    expect(line).toContain("rotation 90, sheet -, undo true, restored true, focus none");
    expect(line).toContain(
      "editor true c1, visible, numbering - ghosts [5>1 3>2] zones 8x6 views 2",
    );
    expect(line).toContain("tool select on [Place balloon,Preview numbers]");
    expect(line).toContain("ribbon 0 groups more yes tall [Long label] width 900 []");
  });

  it("finds a part of the report for an until step", () => {
    const report: SmokeReport = {
      ...empty(),
      project: { locked: "issued_report", undo: true, restored: false },
      balloons: [
        { number: "1", shape: "default", x: 1, y: 2, text: "P1" },
        { number: "2", shape: "default", x: 3, y: 4, text: "P2" },
      ],
    };
    expect(contains(report, {})).toBe(true);
    expect(contains(report, { project: { locked: "issued_report" } })).toBe(true);
    expect(contains(report, { project: { locked: null } })).toBe(false);
    // An array is expected item by item: two balloons, the second with this text.
    expect(contains(report, { balloons: [{}, { text: "P2" }] })).toBe(true);
    expect(contains(report, { balloons: [{}] })).toBe(false);
    expect(contains(report, { balloons: [{}, { text: "P5" }] })).toBe(false);
    expect(contains(report, { numbering: { zones: null } })).toBe(true);
    // A section that does not exist, or a value where a section is, never matches.
    expect(contains(report, { nothing: {} })).toBe(false);
    expect(contains(report, { project: "issued_report" })).toBe(false);
    expect(contains(report, { balloons: {} })).toBe(false);
  });
});
