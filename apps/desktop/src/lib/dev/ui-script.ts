/**
 * Scripted UI steps for `tauri dev` (T1.6, `DIMO_DEV_UI_SCRIPT`). Development only, not a
 * feature: lets an agent drive the drawing with real DOM pointer and key events and time
 * window captures by the marks it writes to the terminal.
 *
 * The script is a JSON array of steps. Points are in sheet units and are converted to screen
 * positions with the current view, so the steps work at any zoom and rotation:
 *
 * ```json
 * [
 *   { "key": "b" },
 *   { "click": [420, 300] },
 *   { "type": "Ø8 f7" }, { "key": "Enter" },
 *   { "drag": [[400, 280], [480, 320]], "shift": true },
 *   { "button": "Flag" },
 *   { "view": [400, 420, 300] },
 *   { "wait": 500 }, { "mark": "placed" }, { "report": "after place" }
 * ]
 * ```
 *
 * - `key`: key down and up on the focused element (`mod`, `shift`, `alt` for modifiers).
 * - `click`, `dblclick`, `drag`: pointer events on the drawing (`shift`, `mod`). With
 *   `"pause": false` the next step starts right after the pointer is released; otherwise a
 *   dragged box has been read (its card is open) before the next step. The script's pointer
 *   has its own ID, so the real mouse moving over the window does not change its gestures.
 * - `type`: waits for a text field to take the focus, then sets its text as typing would.
 * - `keys`: types the characters one by one as key events on whatever has the focus, without
 *   waiting for a field (`\n` is Enter). In a text field each character is inserted as a real
 *   key would; on the drawing the key goes to its key handling (T2.7a, typing right after a
 *   placing click).
 * - `focus`: gives the focus to the first element that matches this CSS selector, for example
 *   `[data-testid=review-list]` before the keys of the review queue (A.10).
 * - `button`: clicks the button whose text is this label (or, for icon buttons, whose
 *   `aria-label` is, or whose `aria-labelledby` element has this text, like the start screen
 *   cards, or else whose `title` is, such as the path of a recent project). Only enabled
 *   buttons count, and while a modal dialog is open only its buttons; the same holds for the fields
 *   of `select`, `fill` and `check` (R.22, the image editor).
 * - `balloon`: clicks the balloon with this number (`shift`, `mod`).
 * - `row`: clicks the requirement cell of the table row with this balloon number (`shift`, `mod`).
 * - `cell`: `[row, sample]` clicks a cell of the measurement grid, both one based (row 1 is the
 *   first measured characteristic), and gives the grid the focus (T3.5).
 * - `paste`: sends a paste event with this text to the focused element, as Cmd/Ctrl+V with that
 *   text on the clipboard would (T3.5).
 * - `view`: zoom percent and the sheet point in the viewport center.
 * - `show`: switches to a work area (`drawing`, `measure`, `export`, `file`, ...), a
 *   ribbon tab (`home`, `report`, `view`, ...; `tab:drawing` for the Drawing tab, whose name is
 *   also a work area) or a pane of the File page (`file:open`, `file:options`, ...).
 * - `select`: `[label, value]` sets the `<select>` of the label that starts with this text
 *   (inside it or named by its `for`), or the `<select>` whose `aria-label` starts with it.
 * - `reveal`: scrolls the field inside the label that starts with this text into view.
 * - `fill`: `[label, text]` sets the text, number or date field or text area of the label that
 *   starts with this text (inside it or named by its `for`), as
 *   typing and leaving the field would (input and change events), e.g. the shorter leg (T2.9a).
 * - `check`: `[label, checked]` sets the check box (or turns on the radio button) of the label
 *   that starts with this text.
 * - `wait`: milliseconds; `mark` writes a line; `time` writes a line with the page clock in ms,
 *   to measure the steps between two of them (A.10: keys on a queue of 500). `report` writes two lines from one reading of
 *   the app (`report.ts`): the text line `<label>: ...` and `report-json <label> {...}` with
 *   the same facts in sections (balloons, selection, card, exports, numbering, limits, ...).
 * - `alerts`: writes a line with the rendered text of every visible alert (`role="alert"`),
 *   for example error messages, so a test can check their language (MF F3). Collapsed
 *   "Details" are not rendered, so their diagnostic text is not part of it.
 * - `until`: waits until the report shows something, at most 20 s; then the step fails. Use it
 *   instead of a fixed `wait` where the next step needs a change that Rust has applied. Give
 *   an object that the report must contain, for example `{ "project": { "locked":
 *   "issued_report" } }` or `{ "balloons": [{}, {}, {}, {}, { "text": "P5" }] }` (an array is
 *   matched item by item, `{}` matches any item). A text is still accepted and waits for that
 *   text in the text line, for example `"\"P5\""`; prefer the object in new scripts.
 *
 * Steps wait for what they act on instead of a fixed time (MF F8): `type` for a text field with
 * the focus, `button`, `select`, `fill`, `check`, `row`, `cell` and `balloon` for their target,
 * `select` also for the option. A target that does not come fails the step with a reason, so a
 * slow first run (cold caches right after a build, a loaded machine) waits longer instead of
 * typing into nothing and failing later with a wrong result.
 */

