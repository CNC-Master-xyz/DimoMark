# Testing

| Layer | Tool | Where |
|---|---|---|
| Rust unit and integration | `cargo test` | next to the code, `tests/` per crate |
| Parsers | `proptest` round trip (generate, print, parse) | `dimo-notation` |
| Command engine | `proptest` random command, undo and redo sequences against snapshots; numbering rules as tables | `dimo-core/tests/` |
| Tolerance tables | table driven tests from `data/tolerances/*.test.toml` | `dimo-tolerance` |
| Output formats (CSV, XLSX, PDF structure, project JSON, report data JSON) | `insta` snapshots | `dimo-io`, `dimo-report` |
| Report PDF text | text runs extracted with PDFium, `insta` snapshots (dimo-report may not use dimo-pdf) | `dimo-cli/tests/report_text.rs` |
| Generated JSON schemas (`docs/schema/`) | test compares with the types; regenerate with `DIMO_UPDATE_SCHEMA=1 cargo test -p dimo-core --test corpus_truth` (truth) or `-p dimo-io --test schema` (project) or `-p dimo-tolerance --test schema` (tolerance tables) or `-p dimo-report --test report` (report data) | `dimo-core/tests/`, `dimo-io/tests/`, `dimo-tolerance/tests/`, `dimo-report/tests/` |
| Export determinism | list exports compared byte for byte with committed golden files; the same on every platform, also the ZIP metadata of XLSX files (host system, attributes, times, entry order); a mismatch names the first differing ZIP entry and field and writes the produced file to `target/golden-mismatch/dimo-io/`, which CI uploads as the artifact `golden-mismatch-<os>` when the job fails; regenerate after an intended change with `DIMO_UPDATE_GOLDEN=1 cargo test -p dimo-io --test export_list` | `dimo-io/tests/golden/` |
| Project file migrations | one fixture per schema version in folder mode, never changed after release; new one with `DIMO_WRITE_FIXTURE=1 cargo test -p dimo-io --test migrations` | `dimo-io/tests/fixtures/v<n>/` |
| Box select (M2 exit criterion) | box select with the tolerance engine on every truth region of the corpus and of synth seeds 1 to 40, per callout category; fails below 99 percent of the common callouts, limits required (angles under a general tolerance read with the shorter leg of the truth, as typed on the card). Report: `cargo run -p dimo-cli -- eval box-select` | `dimo-detect/src/evaluation.rs`, `dimo-detect/tests/box_select_corpus.rs`, `dimo-cli/tests/box_select_evaluation.rs`, run by `check.sh` in CI |
| Auto detect (recognition quality, NFR-REC-05) | auto detect with the tolerance engine on every sheet of the corpus and of synth seeds 1 to 40 (plain, with frame and title block, and with clutter: neighbouring dimensions, hole callouts in several runs, text that is no dimension; `dimo-synth --clutter`): recall, precision, field accuracy and calibration per set and sheet kind; the test fails when a number falls below its threshold (set a little below the measured value, see the test). Runs the full pipeline of a detection job (`detect_document`: frames, notes, flag notes, then dimensions); `--dimensions-only` runs the dimension detection of A.2 alone for comparison. Report with misses, false positives and timings: `cargo run -p dimo-cli -- eval auto-detect` | `dimo-detect/src/pipeline/evaluation.rs`, `dimo-cli/src/auto_evaluation.rs`, `dimo-cli/tests/auto_detect_evaluation.rs` |
| Frames, notes and flag notes (A.3) | annotation detection on synthetic documents with known truth (`dimo-synth --annotated`, seeds 1 to 40: frames, basic dimensions, datum feature labels, a note list, flags across two sheets) and on the corpus drawing; fails below 95 percent of the synthetic frames with a text symbol or when a note of the corpus truth is not proposed. The corpus has no frame yet, so the frame numbers are synthetic only. Report with timings: `cargo run -p dimo-cli -- eval frames` | `dimo-cli/src/frames_evaluation.rs`, `dimo-cli/tests/frames_evaluation.rs`, `dimo-detect/tests/annotations_corpus.rs`, generator `tools/synth/src/annotated.rs` |
| Detection job over a drawing (A.3w) | `detect_document` on the annotated and the cluttered synthetic drawings: frames, basic dimensions, notes and flag notes linked to the right proposals (also across sheets), no text proposed twice, every clutter dimension still found, the result a valid `AddProposals` command. Unit tests for the link numbering, the dedup between the special stage and the dimensions, critical markers and cancel | `dimo-cli/tests/detect_document_synth.rs`, `dimo-detect/src/pipeline/document.rs`, `dimo-detect/src/pipeline/mod.rs` |
| Frontend units | Vitest; fakes of the Rust commands from `src/lib/test/fakes.ts` | `apps/desktop/src/**/*.test.ts` |
| Release bundle | `scripts/check-release-bundle.mjs` builds the production frontend and fails if it holds code of `src/lib/dev` (run by `check.sh`) | `scripts/` |
| End to end | `scripts/e2e-smoke.sh` drives the real app through the development hooks (see "End to end tests" below); manual script for the rest | `scripts/e2e/`, `docs/dev/manual-test-m1.md` to `m3`, `manual-test-r01-images.md` |
| User guide shortcut reference | vitest compares the generated tables in `docs/user/<lang>/shortcuts.md` with `shortcuts.ts` and the message files; a mismatch prints the tables to paste | `apps/desktop/src/lib/shortcuts-docs.test.ts` |
| Timing bounds | `#[ignore]` tests named `perf_*` (measurement state 20 ms, box select 50 ms, XLSX report 5 s), never in the default run; `scripts/perf-tests.sh` runs them one at a time, CI job `perf-tests` on macOS (informative, shared runners vary) | `src-tauri/tests/measurement.rs`, `src-tauri/tests/recognition.rs`, `dimo-report/tests/xlsx.rs` |
| Performance | timed harness with a synthetic 50 sheet PDF, run by `scripts/perf.sh` (release build, takes minutes, not in CI) | `crates/dimo-pdf/examples/perf.rs`, generator `dimo-synth --stress`, results in `docs/perf/` |

