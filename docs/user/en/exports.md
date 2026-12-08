# Exports

## Exporting from the app

Open the **Report** tab (⌘E on macOS, Ctrl+E elsewhere) for the check sheet, the inspection
report, the first article inspection forms and the initial sample report. Its commands choose the document, the format, the language, the blank result columns
and **Open after export**. **Save copy** exports the chosen document, **Print** prints it,
**Issue report** exports it as issued.

The work area shows a **preview** of the chosen document: the PDF exactly as **Save copy** would
write it now, page by page. It follows every change of the project and of the options after a
short pause. With **Excel** as format the preview still shows the PDF; the workbook has the same
content.

The pane on the right, **Before you issue the report**, lists what to look at first: missing
values (with **Go to Measure**, which shows only the rows with missing values), values without
limits, limits from draft tolerance tables, limits changed since the last issued report, and the
report header fields that are still empty (with a link to **File > Info**). Company and inspector
count as filled when issuing would fill them from **Options**. Nothing in the list stops you from
issuing. Below the list are **Issue report…** and **Save copy (not issued)**.

**Print** opens the PDF of the chosen document in the PDF viewer of your computer; print it from
there with its own print dialog. The file is a copy in a temporary folder, the same file that
**Save copy** would write. Like **Save copy**, the first print of a project without a report
date enters today's date as the report date ([below](#check-sheet-and-inspection-report)).

The ballooned PDF and the characteristic list are on **File > Export** (also **Drawing and
list** on the Report tab).

Every export needs an open project, asks where to save the file and then runs in the
background; you can keep working meanwhile. The file contains the project as it was when you
clicked the button. A progress bar and then the saved file name appear below the export, or the
reason why it failed. While a report export runs, **Cancel export** stops it; no file is
written then. DimoMark stops between the steps of the export (prepare, render, write), so a cancel
can take a moment to take effect.

The suggested file names follow the project file (or the drawing, for a project that was never
saved): `part_ballooned.pdf`, `part_characteristics.csv`, `part_characteristics.xlsx`,
`part_check-sheet.pdf` or `.xlsx`, `part_inspection-report.pdf` or `.xlsx`,
`part_first-article.pdf` or `.xlsx`, and `part_initial-sample.pdf` or `.xlsx`.

Options. All but **Export as issued** are remembered for the next start, as is the format chosen for each
report:

- **Language**: English or German headers in the CSV and Excel files, and the language of the
  reports, independent of the language of the app.
- **Balloons in the PDF**: as part of the page (default), or as annotations that PDF viewers can
  show, hide or delete.
- **Blank result columns** (Report tab, check sheet only): how many empty result columns a check
  sheet gets when the project has no parts, 1 to 10 (default 3).
- **Open the file after exporting**: when an export has finished and the file is written, DimoMark
  opens it with the program your computer uses for that file type, for example your PDF viewer
  for a check sheet you want to print. Off by default. It applies to every export.
  DimoMark only opens the file it just wrote, and only if its name still ends in the extension of the
  export (`.pdf`, `.csv` or `.xlsx`). If no program is set up for the type, the file is still
  saved and the export shows a notice.