import { commands, type ExportFormat } from "$lib/ipc/bindings";
import { contains, formatReport, type ReportedExport, type SmokeReport } from "./report";
import { isMacPlatform } from "$lib/shortcuts";
import { balloonTools } from "$lib/stores/balloon-tools.svelte";
import { boxSelect } from "$lib/stores/box-select.svelte";
import { devTools } from "./dev-tools.svelte";
import { measurementStore } from "$lib/stores/measurement.svelte";
import { revisionItems } from "$lib/revision/items";
import { revisionStore } from "$lib/stores/revisions.svelte";
import { documentStore } from "$lib/stores/document.svelte";
import { EXPORT_FORMATS, REPORT_FORMATS, exportStore } from "$lib/stores/export.svelte";
import { guideStore } from "$lib/stores/guide.svelte";
import { numberingStore } from "$lib/stores/numbering.svelte";
import { resultImport } from "$lib/stores/result-import.svelte";
import { profileStore } from "$lib/stores/profiles.svelte";
import { templateStore } from "$lib/stores/spreadsheet-template.svelte";
import { reportTemplates } from "$lib/report/report-templates.svelte";
import { reportView } from "$lib/report/report-view.svelte";
import { projectStore } from "$lib/stores/project.svelte";
import { reviewStore } from "$lib/stores/review.svelte";
import { selection } from "$lib/stores/selection.svelte";
import { settingsStore } from "$lib/stores/settings.svelte";
import { FILE_PANES, isView, view } from "$lib/stores/view.svelte";
import { viewport } from "$lib/stores/viewport.svelte";
import { ACTUAL_SIZE_SCALE, centerOn, sheetToScreen, type Point } from "$lib/viewport/view-math";
import { detectionStore } from "$lib/stores/detection.svelte";

type Pair = [number, number];

interface Mods {
  shift?: boolean;
  mod?: boolean;
  alt?: boolean;
}

/** Pointer steps: whether to pause after the release (default true). */
interface Pause {
  pause?: boolean;
}

export type UiStep =
  | ({ key: string } & Mods)
  | ({ click: Pair } & Mods & Pause)
  | ({ dblclick: Pair } & Mods)
  | ({ drag: [Pair, Pair] } & Mods & Pause)
  | { type: string }
  | { keys: string }
  | { focus: string }
  | { button: string }
  | ({ row: number } & Mods)
  | { cell: [number, number] }
  | { paste: string }
  | ({ balloon: number } & Mods)
  | { view: [number, number, number] }
  | { show: string }
  | { select: [string, string] }
  | { check: [string, boolean] }
  | { reveal: string }
  | { fill: [string, string] }
  | { wait: number }
  | { until: string | Record<string, unknown> }
  | { mark: string }
  | { time: string }
  | { alerts: string }
  | { report: string };

const STEP_PAUSE_MS = 120;
/** Time between two keys of a `keys` step, a fast typist. */
const KEY_GAP_MS = 8;
const DRAG_STEPS = 6;
/**
 * Pointer ID of the script's drawing events. Not 1, the ID of the real mouse in WebKit: the real
 * mouse over the window sends trusted moves with ID 1, and a gesture would take them as its own
 * and end a dragged box at the cursor instead of the scripted point (smoke flake, 2026-10-13).
 * A gesture follows only the pointer that started it, so these events and the real mouse never
 * mix.
 */
const SCRIPT_POINTER_ID = 41;
/**
 * Longest wait for a text field to take the focus before a `type` step. The field opens after
 * Rust added the characteristic; the first command after a build can take seconds (MF F8).
 */
const FIELD_WAIT_MS = 15000;
/** Longest wait for the target of a step (button, field, row, cell, balloon) to appear. */
const TARGET_WAIT_MS = 10000;
/** Longest wait for Rust to read a dragged box before the next step. */
const BOX_WAIT_MS = 20000;
/** Longest wait of an `until` step. */
const UNTIL_WAIT_MS = 20000;

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function log(message: string): Promise<void> {
  return commands.devLog(message).catch(() => undefined);
}