## Rules

- Every bug fix comes with a test that fails without the fix.
- Test data builders grow with the model: extend the existing builder or fixture instead of
  adding one per schema wave (no new `model_v<n>.rs` or `edit_v<n>` helpers).
- Timing bounds never run in the default test run: name such a test `perf_*` and mark it
  `#[ignore]`. Hand run release measurements that assert nothing (for example
  `render_time_300_by_10` in `src-tauri/tests/report_export.rs`) stay ignored under their own
  name.
- Snapshot changes are reviewed, never blindly accepted.
- Tests run on Windows too (CI). Build paths with `Path::join` and `tempfile` directories, never
  `"/..."` literals as absolute paths; compare paths as `Path`, not as strings with `/`; text
  read from disk may be checked out with CRLF where `.gitattributes` does not say `eol=lf`.
- Tests must not need the network. PDFium is loaded from `vendor/pdfium/`; tests that need it
  are skipped with a clear message if it is missing, and CI always provides it. With `CI=true` or
  `DIMO_REQUIRE_PDFIUM=1` a missing library fails these tests instead of skipping them.
- Frontend tests fake Rust with `src/lib/test/fakes.ts` (project, tolerance, numbering and
  measurement commands, a layout stub for happy-dom) and take the result type from
  `$lib/ipc/result`. They find elements by `data-*` attributes (`data-command`, `data-tab`,
  `data-answer`, `data-testid`) and compare texts with the message functions (`m.save()`), not
  with English words, so a reworded label does not break them.
- Corpus based tests reference drawings by file name and verify the SHA-256 from `PROVENANCE.md`.
- Ground truth files `corpus/truth/*.truth.json` are validated against `docs/schema/truth.schema.json`
  and checked for consistency (`dimo_core::truth`). Expected limits come from the drawing and the
  tolerance rules, never from recognizer output.
- `corpus/drawings/test_drawing_1.pdf` is a required regression test: it has a real text layer
  (74 text objects) that some libraries fail to see. Sheet classification must report `vector_text`.

## End to end tests

