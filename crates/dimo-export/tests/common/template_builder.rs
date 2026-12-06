//! Builds a small `.xlsx` template from XML text, for the tests of the spreadsheet template
//! fill (FR-EXP-05) and for the example in `examples/example_template.rs`. No spreadsheet
//! program is involved: the file is written part by part, so a test can name every feature.

#![allow(dead_code, reason = "each test crate uses a part of the builder")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::format_push_string,
    reason = "test support"
)]

use std::io::Write;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// What to add to the basic template.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// An Excel table part on the sheet with the characteristic row.
    pub table: bool,
    /// A chart in the drawing of that sheet.
    pub chart: bool,
    /// The content type of a macro workbook.
    pub macros: bool,
}

/// The shared strings of the template, in the order of their index.
pub const STRINGS: [&str; 22] = [
    "Part {{part_number}} {{part_name}}", // 0
    "Date",                               // 1
    "{{report_date}}",                    // 2
    "{{ sample_count }}",                 // 3
    "No.",                                // 4
    "{{sample.1.serial}}",                // 5
    "{{sample.2.serial}}",                // 6
    "{{c.number}}",                       // 7
    "{{c.requirement}}",                  // 8
    "{{c.nominal}}",                      // 9
    "{{c.result.1}}",                     // 10
    "{{c.result.2}}",                     // 11
    "Remarks",                            // 12
    "{{remarks}}",                        // 13
    "{{nonsense}} and {{part_number}}",   // 14
    "{{ broken",                          // 15
    "",                                   // 16 (rich text, see `shared_strings`)
    "Total",                              // 17
    "{{c.result.9}}",                     // 18
    "Static text",                        // 19
    "{{customer}}",                       // 20
    "Nominal {{c.nominal}} {{c.unit}}",   // 21
];

fn shared_strings() -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<sst xmlns=\"{MAIN}\" count=\"22\" uniqueCount=\"22\">"
    );
    for (i, text) in STRINGS.iter().enumerate() {
        if i == 16 {
            out.push_str(
                "<si><r><rPr><b/><sz val=\"11\"/></rPr><t xml:space=\"preserve\">Customer: </t></r>\
                 <r><t>{{customer}}</t></r></si>",
            );
        } else {
            out.push_str(&format!("<si><t xml:space=\"preserve\">{text}</t></si>"));
        }
    }
    out.push_str("</sst>");
    out
}

fn text_cell(reference: &str, style: u32, index: usize) -> String {
    format!("<c r=\"{reference}\" s=\"{style}\" t=\"s\"><v>{index}</v></c>")
}