/**
 * Waits until `find` returns something (polled every 20 ms) and returns it; throws `what` after
 * `ms`. The step then fails with that reason in the terminal output.
 */
async function waitFor<T>(
  find: () => T | null | undefined,
  what: string,
  ms = TARGET_WAIT_MS,
): Promise<T> {
  for (let waited = 0; ; waited += 20) {
    const found = find();
    if (found !== null && found !== undefined) {
      return found;
    }
    if (waited >= ms) {
      throw new Error(`${what} not found within ${String(ms)} ms`);
    }
    await sleep(20);
  }
}

function surface(): HTMLElement | null {
  return document.querySelector<HTMLElement>("main [role=application]");
}

function client(p: Pair): Point {
  const el = surface();
  const rect = el?.getBoundingClientRect();
  const screen = sheetToScreen(viewport.view, { x: p[0], y: p[1] });
  return { x: screen.x + (rect?.left ?? 0), y: screen.y + (rect?.top ?? 0) };
}

function modifiers(m: Mods) {
  const mac = isMacPlatform();
  return {
    shiftKey: m.shift ?? false,
    altKey: m.alt ?? false,
    metaKey: mac && (m.mod ?? false),
    ctrlKey: !mac && (m.mod ?? false),
  };
}

function pointer(type: string, at: Point, m: Mods, buttons: number): void {
  surface()?.dispatchEvent(
    new PointerEvent(type, {
      bubbles: true,
      cancelable: true,
      pointerId: SCRIPT_POINTER_ID,
      pointerType: "mouse",
      isPrimary: true,
      button: 0,
      buttons,
      clientX: at.x,
      clientY: at.y,
      ...modifiers(m),
    }),
  );
}

async function press(from: Pair, to: Pair, m: Mods & Pause): Promise<void> {
  await waitFor(surface, "the drawing surface");
  const a = client(from);
  const b = client(to);
  pointer("pointerdown", a, m, 1);
  for (let i = 1; i <= DRAG_STEPS && (a.x !== b.x || a.y !== b.y); i++) {
    const t = i / DRAG_STEPS;
    pointer("pointermove", { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t }, m, 1);
    await sleep(16);
  }
  pointer("pointerup", b, m, 0);
  if (m.pause === false) {
    return;
  }
  // A dragged box is read by Rust before the card opens (box select, T2.6); the release starts
  // that read synchronously. Wait for it, so the next step sees the card on a slow machine.
  await waitFor(() => (boxSelect.busy ? null : true), "the end of the box read", BOX_WAIT_MS);
  await sleep(STEP_PAUSE_MS);
}

/**
 * Types `text` key by key on the focused element. Synthetic key events do not insert text, so a
 * character that reaches a text field unhandled is inserted here, as the browser would.
 */
async function typeKeys(text: string): Promise<void> {
  for (const ch of text) {
    const key = ch === "\n" ? "Enter" : ch;
    const target = document.activeElement ?? document.body;
    const init = { key, bubbles: true, cancelable: true };
    const unhandled = target.dispatchEvent(new KeyboardEvent("keydown", init));
    if (unhandled && key !== "Enter" && target instanceof HTMLInputElement) {
      const end = target.value.length;
      target.setRangeText(ch, target.selectionStart ?? end, target.selectionEnd ?? end, "end");
      target.dispatchEvent(new Event("input", { bubbles: true }));
    }
    target.dispatchEvent(new KeyboardEvent("keyup", init));
    await sleep(KEY_GAP_MS);
  }
}

/**
 * Where steps look for buttons and fields: the open modal dialog if there is one, as a person
 * can only reach its controls then (the image editor's "Rotate right" is also a ribbon button).
 */
function scope(): ParentNode {
  const dialogs = [
    ...document.querySelectorAll<HTMLElement>(
      '[role="dialog"][aria-modal="true"], [role="alertdialog"][aria-modal="true"]',
    ),
  ];
  return dialogs.at(-1) ?? document;
}

/** The label element whose text starts with `text`. */
function labelled(text: string): HTMLLabelElement | undefined {
  return [...scope().querySelectorAll("label")].find((l) => l.textContent.trim().startsWith(text));
}

/**
 * The form field of the label that starts with `text` and matches `selector`: the field inside
 * the label, or the one the label names with `for` (File > Info, the properties pane).
 */
function labelledField<T extends Element>(text: string, selector: string): T | undefined {
  const label = labelled(text);
  const control = label?.control;
  if (control?.matches(selector)) {
    return control as unknown as T;
  }
  return label?.querySelector<T>(selector) ?? undefined;
}

