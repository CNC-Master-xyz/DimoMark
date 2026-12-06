// Shared parts of the form documents of the dimo-default template set: first article
// inspection forms and the initial sample inspection report (FR-EXP-02, FR-EXP-03, D-31).
//
// DimoMark's own layout. The data is the form data from Rust (data/templates/README.md), every
// printed value already text. Fields the project has no data for print empty, to be filled in
// by hand.

#import "common.typ": *

// Small number and label above a form value. `n` is the field number of the form, or "".
#let field-label(n, label) = text(size: 5.5pt, fill: muted)[#if n != "" [(#n) ]#label]

// A form field as a table cell: label on top, value below. The strut keeps the value line even
// when the value is empty, so there is room to write.
#let boxed(n, label, value, colspan: 1) = table.cell(colspan: colspan)[
  #field-label(n, label) \
  #box(width: 0pt, height: 3.2mm)#text(size: 8pt, value)
]

// A grid of form fields.
#let fields(columns, ..cells) = table(
  columns: columns,
  inset: (x: 1.2mm, y: 0.9mm),
  ..cells,
)

// An empty check box with its label, ticked by hand.
#let check(label) = box[#box(width: 2.6mm, height: 2.6mm, stroke: 0.5pt + ink, baseline: 15%) #h(0.25em) #label]

// Heading of a form or section.
#let section(title) = block(above: 2.5mm, below: 1.5mm, text(weight: "bold", size: 9pt, title))

// Header cell with field number and label.
#let thn(n, label, align: left) = th(align: align)[#text(weight: "regular", fill: muted, size: 5.5pt)[(#n)] \ #label]

// A result value with its verdict mark, or nothing for a missing result.
#let result-value(c) = {
  if c.type == "none" { [] } else {
    let value = if c.type == "attribute" { L.attributes.at(c.value) } else { c.value }
    [#value #h(0.3em) #mark(c.verdict)]
  }
}

// Requirement text with its tolerance source on a second line.
#let requirement-cell(row) = {
  row.requirement
  if row.rule != none {
    linebreak()
    text(size: 6pt, fill: muted)[
      #L.rules.at(row.rule)#if row.draft { super[\*] }#if row.rule_detail != "" [ #row.rule_detail]
    ]
  }
}

// Reference location: sheet and zone.
#let location-text(row) = {
  let parts = ()
  if row.sheet != "" { parts.push[#L.forms.sheet #row.sheet] }
  if row.zone != "" { parts.push(row.zone) }
  parts.join(", ")
}

// Empty table rows for handwritten entries: `count` rows of `columns` empty cells.
#let blank-rows(count, columns) = range(count * columns).map(_ => box(height: 4mm))

// Signature table: one line per role with name, date and room for a handwritten signature.
// `lines` holds (label, name, date) triples.
#let signature-table(lines, columns: (60mm, 55mm, 28mm, 1fr)) = table(
  columns: columns,
  rows: (auto,) + (11mm,) * lines.len(),
  align: left + horizon,
  th(""),
  th(L.name),
  th(L.date),
  th(L.signature),
  ..lines.map(((label, name, date)) => (text(weight: "bold", label), name, date, [])).flatten(),
)

// Legend of the verdict marks, so a black and white print reads without color.
#let legend() = text(size: 6.5pt)[
  #L.marks: #h(0.4em)
  #mark("pass") #L.verdicts.pass #h(0.8em)
  #mark("fail") #L.verdicts.fail #h(0.8em)
  #mark("not_evaluated") #L.verdicts.not_evaluated #h(0.8em)
  #mark("open") #L.verdicts.open #h(0.8em)
  #L.missing_mark
]

// Remarks from the report info.
#let remarks() = {
  if data.remarks != "" {
    v(2mm)
    block(breakable: false, width: 100%)[
      #text(weight: "bold", size: 8pt, L.remarks) \
      #data.remarks
    ]
  }
}

// The drafts notice: the forms are DimoMark's own layout, to be checked against what the
// customer asks for.
#let form-note() = {
  v(1.5mm)
  text(size: 6pt, fill: muted, L.forms.layout_note)
}