fn sheet_one(options: Options) -> String {
    let mut rows = String::new();
    rows.push_str(&format!("<row r=\"1\">{}</row>", text_cell("A1", 1, 0)));
    rows.push_str(&format!(
        "<row r=\"2\">{}{}{}</row>",
        text_cell("A2", 0, 1),
        text_cell("B2", 0, 2),
        text_cell("D2", 2, 3)
    ));
    rows.push_str(&format!(
        "<row r=\"4\">{}{}{}</row>",
        text_cell("A4", 1, 4),
        text_cell("D4", 1, 5),
        text_cell("E4", 1, 6)
    ));
    // The characteristic row.
    rows.push_str(&format!(
        "<row r=\"5\" ht=\"20\" customHeight=\"1\" x14ac:dyDescent=\"0.25\">{}{}{}{}{}{}\
         <c r=\"G5\" s=\"3\"><f>IF(C5&gt;0,C5,0)</f><v>0</v></c>\
         <c r=\"H5\"><f t=\"shared\" ref=\"H5:H6\" si=\"0\">C5+1</f><v>1</v></c>\
         <c r=\"I5\" s=\"1\"/><c r=\"J5\" s=\"1\"/>{}</row>",
        text_cell("A5", 1, 7),
        text_cell("B5", 0, 8),
        text_cell("C5", 3, 9),
        text_cell("D5", 3, 10),
        text_cell("E5", 3, 11),
        text_cell("F5", 0, 18),
        text_cell("K5", 0, 21),
    ));
    rows.push_str(&format!(
        "<row r=\"6\">{}<c r=\"C6\" s=\"3\"><f>SUM(C5:C5)</f><v>0</v></c>\
         <c r=\"G6\" s=\"3\"><f>SUM(G5:G5)</f><v>0</v></c>\
         <c r=\"H6\"><f t=\"shared\" si=\"0\"/><v>1</v></c></row>",
        text_cell("A6", 1, 17)
    ));
    rows.push_str(&format!(
        "<row r=\"8\">{}{}</row>",
        text_cell("A8", 0, 12),
        text_cell("B8", 0, 13)
    ));
    rows.push_str(&format!("<row r=\"9\">{}</row>", text_cell("A9", 0, 14)));
    rows.push_str(&format!("<row r=\"10\">{}</row>", text_cell("A10", 0, 15)));
    rows.push_str(&format!("<row r=\"11\">{}</row>", text_cell("A11", 0, 16)));
    rows.push_str(&format!("<row r=\"12\">{}</row>", text_cell("A12", 0, 19)));
    let table = if options.table {
        "<tableParts count=\"1\"><tablePart r:id=\"rId2\"/></tableParts>"
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"{MAIN}\" xmlns:r=\"{REL}\" \
         xmlns:x14ac=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac\">\
         <dimension ref=\"A1:K12\"/>\
         <cols><col min=\"1\" max=\"1\" width=\"12\" customWidth=\"1\"/></cols>\
         <sheetData>{rows}</sheetData>\
         <mergeCells count=\"2\"><mergeCell ref=\"B8:E8\"/><mergeCell ref=\"I5:J5\"/></mergeCells>\
         <conditionalFormatting sqref=\"D5:E5\"><cfRule type=\"expression\" dxfId=\"0\" priority=\"1\">\
         <formula>D5&gt;0</formula></cfRule></conditionalFormatting>\
         <dataValidations count=\"1\"><dataValidation type=\"list\" sqref=\"A8\">\
         <formula1>\"a,b\"</formula1></dataValidation></dataValidations>\
         <pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/>\
         <headerFooter><oddHeader>&amp;L{{{{part_number}}}}&amp;R{{{{c.number}}}}</oddHeader></headerFooter>\
         <drawing r:id=\"rId1\"/>{table}</worksheet>"
    )
}

fn sheet_two() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"{MAIN}\"><sheetData>\
         <row r=\"1\"><c r=\"A1\"><f>'Check sheet'!C6</f><v>0</v></c></row>\
         <row r=\"2\">{}</row></sheetData></worksheet>",
        text_cell("A2", 0, 20)
    )
}

fn drawing(chart: bool) -> String {
    let anchor = |from: u32, to: u32| {
        format!(
            "<xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff>\
             <xdr:row>{from}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
             <xdr:to><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{to}</xdr:row>\
             <xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:clientData/></xdr:twoCellAnchor>"
        )
    };
    let frame = if chart {
        "<xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff>\
         <xdr:row>20</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>2</xdr:col>\
         <xdr:colOff>0</xdr:colOff><xdr:row>30</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
         <xdr:graphicFrame macro=\"\"/><xdr:clientData/></xdr:twoCellAnchor>"
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\">\
         {}{}{frame}</xdr:wsDr>",
        anchor(0, 1),
        anchor(7, 8)
    )
}

fn rels(items: &[(&str, &str, &str)]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{PKG_REL}\">"
    );
    for (id, kind, target) in items {
        out.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{REL}/{kind}\" Target=\"{target}\"/>"
        ));
    }
    out.push_str("</Relationships>");
    out
}

/// A pseudo image that compresses a little.
fn image() -> Vec<u8> {
    (0..4000u32)
        .map(|i| u8::try_from((i * 7 + i / 13) % 251).unwrap_or(0))
        .collect()
}