function exportState(format: ExportFormat): ReportedExport {
  const job = exportStore.job(format);
  switch (job?.state) {
    case undefined:
      return { format, state: "none" };
    case "running":
      return { format, state: "running", fraction: job.fraction };
    case "done":
      return {
        format,
        state: "done",
        file: job.fileName,
        ...(job.issued ? { issued: job.issued.state } : {}),
      };
    case "failed":
      return { format, state: "failed", error: job.error.kind };
    case "cancelled":
      return { format, state: "cancelled" };
  }
}

/** What the app shows now, read from the stores and the page (see `report.ts`). */
function gather(): SmokeReport {
  const project = projectStore.project;
  const numberOf = (id: string): string =>
    String(projectStore.characteristicById.get(id)?.number ?? "?");
  const field = document.activeElement;
  const box = field?.getBoundingClientRect();
  // Size of the sheet on screen in sheet units: shows that an image edit was applied (R.22).
  const sheet = projectStore.sheets[documentStore.sheet];
  const size = sheet?.size;
  const grid = sheet?.zone_grid;
  // Measurement grid (T3.5): verdicts per measured row as one letter per sample.
  const letter = { pass: "p", fail: "f", not_evaluated: "n", missing: "-" } as const;
  const times = devTools.commitTimes;
  // The box the open card was read from, in sheet space: shows where a box select landed.
  const r = boxSelect.region;
  // Ribbon fit (T3.20 German length check): groups in the row, whether "More" is shown, and
  // command labels that wrap to more than two lines.
  const rowGroups = [...document.querySelectorAll<HTMLElement>("[role=group][data-group]")];
  return {
    measure: {
      samples: project?.samples.length ?? 0,
      results: project?.results.length ?? 0,
      verdicts: measurementStore.rows.map((row) => ({
        number: numberOf(row.characteristic),
        cells: row.cells.map((v) => letter[v]).join(""),
      })),
      overall: measurementStore.state?.verdict ?? null,
      commits:
        times.length === 0
          ? null
          : {
              count: times.length,
              mean: times.reduce((sum, t) => sum + t, 0) / times.length,
              max: Math.max(...times),
            },
    },
    // The result import dialog (A.4): what Rust's preview says and what the last import did.
    import: {
      open: resultImport.open,
      file: resultImport.file?.name ?? null,
      profile: resultImport.profile,
      policy: resultImport.policy,
      problem: resultImport.preview?.problem ?? null,
      matched: resultImport.preview?.matched_rows ?? 0,
      unmatched: resultImport.preview?.unmatched_rows ?? 0,
      invalid: resultImport.preview?.invalid_values ?? 0,
      conflicts: resultImport.preview?.conflicts ?? 0,
      unchanged: resultImport.preview?.unchanged ?? 0,
      results: resultImport.preview?.results ?? 0,
      new_parts: resultImport.preview?.new_parts ?? [],
      done: resultImport.done
        ? { results: resultImport.done.results, new_parts: resultImport.done.newParts }
        : null,
    },
    // The open proposal card of box select (T2.6): text, limits and rule of each proposal.
    card: {
      proposals: boxSelect.proposals.map((p) => ({
        text: p.requirement_text,
        upper: p.upper_limit ?? null,
        lower: p.lower_limit ?? null,
        rule: p.derivation?.rule.rule ?? null,
        leg: p.shorter_leg?.value ?? null,
      })),
      region: r ? { x: r.x, y: r.y, width: r.width, height: r.height } : null,
    },
    view: {
      current: view.current,
      theme: document.documentElement.dataset.theme ?? "-",
      lang: document.documentElement.lang,
      visibility: document.visibilityState,
      rotation: viewport.view.rotation,
      sheet: size ? { width: size.width ?? 0, height: size.height ?? 0 } : null,
    },
    // Report exports (T3.8) are listed only once they ran, so the list of the M1 flow stays as is.
    exports: [...EXPORT_FORMATS, ...REPORT_FORMATS.filter((f) => exportStore.job(f) !== null)].map(
      exportState,
    ),
    project: {
      locked: project?.numbering.lock?.reason ?? null,
      undo: projectStore.canUndo,
      restored: projectStore.notice?.restored_unsaved ?? false,
    },
    profile: {
      name: project?.profile?.profile.name ?? null,
      lock_on_issue: project?.profile?.numbering.lock_on_issue ?? true,
      markers: project?.profile?.classification.critical_markers ?? [],
      templates: project?.profile?.export.templates ?? [],
      strategy: project?.settings.numbering.strategy ?? null,
      multi_instance: project?.settings.numbering.multi_instance ?? null,
      insert_when_locked: project?.settings.numbering.insert_when_locked ?? null,
      balloon_shape: project?.settings.balloon_style.shape ?? null,
      balloon_size: project?.settings.balloon_style.size_mm ?? null,
      general: project?.settings.tolerance.general
        ? `${project.settings.tolerance.general.table.id} ${project.settings.tolerance.general.class}`
        : null,
      decimal_rules: project?.settings.tolerance.decimal_rules.length ?? 0,
      report: exportStore.document,
      library: profileStore.entries.map((e) => e.profile?.profile.name ?? `(${e.id})`),
    },
    guide: {
      first_run: settingsStore.firstRunPending,
      shown: guideStore.visible,
      done: (guideStore.progress?.steps ?? []).filter((s) => s.done).map((s) => s.step),
      complete: guideStore.progress?.complete === true,
    },
    balloons: (project?.balloons ?? []).map((b) => {
      const c = projectStore.characteristicById.get(b.characteristic);
      return {
        number: String(c?.number ?? "?"),
        shape: b.style.shape ?? "default",
        x: b.position.x ?? null,
        y: b.position.y ?? null,
        text: c?.requirement_text ?? "",
      };
    }),
    selection: {
      count: selection.size,
      numbers: [...selection.ids].map(numberOf),
      rows: [...document.querySelectorAll('[role="row"][aria-selected="true"]')].map((row) =>
        String(Number(row.getAttribute("aria-rowindex")) - 1),
      ),
    },
    focus: field
      ? {
          tag: field.tagName.toLowerCase(),
          id: field.id,
          x: Math.round(box?.x ?? 0),
          y: Math.round(box?.y ?? 0),
        }
      : null,
    editor: {
      open: document.getElementById("balloon-value") !== null,
      editing: balloonTools.editing,
    },
    numbering: {
      strategy: project?.settings.numbering.strategy ?? null,
      ghosts: Object.entries(numberingStore.ghosts).map(([id, n]) => ({
        from: numberOf(id),
        to: n ?? "?",
      })),
      zones: grid ? { columns: grid.column_labels.length, rows: grid.row_labels.length } : null,
      views: sheet?.views.length ?? 0,
    },
    // The active tool and the tool button shown as on (T3.13).
    tools: {
      tool: balloonTools.tool,
      on: [...document.querySelectorAll('[data-state="on"]')]
        .filter(
          (e) => e.getAttribute("role") === "radio" || e.hasAttribute("data-toggle-group-item"),
        )
        .map((e) => e.textContent.trim()),
    },
    // The limits and rule of each characteristic in number order (M3 decision 22).
    limits: (project?.characteristics ?? []).map((c) => ({
      number: String(c.number),
      upper: c.upper_limit ?? null,
      lower: c.lower_limit ?? null,
      rule: c.derivation?.rule.rule ?? null,
    })),
    review: {
      counts: reviewStore.queue?.counts ?? null,
      entries: reviewStore.entries.length,
      first: reviewStore.entries
        .slice(0, 8)
        .map(
          (e) =>
            `${e.item.type}:${e.state}:${e.confidence === null ? "-" : String(e.confidence.overall)}`,
        ),
      active: reviewStore.activeKey,
      pending: (project?.proposals ?? []).filter((p) => !p.rejected).length,
      rejected: (project?.proposals ?? []).filter((p) => p.rejected).length,
      ignored: projectStore.sheets.reduce((n, s) => n + s.ignored_regions.length, 0),
      coverage:
        reviewStore.coverage === null
          ? null
          : { runs: reviewStore.coverage.runs, uncovered: reviewStore.coverage.uncovered.length },
    },
    ribbon: {
      groups: rowGroups.map((g) => ({ name: g.dataset.group ?? "?", width: g.offsetWidth })),
      more: document.querySelector("[data-ribbon-more]") !== null,
      tall: [...document.querySelectorAll<HTMLElement>("button.cmd > span")]
        .filter((span) => {
          const line = parseFloat(getComputedStyle(span).lineHeight);
          return line > 0 && span.getBoundingClientRect().height > line * 2.5;
        })
        .map((span) => span.textContent.trim()),
      width: window.innerWidth,
    },
    revisions: {
      count: project?.revisions.length ?? 0,
      current: project?.revisions.find((x) => x.id === project.current_revision)?.label ?? null,
      import: revisionStore.import.state,
      comparison: revisionStore.comparison !== null,
      items: project
        ? revisionItems(project).map((i) => `${i.kind}:${i.kind === "new" ? "-" : i.number}`)
        : [],
      states: (project?.characteristics ?? [])
        .filter((c) => c.revision_state !== "unchanged")
        .map((c) => ({ number: String(c.number), state: c.revision_state, status: c.status })),
    },
    template: {
      file: templateStore.info?.name ?? null,
      placeholders: (templateStore.info?.placeholders ?? []).map((p) => p.name),
      unknown: (templateStore.info?.placeholders ?? []).filter((p) => !p.known).map((p) => p.name),
      blocks: (templateStore.info?.blocks ?? []).map(
        (b) => `${b.sheet}:${String(b.first_row)}+${String(b.rows)}`,
      ),
      problems: (templateStore.info?.problems ?? []).map((p) => p.problem),
      blocked: templateStore.info?.blocked ?? false,
      refused: (templateStore.exportRefusal ?? templateStore.refusal)?.reason ?? null,
      done: templateStore.done?.fileName ?? null,
      error: templateStore.error?.kind ?? null,
      busy: templateStore.busy,
    },
    detect: detectState(),
    report_templates: templatesReport(),
  };
}

