# Your own report templates

The reports of DimoMark (check sheet, inspection report, first article inspection forms and
initial sample report) are made from a **template set**. DimoMark comes with one set, the
bundled template. You can use a set of your own instead, for example with your company's header
and layout, and you can give a set to a colleague as one file, a **template pack**.

A template only decides how the data of the project is laid out. It cannot change a number, a
limit or a verdict: DimoMark prints them as they are ([Exports](exports.md)).

## Choose a template

Open the **Report** tab. The pane on the right has the card **Report template**:

- **Template for the reports** lists the bundled template and every template of your own. The
  choice applies to the preview, **Save copy**, **Issue report** and **Print**, for all four
  reports. The preview shows the report in the template you chose.
- Your choice is remembered for the next start.
- Under the list the card shows the folder DimoMark looks for templates in, as text. DimoMark
  cannot open folders for you, so copy the path into your file manager.

The same project and the same template give the same bytes, as with the bundled template. A
report that you issue records the id and the version of the template. Reports you issued before
keep the template they were made with.

If a template you chose is not installed any more (the folder was removed, or the project of a
colleague names it), DimoMark uses the bundled template and says so on the card. Nothing stops
and nothing is changed in the project.

## Packs: import and export

A pack is one file with the ending `.dimopack`. It holds one or more template sets.

| Button          | What it does                                                                        |
| --------------- | ----------------------------------------------------------------------------------- |
| **Import pack** | Asks for a pack file and installs its sets in the template folder                   |
| **Export pack** | Writes the set of that line as a pack file you choose, to give it to a colleague    |
| **Remove**      | Deletes the folder of the set after you confirm. Export it first if you want a copy |

A set of a pack that cannot be used is left out and listed with the reason, for example when
another set has the same id. The others are installed. A file that is not a pack is refused with
a message and a **Details** line.

You can export the bundled template too. It is the best start for a template of your own: export
it, unpack the file (a pack is a ZIP archive without compression), change the files and the id,
and copy the folder into the template folder. A template of your own must not use the id
`dimo-default`.

## The template folder

Every template is a folder in the template folder, with the files of the set:

```
acme-forms/
  template.toml          id, version, documents, optional label file
  labels.toml            the words of the report in English and German
  main.typ               a document, written in Typst
```

DimoMark reads the folder when the card opens and after every import and removal. A folder that
cannot be used stays in the list with the reason, and the others keep working. The reasons are:
no `template.toml`, a `template.toml` that is not valid, an id that is not allowed or already
taken, a document that is not known or listed twice, a file that is missing, a path that is not
allowed, a label file that is not valid, a file that cannot be read, or a set that is too large
(128 files, 4 MB per file, 16 MB in all). Choose **Details** for the exact file and key.

### template.toml

```toml
id = "acme-forms"
version = 3
labels = "labels.toml"

[[documents]]
name = "inspection-report"
main = "inspection-report.typ"

[[documents]]
name = "check-sheet"
main = "check-sheet.typ"
```

| Key             | Meaning                                                                                                                                                        |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`            | Name of the set: 1 to 64 characters from `a` to `z`, `0` to `9`, `.`, `_` and `-`. It must not be the id of the bundled set and must be unique among your sets |
| `version`       | A whole number. Increase it whenever the output changes: issued reports record only the id and the version, not the files, so an edit without a new version cannot be told apart later                                                                            |
| `labels`        | Optional file with the words of the report. It is needed for Excel reports                                                                                     |
| `[[documents]]` | One entry per report the set provides: `name` is `check-sheet`, `inspection-report`, `first-article` or `initial-sample`, and `main` is the Typst file for it  |

A set may provide only some of the reports. Choosing a report the set does not have shows an
error on the preview, with the reason; choose another template or report.

### The documents

A document is a Typst file. It reads the report data from `/data.json`, the
language from `sys.inputs.lang` (`en` or `de`) and may include other files of its own set. It
cannot read anything outside its folder, use packages or the clock, or reach the network.
`data.json` is a reserved name. The data format is described in `data/templates/README.md` and
in `docs/schema/report-data.schema.json` of the source, and the bundled files
(`data/templates/dimo-default`) are a complete example.

Rules for a template:

- Print the values as they come. Every printed value is already text, formatted by DimoMark.
- Do not compute with measured values or limits, and do not decide pass or fail.
- Mark every verdict by a shape as well as a color, so that a black and white print reads
  correctly.

If a Typst file has an error, the preview and the export say so, with the file and the line under
**Details**. That text is the compiler's, in English.

### labels.toml

Two tables, `[en]` and `[de]`, with the same keys. The keys are those of the bundled file
`data/templates/dimo-default/labels.toml`; start from a copy of it and change the words. A key
that is missing makes the Excel report fail, with the name of the key in the details.

## Customer profiles

A [customer profile](profiles.md) lists the reports the Report tab starts with in
`[export] templates`. An entry is the name of a document of the bundled template, as before, or
`<id>/<document>` for a document of one of your templates:

```toml
[export]
templates = ["acme-forms/inspection-report"]
```

Applying the profile selects that template and that report for this session. If the template is
not installed, the bundled one is used and the card says that the profile asked for another.

## Command line

```sh
dimo report bracket.dimo --template inspection-report --template-set ./acme-forms -o report.pdf
dimo report bracket.dimo --template inspection-report --template-set acme.dimopack -o report.pdf
```

`--template-set` takes a template folder or a pack with one set; `--template` names the document
the set must provide. A set that cannot be used stops the command with the reason ([Command line
tool](cli.md)).
