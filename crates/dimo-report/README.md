# dimo-report

Report templating and PDF rendering of inspection reports (D-30, FR-EXP-06).

- `ReportModel::build(&Project, &ReportOptions)` (T3.6): the data of a check sheet or an
  inspection report from a project and its evaluation (`dimo_core::measurement_state`). Every
  printed value is text: numbers with their typed decimals and the decimal separator of the
  report language, dates `YYYY-MM-DD`, verdicts and rules as codes the template translates.
  Format and schema: `data/templates/README.md`, `docs/schema/report-data.schema.json`
  (`data_schema_json`, regenerate with `DIMO_UPDATE_SCHEMA=1 cargo test -p dimo-report --test
  report`).
- `render_report(&TemplateSet, &ReportModel)`: renders the matching document (`check-sheet`,
  `inspection-report`) in the model's language with the report date as PDF creation date.
- `render_xlsx(&TemplateSet, &ReportModel)` (T3.7): the same model as an XLSX workbook, built in
  code with `rust_xlsxwriter` (no spreadsheet template before M7). Words come from the label
  file of the template set, the sheet is named like the document. Layout: header block, summary
  (inspection report), table header rows with the sample data, one row per characteristic and
  one column per sample, marks legend, notes, remarks and signature fields. Values are number
  cells that keep the typed decimals; a number format adds the verdict mark and a fill adds the
  color; attribute results and verdicts are text with the same mark and fill. A4 landscape,
  repeated header rows and characteristic columns, blocks of six samples when there are more.
  Fixed document properties and ZIP times, so equal models give identical bytes.
- `ReportDocument`: the documents a user can choose (check sheet, inspection report, first
  article inspection, initial sample report). Not stored in projects; `issued_kind()` is the
  stored `ReportKind` of an issued report and `None` for the forms, which cannot be issued yet.
- `FormModel::build(&Project, &FormOptions)`, `render_form` and `render_form_xlsx` (FR-EXP-02,
  FR-EXP-03, D-31): the first article inspection forms and the initial sample report. The
  model is the inspection report model plus title block fields and the sheet and zone of each
  row (`forms/`). Schema: `docs/schema/form-data.schema.json` (`form_data_schema_json`,
  regenerate with `DIMO_UPDATE_SCHEMA=1 cargo test -p dimo-report --test forms`).
- `TemplateSet`: a template folder with `template.toml`, a label file and Typst files. The
  bundled `dimo-default` set (`data/templates/dimo-default/`) is embedded at compile time.
- `render_pdf(&TemplateSet, &RenderRequest)`: compiles one document with Typst 0.15 and returns
  PDF bytes. The request carries the document name, the data as a JSON value (the template reads
  it with `json("/data.json")`), the language (`sys.inputs.lang`, `en` or `de`) and the creation
  date written into the PDF.
- Sandbox (NFR-SEC-05): the Typst world serves only the template files, the data file and the
  bundled Open Sans fonts from memory. Files outside the template, packages, plugins loaded from
  disk and the clock are refused with an error.
- Determinism (FR-EXP-11): the PDF identifier is a SHA-256 of template, document, language, date
  and data; no clock is read. Two renders give the same bytes (`tests/render.rs`).
- Errors from Typst come back as `ReportError::Compile` with file, line and column.

Tests: `tests/xlsx.rs` (snapshots of the unzipped XML parts in both languages, byte identical
output, 300 rows by 10 samples), `tests/report.rs` (data JSON snapshots in English and German, schema, column blocks,
300 rows by 10 samples, byte identical renders; `DIMO_REPORT_SAMPLES_DIR=<dir>` keeps the
rendered PDFs), `tests/render.rs` (renderer and sandbox). The extracted PDF text snapshots need
PDFium and live in `crates/dimo-cli/tests/report_text.rs`. `tests/forms.rs` covers the form
data, workbooks and byte identical renders; the PDF text of the forms is in
`crates/dimo-cli/tests/form_text.rs`.

Rendering is not cancellable inside Typst; a report of 300 rows by 10 samples takes about
0.2 s in a release build (`spikes/typst-report/RESULTS.md`), so callers cancel between steps.

User template sets (A.22, FR-EXP-07, FR-EXP-08): `TemplateSet::from_user_files` checks a set from
outside with the limits of `MAX_*` and a `TemplateReason` for every refusal. `pack` reads and
writes `.dimopack` files (a stored ZIP with fixed times, so equal sets give equal bytes).
`library::TemplateLibrary` is the template folder: list, find, install, import, export, remove.
`tests/user_templates.rs` holds the table of refusals, the determinism of folder, pack and copy,
the error with file and line, and the sandbox for a user set.