/** The Detect dialog and the summary of its last run (A.12). */
function detectState(): SmokeReport["detect"] {
  const current = detectionStore.current;
  const done = current.state === "done" ? current.summary : null;
  return {
    state: current.state,
    added: done?.added ?? null,
    sheets: (done?.sheets ?? []).map((s) =>
      s.has_text
        ? `${String(s.number)}:${String(s.added)}/${String(s.skipped_existing)}/${String(s.uncovered)}`
        : `${String(s.number)}:no-text`,
    ),
    title_block: (done?.title_block?.fields ?? []).map((f) => `${f.key}=${f.text}`),
    offered: (done?.title_block?.settings ?? []).map(
      (s) => `${s.setting}${s.available ? "" : " (unavailable)"}`,
    ),
    take_over: detectionStore.takeOver.state,
  };
}

/** The `templates` section of the report (A.22). */
function templatesReport(): SmokeReport["report_templates"] {
  const listed = reportTemplates.templates;
  const notice = reportTemplates.notice;
  const error = reportTemplates.error;
  const previewError = reportView.previewError;
  const reasonOf = (e: typeof error): string | null =>
    e === null ? null : "reason" in e ? e.reason : e.kind;
  return {
    chosen: exportStore.template,
    listed: (listed?.entries ?? []).map((e) =>
      e.problem ? `!${e.folder ?? ""}:${e.problem.reason}` : (e.id ?? ""),
    ),
    selected: listed?.selected ?? null,
    missing: listed?.missing ?? null,
    profile_missing: reportTemplates.profileMissing,
    notice: notice
      ? notice.kind === "imported"
        ? `imported ${notice.imported.join(",")} skipped ${notice.skipped
            .map((s) => `${s.name}:${s.problem.reason}`)
            .join(",")}`
        : notice.kind === "exported"
          ? `exported ${notice.file}`
          : `removed ${notice.name}`
      : null,
    error: reasonOf(error),
    preview_pages: reportView.preview?.sheets.length ?? null,
    preview_error: reasonOf(previewError),
  };
}