The tech stack names WebdriverIO with tauri-driver for end to end tests. tauri-driver needs a
WebDriver server for the platform's web view, and WKWebView on macOS has none, so it cannot drive
the app on the main development platform. Instead the app drives itself: debug builds read
`DIMO_DEV_*` environment variables (`apps/desktop/src-tauri/src/dev.rs`) that open a drawing, play a
JSON script of pointer, key and button steps in the webview and write what happened to the
terminal. Release builds ignore all of them (NFR-SEC-01).

| Variable | Effect |
|---|---|
| `DIMO_DEV_OPEN=<path>` | Create a project from this PDF, or open this `.dimo` file, at startup |
| `DIMO_DEV_UI_SCRIPT=<file>` | Play these UI steps once the project (or, without one, the start screen) is shown (steps in `src/lib/dev/ui-script.ts`) |
| `DIMO_DEV_EXPORT_DIR=<dir>` | Exports skip the save dialog and write their suggested file name here |
| `DIMO_DEV_IMPORT_RESULTS=<file>[;<file>...]` | "Import results" skips the open dialog and reads these result files, one per pick in this order, the last one again after that (A.4) |
| `DIMO_DEV_TEMPLATE=<file>[;<file>...]` | "Choose template file" on File > Export skips the open dialog and reads these spreadsheet templates, one per pick in this order, the last one again after that (A.24). `cargo run -p dimo-export --example example_template -- <folder>` writes sample templates |
| `DIMO_DEV_SAVE_AS=<file>` | "Save as" skips the save dialog and saves here |
| `DIMO_DEV_NEW_DRAWING=<pdf>` | "New project" skips the open dialog and uses this PDF (start screen and setup pane, T3.17) |
| `DIMO_DEV_NEW_REVISION=<file>` | "New revision" skips the open dialog and compares this drawing (A.20) |
| `DIMO_DEV_FIRST_RUN=1` | Show the first run dialog in a scripted run. Runs with `DIMO_DEV_OPEN` or `DIMO_DEV_UI_SCRIPT` skip it otherwise, so the scripts need not answer it |
| `DIMO_DEV_HOME=<dir>` | Settings, autosave and tile cache live in `config`, `data` and `cache` below this folder |

`DIMO_DEV_SCRIPT` (document commands, see `dev.rs`) and the other `DIMO_DEV_*` variables are for
measurements and screenshots.

### Smoke test

```sh
./scripts/e2e-smoke.sh          # about 30 seconds after the build
./scripts/e2e-smoke.sh --keep   # keep the work folder (always kept on failure)
```

It builds the app and the `text_runs` and `photo` examples, starts the Vite dev server (port 1420 must be
free, so stop `tauri dev` first), and runs the app several times. The window opens on screen and
the test needs a desktop session. It is not part of `check.sh`. Moving the mouse over the window
while it runs is harmless: the UI script's pointer events carry their own pointer ID, so the
drawing gestures ignore the real mouse, and the script prints how many real pointer events it saw.

1. Main flow on `corpus/drawings/test_drawing_1.pdf`: place five balloons (one by dragging a box,
   two typed as key events right after the click without waiting for the value field),
   edit nominal, deviations and a comment in the table, move a row with Alt+Up, rotate the sheet,
   set scale 2:1 and unit inch, save as, export PDF, CSV and XLSX "as issued", save again.
   Checked from the files: the project (characteristics, exact digits, derived limits, balloons,
   sheet properties, numbering lock, audit log, no journal left), the CSV rows, the XLSX row
   count and strings, and the PDF (five more text runs, the numbers 1 to 5 in the balloon font,
   each at the center of its balloon).
2. Reopen the saved project: balloons, rotation and lock equal the state at the end of step 1.
3. Crash: place two balloons in an unsaved project, kill the app with SIGKILL, start it again:
   the project is restored with a recovery notice.
4. Numbering (`scripts/e2e/numbering.json`): place five balloons, draw a zone grid frame, preview
   and apply "sheet, zone, reading order", draw a view, preview and apply "clockwise per view",
   undo. The ghost numbers of each preview must equal the numbers the apply then gives.
5. Tolerance settings (`tolerance.json`): box select without and with a general tolerance, and
   re-interpret.
