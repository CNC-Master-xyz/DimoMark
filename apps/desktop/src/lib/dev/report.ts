/**
 * What a UI script reports about the app (development builds only, MF D.9): one object with a
 * section per area, so a check reads the section it is about and a new feature adds a section
 * instead of a field somewhere in a long line.
 *
 * `ui-script.ts` gathers the object from the stores and the page. From it come the JSON line
 * `report-json <label> {...}` (read with `scripts/e2e/report.mjs`) and, for the checks of
 * `scripts/e2e-smoke.sh` written before it, the text line of {@link formatReport}, which must
 * keep its wording and field order.
 */

/** A proposal of the open box select card, or the limits of a characteristic. */
export interface ReportedLimits {
  upper: string | null;
  lower: string | null;
  /** Machine name of the rule, `null` without a derivation. */
  rule: string | null;
}

export interface ReportedExport {
  format: string;
  state: "none" | "running" | "done" | "failed" | "cancelled";
  /** Progress of a running job, 0 to 1. */
  fraction?: number;
  /** File name of a finished job. */
  file?: string;
  /** What became of the record of a report exported as issued. */
  issued?: string;
  /** Error kind of a failed job. */
  error?: string;
}

export interface SmokeReport {
  /** Measurement grid (T3.5): one letter per sample (`p`, `f`, `n`, `-`) for each measured row. */
  measure: {
    samples: number;
    results: number;
    verdicts: { number: string; cells: string }[];
    overall: string | null;
    /** Commit times of the grid in ms (dev tools), `null` when none were taken. */
    commits: { count: number; mean: number; max: number } | null;
  };
  /**
   * The result import dialog (A.4): whether it is open, the file, the policy and the preview
   * counts of Rust, and what the last import wrote. JSON line only.
   */
  import: {
    open: boolean;
    file: string | null;
    /** Name of the saved mapping in use, empty for the suggested or an edited one. */
    profile: string;
    policy: string;
    problem: string | null;
    matched: number;
    unmatched: number;
    invalid: number;
    conflicts: number;
    unchanged: number;
    results: number;
    new_parts: string[];
    done: { results: number; new_parts: number } | null;
  };
  /** The open proposal card of box select (T2.6) and the box it was read from, in sheet space. */
  card: {
    proposals: ({ text: string; leg: string | null } & ReportedLimits)[];
    region: { x: number; y: number; width: number; height: number } | null;
  };
  view: {
    current: string;
    theme: string;
    lang: string;
    visibility: string;
    rotation: number;
    /** Size of the sheet on screen in sheet units: shows that an image edit was applied (R.22). */
    sheet: { width: number; height: number } | null;
  };
  exports: ReportedExport[];
  project: {
    /** Why the numbering is locked, `null` if it is not. */
    locked: string | null;
    undo: boolean;
    restored: boolean;
  };
  /**
   * Customer profiles (A.13): the profile applied to the project, the settings it sets as the
   * project holds them, the report the Report tab shows and the names in the library. Only in
   * the JSON line; the text line stays as it is.
   */
  profile: {
    name: string | null;
    lock_on_issue: boolean;
    markers: string[];
    templates: string[];
    strategy: string | null;
    multi_instance: string | null;
    insert_when_locked: string | null;
    balloon_shape: string | null;
    balloon_size: number | null;
    general: string | null;
    decimal_rules: number;
    report: string;
    library: string[];
  };
  /**
   * First run and guided example (R.8): whether the first run dialog is due, whether the guide
   * pane is shown, and the steps Rust reports as done.
   */
  guide: { first_run: boolean; shown: boolean; done: string[]; complete: boolean };
  balloons: { number: string; shape: string; x: number | null; y: number | null; text: string }[];
  selection: {
    count: number;
    /** Numbers of the selected characteristics. */
    numbers: string[];
    /** Indexes of the table rows shown as selected. */
    rows: string[];
  };
  /** The element with the keyboard focus and its top left corner in CSS px, `null` for none. */
  focus: { tag: string; id: string; x: number; y: number } | null;
  editor: { open: boolean; editing: string | null };
  numbering: {
    strategy: string | null;
    /** Ghost numbers of the preview: current number and new number. */
    ghosts: { from: string; to: string }[];
    zones: { columns: number; rows: number } | null;
    views: number;
  };
  /** The active tool and the tool buttons shown as on (T3.13). */
  tools: { tool: string; on: string[] };
  /** Limits and rule of each characteristic in number order (M3 decision 22). */
  limits: ({ number: string } & ReportedLimits)[];
  /**
   * Review queue (A.10): the counts per state for the sheet filter, the entries in queue order
   * with state and confidence, the active entry, pending proposals and ignored regions of the
   * project, and the coverage of the shown sheet while it is on.
   */
  review: {
    counts: { proposed: number; accepted: number; verified: number; rejected: number } | null;
    entries: number;
    /** The first entries of the queue: `<type>:<state>:<permille or ->`. */
    first: string[];
    active: string | null;
    pending: number;
    rejected: number;
    ignored: number;
    coverage: { runs: number; uncovered: number } | null;
  };
  /** Ribbon fit (T3.20): the groups in the row, "More", labels on more than two lines. */
  ribbon: {
    groups: { name: string; width: number }[];
    more: boolean;
    tall: string[];
    width: number;
  };
  /**
   * Drawing revisions (A.20): how many, the label of the current one, the state of the import
   * dialog, whether the comparison is open, the items left to review (`kind:number`, `new` for a
   * proposal) and the characteristics whose revision state is not `unchanged`.
   */
  revisions: {
    count: number;
    current: string | null;
    import: string;
    comparison: boolean;
    items: string[];
    states: { number: string; state: string; status: string }[];
  };
  /**
   * The spreadsheet template card (A.24): the template Rust read, what it found, what is wrong
   * with it and the last export. JSON line only.
   */
  template: {
    file: string | null;
    /** Placeholder names in order of first appearance. */
    placeholders: string[];
    /** Names of the placeholders this version does not know. */
    unknown: string[];
    /** Repeated row groups as `sheet:first row+rows`. */
    blocks: string[];
    /** The `problem` kinds, one per problem. */
    problems: string[];
    blocked: boolean;
    /** The reason of the last refusal of a file or an export, `null` for none. */
    refused: string | null;
    /** The written file of the last export, `null` before one. */
    done: string | null;
    /** Error kind of the last failed command, `null` if it worked. */
    error: string | null;
    /** True while the file dialog is open or a call runs. */
    busy: boolean;
  };
  /**
   * Auto detect (A.12): the state of the Detect dialog, and after a run the proposals added,
   * one line per sheet (`<number>:<added>/<skipped>/<uncovered>`, `<number>:no-text` without
   * PDF text), the title block fields read and the settings offered. JSON line only.
   */
  detect: {
    state: string;
    added: number | null;
    sheets: string[];
    title_block: string[];
    offered: string[];
    take_over: string;
  };
  /**
   * Report templates (A.22): the template the reports use, the listed sets (`<id>` for a usable
   * one, `!<folder>:<reason>` for a folder that cannot be used), the choice Rust says is in use,
   * the sets that are named but not installed, the last notice and error of the card, and the
   * state of the preview. JSON line only.
   */
  report_templates: {
    chosen: string | null;
    listed: string[];
    selected: string | null;
    missing: string | null;
    profile_missing: string | null;
    notice: string | null;
    error: string | null;
    /** Pages of the preview, `null` before the first one. */
    preview_pages: number | null;
    /** Reason of the failed preview, `null` if it worked. */
    preview_error: string | null;
  };
}

