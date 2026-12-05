# Alpha 0.2.0-alpha.1

Goal ([ADR 0011](../adr/0011-one-alpha-release.md)): the open work of release 0.1
([R01.md](R01.md)) and milestones M4 to M6 ([09 Roadmap](../spec/09-roadmap.md)) in one
pre-release, built on 2026-12-05 and 2026-12-06. Test runs go to community testers.

**Exit criterion of the alpha:** the installers of the CI draft release start on the owner's
Windows PC, the demo drawing opens, auto detection gives proposals on it, the review queue and
one report work, and the release notes list every feature that was not measured.

The exit criteria of M4, M5 and M6 are not measured for the alpha (ADR 0011).

## Rules for this push

- One agent per task, each in its own git worktree and with its own `CARGO_TARGET_DIR`. Agents
  do not edit `STATUS.md`, this file or `decisions.md`; they report decisions, the coordinator
  logs them. Agents commit with `-s` and never push.
- Task A.0 (data model) runs alone and first. Later tasks do not change the project schema. If
  a task needs a field that A.0 did not add, the agent stops and reports it.
- No new dependency without the 14 day and license check (rule 10). OCR (A.30) is the only task
  expected to add a large one.
- Report layouts and form structures come from the standards' information content and D-31 only
  (rule 1).
- Cut order when time runs out: A.31 symbol classifier (already out), A.26 QIF, A.30 OCR, A.24
  spreadsheet templates, FR-TOL-05 tables.

## Wave 0

### A.0 Data model for the alpha (schema 5)

Everything the later tasks store, in one schema step with one migration from 4:

- Characteristic: `confidence` (overall and per field), `geometric` (frame: symbol, tolerance,
  zone shape, modifiers, datum references with modifiers, segments), `parent` (composite),
  `flag_note` link (spec 07). Kinds for basic and reference dimensions as far as missing.
- Proposal: confidence, review data, the same new fields; proposals pending in the project
  (spec 07 `PROJECT ||--o{ PROPOSAL`), commands accept, reject, edit with inverses (ADR 0006,
  FR-REV-01, FR-REV-06).
- Sheet: detected title block region and fields, sheet kind set by classification, ignored text
  regions for the coverage view (FR-REV-05).
- Result source: import file name and row (FR-MEA-04).
- Drawing revisions: more than one revision per project, current revision, carried-over origin
  (FR-RVC-01, FR-RVC-03).
- Profile: the profile type of spec 07 with TOML reading and writing, snapshot in the project
  (FR-SET-01, FR-SET-02).

Acceptance:
- [ ] Schema 5 with migration from 4 and a fixture test; JSON Schema regenerated
- [ ] Every new command has an inverse and a test; old projects open and export byte identical

## Wave 1 (after A.0)

### A.1 Sheet classification, zone grid and title block (FR-DOC-03, FR-DOC-06, FR-DOC-08)
`dimo-detect` layout analysis on PDF text and vector paths (spec 08 stages 1 and 3). The title
block feeds the tolerance settings as a proposal, never directly.

### A.2 Token grouping, auto detect and confidence (FR-REC-03, FR-REC-09, FR-REC-10)
Spec 08 stages 5 and 8 for a sheet, view or region; `dimo-cli eval auto-detect` on the corpus
and synthetic drawings with recall and precision.

### A.3 Frames, basic dimensions, notes, flag notes, tables (FR-REC-06, FR-REC-12, FR-CHR-03 to 07)
`dimo-notation` grammar for feature control frames; frame and box detection from vector paths;
notes split per requirement; flag notes linked; variable dimension tables; user token
dictionaries as data files.

### A.4 Result import from CSV and XLSX (FR-MEA-04)
Column mapping with saved mapping profiles, preview, one undo step.

### A.5 Command line tool and JSON output (FR-AUT-01, FR-AUT-02)
`dimo-cli detect`, `export`, `report` headless; JSON characteristic list with a published schema.

### A.6 Draft tables ISO 2768-2, ISO 13920, ISO 9013 (FR-TOL-03, FR-TOL-05)
Draft table files and vector files (tolerance-table skill, rule 7). Engine support for general
geometric tolerances and the welding and cutting classes. Draft tables do not ship (ADR 0011).

### A.7 First run and guided example (R.7, R.8)
First run dialog (language, user name, company name), demo drawing `test_drawing_1.pdf` and a
sample project from the start screen, guided example in the setup pane style.

### A.8 Update check sees pre-releases (ADR 0011)

## Wave 2

### A.10 Review queue and coverage view (FR-REV-01 to FR-REV-07)
Queue lowest confidence first, source crop next to the parsed fields, keyboard review, coverage
view, export warning for unverified characteristics.

### A.11 Automatic balloon placement (FR-BAL-08)
Spec 08 stage 9; re-run for a selection.

### A.12 Auto detect in the app
Detect command as a cancellable job, proposals into the queue, title block proposal in the setup
pane.

### A.13 Customer profiles (FR-SET-01, FR-SET-02)
Profile editor, import and export as TOML, applied to new projects.

## Wave 3

### A.20 Drawing revisions (FR-RVC-01 to FR-RVC-03)
Import a new revision, overlay comparison with changed regions, carry over with flags.

### A.22 Custom templates, packs and preview (FR-EXP-07, FR-EXP-08)
### A.23 First article forms and initial sample report (FR-EXP-02, FR-EXP-03, D-31)
### A.24 Spreadsheet templates with placeholders (FR-EXP-05)
### A.26 QIF plans and results (FR-EXP-10, FR-MEA-05)
### A.30 OCR, experimental (FR-REC-04, FR-REC-05, FR-REC-11, FR-SET-03)
`dimo-vision` with an `OcrEngine` trait, ONNX Runtime and the OCR models of spec 06, off by
default, behind the policy file. Time-boxed.

## Wave 4: release

### A.40 Integration and evaluation
All checks, UI scripts in the app, `eval auto-detect` numbers recorded as they are.

### A.41 Audits (R.6)
Clean room audit and spec review of the whole diff since `48634e4`.

### A.42 Documentation (R.15, R.16)
User guide en and de for every new feature, getting started guide, README, CHANGELOG, release
notes with "known limits" and "what to test", issue templates for testers.

### A.43 Release
Version `0.2.0-alpha.1`, tag, CI draft release, owner install test, owner publishes as
pre-release.

## Owner

- Trademark check for DimoMark (R.5) before publishing.
- Verify the tables of A.6 or leave them out.
- Set ADR 0011 to accepted.
- Install test and publishing.