6. Project and report details (`details.json`): fields typed into the side panel, company name
   and inspector from the settings of the user (Options).
7. Measurement grid (`measure.json`, `measure-setup.json`): three samples, one column typed with
   the keyboard only, a 5 by 3 block pasted (a synthetic paste event), undone and redone.
8. Report export (`report-export.json`, `report-cancel.json`): the inspection report as PDF and
   XLSX twice (byte identical), a cancelled export that leaves no file. The PDF text is read
   back with PDFium (`text_runs`): overall verdict, summary counts and the verdict of each
   sample; the XLSX shared strings hold the verdict words.
9. Start screen and setup pane (`start-setup.json`): no project at startup, the start screen card
   creates one, the setup pane sets general tolerance, unit, scale, part number and customer, and
   Start ballooning switches on Place balloon; checked from the saved project.
10. Error messages in German (`errors.json`): a broken company table and a text file as new
    drawing are refused with German texts.
11. Project from a newer DimoMark (`newer-version.json`, NFR-REL-04): a `.dimo` whose manifest has
    schema version 999 is listed in `recent-projects.json` of the run's settings folder. The UI
    script clicks it on the start screen (the `button` step matches the path in the title; the
    test writes the path into a copy of the script). The alert must show the newer version
    message, and the file must be unchanged.
12. Photo drawing (`image.json`, `image-reexport.json`, R.22): the `photo` example renders the
    corpus drawing to a JPEG turned a quarter to the left, so no binary fixture is needed. The
    project made from it is adjusted in the image editor (rotate right, angle 0.5, A3 landscape,
    clean up), gets two typed balloons and is saved, and the ballooned PDF is exported. Checked:
    the edit and the A3 raster sheet in the project, the stored image equal to the file with its
    SHA-256 as fingerprint, the PDF page size, only the two balloon numbers as text, and a byte
    identical PDF after reopening the project and exporting again. While a modal dialog is
    open, the `button`, `select`, `fill` and `check` steps look only inside it, and `button` waits for an
    enabled button.
13. First run and guided example (`first-run.json`, R.7 and R.8): started with
    `DIMO_DEV_FIRST_RUN=1`, the script fills the first run dialog, opens the demo drawing from
    the start screen and does the steps of the guide (typed balloon, box select, a measured
    value, a report copy). Checked: the dialog is due once, the names and the answer are in the
    settings, every step is reported done by Rust, the report file exists and the closed pane is
    stored.
14. Drawing revisions (`revision.json`, A.20): not part of `e2e-smoke.sh` yet. Generate
    `dimo-synth --seed 5 --count 12` (revision A) and the same with `--revision` (revision B),
    start with `DIMO_DEV_OPEN` on A, `DIMO_DEV_NEW_REVISION` on B and `DIMO_DEV_SAVE_AS`. The
    script balloons the nine upright callouts of A by box select, imports B as revision `B`,
    walks the review list (take the new value of number 2, accept the new dimension, mark
    numbers 3, 5 and 7 checked, delete removed number 4), saves and exports the ballooned PDF.
    Read the `revisions` section of the reports `planned`, `imported` and `reviewed`.

The UI script `scripts/e2e/profiles.json` (A.13, customer profiles) is not part of
`e2e-smoke.sh`; it runs by hand with the app as described below. It sets the repeated
feature rule, the rule for features added while locked and the general tolerance on the Home tab,
saves them as a profile on File > Profiles, changes them back, applies the profile from the
Drawing tab (the More menu at 1280 px; one undo step: undo and redo are checked), imports a
profile file (`DIMO_DEV_IMPORT_PROFILE` replaces the file dialog), applies it from File > Info
(critical markers, `lock_on_issue`, report preselect `check_sheet`), removes it and chooses the
saved profile in the setup pane of a new project. Start it with `DIMO_DEV_NEW_DRAWING` set to a
drawing (the new project step has no other way past the open dialog) and with
`DIMO_DEV_IMPORT_PROFILE` pointing to a profile file named `Imported customer` (numbering
`view_clockwise`, `lock_on_issue = false`, `critical_markers = ["CC"]`, `templates =
["check-sheet"]`). At the default window width of 1280 px the Home ribbon holds the general
tolerance behind its More menu, so the scripts click More first. The facts are in the `profile` section of the
report (applied name, the settings the project holds, markers, templates, the library).

