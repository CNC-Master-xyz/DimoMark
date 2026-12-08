# Command line tool

The command line tool makes projects, lists and exports without the app, for scripts, for a
whole folder of drawings and for other systems. It uses the same code as the app: the same
project and options give byte identical files (FR-EXP-11). It never opens a window.

The tool is not part of the installers yet. Build it from the source with
`cargo build --release -p dimo-cli`; the program is `target/release/dimo-cli` (`dimo-cli.exe` on
Windows) and calls itself `dimo` in its help. It reads drawings with the PDF library that the app
uses: set `DIMO_PDFIUM_PATH` to the folder or file of the library, or run it from the source
folder where `vendor/pdfium` is. The commands below write `dimo`; use the name of your program.

```sh
dimo --help             # the commands
dimo export --help      # the options of one command
```

## Commands

| Command | What it does |
|---|---|
| `dimo new <drawing> -o <project.dimo>` | Makes a project from a drawing (PDF, JPEG, PNG, TIFF). |
| `dimo list <project.dimo>` | Prints the characteristic list: a table, CSV or JSON. |
| `dimo export <project.dimo> ...` | Writes the ballooned PDF and the list as CSV, XLSX or JSON. |
| `dimo report <project.dimo> ...` | Writes the check sheet or the inspection report. |
| `dimo detect <project.dimo or drawing.pdf>` | Runs the recognition; a project gets the proposals for review. |
| `dimo batch <folder> --out <folder>` | New, detect and export for every drawing of a folder. |

**Exit codes** are the same for all commands: `0` done, `1` the work ran but a part of it failed
(one output of several, one file of a batch), `2` a usage error or an input or output error (a
wrong option, a file that cannot be read, a folder that does not exist). Errors go to standard
error, results to standard output, so `dimo list part.dimo --json > list.json` is safe.

**Reproducible runs.** Projects get sequential IDs and the time of the system clock. Set the
variable `SOURCE_DATE_EPOCH` (seconds since 1970) to fix the time, and two runs on the same
drawing make the same project file.

Only `detect` changes a project file that exists: it adds the proposals of the recognition as
pending proposals and saves the project. `new` and `batch` write new project files, and `list`,
`export`, `report` and `detect --dry-run` only read. A project that is open in the app is not
touched (`detect` stops with an error), and changes of the open project that are not saved yet
are not seen.

### new

```sh
dimo new bracket.pdf -o bracket.dimo
dimo new bracket.pdf -o bracket.dimo --general "ISO 2768-mK" --unit mm
dimo new bracket.pdf -o bracket.dimo --profile customer-a.toml
```

`--general` sets the general tolerance as it is written on the drawing (ISO 2768, ISO 13920,
ISO 9013). `--unit mm|in` sets the unit of every sheet. `--profile` applies a customer profile
file ([Options](settings.md)); a `--general` on the command line wins over the one of the
profile. An existing project file is only replaced with `--force`. `--json` prints a summary
(`project`, `drawing`, `sha256`, `sheets`, `general`, `profile`, `unit`).

### list

```sh
dimo list bracket.dimo            # a table for people
dimo list bracket.dimo --csv      # the CSV of the app (--language en|de)
dimo list bracket.dimo --json     # the JSON list, see below
```

Rejected characteristics are left out, as in every export. The rows are in number order.

### export

```sh
dimo export bracket.dimo --csv list.csv --json list.json --xlsx list.xlsx --ballooned-pdf out.pdf
dimo export bracket.dimo --format check-sheet-pdf -o sheet.pdf --date 2026-10-13
```

Every `--ballooned-pdf`, `--csv`, `--xlsx` and `--json` names the file to write; give as many as
you like. `--format <name> -o <file>` writes one file of any format of the app: `ballooned-pdf`,
`csv`, `xlsx`, `json`, `check-sheet-pdf`, `check-sheet-xlsx`, `inspection-report-pdf`,
`inspection-report-xlsx`, `first-article-pdf`, `first-article-xlsx`, `initial-sample-pdf`,
`initial-sample-xlsx`. Options: `--language en|de`, `--annotations` (balloons of the PDF as
annotations), `--blank-columns 1..10` (check sheet without parts) and `--date YYYY-MM-DD`. The
folders of the files must exist. If one file fails, the others are still written and the exit
code is 1.

### report

```sh
dimo report bracket.dimo --template inspection-report --format pdf --language de \
    --date 2026-10-13 -o report.pdf
```

