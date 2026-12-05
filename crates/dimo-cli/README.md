# dimo-cli

Headless command line tool for DimoMark (FR-AUT-01, FR-AUT-02). The user guide is
`docs/user/en/cli.md` (German: `docs/user/de/cli.md`); `dimo <command> --help` lists the options.

```sh
cargo run -p dimo-cli -- new part.pdf -o part.dimo --general "ISO 2768-mK"
cargo run -p dimo-cli -- list part.dimo --json
cargo run -p dimo-cli -- export part.dimo --csv list.csv --json list.json --ballooned-pdf part.pdf
cargo run -p dimo-cli -- report part.dimo --template inspection-report --date 2026-10-13 -o report.pdf
cargo run -p dimo-cli -- detect part.pdf --json
cargo run -p dimo-cli -- batch drawings/ --out projects/ --export csv,json
```

Exit codes: 0 done, 1 a part of the work failed, 2 usage or input and output error. Results go to
standard output, errors to standard error. `SOURCE_DATE_EPOCH` fixes the time written into new
projects, so the same drawing gives the same project file.

## Export

Exports a saved project through the same code as the desktop app, so the files are byte
identical to the app's exports of the same project. It reads the saved file only: the project
file and its autosave journal are never changed, and unsaved changes of a project open in the app
are not exported.

Formats of `export --format`: `ballooned-pdf`, `csv`, `xlsx`, `json`, `check-sheet-pdf`,
`check-sheet-xlsx`, `inspection-report-pdf`, `inspection-report-xlsx`. A report of a project
without a report date needs `--date YYYY-MM-DD`; the app stores today's date at the first report
export, the tool reads no clock.

## Code

The commands are functions of the library part (`src/*.rs`), each returning an `Output`
(standard output, standard error, exit code) or a `CliError`; only `src/main.rs` parses the
arguments and prints. The one place that calls the recognition of a sheet is
`detect::propose_sheet`.

## Evaluations

`eval box-select` (T2.9) and `eval layout` (A.1) are the evaluations of the recognition.