The UI script `scripts/e2e/report-forms.json` (A.23) also runs by hand. It opens the sample
project from the start screen and saves a copy of the first article inspection and of the
initial sample report, each as PDF and Excel, with `DIMO_DEV_EXPORT_DIR` set. Check the
`exports` of the last report line (four files done) and read the PDF text with
`cargo run -p dimo-pdf --example text_runs -- <file.pdf> <sheet>`. When port 1420 is taken,
build the frontend with `NODE_ENV=development vite build --mode development` (the dev tools
stay in) and the app with `--features tauri/custom-protocol`, so it needs no dev server.

The UI script `scripts/e2e/spreadsheet-template.json` (A.24, spreadsheet templates) is not part
of `e2e-smoke.sh` either. It opens the sample project, chooses four files in turn
(`DIMO_DEV_TEMPLATE`, written by the `example_template` example: a check sheet, an old `.xls`
file, a sheet with an Excel table and a file that is no workbook), exports the first one into
`DIMO_DEV_EXPORT_DIR` and reports the `template` section after every step. Run it with its own
Vite port as described below, then open the written file in a spreadsheet program for the
look; no spreadsheet program is part of the run.

The UI script `scripts/e2e/qif.json` (A.26, QIF) also runs by hand. Start it on the sample project
with `DIMO_DEV_EXPORT_DIR=<dir>` and `DIMO_DEV_IMPORT_RESULTS=scripts/fixtures/results/by-name.qif;<dir>/<file>.qif`,
where `<file>` is the QIF results file the script exports first (`sample-project_qif-results.qif` for the sample project; the name is also in the script,
as `sample-project_qif-results.qif`). It exports the plan and the plan with results, imports `by-name.qif` (items
matched by name, two new parts), undoes it, and opens the exported file, which must match every
cell by the ids written into it (`unchanged` 48, nothing to import).

The UI script `scripts/e2e/report-templates.json` (A.22) runs by hand too. Copy the folders of
`scripts/e2e/fixtures/report-templates/` into `<DIMO_DEV_HOME>/config/report-templates/` (one
usable set `acme-forms` and one folder without `template.toml`), and start the app with
`DIMO_DEV_HOME`, `DIMO_DEV_EXPORT_DIR=<dir>` and
`DIMO_DEV_IMPORT_TEMPLATES=<dir>/acme-forms.dimopack` (the pack the script itself exports, so the
import reads it back). The script chooses the own template and saves the inspection report, asks
for the first article forms, which the set does not have, switches back, exports, removes and
imports the pack twice and removes the chosen set. Read the `report_templates` section of the
report lines (`listed`, `chosen`, `selected`, `missing`, `notice`, `preview_error`) and the
`alerts` lines. The PDF of the own template must contain "Acme inspection form"
(`cargo run -p dimo-pdf --example text_runs -- <file.pdf> 0`), the check sheet of the bundled
template must not.

The last check makes sure the dev server never reloaded the page during the run.

The review queue (A.10) has its own script, not yet part of the smoke test: `review.json` with
`DIMO_DEV_OPEN=corpus/drawings/test_drawing_1.pdf` and `DIMO_DEV_SCRIPT=scripts/e2e/review-fill.json`.
The `fill_review` step of `dev.rs` reads the ground truth regions of the demo drawing with box
select and adds the results as pending proposals with varied confidences (24 here; any count,
for example 500 to check a long queue). The script accepts with Enter, edits a field and accepts
with A, rejects, ignores a proposal, verifies a characteristic, turns coverage on, ignores an
uncovered text and undoes that once, waiting on the `review` section of the report each time.

Auto detect (A.12) has its own script as well: `detect.json` with
`DIMO_DEV_OPEN=corpus/drawings/test_drawing_1.pdf` and no `DIMO_DEV_SCRIPT`. It runs Detect from
the Review tab on all sheets, waits for the `detect` section of the report to say `done`, runs it
a second time (0 added: what the project has is not proposed again) and undoes the first run.
The two `time` lines around the first run give the detection time as the user sees it; the
Rust side writes a `detection` line with `millis`, `sheets` and `proposals` to the log as well.

