# 07 Data model

## Entities

```mermaid
erDiagram
  PROJECT ||--o{ DRAWING_REVISION : contains
  PROJECT ||--o{ CHARACTERISTIC : defines
  PROJECT ||--o{ SAMPLE : measures
  PROJECT ||--|| PROFILE : uses
  DRAWING_REVISION ||--o{ SHEET : has
  SHEET ||--o{ BALLOON : shows
  CHARACTERISTIC ||--o{ BALLOON : "marked by"
  CHARACTERISTIC ||--o{ SOURCE_REGION : "read from"
  CHARACTERISTIC ||--o| TOLERANCE_DERIVATION : "limits from"
  SAMPLE ||--o{ RESULT : has
  RESULT }o--|| CHARACTERISTIC : for
  PROJECT ||--o{ PROPOSAL : pending
  PROJECT ||--o{ AUDIT_ENTRY : logs
  PROJECT ||--o{ ISSUED_REPORT : records
```

### Project
Part number, part name, customer, order or purchase reference, current drawing revision, numbering lock state, settings, pending proposals, profile snapshot.

Tolerance settings (schema 5) hold, next to the general tolerance class `general`, the general geometric class `general_geometric` (the K of `ISO 2768-mK`, the F of `ISO 13920-BF`) and the workpiece `thickness` (a length, used by tables that depend on it, for example ISO 9013). All three are optional and are set one field at a time.

### DrawingRevision
Revision label, imported file name, SHA-256 hash, source, import date, sheets. Old revisions stay in the project for comparison and traceability.

Since schema 5 a project can hold several revisions. One is the current one. Characteristics belong to the project, not to a revision: a new revision gets its own balloons for the characteristics that are carried over, and each characteristic says in `revision_state` how it relates to the current revision (`unchanged`, which is also the value when nothing was compared, `changed`, `removed` or `new`). A revision that is current or still referred to by balloons, pending proposals or issued reports cannot be removed.

The source says what kind of file the revision was imported from ([ADR 0010](../adr/0010-drawing-source-and-schema-4.md), schema 4):

- `pdf`: the sheets are the pages of the PDF.
- `image` with `format` (`jpeg`, `png`, `tiff`) and `pages`: a photo or scan, one sheet per page. The image is stored unchanged; each entry of `pages` (in sheet order) holds how that page becomes a sheet: quarter turns, fine angle in degrees (-45 to 45), sheet corners for perspective correction, trim, paper (a standard size with orientation, or a custom size in mm) and a clean up flag. Corner points are pixels of the stored page; the trim edges are fractions from 0 to 1 of the page after rotation and corner correction. All numbers are exact decimals. Image revisions become creatable with release 0.1.

### Sheet
Index, size in sheet units, rotation, kind (`vector_text`, `vector_outlined`, `raster`), raster DPI if applicable, zone grid definition, detected views and title block region, unit and scale.

Schema 5 adds the title block (its region and the fields read from it, each with key, text, region and confidence; the fields are values of the sheet and are not copied into the part data on their own) and the ignored regions (areas that recognition skips, each with the text that was there when the user ignored it).

### Characteristic
| Field | Notes |
|---|---|
| `id` | Stable UUID, never changes |
| `number` | Display number, e.g. `12`, `12.1`, `12A` |
| `kind` | linear, diameter, radius, angle, chamfer, thread, surface_texture, geometric, note, flag_note, ... |
| `role` | For dimensions: `normal`, `basic` (theoretically exact) or `reference`. Basic and reference dimensions are not inspected by default |
| `requirement_text` | Text as it appears on the drawing, normalized |
| `nominal`, `unit` | Decimal stored exactly (`rust_decimal`), never as float |
| `upper_dev`, `lower_dev`, `upper_limit`, `lower_limit` | Limits always stored explicitly, deviations kept for display |
| `fit` | e.g. `H7`, if present |
| `geometric` | For frames: symbol, tolerance, zone shape, modifiers, datum references (primary, secondary, tertiary with modifiers), segments |
| `quantity` | From `4X`, `2 PL` etc. |
| `classification` | critical, major, minor, key, none |
| `inspection` | method, gauge, sampling, frequency |
| `inspect` | bool, false for reference and basic dimensions by default |
| `parent` | For composite characteristics: the characteristic this one is a part of. One level only |
| `flag_note` | Link to flag note characteristic if flagged |
| `status` | proposed, accepted, verified, rejected |
| `origin` | manual, box_select, auto_detect, carried_over |
| `confidence` | Per field and overall, for automated origins. Whole numbers in permille (0 to 1000), no floats |
| `revision_state` | Relation to the current drawing revision, see DrawingRevision |
| `comment` | Free text |

