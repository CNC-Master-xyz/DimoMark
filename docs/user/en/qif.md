# QIF plans and results

QIF is the XML standard for quality information (ISO 23952). DimoMark writes the inspection plan
of a project, and the measured results if you want, as a QIF document, and reads the measured
results of a QIF document into the project. This is a **subset**: it covers what a small shop
needs to hand a plan to another system and to take results back. DimoMark does not claim
conformance to the standard.

The documents are written for QIF version 3.0. The element names were written from the public
standard without the official schema files at hand, so this alpha does not validate its documents
against the official schema. If another program refuses a file, tell us which element it
complains about.

## Export

**File > Export** has two QIF cards:

- **Inspection plan (QIF)**: part, characteristics with nominal value, limits and unit.
- **Plan with results (QIF)**: the same, plus one block of results per part that has results.

The suggested file names are `part_qif-plan.qif` and `part_qif-results.qif`. Like the other
list exports, an export as issued locks the numbering.

The same project and version give the same bytes: there is no time stamp and no random
identifier. Ids are numbers derived from the balloon numbering and the order of the parts, and
the document id is derived from the current drawing revision.

### What is written

| Content | In the document |
|---|---|
| Part number, part name, customer, order reference, drawing revision | Part (customer and order as attributes) |
| Linear dimensions and depths | Linear characteristic |
| Diameters | Diameter characteristic |
| Radii and spherical radii | Radius characteristic |
| Angles | Angle characteristic |
| Geometric tolerances with a frame | One characteristic per symbol (straightness, flatness, circularity, cylindricity, profile of a line or surface, parallelism, perpendicularity, angularity, position, concentricity, symmetry, run-out) with the tolerance value; zone shape and datum letters as attributes |
| Chamfers, threads, counterbores, countersinks, surface texture, notes, flag notes, material and process, other | Attribute characteristic: no typed limits, so nominal and limits are written as attributes |
| Nominal, upper limit, lower limit | Exact decimal text, as stored (`30.000` stays `30.000`) |
| Requirement text, kind, unit, fit, classification, quantity, method, gauge, sampling, frequency, comment | Attributes of the item, named `DimoMark.*` |
| Id of the characteristic in the project | Attribute `DimoMark.CharacteristicId` |
| Results (results export only) | One block per part with its serial number; per characteristic the value and PASS, FAIL or UNKNOWN, or only the status for an OK or not OK result; date, inspector and gauges of the part as attributes |

Characteristics that are rejected, removed by a drawing revision or not inspected (reference and
basic dimensions) are not part of the plan.

The file counts in millimetres and degrees. A characteristic in inches is converted to
millimetres exactly (25.4 mm per inch) and its original unit is kept in an attribute.

### What is not written

Datum reference frames as QIF structures (the datum letters are only text), modifiers of tolerance
zones, tolerance classes, the drawing and balloon positions, feature and measuring device
definitions, inspection steps and a sampling plan. The plan is the list of characteristics with
their limits, not a complete QIF plan.

## Import of results

**Measure > Import results…** accepts a QIF file next to CSV and Excel files. A QIF document
describes itself, so the dialog shows no mapping: it shows the file, the choice of what to do
with cells that hold a result already, and the preview. The preview, the conflict rules and the
undo step are the same as for CSV and Excel files: nothing is overwritten silently, one undo step
takes the import back, and every result remembers the file name and the number of the
measurement in the file.

Matching of a measurement to a characteristic:

1. By the id this app wrote (`DimoMark.CharacteristicId`), so a results file made from the plan of
   this project always finds its characteristics, even after renumbering.
2. Otherwise by the name of the characteristic item, read as balloon number.

Parts are matched by the serial number of the measurement block. A serial that is not in the
project becomes a new part, as for the other imports.

### What is read

- Measurement entries with a value, in the unit of the file. Values are converted to the unit
  of the matched characteristic. A document in inches read into a characteristic in millimetres
  is converted exactly; the other way round the quotient is rounded to 8 decimals. Values with an
  exponent (`1.2E1`) are written out.
- For a characteristic that is judged OK or not OK, the status PASS or FAIL.
- Length units from the conversion factor or the unit name (millimetre, centimetre, metre, inch);
  angles in degrees only.

### What is not read

Part date, inspector and gauges, feature measurements, point data, measurement uncertainty,
statistics and every other part of the document. An entry without a value and without a status
of PASS or FAIL is skipped. A document with angles in radians, or in an unknown length unit, is
refused.

### Refusals

The dialog shows why a file is not read:

- more than 16 MiB, or more than 100000 measurements;
- not well formed XML, not a QIF document, or elements nested deeper than 128 levels;
- a document type declaration: it is refused, so no entity is expanded and nothing outside the
  file is read;
- no measurement results (a plan has nothing to import);
- a unit that is not read.
