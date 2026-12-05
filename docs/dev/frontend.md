# Frontend conventions

Location: `apps/desktop/src`. Svelte 5 with runes, TypeScript strict, Vite, no SSR, no router (ADR 0007).

## Rules

- No business logic. The frontend never computes limits, numbering or pass/fail. It renders what
  Rust sends and dispatches commands. If you need a derived value, add it to the Rust response.
- IPC only through the generated bindings in `src/lib/ipc/`. Never call `invoke` with a string name.
- State: runes based stores in `src/lib/stores/`. Patches from Rust are applied in one place.
- Interactive gestures (drag, box select) update local view state optimistically and send one
  command on release.
- Viewport: tiles via `dimo://tile/...`, one SVG overlay in sheet space with a single transform.
  Do not render per element transforms for pan and zoom. `SheetCanvas.svelte` shows one page:
  it takes a `ViewportStore` and a tile source (`{ doc, page, size }`), draws the tiles, wheel
  and pinch zoom to the cursor, fits a page shown for the first time (unless `onFirstShow` sets
  the view) and renders the `overlay` snippet with the view transform of the tiles.
  `Viewport.svelte` is a canvas plus the balloon layer, the sheet overlay and the gestures; the
  image editor (R.20) gets its own canvas and store with a handle overlay.
- Tables: TanStack Table plus TanStack Virtual. Never render all rows.
- UI primitives: Bits UI. Styling: Tailwind 4 with design tokens in one theme file, light and dark (D-51).
- Colors (M3 decision 24): `bg`, `surface`, `sunken`, `hover`, `border`, `border-strong`, `text`,
  `text-muted`. `accent` (orange) is for marks only: selection bars, underlines, outlines, the
  focus ring. Filled buttons and accent colored text use `bg-accent-strong text-accent-ink`
  (plain `accent` with white text is below 4.5:1). `accent-soft` tints a selected background.
  `danger`, `success` and `warning` never use the accent. `tokens.test.ts` checks the contrast of
  every pair in both themes; add a pair there when you introduce a new combination.
- Fonts (decision 25): body text is `system-ui`; `h1` to `h3` and the brand name use Space
  Grotesk (`font-heading`), values and code `font-mono` (JetBrains Mono). The files are bundled
  from `data/fonts/` (`theme/fonts.css`), never loaded from the network.
- Text: every user visible string goes through Paraglide messages, English and German (FR-SET-04).
- Shortcuts: keys defined in one file (`shortcuts.ts`), shown in the `?` cheat sheet (D-52); commands
  name their shortcut from the registry (`commands.svelte.ts`). Every action reachable by keyboard.
  Each shortcut has a scope: `app` (anywhere), `drawing`, `table`, `grid`, and `imageEditor` and
  `review` for later areas. An area registers its scope with `keyboard.register` while it is
  shown (`drawing`) or for its element (`table` and `grid` count only while they have the focus
  and handle their keys themselves; the window then runs only `app` keys). `focusOnly` keys
  (arrows, Enter, Delete) need their area or nothing focused. `stores/keyboard.svelte.ts`
  decides which shortcut a key triggers, `Shortcuts.svelte` runs it.
- Dialogs: every modal dialog is an `AppDialog` (title, description, content, close button and
  `actions`; `alert` for a question that needs an answer). While any is open it counts itself in
  `keyboard.modals` and no window shortcut acts. A new dialog never adds its own key checks.