/** The text line of a report, for the checks that read it with regular expressions. */
function report(label: string): string {
  return formatReport(label, gather());
}

async function run(step: UiStep): Promise<void> {
  if ("key" in step) {
    const target = document.activeElement ?? document.body;
    const init = { key: step.key, bubbles: true, cancelable: true, ...modifiers(step) };
    target.dispatchEvent(new KeyboardEvent("keydown", init));
    target.dispatchEvent(new KeyboardEvent("keyup", init));
    await sleep(STEP_PAUSE_MS);
  } else if ("click" in step) {
    await press(step.click, step.click, step);
  } else if ("dblclick" in step) {
    await press(step.dblclick, step.dblclick, step);
    await press(step.dblclick, step.dblclick, step);
  } else if ("drag" in step) {
    await press(step.drag[0], step.drag[1], step);
  } else if ("type" in step) {
    // The field opens after the command came back from Rust; wait for it instead of typing
    // into nothing on a slow machine.
    const field = await waitFor(
      () => (document.activeElement instanceof HTMLInputElement ? document.activeElement : null),
      "a text field with the focus",
      FIELD_WAIT_MS,
    );
    field.value = step.type;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await sleep(STEP_PAUSE_MS);
  } else if ("keys" in step) {
    await typeKeys(step.keys);
    await sleep(STEP_PAUSE_MS);
  } else if ("focus" in step) {
    const element = await waitFor(
      () => document.querySelector<HTMLElement>(step.focus),
      `element "${step.focus}" to focus`,
    );
    element.focus();
    await sleep(STEP_PAUSE_MS);
  } else if ("button" in step) {
    // Icon only buttons of the title bar are found by their accessible name (T3.15), the cards
    // of the start screen by the title they are labelled by (T3.17).
    const labelledBy = (b: HTMLElement): string | undefined => {
      const id = b.getAttribute("aria-labelledby");
      return id === null ? undefined : document.getElementById(id)?.textContent.trim();
    };
    // A disabled button ignores the click, so the step waits until it is enabled, for example
    // a command that needs the drawing still loading. Command buttons stay focusable while
    // disabled (`aria-disabled`, T3.15); they do not count either, so of two buttons with one
    // label the one that acts is clicked (A.10: Ignore of the ribbon and of the coverage list).
    const button = await waitFor(() => {
      const buttons = [
        ...scope().querySelectorAll<HTMLButtonElement>(
          "button:enabled:not([aria-disabled='true'])",
        ),
      ];
      return (
        buttons.find((b) => b.textContent.trim() === step.button) ??
        buttons.find((b) => b.getAttribute("aria-label") === step.button) ??
        buttons.find((b) => labelledBy(b) === step.button) ??
        buttons.find((b) => b.title === step.button)
      );
    }, `button "${step.button}"`);
    button.click();
    await sleep(STEP_PAUSE_MS);
  } else if ("balloon" in step) {
    const b = await waitFor(
      () =>
        projectStore.project?.balloons.find(
          (x) =>
            projectStore.characteristicById.get(x.characteristic)?.number === String(step.balloon),
        ),
      `balloon ${String(step.balloon)}`,
    );
    const at: Pair = [b.position.x ?? 0, b.position.y ?? 0];
    await press(at, at, step);
  } else if ("row" in step) {
    // Rows are in number order: number n is row index n + 1 (the header is row 1).
    const cell = await waitFor(
      () =>
        document.querySelector<HTMLElement>(
          `[role="row"][aria-rowindex="${String(step.row + 1)}"] [data-col="2"]`,
        ),
      `table row ${String(step.row)}`,
    );
    const box = cell.getBoundingClientRect();
    cell.dispatchEvent(
      new PointerEvent("pointerdown", {
        bubbles: true,
        cancelable: true,
        pointerId: 2,
        pointerType: "mouse",
        isPrimary: true,
        button: 0,
        buttons: 1,
        clientX: box.left + 4,
        clientY: box.top + 4,
        ...modifiers(step),
      }),
    );
    // A real click focuses the grid; a synthetic event does not, and the table reads keys only
    // from the focused grid.
    document.querySelector<HTMLElement>('[role="grid"]')?.focus({ preventScroll: true });
    await sleep(STEP_PAUSE_MS);
  } else if ("cell" in step) {
    const [row, col] = step.cell;
    const grid = await waitFor(
      () =>
        [...document.querySelectorAll<HTMLElement>('[role="grid"]')].find(
          (g) => g.offsetParent !== null && g.querySelector("[data-verdict]") !== null,
        ),
      "the measurement grid",
    );
    const cell = await waitFor(
      () =>
        grid.querySelector<HTMLElement>(
          `[data-row="${String(row - 1)}"] [data-col="${String(col - 1)}"]`,
        ),
      `grid cell ${String(row)}, ${String(col)}`,
    );
    cell.dispatchEvent(
      new PointerEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, buttons: 1 }),
    );
    grid.focus({ preventScroll: true });
    await sleep(STEP_PAUSE_MS);
  } else if ("paste" in step) {
    const target = document.activeElement ?? document.body;
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", {
      value: { getData: (type: string) => (type === "text/plain" ? step.paste : "") },
    });
    target.dispatchEvent(event);
    await sleep(STEP_PAUSE_MS);
  } else if ("view" in step) {
    const [percent, x, y] = step.view;
    viewport.set(
      centerOn(
        { x, y },
        (percent / 100) * ACTUAL_SIZE_SCALE,
        viewport.size,
        viewport.view.rotation,
      ),
    );
    await sleep(STEP_PAUSE_MS);
  } else if ("show" in step) {
    // A work area (`drawing`, `export`, `file`, ...), a File pane (`file:open`) or else a
    // tab (`home`, `report`, ...).
    const pane = FILE_PANES.find((p) => step.show === `file:${p}`);
    if (pane !== undefined) {
      view.openFile(pane);
    } else if (step.show.startsWith("tab:")) {
      view.setTab(step.show.slice(4)); // `tab:drawing`: the Drawing tab, not only its work area.
    } else if (isView(step.show)) {
      view.set(step.show);
    } else {
      view.setTab(step.show);
    }
    await sleep(STEP_PAUSE_MS);
  } else if ("select" in step) {
    // The options may come from Rust after the field (the tolerance tables): wait for both.
    const [label, value] = step.select;
    const field = await waitFor(() => {
      const select =
        labelledField<HTMLSelectElement>(label, "select") ??
        [...scope().querySelectorAll("select")].find((f) =>
          (f.getAttribute("aria-label") ?? "").startsWith(label),
        );
      return select && [...select.options].some((o) => o.value === value) ? select : null;
    }, `choice "${label}" with option "${value}"`);
    field.value = value;
    field.dispatchEvent(new Event("change", { bubbles: true }));
    await sleep(STEP_PAUSE_MS);
  } else if ("reveal" in step) {
    labelled(step.reveal)?.scrollIntoView({ block: "center" });
    await sleep(STEP_PAUSE_MS);
  } else if ("fill" in step) {
    const field = await waitFor(
      () =>
        labelledField<HTMLInputElement | HTMLTextAreaElement>(
          step.fill[0],
          "input:not([type]), input[type=text], input[type=number], input[type=date], textarea",
        ),
      `field "${step.fill[0]}"`,
    );
    field.focus({ preventScroll: true });
    field.value = step.fill[1];
    field.dispatchEvent(new Event("input", { bubbles: true }));
    field.dispatchEvent(new Event("change", { bubbles: true }));
    await sleep(STEP_PAUSE_MS);
  } else if ("check" in step) {
    const box = await waitFor(
      () =>
        labelledField<HTMLInputElement>(step.check[0], "input[type=checkbox], input[type=radio]"),
      `check box "${step.check[0]}"`,
    );
    if (box.checked !== step.check[1]) {
      box.click();
    }
    await sleep(STEP_PAUSE_MS);
  } else if ("wait" in step) {
    await sleep(step.wait);
  } else if ("until" in step) {
    // Polls the store state that `report` describes, so the step ends as soon as the change
    // arrived, however loaded the machine is (smoke step 4 read too early, 2026-10-13).
    // A text waits for that text in the report line; an object waits until the report
    // contains it (`contains` in report.ts), which does not depend on the wording of the line.
    const expected = step.until;
    const reached = (): boolean =>
      typeof expected === "string"
        ? report("until").includes(expected)
        : contains(gather(), expected);
    for (let waited = 0; !reached(); waited += 50) {
      if (waited >= UNTIL_WAIT_MS) {
        throw new Error(
          `${JSON.stringify(expected)} not reported within ${String(UNTIL_WAIT_MS)} ms`,
        );
      }
      await sleep(50);
    }
  } else if ("mark" in step) {
    await log(`mark ${step.mark}`);
  } else if ("time" in step) {
    await log(`time ${step.time} ${performance.now().toFixed(0)} ms`);
  } else if ("alerts" in step) {
    const texts = [...document.querySelectorAll<HTMLElement>('[role="alert"]')]
      .filter((e) => e.offsetParent !== null)
      .map((e) => e.innerText.replace(/\s+/g, " ").trim())
      .filter((t) => t !== "");
    await log(`${step.alerts}: alerts [${texts.join(" | ")}]`);
  } else {
    // Both from one reading: the text line the smoke checks know, and the same as JSON.
    const data = gather();
    await log(formatReport(step.report, data));
    await log(`report-json ${step.report} ${JSON.stringify(data)}`);
  }
}

/** Plays a UI script; every step waits for the previous one. */
export async function runUiScript(text: string): Promise<void> {
  let steps: UiStep[];
  try {
    steps = JSON.parse(text) as UiStep[];
  } catch (e) {
    await log(`script is not valid JSON: ${String(e)}`);
    return;
  }
  await log(`script start, ${String(steps.length)} steps`);
  // Real mouse input while the script plays. The script's own pointer ID keeps it out of the
  // scripted gestures; the count is reported to explain a run that still looks odd.
  let real = 0;
  const countReal = (e: PointerEvent) => {
    if (e.isTrusted) {
      real += 1;
    }
  };
  window.addEventListener("pointermove", countReal, true);
  window.addEventListener("pointerdown", countReal, true);
  try {
    for (const [index, step] of steps.entries()) {
      try {
        await run(step);
      } catch (e) {
        await log(`step ${String(index + 1)} failed: ${String(e)}`);
      }
    }
  } finally {
    window.removeEventListener("pointermove", countReal, true);
    window.removeEventListener("pointerdown", countReal, true);
  }
  await log(`real pointer events during the script: ${String(real)}`);
  await log("script done");
}