The first run after a build used to fail now and then while later runs passed (MF F8). Two
causes, both fixed: Vite reused a dependency cache from older code, found new imports only when
the app loaded them and reloaded the page (`optimized dependencies changed. reloading` in
`vite.log`), which ends a running UI script; the dev server of the smoke test now bundles the
dependencies from a full scan at every start (`optimizeDeps.force` with `DIMO_E2E=1`). And the UI
script gave a value field three seconds to open and then typed into nothing; the first commands
after a build (PDFium start, empty tile cache) and a machine busy with parallel builds take
longer. Steps now wait for their target (field, button, option, row, cell) for up to 10 to 20
seconds and fail with the reason when it does not come, and a script starts only once the first
tiles of the drawing are shown.

Work happens in a temporary folder below the target directory with its own `DIMO_DEV_HOME`, so
your settings and your own unsaved work are untouched. The language is forced to English because
the scripts click buttons by their label.

To add a step to the flow, extend `scripts/e2e/main-flow.json` and the checks in the script.

A `report` step reads the app once and writes two lines to the log (MF D.9):

- `ui: report-json <label> {...}`: one JSON object with a section per area (`measure`, `card`,
  `view`, `exports`, `project`, `balloons`, `selection`, `focus`, `editor`, `numbering`,
  `tools`, `limits`, `ribbon`, `guide`, `import`, `profile`, `revisions`, `review`, `template`, `detect`; the type is `SmokeReport` in `apps/desktop/src/lib/dev/report.ts`).
  Read it with `node scripts/e2e/report.mjs <log> <label> [path]`, for example
  `node scripts/e2e/report.mjs "$WORK/main.log" final project.locked` or `balloons.length`.
  Write new checks against this line, and put new facts into a section of `SmokeReport`.
- `ui: <label>: ...`: the older text line, built from the same object by `formatReport`. The
  checks in `scripts/e2e-smoke.sh` still pick it apart with regular expressions, so its wording
  and field order are fixed (`report.test.ts` holds a line word for word). Move a check to the
  JSON line when you touch it; when none is left, the text line can go.

An `until` step takes an object that the report must contain (see the header of
`apps/desktop/src/lib/dev/ui-script.ts`); the scripts still use the text form.

The smoke script has only run on macOS. On Windows it does not start (it needs `jq` and knows
only the macOS and Linux PDFium paths), but the app and the UI scripts do run there: start
Vite with `DIMO_E2E=1`, then `target/debug/dimo-desktop.exe` with `DIMO_DEV_HOME`,
`DIMO_DEV_OPEN`, `DIMO_DEV_UI_SCRIPT` and `DIMO_PDFIUM_PATH` set, and read the `ui:` lines of
its output. On the owner's Windows PC an app start within a few seconds after the previous
instance was killed sometimes showed no page (no `ui:` line at all); a second start worked.

### Manual test

What the script cannot reach (native file dialogs, the close prompt, pinch zoom feel, looking at
the result) is in `docs/dev/manual-test-m1.md`. Run it before a release and after changes to
dialogs, window events or viewport gestures. `docs/dev/manual-test-m2.md` covers box select and
the tolerance views, `docs/dev/manual-test-m3.md` the measurement grid with the real clipboard,
the reports in a spreadsheet program and in print, and the German wording, and
`docs/dev/manual-test-r01-images.md` drawings from real phone photos and scans (EXIF
orientation, corner handles, TIFF pages, HEIC, the printed size of the ballooned PDF).

### Other platforms

The script runs on macOS. On Linux it should work under `xvfb-run` with WebKitGTK, and on Windows
it needs a bash environment; neither is tried, and there is no CI job for it. Where WebDriver is
available (Linux with `webkit2gtk-driver`, Windows with Edge WebDriver), WebdriverIO with
tauri-driver can be added later. Until it exists, its place in the table above is taken by the
script and the manual test.