function limitsText(l: ReportedLimits): string {
  return `${l.upper ?? "-"}/${l.lower ?? "-"} ${l.rule ?? "none"}`;
}

function exportText(e: ReportedExport): string {
  switch (e.state) {
    case "none":
      return `${e.format} -`;
    case "running":
      return `${e.format} running ${String(e.fraction)}`;
    case "done":
      return `${e.format} done ${e.file ?? ""}${e.issued === undefined ? "" : ` issued ${e.issued}`}`;
    case "failed":
      return `${e.format} failed ${e.error ?? ""}`;
    case "cancelled":
      return `${e.format} cancelled`;
  }
}

/**
 * The text line of a report, as `scripts/e2e-smoke.sh` picks it apart with regular expressions.
 * Wording and field order are fixed; new facts go into {@link SmokeReport} and the JSON line.
 */
export function formatReport(label: string, r: SmokeReport): string {
  const verdicts = r.measure.verdicts.map((v) => `${v.number}:${v.cells}`).join(" ");
  const c = r.measure.commits;
  const commits =
    c === null ? "-" : `${String(c.count)} mean ${c.mean.toFixed(1)} ms max ${c.max.toFixed(1)} ms`;
  const measure = `samples ${String(r.measure.samples)} results ${String(r.measure.results)} verdicts [${verdicts}] overall ${r.measure.overall ?? "-"} commits ${commits}`;
  const card = r.card.proposals
    .map((p) => `"${p.text}" ${limitsText(p)}${p.leg === null ? "" : ` leg ${p.leg}`}`)
    .join("; ");
  const box = r.card.region;
  const region = box
    ? ` region ${box.x.toFixed(1)},${box.y.toFixed(1)} ${box.width.toFixed(1)}x${box.height.toFixed(1)}`
    : "";
  const exports = r.exports.map(exportText).join(", ");
  const balloons = r.balloons.map(
    (b) =>
      `#${b.number} ${b.shape} at ${b.x?.toFixed(1) ?? "?"},${b.y?.toFixed(1) ?? "?"} "${b.text}"`,
  );
  const sheet = r.view.sheet
    ? `${r.view.sheet.width.toFixed(1)}x${r.view.sheet.height.toFixed(1)}`
    : "-";
  const focus = r.focus
    ? `${r.focus.tag}#${r.focus.id} at ${String(r.focus.x)},${String(r.focus.y)}`
    : "none";
  const ghosts = r.numbering.ghosts.map((g) => `${g.from}>${g.to}`).join(" ");
  const zones = r.numbering.zones
    ? `${String(r.numbering.zones.columns)}x${String(r.numbering.zones.rows)}`
    : "none";
  const limits = r.limits.map((l) => `#${l.number} ${limitsText(l)}`).join("; ");
  const groups = r.ribbon.groups.map((g) => `${g.name}:${String(g.width)}`).join(" ");
  const ribbon = `ribbon ${String(r.ribbon.groups.length)} groups more ${r.ribbon.more ? "yes" : "no"} tall [${r.ribbon.tall.join("; ")}] width ${String(r.ribbon.width)} [${groups}]`;
  return `${label}: ${measure}, card [${card}]${region}, view ${r.view.current}, theme ${r.view.theme}, lang ${r.view.lang}, exports [${exports}], locked ${r.project.locked ?? "no"}, ${String(r.balloons.length)} balloons [${balloons.join("; ")}], selected ${String(r.selection.count)} [${r.selection.numbers.join(",")}], table rows [${r.selection.rows.join(",")}], rotation ${String(r.view.rotation)}, sheet ${sheet}, undo ${String(r.project.undo)}, restored ${String(r.project.restored)}, focus ${focus}, editor ${String(r.editor.open)} ${r.editor.editing ?? "-"}, ${r.view.visibility}, numbering ${r.numbering.strategy ?? "-"} ghosts [${ghosts}] zones ${zones} views ${String(r.numbering.views)}, tool ${r.tools.tool} on [${r.tools.on.join(",")}], limits [${limits}], ${ribbon}, first run ${r.guide.first_run ? "due" : "done"}, guide ${r.guide.shown ? "shown" : "hidden"} [${r.guide.done.join(",")}]${r.guide.complete ? " complete" : ""}`;
}

/**
 * True if `actual` contains `expected`: every key of an expected object is contained in the
 * actual one, an expected array has the same length with each item contained, and everything
 * else is equal. An `until` step of a UI script waits with it for a part of the report, for
 * example `{ "balloons": [{}, {}, {}] }` for three balloons or
 * `{ "project": { "locked": "issued_report" } }`.
 */
export function contains(actual: unknown, expected: unknown): boolean {
  if (Array.isArray(expected)) {
    return (
      Array.isArray(actual) &&
      actual.length === expected.length &&
      expected.every((item, i) => contains(actual[i], item))
    );
  }
  if (typeof expected === "object" && expected !== null) {
    if (typeof actual !== "object" || actual === null || Array.isArray(actual)) {
      return false;
    }
    const have = actual as Record<string, unknown>;
    return Object.entries(expected).every(([key, value]) => contains(have[key], value));
  }
  return actual === expected;
}
