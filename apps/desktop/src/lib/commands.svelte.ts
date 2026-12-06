/**
 * The command registry (ADR 0007, M3 decisions 26 and 27, D-52). Every command of the ribbon and
 * the title bar is defined here once: label, icon, keyboard shortcut, tooltip sentence, why it is
 * disabled, and what it does. The ribbon, the title bar, the tooltips and the shortcut handler
 * read from this list; the cheat sheet lists the keys of `shortcuts.ts`, which stays the only
 * place where key combinations are defined. A command names its shortcut by action, it never
 * repeats the keys.
 *
 * Commands only call stores, and the stores send Rust commands (rule 2): nothing here computes
 * limits, numbers or verdicts.
 */

import { m } from "$lib/i18n";
import { icons, type Icon } from "$lib/icons";
import { measureUi } from "$lib/measure/measure-ui.svelte";
import { parts } from "$lib/measure/parts.svelte";
import { currentView, reportView } from "$lib/report/report-view.svelte";
import { rotateShownSheet, shownSheet } from "$lib/sheet-properties";
import {
  formatCombo,
  isMacPlatform,
  SHORTCUTS,
  shortcutKeys,
  type ShortcutAction,
} from "$lib/shortcuts";
import { balloonTools } from "$lib/stores/balloon-tools.svelte";
import { detectionStore } from "$lib/stores/detection.svelte";
import { documentStore } from "$lib/stores/document.svelte";
import { canIssue, exportStore } from "$lib/stores/export.svelte";
import { guideStore } from "$lib/stores/guide.svelte";
import { imageEditor } from "$lib/stores/image-editor.svelte";
import { resultImport } from "$lib/stores/result-import.svelte";
import { numberingStore } from "$lib/stores/numbering.svelte";
import { placeAgain } from "$lib/stores/place-again.svelte";
import { profileStore } from "$lib/stores/profiles.svelte";
import { projectStore } from "$lib/stores/project.svelte";
import { revisionStore } from "$lib/stores/revisions.svelte";
import { reviewStore } from "$lib/stores/review.svelte";
import { selection } from "$lib/stores/selection.svelte";
import { settingsStore } from "$lib/stores/settings.svelte";
import { setupStore } from "$lib/stores/setup.svelte";
import { sheetRegions, type RegionTool } from "$lib/stores/sheet-regions.svelte";
import { toleranceStore } from "$lib/stores/tolerance.svelte";
import { view, type PaneTool } from "$lib/stores/view.svelte";
import { viewport } from "$lib/stores/viewport.svelte";
import type { ReportDocument } from "$lib/ipc/bindings";

export interface CommandDef {
  /** Short label (Paraglide message). */
  label: () => string;
  icon: Icon;
  /** One sentence of what the command does, for the tooltip. */
  description: () => string;
  /** The shortcut action of `shortcuts.ts` that runs this command, if any. */
  shortcut?: ShortcutAction;
  /** Why the command cannot run now, `null` when it can. Disabled commands stay visible. */
  disabled?: () => string | null;
  /** For on/off commands: whether it is on. */
  pressed?: () => boolean;
  /** Runs the command. Returns `false` when it did nothing, so a key keeps its usual meaning. */
  run: () => unknown;
}

// Reasons, checked in this order by the commands that need them.
const needProject = (): string | null => (projectStore.isOpen ? null : m.reason_no_project());

const needIdle = (): string | null => needProject() ?? (projectStore.busy ? m.reason_busy() : null);

const needSelection = (): string | null =>
  needProject() ?? (selection.isEmpty ? m.reason_no_selection() : null);

const needDrawing = (): string | null =>
  needProject() ??
  (documentStore.current === null
    ? m.reason_no_sheet()
    : view.current !== "drawing" && view.current !== "review"
      ? m.reason_not_drawing()
      : null);

const needEntry = (): string | null =>
  needIdle() ?? (reviewStore.active === null ? m.reason_review_nothing() : null);