`--template` is `check-sheet`, `inspection-report`, `first-article` (first article inspection)
or `initial-sample` (initial sample report), `--format` is `pdf` (default) or `xlsx`.
`--template-set <folder or pack>` renders with a template set of your own instead of the bundled
one ([Your own report templates](own-templates.md)). The report is written as **Save copy** of the app does: it is not issued, so nothing is recorded in
the project and the numbering is not locked. A report prints the report date of the project; a
project without one needs `--date`, because the tool does not read the clock for it. Issuing a
report from the command line is not available.

### detect

```sh
dimo detect bracket.pdf                   # a summary for people, nothing is written
dimo detect bracket.dimo                  # stores the proposals in the project
dimo detect bracket.dimo --sheet 1 --json --dry-run
```

Runs the recognition of the app on a drawing or on the drawing of a project and shows, per
sheet: the kind of the sheet, the drawing frame, the zone grid, the title block fields, tables
and views, the number of proposals per kind, and the number of text runs outside the title
block, the tables and the zone labels that no proposal covers. The recognition proposes
dimensions, feature control frames, basic dimensions, notes, flag notes and the material and
surface statements of the title block, and links them: a frame to the dimension it belongs to,
a dimension or a flag to its note, also on another sheet. A critical marker of the project's
profile (such as `CC`) next to a dimension proposes it as critical. It reads PDF drawings; a
photo or scan has no detection yet.

For a project the proposals are stored as pending proposals, one undo step, and the project is
saved. Review them in the app: the tool never accepts a proposal. A second run proposes nothing
the project has already, as a characteristic or as a pending or rejected proposal. With
`--dry-run` the project is only read. A drawing file is never changed; its proposals are only
shown. If the tolerance tables of the project do not load, the command stops with exit code 2
and stores nothing, because the proposals would have no limits.

### batch

```sh
dimo batch drawings/ --out projects/ --export csv,json --report inspection-report \
    --date 2026-10-13 --general "ISO 2768-mK"
```

For every PDF, JPEG, PNG and TIFF file of the folder (subfolders are not read), in file name
order: makes `<out>/<name>.dimo` like `new`, runs the detection and stores its proposals in the
project as pending proposals for review in the app (they are never accepted by the tool), and
writes the files asked for next to it: `--export` takes `ballooned-pdf`, `csv`, `xlsx` and `json`
(separated by commas), `--report` takes `check-sheet`, `inspection-report`, `first-article` and
`initial-sample` with the file
format of `--report-format pdf|xlsx`. The files are named like the app suggests:
`<name>_characteristics.json`, `<name>_check-sheet.pdf` and so on. The options of `new`
(`--general`, `--unit`, `--profile`, `--force`) and of `export` (`--language`, `--annotations`,
`--blank-columns`, `--date`) apply to every file.

A file that fails does not stop the run. The run ends with a table (or, with `--json`, the summary
below), the errors on standard error and exit code 1 if any file failed or the folder holds no
drawing. Two drawings with the same name but different extensions in one folder would write the
same files; the second one is reported as failed.

## The JSON list

`dimo list --json` and `dimo export --json` write one document with the format name
`dimo.characteristics` and `format_version` 1. The format is described by the JSON Schema
[`docs/schema/characteristics.schema.json`](../../schema/characteristics.schema.json). A new key
does not change the version; a key that is removed or changes its meaning does, so a reader can
check the version and ignore keys it does not know.

```json
{
  "format": "dimo.characteristics",
  "format_version": 1,
  "project": { "part_number": "BR-2041", "part_name": "Bracket, left", "customer": "...", "order_reference": "..." },
  "drawing": {
    "file_name": "bracket_rev-B.pdf",
    "sha256": "3f9a...0615",
    "revision": "B",
    "sheets": [ { "number": 1, "width": 1191.0, "height": 842.0, "unit": "mm" } ]
  },
  "characteristics": [
    {
      "id": "00000000-0000-0000-0000-000000000004",
      "number": "1",
      "kind": "diameter",
      "role": "normal",
      "requirement_text": "⌀30 H7",
      "nominal": "30",
      "upper_deviation": "0.021",
      "lower_deviation": "0",
      "upper_limit": "30.021",
      "lower_limit": "30.000",
      "unit": "mm",
      "fit": "H7",
      "tolerance_rule": "fit",
      "tolerance_draft": true,
      "geometric": null,
      "quantity": 1,
      "classification": "none",
      "inspection": { "method": "CMM", "gauge": "", "sampling": "", "frequency": "" },
      "result_type": "variable",
      "inspect": true,
      "status": "accepted",
      "origin": "manual",
      "revision_state": "unchanged",
      "parent": null,
      "comment": "",
      "sheet": 1,
      "zone": { "label": "B3", "column": "3", "row": "B" },
      "balloons": [ { "sheet": 1, "zone": { "label": "B3", "column": "3", "row": "B" },
                      "position": { "x": 700.0, "y": 300.0 }, "anchor": { "x": 690.0, "y": 320.0 } } ],
      "source": { "sheet": 1, "region": { "center": { "x": 100.0, "y": 100.0 },
                  "size": { "width": 40.0, "height": 10.0 }, "angle": 0.0 },
                  "text_source": { "type": "pdf_text" }, "raw_text": "⌀30 H7" },
      "confidence": null
    }
  ]
}
```