/// The parts of the template as (name, bytes), in package order.
pub fn parts(options: Options) -> Vec<(String, Vec<u8>)> {
    let main_type = if options.macros {
        "application/vnd.ms-excel.sheet.macroEnabled.main+xml"
    } else {
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"
    };
    let content_types = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Default Extension=\"png\" ContentType=\"image/png\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"{main_type}\"/>\
         <Override PartName=\"/xl/calcChain.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml\"/>\
         </Types>"
    );
    let workbook = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <workbook xmlns=\"{MAIN}\" xmlns:r=\"{REL}\"><sheets>\
         <sheet name=\"Check sheet\" sheetId=\"1\" r:id=\"rId1\"/>\
         <sheet name=\"Notes\" sheetId=\"2\" r:id=\"rId2\"/></sheets>\
         <definedNames><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">'Check sheet'!$A$1:$H$12</definedName></definedNames>\
         <calcPr calcId=\"191029\"/></workbook>"
    );
    let mut parts = vec![
        ("[Content_Types].xml".to_owned(), content_types.into_bytes()),
        (
            "_rels/.rels".to_owned(),
            rels(&[("rId1", "officeDocument", "xl/workbook.xml")]).into_bytes(),
        ),
        ("docProps/app.xml".to_owned(), b"<Properties/>".to_vec()),
        ("xl/workbook.xml".to_owned(), workbook.into_bytes()),
        (
            "xl/_rels/workbook.xml.rels".to_owned(),
            rels(&[
                ("rId1", "worksheet", "worksheets/sheet1.xml"),
                ("rId2", "worksheet", "worksheets/sheet2.xml"),
                ("rId3", "styles", "styles.xml"),
                ("rId4", "sharedStrings", "sharedStrings.xml"),
                ("rId5", "calcChain", "calcChain.xml"),
            ])
            .into_bytes(),
        ),
        (
            "xl/styles.xml".to_owned(),
            format!("<styleSheet xmlns=\"{MAIN}\"><fonts count=\"1\"><font/></fonts></styleSheet>")
                .into_bytes(),
        ),
        (
            "xl/sharedStrings.xml".to_owned(),
            shared_strings().into_bytes(),
        ),
        (
            "xl/calcChain.xml".to_owned(),
            format!("<calcChain xmlns=\"{MAIN}\"><c r=\"G5\" i=\"1\"/></calcChain>").into_bytes(),
        ),
        (
            "xl/worksheets/sheet1.xml".to_owned(),
            sheet_one(options).into_bytes(),
        ),
        (
            "xl/worksheets/sheet2.xml".to_owned(),
            sheet_two().into_bytes(),
        ),
        (
            "xl/worksheets/_rels/sheet1.xml.rels".to_owned(),
            if options.table {
                rels(&[
                    ("rId1", "drawing", "../drawings/drawing1.xml"),
                    ("rId2", "table", "../tables/table1.xml"),
                ])
            } else {
                rels(&[("rId1", "drawing", "../drawings/drawing1.xml")])
            }
            .into_bytes(),
        ),
        (
            "xl/drawings/drawing1.xml".to_owned(),
            drawing(options.chart).into_bytes(),
        ),
        ("xl/media/image1.png".to_owned(), image()),
    ];
    if options.table {
        parts.push((
            "xl/tables/table1.xml".to_owned(),
            format!("<table xmlns=\"{MAIN}\" ref=\"A4:E5\"/>").into_bytes(),
        ));
    }
    parts
}

/// The template as a ZIP file; every second part is stored, the others deflated.
pub fn build(options: Options) -> Vec<u8> {
    write(&parts(options))
}

/// A ZIP file of `parts` with a fixed time.
pub fn write(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (i, (name, data)) in parts.iter().enumerate() {
        let method = if i % 2 == 0 {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        };
        let options = SimpleFileOptions::default()
            .compression_method(method)
            .last_modified_time(
                zip::DateTime::from_date_and_time(2024, 3, 5, 10, 20, 30).expect("time"),
            );
        writer.start_file(name.as_str(), options).expect("start");
        writer.write_all(data).expect("write");
    }
    writer.finish().expect("finish").into_inner()
}

/// The example template: a check sheet with the title, the characteristic rows and two result
/// columns.
pub fn example() -> Vec<u8> {
    build(Options::default())
}