const needSheet = (): string | null =>
  needProject() ?? (shownSheet() === undefined ? m.reason_no_sheet() : null);

const needPart = (): string | null =>
  needProject() ?? (parts.sample === undefined ? m.reason_no_part() : null);

const needCell = (): string | null =>
  needProject() ??
  (measureUi.activeRow === null || measureUi.activeSample === null ? m.reason_no_part() : null);

function reportBusy(kind: ReportDocument): string | null {
  return (
    needProject() ??
    (exportStore.busy(exportStore.reportFormat(kind)) ? m.reason_export_running() : null)
  );
}

/**
 * Opens the pane section of a ribbon command (zone grid, views; T3.18); the same command again
 * closes the section. Drawing the rectangle starts at once only when the sheet has no grid (no
 * views) yet, so opening the section to edit labels never replaces the frame by a stray drag;
 * "Draw frame" and "Draw view" in the section start it otherwise. The section stays after the
 * rectangle is drawn, so the grid or the view names can be edited.
 */
function togglePaneTool(tool: PaneTool, region: RegionTool): void {
  if (view.paneTool === tool) {
    view.paneTool = null;
    if (sheetRegions.tool === region) {
      sheetRegions.cancel();
    }
    return;
  }
  view.set("drawing");
  view.showSidePanel = true;
  if (setupStore.visible) {
    setupStore.close(); // The setup pane takes the place of the properties pane.
  }
  view.paneTool = tool;
  const sheet = shownSheet();
  const empty = tool === "zones" ? sheet?.zone_grid === null : sheet?.views.length === 0;
  if (empty && sheetRegions.tool !== region) {
    sheetRegions.toggle(region);
  } else if (!empty && sheetRegions.tool !== null) {
    sheetRegions.cancel();
  }
}

/** The theme in effect, read from the document root (`theme.ts` sets it). */
function shownTheme(): "light" | "dark" {
  return typeof document !== "undefined" && document.documentElement.dataset.theme === "dark"
    ? "dark"
    : "light";
}