- Fields and buttons: classes from `lib/ui/fields.ts` (`fieldClass("w-full")`,
  `buttonClass.primary`, `RIBBON_FIELD_CLASS` for ribbon fields). A field whose change goes to
  Rust uses `commitField(input, stored, send)`: it sends only a changed value and then shows
  what the project holds (Rust's trimmed text, or the old value when Rust refused).
- Development tools (`lib/dev/`: UI script, dev panel, dummy balloons, frame time checks) are
  loaded only as `if (import.meta.env.DEV) await import(...)` or
  `import.meta.env.DEV ? import(...) : null`, never with a static import from app code, so
  production bundles hold none of them. `scripts/check-release-bundle.mjs` (run by `check.sh`)
  fails if they do.
- Pass/fail and status always use shape plus color, never color alone (NFR-UX-05, D-24).
- Accessibility: semantic elements, labels on controls, focus visible.

## Project state

`src/lib/stores/project.svelte.ts` (`projectStore`) mirrors the open project. It is the only place
that applies Rust's state:

- `project-loaded` (and `project_state` at startup): full snapshot, or `null` when closed.
  `session` increases with every load or close.
- `project-patched`: a `Patch` with a `revision` that increases by one. A gap or a patch that does
  not fit makes the store fetch the full state again.
- `project-status-changed`: file name, modified, undo/redo and autosave state after save or an
  autosave write.

`projectStore.project` is replaced, never mutated (`$state.raw`). `applyChanges` in `patch.ts`
gives new objects only to changed lists and items, so unchanged rows and balloons keep their
identity for keyed lists and TanStack memoization.

Reading: `characteristics`, `characteristicById`, `sheets` (current revision), `balloonsOnSheet(id)`,
`status`, `canUndo`, `canRedo`. Changing: `execute(command)`, `undo()`, `redo()`. They run one after
another in call order. When `execute` resolves the store already shows the change (the command
result and the event carry the same revision; the first one applies), and the returned patch tells
you what was created, for example the ID of a new characteristic to select. Several changes that
must be one undo step go into one `batch` command. Selection, hover and tool state are view state
and belong in their own stores, keyed by ID.

Every edit takes one path through the project store (MF D.7), also an edit whose command Rust
builds (image editor, tolerance commands, typed text): `editWith(send, patchedOf)` runs it in
turn with the other edits and applies its patch. No other module applies a patch or writes
`projectStore.error`. A refusal is part of the result, and the caller picks who shows it:

| The store shows it (window wide error line) | The caller shows it where the input was made |
|---|---|
| `execute(command)`, `executeWith(build)` | `attempt(command)` |
| `editWith(send, patchedOf)` | `attemptWith(send, patchedOf)` |

The left column returns the value or `undefined`, the right column a `Result`. A refused
question to Rust that belongs to an edit (the check before a deletion) is shown with
`projectStore.report(error)`. Wrap command calls that are not edits in `callCommand`
(`lib/ipc/result.ts`), which gives thrown errors the shape of a refusal.

A value asked from Rust that depends on the project follows it itself (MF D.8): build it with
`Followed` (`lib/stores/follow.svelte.ts`) from a reactive `key` (what makes the answer stale,
`null` for nothing to ask), a `load` and a `deliver`. It asks again when the key changes and
drops overtaken answers; no component calls a refresh after a project change, and nobody
writes a sequence counter by hand. Stores of the app window call `follow()` where they are
created (tolerance tables, numbering preview); panels call `new Followed({...}).follow()` in
their setup (explanation, history and leg unit of the detail panel). Read a nested value
through a `$derived` when only its change should count: `projectStore.project` is replaced by
every patch. A store test that needs following starts with `// @vitest-environment happy-dom`,
because effects are compiled away in the Node environment. The measurement state and the report
preview are still asked for by the views that show them, with their own counters.

New, open and window close ask about unsaved changes through `unsavedPrompt`
(`UnsavedChangesDialog.svelte`); Rust refuses to drop changes unless the call says `discard`.

The guided example (`lib/stores/guide.svelte.ts`, `GuidePane.svelte`, R.8) follows the project that way: Rust
reads from the open project which steps are done (`guide_progress`, `dimo-core/src/guide.rs`) and
the pane only shows the answer. Whether the pane is open (`guide_open`) and whether the first run
dialog was answered (`first_run_done`) are settings of the user; Rust decides when the dialog is
due (`SettingsView.first_run_pending`). The demo drawing and the sample project come from
`apps/desktop/src-tauri/src/demo.rs`: the drawing is compiled into the app, and the sample
project is built from code at every opening, never from a stored project file.

## Selection and the characteristic table

`src/lib/stores/selection.svelte.ts` holds the selected characteristic IDs for the viewport and
the table: `ids`, `primary`, `size`, `isEmpty`, `has(id)`; `select(ids, primary?)`, `add`,
`remove`, `toggle`, `clear`, `retain(exists)`; `focus(id, from)` for "edit this one now". The
view named in `from` (`"viewport"` or `"table"`) takes the keyboard focus, the other one only
brings the item into view: after placing a balloon the viewport's value field has the keys and
the table only makes the row active.

The viewport follows a selection of exactly one characteristic (`viewport/reveal.ts`): it shows
the balloon's sheet and centers the balloon when it is out of view or on another sheet. Group
selections never move the view. While the table has focus, single key window shortcuts (R, V,
B, S, zoom, PageUp) are ignored (the table registers the `table` scope, see Rules); Cmd/Ctrl
shortcuts still work.

The table (`src/lib/table/`) uses TanStack Table for the column and row model and
`@tanstack/virtual-core` (wrapped in `virtual.svelte.ts`) with one fixed row height. Cells send
typed text as `update_fields`; decimals are never parsed in TypeScript, and a quantity is
read only if it is plain digits (anything else goes to Rust as `NaN`, which it refuses). Rust's
refusal is shown in the table's status line: `rejected` errors carry a machine readable `reason`
(`RejectReason`) that `src/lib/i18n.ts` translates, unknown reasons show Rust's English text.
Reordering sends one `move_characteristics`, also while numbering is locked: Rust refuses it with
`numbering_locked` and the table explains the lock.

To check scrolling with a large list in `tauri dev`:

```sh
node scripts/dev-characteristics.mjs 1000 target/dev/chars-1000.json
DIMO_DEV_OPEN=$PWD/corpus/drawings/test_drawing_1.pdf DIMO_DEV_SCRIPT=$PWD/target/dev/chars-1000.json \
  VITE_DIMO_DEV_TABLE_CHECK=1 pnpm -C apps/desktop tauri dev
```

The frame times of a scripted scroll are printed to the terminal ("0 balloons", the viewport size
is the table's) and shown in the developer tools.

## Views, settings and exports

The shell follows [ADR 0007](../adr/0007-office-style-shell.md) (`src/lib/shell/`): `TitleBar`,
`TabBar` with one ribbon per tab (`HomeRibbon`, `DrawingRibbon`, ...), the work area and
`StatusBar`. `stores/view.svelte.ts` holds the tab (`tab`: file, home, drawing, review, measure,
report, view) and the work area it shows (`current`: drawing, review, measure, export, file);
Home and Drawing both show the drawing, the View tab keeps the area that was shown. The
drawing stays mounted (hidden) while another area is shown, so tiles, zoom and table scroll are
kept; drawing shortcuts act only while it is shown (the viewport registers the `drawing`
scope with `shown`, `app` shortcuts act everywhere). Hiding the table or the side panel (View
tab) hides them with CSS, they stay mounted.

Commands (T3.15, decision 27): `src/lib/commands.svelte.ts` defines every ribbon and title bar
command once: label, icon (`src/lib/icons.ts`, Lucide, one import per icon), the shortcut action
of `shortcuts.ts`, a tooltip sentence, `disabled()` returning the reason or `null`, `pressed()`
for on/off commands, and `run()`. `CommandButton` renders one (large, small or icon only);
disabled commands use `aria-disabled` so the tooltip with the reason still shows. The window
shortcut handler (`Shortcuts.svelte`) runs the same command when a key has one, so key and
button share one disabled state. Keys are defined only in `shortcuts.ts`; a command never repeats
them. A new command gets an entry in the registry, a message for label and description in both
languages, and a place in a ribbon; `commands.test.ts` checks labels, icons, tooltips and
shortcuts. Ribbon groups that do not fit the window move into "More" (`ribbon-fit.ts`).

Guidance (T3.17): without a project `StartScreen` covers the drawing area (the drawing stays
mounted underneath, `inert`). After `projectStore.newProject()` created a project,
`projectStore.createdSession` names its session and `stores/setup.svelte.ts` shows `SetupPane`
in place of the side panel; opened projects never match. Its answers go through
`toleranceStore.setSettings` (so the decision 22 offer still works) and one `batch` of
`update_sheet` and `update_project_info`. Empty views and panes use `EmptyState`: a title, one
sentence and buttons that are registry commands, or a tab to switch to for plain navigation.

- File page (T3.16, `shell/FilePage.svelte`): a rail with Back, project commands and the panes
  `info` (`FileInfo`), `open` (with `RecentProjects`), `options` (`OptionsPane`) and `about`
  (`AboutPane`), chosen by `view.filePane`; `view.openFile(pane)` opens one, `view.back()` returns
  to the tab before File. There is no settings page: personal settings are in Options, project
  settings on the tabs. Decimal rules, company tables and the project balloon style open
  `ProjectSettingsDialog` (`view.projectDialog`) from the Drawing tab.
- Recent projects (`stores/recent.svelte.ts`, `components/RecentProjects.svelte`): Rust keeps the
  list in `recent-projects.json` next to `settings.json` (`src-tauri/src/recent.rs`) and adds an
  entry after open and save as; `open_recent_project` opens only paths on the list. The component
  takes `compact`, `limit` and `heading`; the start screen shows it compact with five entries.
- About (`lib/about.ts`): `LICENSE`, `NOTICE`, the OFL files in `data/fonts/` and the Lucide
  `LICENSE` from `node_modules` are embedded with Vite `?raw`. A new bundled font or asset needs
  an entry in `BUNDLED`; `about.test.ts` fails for a font file without one. `THIRD_PARTY_LICENSES`
  (T3.23) is embedded the same way, as a chunk of its own that About loads on demand. It is
  generated by `node scripts/third-party-licenses.mjs` from the dependency graph of `dimo-desktop`
  for the release targets, the modules of a production Vite build, the fetched PDFium and the
  AppImage data in `scripts/appimage/` (about 2 MB in all); rerun it after a dependency change and
  commit the result. `check.sh` runs it with `--check`, and `about.test.ts` compares the listed
  versions with `Cargo.lock`, `package.json` and `scripts/appimage/libs.txt`.
- Settings of the user (`stores/settings.svelte.ts`): theme, UI language, audit user name,
  company name and the last export options. Rust stores them in `settings.json` in the app config directory
  (`src-tauri/src/settings.rs`). `main.ts` reads them before mounting, so the first render has
  the stored language and theme. The theme sets `data-theme` on `<html>` (`theme/theme.ts`);
  colors live only in `theme/tokens.css`.
- Exports (`stores/export.svelte.ts`): `export_project` opens the save dialog in Rust and
  returns a job ID; `job-progress` and `job-finished` events carry the progress and the result.
  Events can arrive before the ID, so job states are kept by ID.
- Tolerances (`stores/tolerance.svelte.ts`, T2.8): `tolerance_tables` lists shipped and custom
  tables with their classes and draft state, settings change with `update_tolerance_settings`,
  `add_decimal_rule` and `remove_decimal_rule` (one field or rule per command, MF F4),
  `import_tolerance_table` opens the file dialog in Rust (`DIMO_DEV_IMPORT_TABLE` skips it in
  debug builds), `reinterpret_characteristics` re-reads the selection as one undo step, and
  `explain_characteristic` and `characteristic_history` feed the detail panel
  (`CharacteristicDetail.svelte`). Markers of a derivation are drawn by `ToleranceBadges.svelte`
  only, each with its own shape.
- Result import (A.4, `stores/result-import.svelte.ts`, `measure/ImportResultsDialog.svelte`):
  "Import results" on the Measure tab. `open_result_file` opens the file dialog in Rust
  (`DIMO_DEV_IMPORT_RESULTS` skips it in debug builds), reads CSV or `.xlsx` and returns the
  first rows, the delimiter and a mapping suggested from the header row. Every change of the
  mapping or of the policy for cells that hold a result calls `preview_result_import`; Rust
  matches rows to characteristics, reads the numbers and lists what is left out and what would
  be overwritten. `apply_result_import` plans again and runs one `import_results` command (one
  undo step). Saved mappings are per user (`result-import-profiles.json` next to the recent
  projects), never in the project. The frontend only shows the preview and holds the mapping.
- Verdicts (T3.3): `measurement_state` returns the verdict of every cell (`pass`, `fail`,
  `not_evaluated`, `missing`), the effective result type and draft mark per row, and counts with
  a `pass`, `fail` or `open` verdict per row, per sample and for the report. Rows are the
  measured characteristics in number order, cells follow the sample order. Call it again after
  each `project-patched` event; the frontend never compares values with limits (rule 2).
- Measurement grid (T3.5, `src/lib/measure/`): `MeasureView` refreshes `measurementStore`
  (`stores/measurement.svelte.ts`) after every project change, and asks for
  `changed_since_issued_report` (decision 16 hint marker) only when a report was issued. Rows
  come from `measurement_state`, not from a frontend filter. Rows are virtualized
  (`RowVirtualizer`), sample columns are windowed by hand (fixed width), the left columns are
  sticky. Every commit is one `set_results` (typed text, Rust parses it); the active cell moves on
  at once and a refused value is opened again with the reason. Cmd/Ctrl+V moves the focus to a
  hidden text field for the browser's paste, whose `paste` event the grid handles; the dev UI
  script steps `cell` and `paste` drive it. Grid keys are the `grid` scope of `shortcuts.ts`. In
  `tauri dev`, `devTools.commitTimes` holds commit to repaint times and the UI script report
  prints their mean; `node scripts/dev-characteristics.mjs 300 out.json 10` makes a 300 by 10
  project for the check. The Measure bar (`MeasureBar.svelte`, T3.19) is part of the grid: the
  grid's edit state has a `source` (cell or bar), so the cell editor and the bar's value field
  show one edit. The verdict words come from the cell's `Verdict` and the `LimitPosition` that
  `measurement_state` returns per cell; `to_inspect` and `complete_samples` feed File > Info.
- Report tab (T3.19, `src/lib/report/`): `report_preview` renders the PDF that Save copy would
  write (same Rust path, date filled as the export fills it) and opens it in the tile service;
  `PreviewPage` shows its pages through `dimo://tile/...` like a drawing. `report-view.svelte.ts`
  debounces the refresh after project or option changes and drops late answers. `report_checks`
  feeds the pane "Before you issue the report"; `print_report` writes the same PDF to a
  temporary folder and opens it with the system viewer (the open after export path). File >
  Export (`ExportView.svelte`) keeps the ballooned PDF and the lists.
- Balloon sizes: `viewport/balloons.ts` follows `dimo_core::BalloonMetrics` with the generated
  `BALLOON_METRICS`. The Rust test `balloon_layout` writes `balloon-layout.fixture.json`, and
  `balloons.test.ts` checks the viewport against it, so viewport and ballooned PDF agree.

To check exports in `tauri dev` without the save dialog, set `DIMO_DEV_EXPORT_DIR=<dir>` (debug
builds only) and click the export buttons, by hand or from a `DIMO_DEV_UI_SCRIPT`
(steps `show`, `select`, `check`, `button`, see `src/lib/dev/ui-script.ts`).

## Tauri capabilities

Grant the webview only the commands it uses. No shell plugin, no fs plugin, no http plugin.
File dialogs go through Rust commands that return paths the core then opens.
