// Initial sample inspection report of the dimo-default template set (FR-EXP-03, D-31), in
// DimoMark's own layout: a cover sheet with supplier, customer, part and drawing, the reason for
// submission, the results by test area and the decisions, then the dimensional results of every
// sample. The dimensional result is the overall verdict from Rust; the other test areas, the
// reason and the customer's part are left empty to be filled in by hand.

#import "forms.typ": *

#let S = L.isr
#show: report.with(S.title)

#let hdr = data.header
#let d = data.drawing
#let sigs = data.signatures
#let serial-list = data.samples.map(s => s.serial).filter(s => s != "")
#let serials = if serial-list.len() == 0 { "" } else { serial-list.join(", ") }

// Supplier and customer.
#grid(
  columns: (1fr, 1fr),
  column-gutter: 3mm,
  [
    #section(S.supplier)
    #fields((2fr, 1fr), boxed("", S.supplier_name, hdr.company), boxed("", S.supplier_code, ""))
  ],
  [
    #section(S.customer)
    #fields((2fr, 1fr), boxed("", S.customer_name, hdr.customer), boxed("", S.plant, ""))
  ],
)

// Part and drawing.
#section(S.part)
#fields(
  (1fr, 1fr, 1fr, 1fr, 1fr),
  boxed("", S.part_number, hdr.part_number),
  boxed("", S.part_name, hdr.part_name),
  boxed("", S.drawing_number, d.number),
  boxed("", S.drawing_revision, hdr.revision),
  boxed("", L.drawing, hdr.drawing_file),
  boxed("", S.material, d.material),
  boxed("", S.general_tolerance, d.general_tolerance),
  boxed("", S.order, hdr.order_reference),
  boxed("", S.delivery_note, ""),
  boxed("", S.weight, ""),
  boxed("", S.report_number, hdr.report_number),
  boxed("", L.report_date, hdr.report_date),
  boxed("", S.quantity, data.summary.samples),
  boxed("", S.serials, serials, colspan: 2),
)

// Reason for submission, ticked by hand.
#section(S.reason)
#block(inset: (x: 1.2mm), {
  for key in ("new_part", "product_change", "process_change", "supplier_change", "tool", "interruption", "other") {
    check(S.reasons.at(key))
    h(1.2em)
  }
})

// Results by test area on the left: the dimensional result from the evaluation, the others by
// hand. Decision of the customer and the signatures on the right, so the cover fits one page.
#grid(
  columns: (1.15fr, 1fr),
  column-gutter: 3mm,
  [
    #section(S.results)
    #table(
      columns: (36mm, 22mm, 22mm, 1fr),
      align: left + horizon,
      th(S.area),
      th(S.supplier_result),
      th(S.customer_result),
      th(L.comment),
      text(weight: "bold", S.areas.dimensions),
      verdict-text(data.summary.verdict),
      [],
      text(size: 6.5pt, S.see_results),
      ..("material", "function", "appearance", "reliability", "process", "documents").map(key => (
        text(weight: "bold", S.areas.at(key)),
        box(height: 4mm),
        [],
        [],
      )).flatten(),
      ..if data.summary.verdict == "fail" { bold-frame(1, 1) } else { () },
    )
    #if data.flags.open_results { text(size: 6.5pt, L.open_note) }
  ],
  [
    // Decision of the customer, ticked by hand.
    #section(S.decision)
    #block(inset: (x: 1.2mm))[
      #check(S.approved) \ #check(S.conditional) \ #check(S.rejected)
    ]
    // Signatures: supplier and customer.
    #v(1mm)
    #block(breakable: false, width: 100%)[
      #signature-table(
        (
          ([#S.supplier: #L.inspected_by], sigs.inspected_by.name, sigs.inspected_by.date),
          ([#S.supplier: #L.approved_by], sigs.approved_by.name, sigs.approved_by.date),
          ([#S.customer: #S.decided_by], "", ""),
        ),
        columns: (34mm, 1fr, 18mm, 1fr),
      )
    ]
  ],
)

#remarks()
#form-note()

// Dimensional results: the characteristics with the values of every sample, in blocks of
// sample columns, and a column for the customer.
#let result-width = 16mm
#let verdict-width = 14mm
#let customer-width = 20mm

#let cell-frames(block) = {
  let frames = ()
  for (r, row) in data.rows.enumerate() {
    for (j, c) in row.cells.slice(block.from, block.to).enumerate() {
      if c.verdict == "fail" { frames += bold-frame(fixed-widths.len() + j, r + 1) }
    }
  }
  frames
}

#for block in data.column_blocks {
  pagebreak()
  section(S.dimensional)
  block-heading(block)
  let samples = data.samples.slice(block.from, block.to)
  table(
    columns: fixed-widths + (result-width,) * samples.len() + (verdict-width, customer-width),
    table.header(
      ..fixed-headers,
      ..samples.map(p => th(align: right)[
        #text(weight: "regular", fill: muted, size: 6pt)[#L.part #p.index] \
        #p.serial
      ]),
      th(L.result, align: center),
      th(S.customer_remark),
    ),
    ..data.rows.map(row => (
      ..fixed-cells(row),
      ..row.cells.slice(block.from, block.to).map(c => table.cell(align: right, result-value(c))),
      table.cell(align: center, mark(row.verdict)),
      [],
    )).flatten(),
    ..cell-frames(block),
  )
  if data.rows.len() == 0 { text(fill: muted, L.no_rows) }
}

#notes()
#v(1.5mm)
#legend()