### SourceRegion
Sheet, oriented bounding box (center, size, angle), text source (`pdf_text`, `ocr:<engine>@<model version>`), raw recognized text. Allows reproducing exactly what the machine saw.

### ToleranceDerivation
Which rule produced the limits: `explicit`, `fit(ISO 286, H7)`, `general(ISO 2768, m, linear, range 30..120)`, `decimal_rule(X.XX)`, `custom_table(<name>)`, plus the human readable explanation shown in the UI.

A general geometric tolerance (schema 5) keeps the rule `general` with its table lookup and adds `geometric`: the symbol of the geometric characteristic asked for, which length was used (the feature, the shorter or the longer side), that length if known, and the zone width. This is enough to explain the value later without the table.

### Balloon
Characteristic ID, sheet, position, leader anchor, style override, sub-index for multi-instance numbering.

### Sample and Result
A sample is a measured part (serial number, date, inspector, gauge list). A result holds a measured value or attribute (OK / not OK), the evaluation, and the source (manual, import file plus row).

The source is `manual` or, since schema 5, `import` with the file name and the row (counted from 1) the value came from. Imported results enter the project in one undoable command.

### Proposal
Output of recognition before acceptance. Same shape as characteristic fields plus job ID and engine versions.

Since schema 5 pending proposals are stored in the project (`proposals`), each with a stable ID, a `rejected` flag and the proposal itself, so a review survives saving and closing. Rejected proposals stay in the list until they are discarded, which lets a later recognition run skip them. A proposal can link to its parent or flag note, either an existing characteristic or another pending proposal. Adding, editing, accepting, rejecting and discarding are undoable commands; accepting never overwrites a characteristic the user already has (FR-REV-06).

### AuditEntry
Timestamp, user name (local OS user or configured name), command, before and after. Used for history and traceability. Edits of characteristics, part data, report data, sheets, samples and single tolerance settings name only the fields they change; the before and after states are whole records. Commands of older schema versions are migrated with the project.

### IssuedReport
Template ID and version, drawing revision hash, export time, output file hash. Locks numbering when the first report is issued (configurable).

## Project file format

Project file extension: `.dimo`.

A ZIP container:

```
project.dimo
  manifest.json          format name, schema version, app version, created/modified
  project.json           project, characteristics, balloons, samples, results, settings
  audit.jsonl            append only audit log
  drawings/
    <sha256>.<ext>       original files, byte identical to import; extension from the
                         revision source: pdf, jpg, png or tiff
  profile.toml           snapshot of the profile used (customer settings); written only when
                         the project has a profile. The copy in project.json is the one that
                         is read; this file is for people and other tools
  templates/             snapshots of templates used for issued reports (optional)
```

Rules:

- Caches (tiles, OCR intermediates) are **never** stored in the project. They live in the user cache directory, keyed by file hash.
- `schema_version` is an integer. Every increase ships a migration and a test fixture.
- A JSON Schema is generated from the Rust types (`schemars`) and published in `docs/schema/`, so other tools can read projects.
- A "folder mode" stores the same structure unzipped, useful for version control and debugging.

## Profiles and data files

Profiles are TOML files that bundle customer specific behavior:

```toml
[profile]
name = "Customer A, aerospace"

[numbering]
strategy = "sheet_zone"
multi_instance = "sub_number"   # or "quantity"
lock_on_issue = true
insert_when_locked = "sub_number"

[balloon]
shape = "circle"
size_mm = 6.0
color = "#0050ff"
leader = true

[tolerance]
default_general = "ISO 2768-mK"
decimal_rules = [ { places = 1, tol = "0.1" }, { places = 2, tol = "0.05" } ]

[classification]
critical_markers = ["CC", "▼"]

[export]
templates = ["fai-forms", "check-sheet"]
```

The types are in `dimo_core::profile`, reading and writing in `dimo_io::profile`. Reading is lenient about missing keys (they take the default) and strict about unknown ones. The writer prints the decimal rules as `[[tolerance.decimal_rules]]` tables; the inline form above is read as well. Applying a profile to a project is one undoable command that stores the snapshot and sets numbering, balloon style and tolerance settings from it.

Tolerance tables are data files in `data/tolerances/` with source references, a verification status (`draft` or `verified`, see D-43) and a test vector file each. Users can add custom tables in the same format.