- **Exact numbers.** `nominal`, the deviations and the limits are decimal strings, exactly as in
  the project file, with the scale as stored (`"30.000"` stays `"30.000"`), or `null`. Parse them
  with a decimal type, not a float.
- `number` is the display number as text (`"12"`, `"12.1"`, `"12A"`). `id` never changes, the
  number may.
- `kind`: `linear`, `diameter`, `radius`, `spherical_radius`, `angle`, `chamfer`, `thread`,
  `counterbore`, `countersink`, `depth`, `surface_texture`, `geometric`, `note`, `flag_note`,
  `material_process`, `other`. `role`: `normal`, `basic`, `reference`. `unit`: `mm`, `in`, `deg`
  or `null`.
- `tolerance_rule` says which rule produced the limits: `explicit`, `fit`, `drawing_rule`,
  `general`, `decimal_rule`, `custom_table`, `manual`, `no_tolerance_defined`, or `null`.
  `tolerance_draft` is true if the limits came from a tolerance table that is still a draft.
- `geometric` is the feature control frame of a geometric tolerance in the format of the project
  file (`kind` and `segments` with symbol, zone shape, tolerance, modifiers and datums), or `null`.
- `classification`: `critical`, `major`, `minor`, `key`, `none`. `status`: `proposed`, `accepted`,
  `verified` (rejected characteristics are not listed). `result_type`: `variable` or `attribute`.
- `sheet` is the page of the drawing, from 1. `zone` is the zone of the first balloon on the zone
  grid of the sheet, else of the center of the source region, and `null` without a zone grid or
  outside it. `label` is the row label followed by the column label as printed on the frame.
- Positions are in sheet space: PDF units (1/72 inch), origin at the top left of the sheet,
  y downwards, the same as on the unrotated sheet. A characteristic can have several balloons.
- `confidence` is the confidence of recognition (`overall` and `fields`, in permille, 0 to 1000),
  or `null` for a characteristic made by hand.

The text is pretty printed with two spaces and ends with a newline. The same project always gives
the same bytes.

## The detect report

`dimo detect --json` prints a document with `format` `dimo.detect` and `format_version` 1:
`source` (`kind` `project` or `drawing`, `file`, `sha256`), `detection` (`sheet`), `sheets`,
`links` and `stored`. `links` are the links between the proposals (`from`, `to`, `kind` `parent`
or `flag_note`), by position in the proposals of all sheets in sheet order, counted from 0.
`stored` is the number of proposals stored in the project (0 for a drawing and with
`--dry-run`). Each sheet has `sheet` (from 1), `sheet_id`, `layout`, `proposals` and
`uncovered_text`. `layout` has `kind` (`vector_text`, `vector_outlined`, `raster`), `frame`,
`zone_grid`, `title_block` (with `fields`, each with `kind`, `text`, `value`, `region` and
`confidence`), `loose_fields`, `tables` and `views`; parts that were not found are `null` or
empty. `proposals` are in the format of the pending proposals of the project file
(`docs/schema/project.schema.json`, `Proposal`), including `confidence`.

## The batch summary

`dimo batch --json` prints `format` `dimo.batch`, `format_version` 1, `folder`, `out`, `ok`,
`failed` and `files`. Each file has `file`, `status` (`ok` or `failed`), `project`, `sheets`,
`proposals` (stored in the project), `uncovered_text`, `detection` (`sheet` or `skipped`), `outputs` (`format`, `path`, `bytes`, `sha256` of each file written) and `errors`.
