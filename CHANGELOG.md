# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow
[Semantic Versioning](https://semver.org/).

## [0.2.0-alpha.1]

Pre-release for testers. Read the [release notes](docs/release/0.2.0-alpha.1.md) for the known
limits and what to test. This version also contains the open work of the planned release 0.1.

### Added

First start
- First run dialog (language, user name, company name).
- Demo drawing, sample project and a guided example with six steps.

Recognition
- Layout analysis: sheet kind, title block fields, zone grid, tables and views.
- Automatic detection of dimensions, tolerances, fits, notes, basic dimensions, feature control
  frames, flag notes and variable dimension tables in PDF text and vector drawings, with a
  confidence value for each field.
- Draft proposals are stored in the project and are accepted, rejected or edited with undo.

Review
- Review queue, lowest confidence first, with the source crop next to the parsed fields.
- Keyboard review, batch accept above a confidence threshold, ignore for text that needs no
  characteristic.
- Coverage view that shows text without a characteristic.
- Export warning for characteristics that are not reviewed.

Ballooning
- Automatic balloon placement that avoids text, other balloons and leader lines, and
  "Place balloons again" for a selection.

Results
- Result import from CSV and XLSX with column mapping, saved mappings, preview and conflict
  handling, in one undo step.

Customer settings
- Customer profiles: save settings for a customer as a TOML file, apply them to a project.

Drawing revisions
- Import a new revision of a drawing, compare it with the old one, carry over characteristics
  and balloons, and flag what changed.

Exports
- First article forms and initial sample report as PDF and Excel (cannot be issued yet).
- Spreadsheet templates: fill your own `.xlsx` check sheet with `{{placeholders}}`.

Command line
- `dimo` command line tool: `new`, `list`, `export`, `report`, `detect` and `batch`, and a JSON
  characteristic list with a published schema.

Tolerances
- Tables for ISO 2768-2, ISO 13920 and ISO 9013 as drafts. They are not part of release builds.

Project file
- Project schema 5, with migration from schema 4.

Updates
- The update check sees pre-releases when the installed version is a pre-release.

[0.2.0-alpha.1]: docs/release/0.2.0-alpha.1.md