export const COMMANDS = {
  // Title bar and File.
  save: {
    label: () => m.cmd_save(),
    icon: icons.save,
    description: () => m.cmd_save_desc(),
    shortcut: "save_project",
    disabled: needIdle,
    run: () => projectStore.save(),
  },
  save_as: {
    label: () => m.cmd_save_as(),
    icon: icons.saveAs,
    description: () => m.cmd_save_as_desc(),
    shortcut: "save_project_as",
    disabled: needIdle,
    run: () => projectStore.saveAs(),
  },
  new_project: {
    label: () => m.cmd_new(),
    icon: icons.newProject,
    description: () => m.cmd_new_desc(),
    shortcut: "new_project",
    disabled: () => (projectStore.busy ? m.reason_busy() : null),
    run: () => projectStore.newProject(),
  },
  open_project: {
    label: () => m.cmd_open(),
    icon: icons.openProject,
    description: () => m.cmd_open_desc(),
    shortcut: "open_project",
    disabled: () => (projectStore.busy ? m.reason_busy() : null),
    run: () => projectStore.open(),
  },
  // The demo drawing and the sample project that come with the app, and the guided example
  // (R.7, R.8).
  open_demo: {
    label: () => m.cmd_open_demo(),
    icon: icons.openDemo,
    description: () => m.cmd_open_demo_desc(),
    disabled: () => (projectStore.busy ? m.reason_busy() : null),
    run: () => guideStore.openDemo(),
  },
  open_sample: {
    label: () => m.cmd_open_sample(),
    icon: icons.openSample,
    description: () => m.cmd_open_sample_desc(),
    disabled: () => (projectStore.busy ? m.reason_busy() : null),
    run: () => projectStore.openSample(),
  },
  guided_example: {
    label: () => m.cmd_guide(),
    icon: icons.guide,
    description: () => m.cmd_guide_desc(),
    pressed: () => guideStore.visible,
    // Shown next to the drawing; the same command again closes it.
    run: () => {
      if (guideStore.visible) {
        return guideStore.close();
      }
      view.shortcutsOpen = false;
      if (view.current === "file") {
        view.back();
      }
      return guideStore.open();
    },
  },
  undo: {
    label: () => m.cmd_undo(),
    icon: icons.undo,
    description: () => m.cmd_undo_desc(),
    shortcut: "undo",
    disabled: () => needProject() ?? (projectStore.canUndo ? null : m.reason_nothing_to_undo()),
    run: () => projectStore.undo(),
  },
  redo: {
    label: () => m.cmd_redo(),
    icon: icons.redo,
    description: () => m.cmd_redo_desc(),
    shortcut: "redo",
    disabled: () => needProject() ?? (projectStore.canRedo ? null : m.reason_nothing_to_redo()),
    run: () => projectStore.redo(),
  },
  toggle_theme: {
    label: () => m.cmd_theme(),
    icon: icons.themeDark,
    description: () => m.cmd_theme_desc(),
    run: () => settingsStore.update({ theme: shownTheme() === "dark" ? "light" : "dark" }),
  },
  help: {
    label: () => m.cmd_help(),
    icon: icons.help,
    description: () => m.cmd_help_desc(),
    shortcut: "show_shortcuts",
    run: () => {
      view.shortcutsOpen = !view.shortcutsOpen;
    },
  },
  close_project: {
    label: () => m.cmd_close_project(),
    icon: icons.closeProject,
    description: () => m.cmd_close_project_desc(),
    disabled: needIdle,
    run: () => projectStore.close(),
  },
  export_report: {
    label: () => m.cmd_export(),
    icon: icons.saveCopy,
    description: () => m.cmd_export_desc(),
    disabled: needProject,
    // The ballooned PDF and the lists; the reports are on the Report tab (T3.19).
    run: () => {
      view.openFile("export");
    },
  },
  print: {
    label: () => m.cmd_print(),
    icon: icons.print,
    description: () => m.cmd_print_desc(),
    disabled: () =>
      needProject() ?? (reportView.print.state === "running" ? m.reason_print_running() : null),
    // Rust opens the PDF that Save copy would write in the system viewer, which prints it
    // (T3.19). The Report tab shows what is printed and how it went.
    run: () => {
      view.set("export");
      return reportView.printReport(currentView());
    },
  },
  options: {
    label: () => m.cmd_options(),
    icon: icons.options,
    description: () => m.cmd_options_desc(),
    shortcut: "show_options",
    run: () => {
      view.openFile("options");
    },
  },
  about: {
    label: () => m.cmd_about(),
    icon: icons.about,
    description: () => m.cmd_about_desc(),
    run: () => {
      view.openFile("about");
    },
  },

  // Home: tools, balloon, numbering, tolerance.
  select_tool: {
    label: () => m.cmd_select(),
    icon: icons.select,
    description: () => m.cmd_select_desc(),
    shortcut: "select_tool",
    disabled: needSheet,
    pressed: () => balloonTools.tool === "select",
    run: () => {
      balloonTools.setTool("select");
    },
  },
  place_tool: {
    label: () => m.cmd_place(),
    icon: icons.place,
    description: () => m.cmd_place_desc(),
    shortcut: "place_tool",
    disabled: needSheet,
    pressed: () => balloonTools.tool === "place",
    // Clicking the active tool again stops it (T3.13). Switching it on shows the drawing, so
    // the empty states of other views can offer it (T3.17).
    run: () => {
      const placing = balloonTools.tool === "place";
      if (!placing && view.current !== "drawing") {
        view.set("drawing");
      }
      balloonTools.setTool(placing ? "select" : "place");
    },
  },
  edit_value: {
    label: () => m.cmd_edit_value(),
    icon: icons.editValue,
    description: () => m.cmd_edit_value_desc(),
    shortcut: "edit_value",
    disabled: () => needSelection() ?? (view.current !== "drawing" ? m.reason_not_drawing() : null),
    run: () => balloonTools.editPrimary(),
  },
  balloon_style: {
    label: () => m.cmd_balloon_style(),
    icon: icons.balloonStyle,
    description: () => m.cmd_balloon_style_desc(),
    shortcut: "restyle",
    disabled: needSelection,
    run: () => {
      // The style picker opens under its ribbon button, which is on Home.
      if (view.tab !== "home") {
        view.setTab("home");
      }
      balloonTools.styleOpen = !balloonTools.styleOpen;
    },
  },
  delete_selection: {
    label: () => m.cmd_delete(),
    icon: icons.delete,
    description: () => m.cmd_delete_desc(),
    shortcut: "delete_selection",
    disabled: needSelection,
    run: () => balloonTools.deleteSelection(),
  },
  renumber: {
    label: () => m.cmd_renumber(),
    icon: icons.renumber,
    description: () => m.cmd_renumber_desc(),
    disabled: () =>
      needIdle() ??
      (numberingStore.locked
        ? m.reason_numbering_locked()
        : projectStore.characteristics.length === 0
          ? m.reason_no_characteristics()
          : null),
    run: () => numberingStore.apply(),
  },
  preview_numbers: {
    label: () => m.cmd_preview_numbers(),
    icon: icons.previewNumbers,
    description: () => m.cmd_preview_numbers_desc(),
    disabled: () => needProject() ?? (numberingStore.locked ? m.reason_numbering_locked() : null),
    pressed: () => numberingStore.previewing,
    run: () => {
      numberingStore.setPreviewing(!numberingStore.previewing);
    },
  },
  numbering_options: {
    label: () => m.cmd_numbering_options(),
    icon: icons.numberingOptions,
    description: () => m.cmd_numbering_options_desc(),
    disabled: needProject,
    run: () => {
      view.projectDialog = "numbering";
    },
  },
  place_again: {
    label: () => m.cmd_place_again(),
    icon: icons.placeAgain,
    description: () => m.cmd_place_again_desc(),
    disabled: () => needSelection() ?? (placeAgain.busy ? m.reason_busy() : null),
    run: () => placeAgain.run(selection.ids),
  },
  update_limits: {
    label: () => m.cmd_update_limits(),
    icon: icons.updateLimits,
    description: () => m.cmd_update_limits_desc(),
    disabled: () => needSelection() ?? (toleranceStore.busy ? m.reason_busy() : null),
    run: () => toleranceStore.reinterpret(selection.ids),
  },

  // Drawing: sheet, zones and views, tolerances, project.
  // R.20: the image editor of photo and scan drawings.
  adjust_image: {
    label: () => m.cmd_adjust_image(),
    icon: icons.adjustImage,
    description: () => m.cmd_adjust_image_desc(),
    disabled: () => needSheet() ?? (imageEditor.available ? null : m.reason_not_image()),
    run: () => {
      imageEditor.show();
    },
  },
  rotate_left: {
    label: () => m.rotate_left(),
    icon: icons.rotateLeft,
    description: () => m.cmd_rotate_left_desc(),
    shortcut: "rotate_left",
    disabled: needSheet,
    run: () => rotateShownSheet(-1),
  },
  rotate_right: {
    label: () => m.rotate_right(),
    icon: icons.rotateRight,
    description: () => m.cmd_rotate_right_desc(),
    shortcut: "rotate_right",
    disabled: needSheet,
    run: () => rotateShownSheet(1),
  },
  zone_grid: {
    label: () => m.cmd_zone_grid(),
    icon: icons.zoneGrid,
    description: () => m.cmd_zone_grid_desc(),
    disabled: needSheet,
    pressed: () => view.paneTool === "zones",
    run: () => {
      togglePaneTool("zones", "zone_frame");
    },
  },
  draw_view: {
    label: () => m.cmd_draw_view(),
    icon: icons.drawView,
    description: () => m.cmd_draw_view_desc(),
    disabled: needSheet,
    pressed: () => view.paneTool === "views",
    run: () => {
      togglePaneTool("views", "view");
    },
  },
  profile: {
    label: () => m.cmd_profile(),
    icon: icons.profile,
    description: () => m.cmd_profile_desc(),
    disabled: needProject,
    run: () => {
      profileStore.openApply();
    },
  },
  decimal_rules: {
    label: () => m.cmd_decimal_rules(),
    icon: icons.decimalRules,
    description: () => m.cmd_decimal_rules_desc(),
    disabled: needProject,
    run: () => {
      view.projectDialog = "decimal_rules";
    },
  },
  company_tables: {
    label: () => m.cmd_company_tables(),
    icon: icons.companyTables,
    description: () => m.cmd_company_tables_desc(),
    disabled: needProject,
    run: () => {
      view.projectDialog = "company_tables";
    },
  },
  project_balloon_style: {
    label: () => m.cmd_project_balloon_style(),
    icon: icons.projectBalloonStyle,
    description: () => m.cmd_project_balloon_style_desc(),
    disabled: needProject,
    run: () => {
      view.projectDialog = "balloon_style";
    },
  },
  project_info: {
    label: () => m.cmd_project_info(),
    icon: icons.projectInfo,
    description: () => m.cmd_project_info_desc(),
    disabled: needProject,
    // Part, drawing and report data have one home: File > Info (M3 decision 21, T3.18).
    run: () => {
      view.openFile("info");
    },
  },
  // A.20: a new revision of the drawing and its comparison with the one before.
  new_revision: {
    label: () => m.cmd_new_revision(),
    icon: icons.newRevision,
    description: () => m.cmd_new_revision_desc(),
    disabled: () =>
      needIdle() ?? (revisionStore.import.state === "running" ? m.reason_busy() : null),
    run: () => revisionStore.start(),
  },
  compare_revisions: {
    label: () => m.cmd_compare_revisions(),
    icon: icons.compareRevisions,
    description: () => m.cmd_compare_revisions_desc(),
    disabled: () =>
      needProject() ??
      ((projectStore.project?.revisions.length ?? 0) < 2 ? m.reason_one_revision() : null),
    pressed: () => revisionStore.comparison !== null,
    run: () => {
      if (revisionStore.comparison !== null) {
        return revisionStore.closeComparison();
      }
      view.set("drawing");
      return revisionStore.openComparison();
    },
  },
  // T3.17, decision 23: the setup pane of a new project, opened again from the Drawing tab.
  setup_checklist: {
    label: () => m.cmd_setup_checklist(),
    icon: icons.setupChecklist,
    description: () => m.cmd_setup_checklist_desc(),
    disabled: needSheet,
    pressed: () => setupStore.visible,
    run: () => {
      setupStore.toggle();
    },
  },

  // Measure: parts, values, show.
  add_parts: {
    label: () => m.cmd_add_parts(),
    icon: icons.addParts,
    description: () => m.cmd_add_parts_desc(),
    disabled: needIdle,
    run: () => parts.add(),
  },
  move_part_left: {
    label: () => m.cmd_move_part_left(),
    icon: icons.moveLeft,
    description: () => m.cmd_move_part_left_desc(),
    disabled: () => needPart() ?? (parts.index <= 0 ? m.reason_first_part() : null),
    run: () => parts.moveBy(-1),
  },
  move_part_right: {
    label: () => m.cmd_move_part_right(),
    icon: icons.moveRight,
    description: () => m.cmd_move_part_right_desc(),
    disabled: () =>
      needPart() ?? (parts.index >= parts.samples.length - 1 ? m.reason_last_part() : null),
    run: () => parts.moveBy(1),
  },
  delete_part: {
    label: () => m.cmd_delete_part(),
    icon: icons.delete,
    description: () => m.cmd_delete_part_desc(),
    disabled: needPart,
    run: () => parts.remove(),
  },
  paste_values: {
    label: () => m.cmd_paste_values(),
    icon: icons.paste,
    description: () => m.cmd_paste_values_desc(),
    shortcut: "grid_paste",
    disabled: needCell,
    run: () => measureUi.paste(m.cmd_paste_hint({ keys: shortcutKeys("grid_paste") })),
  },
  clear_cell: {
    label: () => m.cmd_clear_cell(),
    icon: icons.clearCell,
    description: () => m.cmd_clear_cell_desc(),
    shortcut: "grid_clear",
    disabled: needCell,
    run: () => measureUi.clear(),
  },
  import_results: {
    label: () => m.cmd_import_results(),
    icon: icons.importResults,
    description: () => m.cmd_import_results_desc(),
    disabled: needIdle,
    run: () => resultImport.start(),
  },
  only_missing: {
    label: () => m.cmd_only_missing(),
    icon: icons.onlyMissing,
    description: () => m.cmd_only_missing_desc(),
    disabled: needProject,
    pressed: () => measureUi.onlyMissing,
    run: () => {
      measureUi.onlyMissing = !measureUi.onlyMissing;
    },
  },
  only_failed: {
    label: () => m.cmd_only_failed(),
    icon: icons.onlyFailed,
    description: () => m.cmd_only_failed_desc(),
    disabled: needProject,
    pressed: () => measureUi.onlyFailed,
    run: () => {
      measureUi.onlyFailed = !measureUi.onlyFailed;
    },
  },

  // Review (A.10, FR-REV-04): the active entry of the queue, moving, batches, coverage.
  review_accept: {
    label: () => m.cmd_review_accept(),
    icon: icons.reviewAccept,
    description: () => m.cmd_review_accept_desc(),
    shortcut: "review_accept",
    disabled: needEntry,
    run: () => reviewStore.accept(),
  },
  review_reject: {
    label: () => m.cmd_review_reject(),
    icon: icons.reviewReject,
    description: () => m.cmd_review_reject_desc(),
    shortcut: "review_reject",
    disabled: () =>
      needEntry() ?? (reviewStore.active?.state === "rejected" ? m.reason_review_rejected() : null),
    run: () => reviewStore.reject(),
  },
  review_verify: {
    label: () => m.cmd_review_verify(),
    icon: icons.reviewVerify,
    description: () => m.cmd_review_verify_desc(),
    shortcut: "review_verify",
    disabled: () =>
      needEntry() ?? (reviewStore.verifyBlocked === "proposal" ? m.reason_review_proposal() : null),
    pressed: () => reviewStore.active?.state === "verified",
    run: () => reviewStore.verify(),
  },
  review_ignore: {
    label: () => m.cmd_review_ignore(),
    icon: icons.reviewIgnore,
    description: () => m.cmd_review_ignore_desc(),
    shortcut: "review_ignore",
    disabled: () =>
      needEntry() ??
      (reviewStore.ignoreBlocked === "characteristic"
        ? m.reason_review_characteristic()
        : reviewStore.ignoreBlocked === "nothing"
          ? m.reason_review_no_region()
          : null),
    run: () => reviewStore.ignore(),
  },
  review_edit: {
    label: () => m.cmd_review_edit(),
    icon: icons.reviewEdit,
    description: () => m.cmd_review_edit_desc(),
    shortcut: "review_edit",
    disabled: needEntry,
    run: () => reviewStore.startEdit(),
  },
  review_previous: {
    label: () => m.cmd_review_previous(),
    icon: icons.reviewPrevious,
    description: () => m.cmd_review_previous_desc(),
    shortcut: "review_previous",
    disabled: () => needEntry() ?? (reviewStore.activeIndex <= 0 ? m.reason_review_first() : null),
    run: () => {
      reviewStore.previous();
    },
  },
  review_next: {
    label: () => m.cmd_review_next(),
    icon: icons.reviewNext,
    description: () => m.cmd_review_next_desc(),
    shortcut: "review_next",
    disabled: () =>
      needEntry() ??
      (reviewStore.activeIndex >= reviewStore.entries.length - 1 ? m.reason_review_last() : null),
    run: () => {
      reviewStore.next();
    },
  },
  review_accept_above: {
    label: () => m.cmd_review_accept_above({ count: String(reviewStore.aboveThreshold) }),
    icon: icons.reviewAcceptAbove,
    description: () => m.cmd_review_accept_above_desc(),
    disabled: () =>
      needIdle() ?? (reviewStore.aboveThreshold === 0 ? m.reason_review_none_above() : null),
    run: () => reviewStore.acceptAbove(),
  },
  review_reject_sheet: {
    label: () => m.cmd_review_reject_sheet(),
    icon: icons.reviewReject,
    description: () => m.cmd_review_reject_sheet_desc(),
    disabled: () =>
      needIdle() ?? (reviewStore.rejectableCount === 0 ? m.reason_review_none_on_sheet() : null),
    run: () => {
      const sheet = reviewStore.rejectTarget;
      return sheet === undefined ? false : reviewStore.rejectSheet(sheet);
    },
  },
  review_discard_rejected: {
    label: () => m.cmd_review_discard_rejected(),
    icon: icons.reviewDiscardRejected,
    description: () => m.cmd_review_discard_rejected_desc(),
    disabled: () =>
      needIdle() ?? (reviewStore.rejectedCount === 0 ? m.reason_review_none_rejected() : null),
    run: () => reviewStore.discardRejected(),
  },
  review_coverage: {
    label: () => m.cmd_review_coverage(),
    icon: icons.reviewCoverage,
    description: () => m.cmd_review_coverage_desc(),
    disabled: needProject,
    pressed: () => reviewStore.coverageOn,
    run: () => {
      reviewStore.setCoverage(!reviewStore.coverageOn);
    },
  },

  // Report: document, options, output.
  check_sheet: {
    label: () => m.export_check_sheet_title(),
    icon: icons.checkSheet,
    description: () => m.cmd_check_sheet_desc(),
    disabled: needProject,
    pressed: () => exportStore.document === "check_sheet",
    run: () => {
      exportStore.document = "check_sheet";
    },
  },
  inspection_report: {
    label: () => m.export_inspection_report_title(),
    icon: icons.inspectionReport,
    description: () => m.cmd_inspection_report_desc(),
    disabled: needProject,
    pressed: () => exportStore.document === "inspection_report",
    run: () => {
      exportStore.document = "inspection_report";
    },
  },
  first_article: {
    label: () => m.export_first_article_title(),
    icon: icons.firstArticle,
    description: () => m.cmd_first_article_desc(),
    disabled: needProject,
    pressed: () => exportStore.document === "first_article",
    run: () => {
      exportStore.document = "first_article";
    },
  },
  initial_sample: {
    label: () => m.export_initial_sample_title(),
    icon: icons.initialSample,
    description: () => m.cmd_initial_sample_desc(),
    disabled: needProject,
    pressed: () => exportStore.document === "initial_sample",
    run: () => {
      exportStore.document = "initial_sample";
    },
  },
  open_after_export: {
    label: () => m.cmd_open_after(),
    icon: icons.openAfter,
    description: () => m.cmd_open_after_desc(),
    pressed: () => settingsStore.current.export.open_after_export,
    run: () => {
      const prefs = settingsStore.current.export;
      return settingsStore.update({
        export: { ...prefs, open_after_export: !prefs.open_after_export },
      });
    },
  },
  save_copy: {
    label: () => m.cmd_save_copy(),
    icon: icons.saveCopy,
    description: () => m.cmd_save_copy_desc(),
    disabled: () => reportBusy(exportStore.document),
    run: () => exportStore.startReport(exportStore.document, false),
  },
  issue_report: {
    label: () => m.cmd_issue_report(),
    icon: icons.issueReport,
    description: () => m.cmd_issue_report_desc(),
    disabled: () =>
      reportBusy(exportStore.document) ??
      (canIssue(exportStore.document) ? null : m.reason_form_not_issuable()),
    run: () => {
      view.set("export"); // The warnings before issuing are shown in the Report pane.
      return exportStore.startReport(exportStore.document, true);
    },
  },
  more_exports: {
    label: () => m.cmd_more_exports(),
    icon: icons.saveCopy,
    description: () => m.cmd_more_exports_desc(),
    disabled: needProject,
    run: () => {
      view.openFile("export");
    },
  },

  // View: zoom, panes.
  zoom_in: {
    label: () => m.zoom_in(),
    icon: icons.zoomIn,
    description: () => m.cmd_zoom_in_desc(),
    shortcut: "zoom_in",
    disabled: needDrawing,
    run: () => {
      viewport.zoomIn();
    },
  },
  zoom_out: {
    label: () => m.zoom_out(),
    icon: icons.zoomOut,
    description: () => m.cmd_zoom_out_desc(),
    shortcut: "zoom_out",
    disabled: needDrawing,
    run: () => {
      viewport.zoomOut();
    },
  },
  fit: {
    label: () => m.fit_sheet(),
    icon: icons.fit,
    description: () => m.cmd_fit_desc(),
    shortcut: "fit",
    disabled: needDrawing,
    run: () => {
      viewport.fit();
    },
  },
  show_table: {
    label: () => m.cmd_show_table(),
    icon: icons.table,
    description: () => m.cmd_show_table_desc(),
    pressed: () => view.showTable,
    run: () => {
      view.showTable = !view.showTable;
    },
  },
  show_side_panel: {
    label: () => m.cmd_show_side_panel(),
    icon: icons.sidePanel,
    description: () => m.cmd_show_side_panel_desc(),
    pressed: () => view.showSidePanel,
    run: () => {
      view.showSidePanel = !view.showSidePanel;
    },
  },

  // A.12: auto detect, on the Review tab and next to Place balloon on Home.
  detect: {
    label: () => m.cmd_detect(),
    icon: icons.detect,
    description: () => m.cmd_detect_desc(),
    disabled: () => needSheet() ?? (detectionStore.running ? m.reason_detect_running() : null),
    run: () => {
      detectionStore.open();
    },
  },
} satisfies Record<string, CommandDef>;