- **Export as issued** (File > Export; on the Report tab use **Issue report**): locks the
  numbering. Use it for drawings and reports that go to a
  customer. While locked, numbers never change, deleted numbers are not reused, a new
  characteristic gets the highest number ever used plus one, and rows of the table cannot be
  moved. The lock is recorded in the change log. A report exported as issued is also recorded
  in the project (see [Issued reports](#issued-reports)). This box is not remembered and is off
  at every start. While the numbering is locked the box says so; reports exported as issued are
  still recorded.

DimoMark has no unlock button in this version. The lock is a change like any other, so ⌘Z undoes it
as long as it is the last change you made, for example right after the export. Anything you
change after the export goes on top of it in the history.

## Check sheet and inspection report

Both reports list the inspected characteristics in number order: characteristics with
**Inspect** cleared (reference and basic dimensions) and rejected ones are left out. Each row
shows number, requirement, nominal, limits, unit, the rule that gave the limits, method and
gauge. The header on every page shows the company, part, customer, order, drawing file,
revision, the start of the SHA-256 of the drawing file (in full on the first page), report
number, date and page. The values come from [Project and report details](project-details.md).
A header field that is empty prints neither its label nor a value.

- **Check sheet**: empty result columns to print and fill in by hand, and a line for the
  inspector. With parts in the project there is one column per part with its serial number;
  without parts the number of blank result columns set in the options, with a note to write the serial
  of each part in the column head. The check sheet shows no verdicts.
- **Inspection report**: a summary (overall verdict, number of characteristics and parts, and
  counts of pass, fail, not evaluated and missing), a parts block with one line per part (serial number,
  date, inspector, gauges, comment, its own counts and verdict), the table of results with the
  mark of every verdict and the verdict of every row, a legend of the marks, remarks, and the
  signature block. How verdicts are found is explained in [Entering results](measuring.md).

The signature block has two lines, **Inspected by** and **Approved by**, each with name, date and
an empty field for a handwritten signature. The names come from the report fields. The date of
"Inspected by" is the report date; the date of "Approved by" stays empty to be written by hand.
There are no digital signatures. If the overall verdict is open, the report says that not every
result is entered and evaluated. The failing cells and the failing parts have a bold border.

Choose **PDF** or **Excel** under **Format** on the Report tab, once for each report. Both
contain the same values.

- **PDF**: A4 landscape, header on every page, table header repeated on every page. With more than
  six parts the table is printed in blocks of six part columns, each block on a new page, with
  the characteristic columns repeated and a heading such as "Parts 7 to 12 of 12".
- **Excel**: one sheet named after the report. Values are number cells with the digits you typed;
  the mark (✓ ✗ ○) is part of the cell format, so the cell stays a number. Verdicts and OK / not OK
  results are text with the mark. Cells have a colored fill as well (green, red, yellow, grey for
  open). Columns A and B are frozen. The sheet is set up for A4 landscape with the header rows
  repeated on every printed page; with more than six parts it prints at 60 percent with a page
  break after every six part columns, and the characteristic columns repeat. The inspection
  report carries the counts of pass, fail, not evaluated and missing for every part, as the PDF.

Words on the reports follow the report language of the export (English or German), not the
language of the app. In German the verdicts read **i.O.** and **n.i.O.**, in English **Pass** and
**Fail**.

Limits from tolerance tables that are still drafts are marked in the rule column with an asterisk
and the report says in a footnote that these limits are from a draft table and not yet verified.

The date printed on a report is the report date of the project. If it is empty when you export
a check sheet or an inspection report, DimoMark enters today's date (the date of your computer) as
the report date first, as one change you can undo with ⌘Z, and prints it. Later exports print
the stored date, so the same project gives the same files, byte for byte, on any day. To use
another date, enter it under **Report date** in [Project and report details](project-details.md)
before you export. If you clear the date again, the next report export fills in the date of that
day anew. The ballooned PDF and the lists do not use the report date.

### Issued reports

With **Export as issued** a report export does three things in one step, after the file is
written:

1. The numbering is locked, if it is not locked yet.
2. An empty company name is filled in from **Options**, an empty "inspected by" with your
   user name and an empty report date with today's date. The report already shows these
   values. A normal export prints the project as it is and leaves the other empty fields empty;
   only the report date is entered then too, as described above.
3. The project records the issued report: which report, the template and its version, the file
   format, the drawing revision and its SHA-256, the SHA-256 of the written file and the export
   time. The export time is kept in the project only, it is not printed in the report.

Recording is a change of the project. If the report date was empty, the same step also stores
today's date as the report date, so the report shows it and later exports print it as well.

⌘Z undoes all of it at once. Below the export DimoMark confirms "Recorded as issued". If you changed
the project while the export ran, the file is written but nothing is recorded, because the file
no longer shows the project; export again.

Before an issued export DimoMark warns when limits come from draft tables, when results are missing
or not evaluated (inspection report), or when limits or result types changed after the last
issued report ([When limits change](measuring.md#when-limits-change)). You can export anyway or
go back. The warnings never prevent the export. Both reports can be issued, as PDF and as Excel;
every issued file is recorded on its own. The first article forms and the initial sample report
cannot be issued yet ([below](#first-article-inspection-and-initial-sample-report)).

## First article inspection and initial sample report

Two more documents on the Report tab put the results of the project into forms that customers
often ask for with the first parts of a new or changed product.

**These forms are drafts.** Their layout is DimoMark's own and the field list follows the usual
content of such forms. Check every form against the requirements of your customer before you
send it, and add or fill in by hand what your customer asks for. Every page says so in a small
note at its foot.

What the two forms have in common:

- The characteristics are the same as in the inspection report: in number order, with the same
  values, limits, verdicts and marks. Characteristics with **Inspect** cleared (reference and
  basic dimensions) and rejected ones are left out, as there. The page header, the drafts note on
  limits from draft tables, the legend and the remarks are the same too.
- Fields the project has no data for are printed empty, to be filled in by hand. DimoMark adds
  nothing that is not in the project.
- The drawing number, the material and the general tolerance come from the title block of the
  current drawing revision. Without a general tolerance there, DimoMark prints the general
  tolerance of the tolerance settings of the project. The part number, part name, order, report
  number, report date and the names come from [Project and report details](project-details.md).
- The location of a characteristic is its sheet and the drawing zone of its balloon, for example
  "Sheet 1, C5". Without a balloon on the current revision the box of its source is used; without
  a zone grid only the sheet is printed.
- The report date is filled in as for the other reports ([above](#check-sheet-and-inspection-report)).
- The checks in **Before you issue the report** are those of the inspection report.
- **Issue report** is not available for these two documents yet: an issued report has to be
  recorded in the project, and the project file of this version can record only the check sheet
  and the inspection report. Use **Save copy**.
- PDF and Excel, English and German, as for the other reports. The same project gives the same
  files, byte for byte.

### First article inspection

Three forms with numbered fields, so they can be matched with the customer's form:

- **Form 1, part and documents**: part number, part name, serial numbers of the parts,
  report number, drawing number and revision, organization (the company name) and purchase
  order. Part revision, additional changes, process reference, supplier code, detail or
  assembly, full or partial inspection, the table of parts and sub-assemblies and the customer
  approval stay empty. The first two signature lines carry the names of "Inspected by" and
  "Approved by" from the report details, the first one with the report date.
- **Form 2, materials, processes and tests**: a table for materials, special processes and their
  certificates, with the material of the title block in the first line, a table for functional
  tests, comments, and the preparer with the date.
- **Form 3, characteristics and results**: one form for each part with its serial number, every
  characteristic with number, location, classification, requirement, nominal, limits, unit,
  result with its mark, method and gauge, and the comment of the result. Tooling and
  nonconformance number stay empty. A project without parts prints one empty form 3 to fill in
  by hand.

In Excel each form is a sheet: "Form 1", "Form 2" and "Form 3", or "Form 3 (1)", "Form 3 (2)"
and so on with more than one part.

### Initial sample report

- **Cover sheet**: supplier (the company name) and customer, part and drawing (part number and
  name, drawing number and revision, drawing file, material, general tolerance, order, report
  number and date, number of samples and their serial numbers), the reason for submission to
  tick by hand, the results by test area, the customer's decision to tick by hand, remarks, and
  signature lines for supplier and customer. The dimensional result is the overall verdict of
  the project; material, function, appearance, reliability, process capability and documents
  are left empty.
- **Dimensional results**: every characteristic with the values of every sample, the verdict of
  the row and an empty column for the customer. With more than six samples the table is printed
  in blocks of six sample columns, as the inspection report.

In Excel the two parts are the sheets "Cover sheet" and "Dimensional results".

## Ballooned PDF

A copy of the drawing with the balloons drawn in, as vector graphics. The original drawing file
is not changed. Balloons look as in the app: same shape, size, colors and leader lines.
Characteristics with the status `rejected` get no balloon in the PDF.

The same project gives the same PDF file, byte for byte. In annotation mode the date of the
annotations is the time of the last change of the project, not the time of the export.

For a drawing from a photo or scan the PDF shows the sheet as **Adjust image** made it:
straightened, trimmed, at the chosen paper size, cleaned up if that is on. Each sheet is one
picture at the resolution DimoMark keeps (at most 300 dpi), grey pages in full quality, colour
pages as JPEG. The balloons are drawn on top as for a PDF drawing ([Drawings from photos and scans](photos.md)).

## Characteristic list (CSV and XLSX)

The characteristic list has one row per characteristic, in display number order. It is meant
for programming a coordinate measuring machine (CSV) and for working in a spreadsheet (XLSX).
Both files have the same columns.

Characteristics with the status `rejected` are not exported. Characteristics for which you cleared
**Inspect**, such as reference and basic dimensions, are exported with `Inspect` set to `no`, so you
can filter them out.

You choose the language of the column headers per export: English or German. The values do not
change with the language.

### Columns

| Column (English) | Column (German) | Content |
|---|---|---|
| No | Nr | Display number (the number in the balloon), e.g. `12`, or `12.1` and `12A` for characteristics added to a locked numbering. Plain numbers are number cells in XLSX, the others text |
| Kind | Art | `linear`, `diameter`, `radius`, `spherical_radius`, `angle`, `chamfer`, `thread`, `counterbore`, `countersink`, `depth`, `surface_texture`, `geometric`, `note`, `flag_note`, `material_process`, `other` |
| Requirement | Anforderung | Text as it appears on the drawing |
| Nominal | Nennmaß | Nominal value |
| Upper deviation | Oberes Abmaß | Upper deviation, with sign |
| Lower deviation | Unteres Abmaß | Lower deviation, with sign |
| Upper limit | Obere Grenze | Upper limit, absolute value |
| Lower limit | Untere Grenze | Lower limit, absolute value |
| Unit | Einheit | `mm`, `in` or `deg` |
| Fit | Passung | Fit designation such as `H7` |
| Rule | Regel | Rule that gave the limits: `explicit`, `fit`, `drawing_rule`, `general`, `decimal_rule`, `custom_table`, `no_tolerance_defined` or `manual` (entered by hand); empty if none is recorded ([Tolerances](tolerances.md)) |
| Quantity | Anzahl | Number of features the characteristic stands for, from the Qty column |
| Classification | Klassifizierung | `critical`, `major`, `minor` or `key`; empty if not classified |
| Inspection method | Prüfmethode | Free text |
| Gauge | Prüfmittel | Free text |
| Sampling | Stichprobe | Free text |
| Frequency | Häufigkeit | Free text |
| Inspect | Prüfen | `yes` or `no` |
| Status | Status | `proposed`, `accepted` or `verified` |
| Sheet | Blatt | Page number of the sheet, starting at 1. Empty if the characteristic has no region and no balloon |
| Comment | Kommentar | Free text |

A value that is not set is an empty field or an empty cell.

### Numbers are exact

Nominals, deviations and limits are written with exactly the digits stored in the project.
`90.0` stays `90.0` and `30.0203` stays `30.0203`. The decimal separator is always a point.

- CSV: plain text such as `-0.2`. Nothing is rounded or converted.
- XLSX: a value with up to 15 significant digits is a number cell, shown with the same number
  of decimal places as stored. A value with more digits is written as text, because a
  spreadsheet number cannot hold it exactly. Such cells are left aligned.

### CSV format

UTF-8 without byte order mark, comma as separator, one header row, `\n` line ends. A field is
put in double quotes if it contains a comma, a quote or a line break; quotes inside are doubled
(RFC 4180). Requirement texts and comments are written as they are. If you open the CSV in a
spreadsheet program, check texts that start with `=`, `+`, `-` or `@` before you save it again.

### XLSX format

One worksheet (`Characteristics` or `Merkmale`) with a bold header row, a frozen header and
column filters.

### Identical files

The same project, version and options give byte identical files. The XLSX contains no creation
time, user name or other value that depends on when or where you export.

### JSON list

For other systems the same list is available as JSON, with exact decimal values, tolerance rule,
geometric frame, zone and balloon positions. It is written by the [command line tool](cli.md)
(`dimo export --json`), not by the app.

### QIF

The plan, with or without the measured results, is also available as a QIF document in
**File > Export**. It is a subset of the standard; see [QIF plans and results](qif.md).

## Your own spreadsheet template

For a customer form or your own check sheet, fill an Excel file with placeholders from the
project: card **Fill a spreadsheet template** in **File** > **Export**. See
[Spreadsheet templates](spreadsheet-templates.md).
