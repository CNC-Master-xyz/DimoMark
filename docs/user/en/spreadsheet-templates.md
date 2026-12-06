# Spreadsheet templates

Use your own Excel file as the form for a report. You write placeholders such as
`{{part_number}}` into the cells of a copy of your check sheet. DimoMark reads that file and writes
a new one with the values of the open project. The layout, formulas, logos, other sheets, column
widths and print setup of your file stay as they are.

## Fill a template

1. Prepare an `.xlsx` file with placeholders (see below). Files in the old `.xls` format, with
   macros (`.xlsm`) or with a password are not read: save a plain `.xlsx` copy first.
2. Open **File** > **Export** and find the card **Fill a spreadsheet template**.
3. Choose **Choose template file**. DimoMark reads the file and shows what it found: the
   placeholders with how often they are used, the rows that are repeated for every
   characteristic, and problems.
4. Choose **Export filled copy** and say where to save the result. The language of the export (option
   **Language** above the cards) decides the words (`i.O.` or `OK`) and the decimal separator of
   numbers that are part of a longer text.

The template file is not changed. A template can be at most 16 MiB.

## Placeholders

A placeholder is a name between double braces: `{{part_number}}`. Spaces inside the braces and
capital letters are tolerated. Write it into the text of a cell or into the page header or footer
of a sheet (only names marked "everywhere" can be used there).

- A cell that contains only a number placeholder becomes a number cell with exactly the digits
  of the value (`20.00` stays `20.00`). The number format of your cell decides how it is shown.
  Numbers in the file always use a decimal point.
- In every other case the cell gets text. A placeholder inside a longer text, such as
  `Nominal {{c.nominal}} {{c.unit}}`, uses the decimal separator of the export language.
- A value that does not exist gives an empty cell: no nominal, a part that does not exist
  (`{{c.result.9}}` in a project with three parts), a title block field that was not read.

### Project and report

| Placeholder | Value |
|---|---|
| `{{part_number}}` | Part number of the project |
| `{{part_name}}` | Part name |
| `{{customer}}` | Customer |
| `{{order_reference}}` | Order or purchase reference |
| `{{drawing_file}}` | File name of the current drawing revision |
| `{{revision}}` | Revision label of the drawing |
| `{{drawing_sha256}}` | SHA-256 of the drawing file |
| `{{report_number}}` | Report number |
| `{{report_date}}` | Report date as `YYYY-MM-DD` |
| `{{company}}` | Company name of the report |
| `{{inspected_by}}` | Inspected by |
| `{{approved_by}}` | Approved by |
| `{{remarks}}` | Remarks of the report, line breaks kept |
| `{{verdict}}` | Overall result: `Pass`, `Fail` or `Open` (`i.O.`, `n.i.O.`, `Offen` in German) |
| `{{characteristic_count}}` | Number of characteristics in the report (number) |
| `{{sample_count}}` | Number of parts (number) |
| `{{pass_count}}` | Results that pass (number) |
| `{{fail_count}}` | Results that fail (number) |
| `{{not_evaluated_count}}` | Values for characteristics without limits (number) |
| `{{missing_count}}` | Results that are missing (number) |

### Title block of the drawing

These come from the title block that DimoMark read from the drawing (first sheet that has the
field). They are empty if the field was not read.

| Placeholder | Value |
|---|---|
| `{{title.part_number}}` | Part or drawing number |
| `{{title.part_name}}` | Part name or title |
| `{{title.revision}}` | Revision |
| `{{title.material}}` | Material |
| `{{title.general_tolerance}}` | General tolerance as printed |
| `{{title.units}}` | Units as printed |
| `{{title.projection}}` | Projection method |
| `{{title.scale}}` | Scale as printed |
| `{{title.surface_texture}}` | Default surface texture |

### Parts

`N` is the position of the part in the project, from 1 to 200. A part that does not exist gives an
empty cell, so one template can have more columns than a project has parts.

| Placeholder | Value |
|---|---|
| `{{sample.N.serial}}` | Serial number of part N |
| `{{sample.N.date}}` | Measuring date |
| `{{sample.N.inspector}}` | Inspector |
| `{{sample.N.gauges}}` | Gauges and instruments |
| `{{sample.N.comment}}` | Comment |
| `{{sample.N.verdict}}` | Result of the whole part: pass, fail or open |

### Characteristics

A row that contains one of the following placeholders is written once for every characteristic,
in the numbering order of the reports. Rejected characteristics and characteristics that are not
inspected (reference dimensions) are left out, as in the reports. The rows below move down.

| Placeholder | Value |
|---|---|
| `{{c.index}}` | Position in the list from 1 (number) |
| `{{c.number}}` | Balloon number (number if it is a plain number) |
| `{{c.kind}}` | Kind such as `linear`, `diameter` or `thread` |
| `{{c.requirement}}` | Requirement text as on the drawing |
| `{{c.quantity}}` | Number of features (number) |
| `{{c.nominal}}` | Nominal value (number) |
| `{{c.upper_deviation}}` | Upper deviation (number, sign dropped for `+`) |
| `{{c.lower_deviation}}` | Lower deviation (number) |
| `{{c.lower_limit}}` | Lower limit (number) |
| `{{c.upper_limit}}` | Upper limit (number) |
| `{{c.unit}}` | Unit: `mm`, `in` or `°` |
| `{{c.fit}}` | Fit such as `H7` |
| `{{c.rule}}` | Which rule produced the limits, as a word |
| `{{c.rule_detail}}` | Source of the rule such as `ISO 286 H7` |
| `{{c.method}}` | Inspection method |
| `{{c.gauge}}` | Gauge or instrument |
| `{{c.classification}}` | Classification: `critical`, `major`, `minor`, `key` or `none` |
| `{{c.verdict}}` | Result of the characteristic over all parts |
| `{{c.result.N}}` | Result of part N: a number, or `OK` or `Not OK` for an attribute |
| `{{c.result_verdict.N}}` | Pass, fail, not evaluated or missing for that result |

Rules for the repeated rows:

- Directly following rows that contain such placeholders are repeated together, as one block. A
  template with two lines per characteristic has two such rows.
- With no characteristic the block stays once and its cells are empty.
- Formulas in the block follow their copy: `=C5*2` in row 5 becomes `=C6*2` in the second copy.
  A formula below the block that sums over it (`=SUM(C5:C5)`) covers all copies. References to
  cells outside the block stay on the same cells, as after inserting rows.
- Merged cells, conditional formats, data validation, the print area, defined names, formulas of
  other sheets and the anchors of pictures move with the rows. Cached formula results of the
  repeated rows are dropped, and the file asks the spreadsheet program to calculate when it is
  opened.
- Not supported next to repeated rows, and shown as a problem that stops the export: Excel tables,
  cell comments, charts and form controls on that sheet, merged cells that reach out of the
  block, hyperlinks and array formulas inside the block, and extended conditional formats.
  Move them to another sheet or remove them.

## Problems that are shown

DimoMark lists these before you export. Only the last kind stops the export.

- **Unknown placeholder**: a name this version does not know, for example a typing error. The
  text stays in the cell exactly as you wrote it. Check the spelling against the tables above.
- **Incomplete placeholder**: `{{` without a closing `}}`, or something that is not a name. The
  text stays.
- **Placeholder split by formatting**: a placeholder in which part of the text has another font.
  The cell stays as it is. Retype the placeholder in one go.
- **Cannot be moved with the rows**: see the list above.

## Identical files

The same template and the same project give byte identical files. The parts of the file that
need no change (styles, pictures, other sheets) are copied without being unpacked.