export type CommandId = keyof typeof COMMANDS;

export const COMMAND_IDS = Object.keys(COMMANDS) as CommandId[];

export function command(id: CommandId): CommandDef {
  return COMMANDS[id];
}

/** Why command `id` cannot run now, `null` when it can. */
export function disabledReason(id: CommandId): string | null {
  return command(id).disabled?.() ?? null;
}

/** Display text of the shortcut of command `id`, empty without one. */
export function commandKeys(id: CommandId, mac: boolean = isMacPlatform()): string {
  const action = command(id).shortcut;
  const combo = action === undefined ? undefined : SHORTCUTS.find((s) => s.action === action);
  return combo?.keys[0] === undefined ? "" : formatCombo(combo.keys[0], mac);
}

/**
 * Tooltip of command `id` (decision 27): the label with the shortcut, one sentence of what it
 * does and, when disabled, why.
 */
export function commandTooltip(id: CommandId, mac: boolean = isMacPlatform()): string {
  const c = command(id);
  const keys = commandKeys(id, mac);
  const reason = disabledReason(id);
  return [keys === "" ? c.label() : `${c.label()} (${keys})`, c.description(), reason]
    .filter((line): line is string => line !== null && line !== "")
    .join("\n");
}

/** Runs command `id` unless it is disabled. Returns whether it did something. */
export function runCommand(id: CommandId): boolean {
  if (disabledReason(id) !== null) {
    return false;
  }
  const result = command(id).run();
  if (result instanceof Promise) {
    void result;
    return true;
  }
  return result !== false;
}

/** The command a shortcut action runs, if any. */
export function commandForShortcut(action: ShortcutAction): CommandId | undefined {
  return COMMAND_IDS.find((id) => command(id).shortcut === action);
}
