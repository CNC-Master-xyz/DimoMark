// First article inspection report of the dimo-default template set (FR-EXP-02, D-31): forms 1
// to 3 in DimoMark's own layout. Form 1 accounts for the part and its documents, form 2 for
// materials, special processes and functional tests, form 3 for every characteristic with its
// result. The fields and their numbers in brackets follow the public standard for first article
// inspection (AS9102 / EN 9102, an allowed source of the clean room policy), so the fields can be
// matched. They were written from memory and are not yet checked against its text. Form 3 is printed once per part; without parts once, empty, to be
// filled in by hand. Values and verdicts come from Rust.

#import "forms.typ": *

#let F = L.fai
#show: report.with(F.title)

#let hdr = data.header
#let serial-list = data.samples.map(s => s.serial).filter(s => s != "")
#let serials = if serial-list.len() == 0 { "" } else { serial-list.join(", ") }
#let sigs = data.signatures

// Fields 1 to 4, at the top of every form. `serial` is the serial number the form is for.
#let id-fields(serial) = fields(
  (1fr, 1fr, 1fr, 1fr),
  boxed("1", F.part_number, hdr.part_number),
  boxed("2", F.part_name, hdr.part_name),
  boxed("3", F.serial_number, serial),
  boxed("4", F.report_number, hdr.report_number),
)

// Form 1: the part and its documents.
#section(F.form1)
#id-fields(serials)
#v(-1.2mm)
#fields(
  (1fr, 1fr, 1fr, 1fr),
  boxed("5", F.part_revision, ""),
  boxed("6", F.drawing_number, data.drawing.number),
  boxed("7", F.drawing_revision, hdr.revision),
  boxed("8", F.additional_changes, ""),
  boxed("9", F.process_reference, ""),
  boxed("10", F.organization, hdr.company),
  boxed("11", F.supplier_code, ""),
  boxed("12", F.purchase_order, hdr.order_reference),
  boxed("13", F.detail_assembly, [#check(F.detail) #h(1em) #check(F.assembly)]),
  boxed(
    "14",
    F.full_partial,
    [#check(F.full) #h(1em) #check(F.partial) #h(1.5em) #text(size: 6pt, fill: muted)[#F.baseline:] #h(14mm) #text(size: 6pt, fill: muted)[#F.reason:]],
    colspan: 3,
  ),
)

#section(F.index)
#table(
  columns: (1fr, 1fr, 30mm, 1fr),
  thn("15", F.part_number),
  thn("16", F.part_name),
  thn("17", F.part_type),
  thn("18", F.report_number),
  ..blank-rows(3, 4),
)

#v(2mm)
#block(breakable: false, width: 100%)[
  #signature-table((
    ([(19) #F.accounted \ #text(weight: "regular", size: 5.5pt, fill: muted)[(20) #L.date]], sigs.inspected_by.name, sigs.inspected_by.date),
    ([(21) #F.reviewed_by \ #text(weight: "regular", size: 5.5pt, fill: muted)[(22) #L.date]], sigs.approved_by.name, sigs.approved_by.date),
    ([(23) #F.customer_approval \ #text(weight: "regular", size: 5.5pt, fill: muted)[(24) #L.date]], "", ""),
  ))
]
#form-note()

// Form 2: materials, processes and tests. The material from the title block is the first line.
#pagebreak()
#section(F.form2)
#id-fields(serials)
#v(1mm)
#table(
  columns: (1fr, 1fr, 18mm, 26mm, 26mm, 1fr),
  thn("5", F.material_process),
  thn("6", F.specification),
  thn("7", F.code),
  thn("8", F.special_supplier),
  thn("9", F.customer_verified),
  thn("10", F.certificate),
  box(height: 4mm, data.drawing.material),
  ..blank-rows(1, 5),
  ..blank-rows(5, 6),
)
#v(1mm)
#table(
  columns: (1fr, 1fr),
  thn("11", F.functional_test),
  thn("12", F.acceptance_report),
  ..blank-rows(3, 2),
)
#v(1mm)
#fields(
  (1fr, 60mm, 28mm),
  [#field-label("13", F.comments) \ #box(height: 12mm)],
  boxed("14", F.prepared_by, sigs.inspected_by.name),
  boxed("15", L.date, sigs.inspected_by.date),
)
#form-note()

// Form 3: characteristics and results, one per part.
#let parts = if data.samples.len() == 0 { (none,) } else { data.samples.enumerate() }

#for part in parts {
  pagebreak()
  let (index, sample) = if part == none { (none, none) } else { part }
  let serial = if sample == none { "" } else { sample.serial }
  section(F.form3)
  id-fields(serial)
  v(1mm)
  table(
    columns: (10mm, 16mm, 16mm, 1fr, 14mm, 14mm, 14mm, 8mm, 22mm, 26mm, 18mm, 18mm, 30mm),
    table.header(
      thn("5", F.char_number),
      thn("6", F.location),
      thn("7", F.designator),
      thn("8", F.requirement),
      th(L.nominal, align: right),
      th(L.lower_limit, align: right),
      th(L.upper_limit, align: right),
      th(L.unit),
      thn("9", F.results, align: right),
      th(L.method),
      thn("10", F.tooling),
      thn("11", F.nonconformance),
      thn("12", F.additional),
    ),
    ..data.rows.map(row => {
      let cell = if index == none { none } else { row.cells.at(index) }
      (
        text(weight: "bold", row.number),
        location-text(row),
        L.classifications.at(row.classification),
        requirement-cell(row),
        table.cell(align: right, row.nominal),
        table.cell(align: right, row.lower_limit),
        table.cell(align: right, row.upper_limit),
        row.unit,
        table.cell(align: right, if cell == none { box(height: 4mm) } else { result-value(cell) }),
        {
          row.method
          if row.method != "" and row.gauge != "" { linebreak() }
          row.gauge
        },
        [],
        [],
        if cell == none { [] } else { cell.comment },
      )
    }).flatten(),
  )
  if data.rows.len() == 0 { text(fill: muted, L.no_rows) }
  if sample == none { text(size: 6.5pt, F.no_samples) }
  notes()
  v(1mm)
  legend()
  remarks()
  v(2mm)
  block(breakable: false, width: 100%, fields(
    (1fr, 60mm, 28mm),
    table.cell(stroke: none, []),
    boxed("13", F.prepared_by, sigs.inspected_by.name),
    boxed("14", L.date, sigs.inspected_by.date),
  ))
}
