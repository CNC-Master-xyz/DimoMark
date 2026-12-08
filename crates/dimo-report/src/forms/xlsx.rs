//! The form documents as XLSX workbooks (FR-EXP-02, FR-EXP-03, D-31, FR-EXP-11).
//!
//! [`render_form_xlsx`] writes the same [`FormModel`] as the PDF templates, with the words of the
//! label file of the template set, built in code like the check sheet and inspection report
//! workbooks (`crate::xlsx`):
//!
//! - First article inspection: one sheet per form. Forms 1 and 2 list their fields as label and
//!   value lines with empty tables for the entries made by hand; form 3 is a table with one row
//!   per characteristic, one sheet per part (one empty sheet without parts).
//! - Initial sample report: a cover sheet (supplier, customer, part, reason for submission,
//!   results by test area, customer decision, signatures) and a sheet with the dimensional
//!   results of every sample.
//!
//! The fields of the first article forms and their numbers in brackets follow the public
//! standard for first article inspection (AS9102 / EN 9102, an allowed source of the clean room
//! policy), written from memory and not yet checked against its text. Layout and wording are
//! DimoMark's own. Values
//! are number cells with the typed decimals and verdict marks, as in the inspection report
//! workbook. Every
//! sheet prints on A4 landscape, one page wide, with its table header repeated and page numbers
//! in the header. Constant document properties and ZIP times give identical bytes for equal
//! models (rule 11).

use std::fmt::Write as _;

use dimo_core::Language;
use rust_xlsxwriter::{
    DocProperties, ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook, Worksheet,
};

use super::{FormKind, FormModel, FormRow};
use crate::model::{Cell, CellType, CellVerdict, GroupVerdict, Row};
use crate::xlsx::{
    FILL_FAIL, FILL_HEAD, FILL_NOT_EVALUATED, FILL_OPEN, FILL_PASS, Labels, MARK_FAIL,
    MARK_NOT_EVALUATED, MARK_OPEN, MARK_PASS, bordered, cut, escape, join, sheet_name,
    write_decimal,
};
use crate::{ReportError, TemplateSet};

/// Empty table rows for entries made by hand.
const BLANK_ROWS: u32 = 4;

/// Writes `model` as an XLSX workbook with the words of `template`'s label file.
///
/// Same model and template give byte identical output (FR-EXP-11).
pub fn render_form_xlsx(template: &TemplateSet, model: &FormModel) -> Result<Vec<u8>, ReportError> {
    let labels = Labels::load(template, model.language)?;
    let writer = Writer {
        model,
        labels: &labels,
    };
    let mut workbook = Workbook::new();
    let title = match model.document {
        FormKind::FirstArticle => labels.nested("fai", "title")?,
        FormKind::InitialSample => labels.nested("isr", "title")?,
    };
    let doc_title = join(" ", [title, model.header.part_number.as_str()]);
    let properties = DocProperties::new()
        .set_title(doc_title)
        .set_author("DimoMark")
        .set_creation_datetime(&ExcelDateTime::from_ymd(2000, 1, 1)?);
    workbook.set_properties(&properties);
    match model.document {
        FormKind::FirstArticle => writer.first_article(&mut workbook, title)?,
        FormKind::InitialSample => writer.initial_sample(&mut workbook, title)?,
    }
    let mut bytes = workbook.save_to_buffer()?;
    // FR-EXP-11, NFR-PORT-03: the ZIP host system would otherwise depend on the platform.
    dimo_core::zip_host::set_unix_host(&mut bytes)?;
    Ok(bytes)
}

fn bold() -> Format {
    Format::new().set_bold()
}

fn head() -> Format {
    Format::new()
        .set_bold()
        .set_text_wrap()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_border(FormatBorder::Thin)
        .set_background_color(FILL_HEAD)
}

fn text_cell() -> Format {
    bordered().set_text_wrap()
}

/// A label with its field number in brackets, or the label alone for `n` empty.
fn numbered(n: &str, label: &str) -> String {
    if n.is_empty() {
        label.to_owned()
    } else {
        format!("({n}) {label}")
    }
}

struct Writer<'a> {
    model: &'a FormModel,
    labels: &'a Labels,
}

impl Writer<'_> {
    fn fai(&self, key: &str) -> Result<&str, ReportError> {
        self.labels.nested("fai", key)
    }

    fn isr(&self, key: &str) -> Result<&str, ReportError> {
        self.labels.nested("isr", key)
    }

    fn language(&self) -> Language {
        self.model.language
    }

    /// Serial numbers of all samples, comma separated.
    fn serials(&self) -> String {
        join(", ", self.model.samples.iter().map(|s| s.serial.as_str()))
    }

    /// Title, document name and the form heading; returns the next free row.
    fn title_rows(
        &self,
        sheet: &mut Worksheet,
        title: &str,
        heading: &str,
    ) -> Result<u32, ReportError> {
        sheet.write_string_with_format(0, 0, title, &bold().set_font_size(14.0))?;
        if !self.model.header.company.is_empty() {
            sheet.write_string_with_format(1, 0, &self.model.header.company, &bold())?;
        }
        sheet.write_string_with_format(2, 0, heading, &bold().set_font_size(11.0))?;
        Ok(4)
    }

    /// Label and value lines; returns the next free row.
    fn field_lines(
        sheet: &mut Worksheet,
        mut row: u32,
        lines: &[(&str, &str, &str)],
    ) -> Result<u32, ReportError> {
        for (n, label, value) in lines {
            sheet.write_string_with_format(row, 0, numbered(n, label), &bold())?;
            sheet.merge_range(row, 1, row, 3, value, &text_cell())?;
            row += 1;
        }
        Ok(row + 1)
    }

    /// A table head and `rows` empty bordered rows; returns the next free row.
    fn blank_table(
        sheet: &mut Worksheet,
        mut row: u32,
        heads: &[String],
        rows: u32,
    ) -> Result<u32, ReportError> {
        for (col, text) in (0u16..).zip(heads) {
            sheet.write_string_with_format(row, col, text, &head())?;
        }
        sheet.set_row_height(row, 30.0)?;
        row += 1;
        for _ in 0..rows {
            for col in (0u16..).take(heads.len()) {
                sheet.write_blank(row, col, &bordered())?;
            }
            sheet.set_row_height(row, 20.0)?;
            row += 1;
        }
        Ok(row + 1)
    }

    /// Fields 1 to 4 of every first article form.
    fn id_lines(&self, sheet: &mut Worksheet, row: u32, serial: &str) -> Result<u32, ReportError> {
        let h = &self.model.header;
        Self::field_lines(
            sheet,
            row,
            &[
                ("1", self.fai("part_number")?, &h.part_number),
                ("2", self.fai("part_name")?, &h.part_name),
                ("3", self.fai("serial_number")?, serial),
                ("4", self.fai("report_number")?, &h.report_number),
            ],
        )
    }

    /// Signature lines: label, name, date and an empty signature cell; returns the next row.
    fn signature_lines(
        &self,
        sheet: &mut Worksheet,
        mut row: u32,
        lines: &[(String, &str, &str)],
    ) -> Result<u32, ReportError> {
        let labels = self.labels;
        sheet.write_string_with_format(row, 1, labels.get("name")?, &head())?;
        sheet.write_string_with_format(row, 2, labels.get("date")?, &head())?;
        sheet.write_string_with_format(row, 3, labels.get("signature")?, &head())?;
        row += 1;
        let boxed = bordered().set_text_wrap();
        for (label, name, date) in lines {
            sheet.write_string_with_format(row, 0, label, &bold().set_text_wrap())?;
            sheet.write_string_with_format(row, 1, *name, &boxed)?;
            sheet.write_string_with_format(row, 2, *date, &boxed)?;
            sheet.write_blank(row, 3, &boxed)?;
            sheet.set_row_height(row, 30.0)?;
            row += 1;
        }
        Ok(row + 1)
    }

    /// Page setup: A4 landscape, one page wide, header rows repeated, title and page numbers in
    /// the page header, drawing in the footer.
    fn print_setup(
        &self,
        sheet: &mut Worksheet,
        title: &str,
        repeat: Option<(u32, u32)>,
    ) -> Result<(), ReportError> {
        let labels = self.labels;
        let h = &self.model.header;
        sheet.set_landscape();
        sheet.set_paper_size(9); // A4
        sheet.set_print_fit_to_pages(1, 0);
        if let Some((first, last)) = repeat {
            sheet.set_repeat_rows(first, last)?;
        }
        let page = format!(
            "{} &P {} &N",
            escape(labels.get("page")?),
            escape(labels.get("of")?)
        );
        sheet.set_header(format!(
            "&L&B{}&B\n{}&C&B{}&B&R{}\n{page}",
            cut(&join(" ", [&h.company, &h.part_number, &h.part_name])),
            cut(&join(" ", [labels.get("customer")?, &h.customer])),
            cut(title),
            cut(&join(" ", [&h.report_number, &h.report_date])),
        ));
        sheet.set_footer(format!(
            "&L{}",
            cut(&join(
                " ",
                [
                    h.drawing_file.as_str(),
                    labels.get("revision")?,
                    h.revision.as_str(),
                    labels.get("sha256")?,
                    h.sha256_short.as_str(),
                ],
            ))
        ));
        Ok(())
    }

    /// The layout note under each form.
    fn note(&self, sheet: &mut Worksheet, row: u32) -> Result<u32, ReportError> {
        let note = self.labels.nested("forms", "layout_note")?;
        sheet.write_string(row, 0, note)?;
        Ok(row + 1)
    }

    fn first_article(&self, workbook: &mut Workbook, title: &str) -> Result<(), ReportError> {
        self.form1(workbook.add_worksheet(), title)?;
        self.form2(workbook.add_worksheet(), title)?;
        let samples = &self.model.samples;
        if samples.is_empty() {
            let name = self.fai("sheet3")?.to_owned();
            self.form3(workbook.add_worksheet(), title, &name, None)?;
        }
        for index in 0..samples.len() {
            let base = self.fai("sheet3")?;
            let name = if samples.len() == 1 {
                base.to_owned()
            } else {
                format!("{base} ({})", index + 1)
            };
            self.form3(workbook.add_worksheet(), title, &name, Some(index))?;
        }
        Ok(())
    }

    fn form1(&self, sheet: &mut Worksheet, title: &str) -> Result<(), ReportError> {
        let h = &self.model.header;
        sheet.set_name(sheet_name(self.fai("sheet1")?))?;
        for (col, width) in [(0, 42.0), (1, 30.0), (2, 22.0), (3, 30.0)] {
            sheet.set_column_width(col, width)?;
        }
        let mut row = self.title_rows(sheet, title, self.fai("form1")?)?;
        row = self.id_lines(sheet, row, &self.serials())?;
        let detail = join(" / ", [self.fai("detail")?, self.fai("assembly")?]);
        let full = join(" / ", [self.fai("full")?, self.fai("partial")?]);
        row = Self::field_lines(
            sheet,
            row,
            &[
                ("5", self.fai("part_revision")?, ""),
                ("6", self.fai("drawing_number")?, &self.model.drawing.number),
                ("7", self.fai("drawing_revision")?, &h.revision),
                ("8", self.fai("additional_changes")?, ""),
                ("9", self.fai("process_reference")?, ""),
                ("10", self.fai("organization")?, &h.company),
                ("11", self.fai("supplier_code")?, ""),
                ("12", self.fai("purchase_order")?, &h.order_reference),
                (
                    "13",
                    &format!("{} ({detail})", self.fai("detail_assembly")?),
                    "",
                ),
                ("14", &format!("{} ({full})", self.fai("full_partial")?), ""),
                ("", self.fai("baseline")?, ""),
                ("", self.fai("reason")?, ""),
            ],
        )?;
        sheet.write_string_with_format(row, 0, self.fai("index")?, &bold())?;
        row += 1;
        let heads = [
            numbered("15", self.fai("part_number")?),
            numbered("16", self.fai("part_name")?),
            numbered("17", self.fai("part_type")?),
            numbered("18", self.fai("report_number")?),
        ];
        row = Self::blank_table(sheet, row, &heads, BLANK_ROWS - 1)?;
        let sigs = &self.model.signatures;
        let date = self.labels.get("date")?;
        row = self.signature_lines(
            sheet,
            row,
            &[
                (
                    format!("(19) {}, (20) {date}", self.fai("accounted")?),
                    &sigs.inspected_by.name,
                    &sigs.inspected_by.date,
                ),
                (
                    format!("(21) {}, (22) {date}", self.fai("reviewed_by")?),
                    &sigs.approved_by.name,
                    &sigs.approved_by.date,
                ),
                (
                    format!("(23) {}, (24) {date}", self.fai("customer_approval")?),
                    "",
                    "",
                ),
            ],
        )?;
        self.note(sheet, row)?;
        self.print_setup(sheet, title, None)
    }

    fn form2(&self, sheet: &mut Worksheet, title: &str) -> Result<(), ReportError> {
        sheet.set_name(sheet_name(self.fai("sheet2")?))?;
        for (col, width) in [
            (0, 42.0),
            (1, 30.0),
            (2, 22.0),
            (3, 30.0),
            (4, 22.0),
            (5, 26.0),
        ] {
            sheet.set_column_width(col, width)?;
        }
        let mut row = self.title_rows(sheet, title, self.fai("form2")?)?;
        row = self.id_lines(sheet, row, &self.serials())?;
        let heads = [
            numbered("5", self.fai("material_process")?),
            numbered("6", self.fai("specification")?),
            numbered("7", self.fai("code")?),
            numbered("8", self.fai("special_supplier")?),
            numbered("9", self.fai("customer_verified")?),
            numbered("10", self.fai("certificate")?),
        ];
        let first_line = row + 1;
        row = Self::blank_table(sheet, row, &heads, BLANK_ROWS + 2)?;
        // The material from the title block is the first line.
        sheet.write_string_with_format(first_line, 0, &self.model.drawing.material, &bordered())?;
        let heads = [
            numbered("11", self.fai("functional_test")?),
            numbered("12", self.fai("acceptance_report")?),
        ];
        row = Self::blank_table(sheet, row, &heads, BLANK_ROWS - 1)?;
        let sigs = &self.model.signatures;
        row = Self::field_lines(
            sheet,
            row,
            &[
                ("13", self.fai("comments")?, ""),
                ("14", self.fai("prepared_by")?, &sigs.inspected_by.name),
                ("15", self.labels.get("date")?, &sigs.inspected_by.date),
            ],
        )?;
        self.note(sheet, row)?;
        self.print_setup(sheet, title, None)
    }

    fn form3(
        &self,
        sheet: &mut Worksheet,
        title: &str,
        name: &str,
        sample: Option<usize>,
    ) -> Result<(), ReportError> {
        let labels = self.labels;
        sheet.set_name(sheet_name(name))?;
        for (col, width) in [
            (0, 9.0),
            (1, 12.0),
            (2, 14.0),
            (3, 34.0),
            (4, 11.0),
            (5, 11.0),
            (6, 11.0),
            (7, 6.0),
            (8, 13.0),
            (9, 20.0),
            (10, 14.0),
            (11, 14.0),
            (12, 26.0),
        ] {
            sheet.set_column_width(col, width)?;
        }
        let mut row = self.title_rows(sheet, title, self.fai("form3")?)?;
        let serial = sample
            .and_then(|i| self.model.samples.get(i))
            .map_or("", |s| s.serial.as_str());
        row = self.id_lines(sheet, row, serial)?;
        let heads = [
            numbered("5", self.fai("char_number")?),
            numbered("6", self.fai("location")?),
            numbered("7", self.fai("designator")?),
            numbered("8", self.fai("requirement")?),
            labels.get("nominal")?.to_owned(),
            labels.get("lower_limit")?.to_owned(),
            labels.get("upper_limit")?.to_owned(),
            labels.get("unit")?.to_owned(),
            numbered("9", self.fai("results")?),
            labels.get("method")?.to_owned(),
            numbered("10", self.fai("tooling")?),
            numbered("11", self.fai("nonconformance")?),
            numbered("12", self.fai("additional")?),
        ];
        let head_row = row;
        for (col, text) in (0u16..).zip(&heads) {
            sheet.write_string_with_format(row, col, text, &head())?;
        }
        sheet.set_row_height(row, 32.0)?;
        row += 1;
        for r in &self.model.rows {
            self.form3_row(sheet, row, r, sample)?;
            row += 1;
        }
        row += 1;
        if self.model.rows.is_empty() {
            sheet.write_string(row, 3, labels.get("no_rows")?)?;
            row += 1;
        }
        if sample.is_none() {
            sheet.write_string(row, 3, self.fai("no_samples")?)?;
            row += 1;
        }
        row = self.notes(sheet, row)?;
        let sigs = &self.model.signatures;
        row = Self::field_lines(
            sheet,
            row + 1,
            &[
                ("13", self.fai("prepared_by")?, &sigs.inspected_by.name),
                ("14", labels.get("date")?, &sigs.inspected_by.date),
            ],
        )?;
        self.note(sheet, row)?;
        sheet.set_freeze_panes(head_row + 1, 1)?;
        self.print_setup(sheet, title, Some((head_row, head_row)))
    }

    fn form3_row(
        &self,
        sheet: &mut Worksheet,
        row: u32,
        r: &FormRow,
        sample: Option<usize>,
    ) -> Result<(), ReportError> {
        let labels = self.labels;
        let text = text_cell();
        let data = &r.row;
        sheet.write_string_with_format(row, 0, &data.number, &text.clone().set_bold())?;
        sheet.write_string_with_format(row, 1, location(self.labels, r)?, &text)?;
        let designator = labels.nested("classifications", classification_code(data))?;
        sheet.write_string_with_format(row, 2, designator, &text)?;
        sheet.write_string_with_format(row, 3, requirement(labels, data)?, &text)?;
        self.limits(sheet, row, 4, data)?;
        let cell = sample.and_then(|i| data.cells.get(i));
        match cell {
            Some(cell) => self.result(sheet, row, 8, cell)?,
            None => {
                sheet.write_blank(row, 8, &bordered())?;
            }
        }
        sheet.write_string_with_format(row, 9, join(" / ", [&data.method, &data.gauge]), &text)?;
        sheet.write_blank(row, 10, &bordered())?;
        sheet.write_blank(row, 11, &bordered())?;
        sheet.write_string_with_format(row, 12, cell.map_or("", |c| c.comment.as_str()), &text)?;
        Ok(())
    }

    /// Nominal, lower and upper limit as number cells from `col`, then the unit.
    fn limits(
        &self,
        sheet: &mut Worksheet,
        row: u32,
        col: u16,
        data: &Row,
    ) -> Result<(), ReportError> {
        for (offset, value) in [&data.nominal, &data.lower_limit, &data.upper_limit]
            .into_iter()
            .enumerate()
        {
            let at = col + u16::try_from(offset).unwrap_or(0);
            write_decimal(sheet, row, at, value, &bordered(), None, self.language())?;
        }
        sheet.write_string_with_format(row, col + 3, &data.unit, &text_cell())?;
        Ok(())
    }

    /// A result cell with its verdict mark and fill, as in the inspection report workbook.
    fn result(
        &self,
        sheet: &mut Worksheet,
        row: u32,
        col: u16,
        cell: &Cell,
    ) -> Result<(), ReportError> {
        let (mark, fill, is_fail) = match cell.verdict {
            CellVerdict::Pass => (MARK_PASS, Some(FILL_PASS), false),
            CellVerdict::Fail => (MARK_FAIL, Some(FILL_FAIL), true),
            CellVerdict::NotEvaluated => (MARK_NOT_EVALUATED, Some(FILL_NOT_EVALUATED), false),
            CellVerdict::Missing => ("", None, false),
        };
        let mut format = bordered().set_align(FormatAlign::Right);
        if let Some(fill) = fill {
            format = format.set_background_color(fill);
        }
        if is_fail {
            format = format.set_bold().set_border(FormatBorder::Medium);
        }
        match cell.cell_type {
            CellType::None => {
                sheet.write_blank(row, col, &format)?;
            }
            CellType::Variable => {
                write_decimal(
                    sheet,
                    row,
                    col,
                    &cell.value,
                    &format,
                    Some(mark),
                    self.language(),
                )?;
            }
            CellType::Attribute => {
                let key = if cell.value == "ok" { "ok" } else { "not_ok" };
                let label = self.labels.nested("attributes", key)?;
                sheet.write_string_with_format(row, col, join(" ", [mark, label]), &format)?;
            }
        }
        Ok(())
    }

    /// Text and format of a group verdict: mark, label and fill.
    fn group_verdict(&self, verdict: GroupVerdict) -> Result<(String, Format), ReportError> {
        let (mark, key, fill) = match verdict {
            GroupVerdict::Pass => (MARK_PASS, "pass", FILL_PASS),
            GroupVerdict::Fail => (MARK_FAIL, "fail", FILL_FAIL),
            GroupVerdict::Open => (MARK_OPEN, "open", FILL_OPEN),
        };
        let mut format = bordered()
            .set_align(FormatAlign::Center)
            .set_background_color(fill)
            .set_bold();
        if verdict == GroupVerdict::Fail {
            format = format.set_border(FormatBorder::Medium);
        }
        Ok((self.labels.marked(mark, key)?, format))
    }

    /// Draft and open notes and the marks legend; returns the next free row.
    fn notes(&self, sheet: &mut Worksheet, mut row: u32) -> Result<u32, ReportError> {
        let labels = self.labels;
        let flags = &self.model.flags;
        if flags.draft_limits {
            sheet.write_string(row, 3, format!("* {}", labels.get("draft_note")?))?;
            row += 1;
        }
        if flags.open_results {
            sheet.write_string(row, 3, labels.get("open_note")?)?;
            row += 1;
        }
        let mut legend = String::new();
        for (mark, key) in [
            (MARK_PASS, "pass"),
            (MARK_FAIL, "fail"),
            (MARK_NOT_EVALUATED, "not_evaluated"),
            (MARK_OPEN, "open"),
        ] {
            let _ = write!(legend, "{mark} {}   ", labels.verdict(key)?);
        }
        legend.push_str(labels.get("missing_mark")?);
        sheet.write_string_with_format(row, 2, labels.get("marks")?, &bold())?;
        sheet.write_string(row, 3, &legend)?;
        row += 1;
        if !self.model.remarks.is_empty() {
            sheet.write_string_with_format(row, 2, labels.get("remarks")?, &bold())?;
            let wrap = Format::new().set_text_wrap().set_align(FormatAlign::Top);
            sheet.write_string_with_format(row, 3, &self.model.remarks, &wrap)?;
            let lines = u32::try_from(self.model.remarks.lines().count().max(1)).unwrap_or(1);
            sheet.set_row_height(row, 15.0 * f64::from(lines))?;
            row += 1;
        }
        Ok(row)
    }

    fn initial_sample(&self, workbook: &mut Workbook, title: &str) -> Result<(), ReportError> {
        self.cover(workbook.add_worksheet(), title)?;
        self.dimensional(workbook.add_worksheet(), title)
    }

    fn cover(&self, sheet: &mut Worksheet, title: &str) -> Result<(), ReportError> {
        let labels = self.labels;
        let h = &self.model.header;
        let d = &self.model.drawing;
        sheet.set_name(sheet_name(self.isr("sheet_cover")?))?;
        for (col, width) in [(0, 36.0), (1, 30.0), (2, 22.0), (3, 34.0)] {
            sheet.set_column_width(col, width)?;
        }
        let mut row = self.title_rows(sheet, title, self.isr("sheet_cover")?)?;
        let supplier = self.isr("supplier")?;
        let customer = self.isr("customer")?;
        let quantity = &self.model.summary.samples;
        let serials = self.serials();
        let lines: [(String, &str); 17] = [
            (
                format!("{supplier}: {}", self.isr("supplier_name")?),
                &h.company,
            ),
            (format!("{supplier}: {}", self.isr("supplier_code")?), ""),
            (
                format!("{customer}: {}", self.isr("customer_name")?),
                &h.customer,
            ),
            (format!("{customer}: {}", self.isr("plant")?), ""),
            (self.isr("part_number")?.to_owned(), &h.part_number),
            (self.isr("part_name")?.to_owned(), &h.part_name),
            (self.isr("drawing_number")?.to_owned(), &d.number),
            (self.isr("drawing_revision")?.to_owned(), &h.revision),
            (labels.get("drawing")?.to_owned(), &h.drawing_file),
            (self.isr("material")?.to_owned(), &d.material),
            (
                self.isr("general_tolerance")?.to_owned(),
                &d.general_tolerance,
            ),
            (self.isr("order")?.to_owned(), &h.order_reference),
            (self.isr("delivery_note")?.to_owned(), ""),
            (self.isr("weight")?.to_owned(), ""),
            (self.isr("report_number")?.to_owned(), &h.report_number),
            (labels.get("report_date")?.to_owned(), &h.report_date),
            (self.isr("quantity")?.to_owned(), quantity),
        ];
        let mut all: Vec<(&str, &str, &str)> = lines
            .iter()
            .map(|(label, value)| ("", label.as_str(), *value))
            .collect();
        let serials_label = self.isr("serials")?;
        all.push(("", serials_label, &serials));
        row = Self::field_lines(sheet, row, &all)?;
        row = self.cover_checks(sheet, row)?;

        if !self.model.remarks.is_empty() {
            sheet.write_string_with_format(row, 0, labels.get("remarks")?, &bold())?;
            let wrap = Format::new().set_text_wrap().set_align(FormatAlign::Top);
            sheet.merge_range(row, 1, row, 3, &self.model.remarks, &wrap)?;
            let lines = u32::try_from(self.model.remarks.lines().count().max(1)).unwrap_or(1);
            sheet.set_row_height(row, 15.0 * f64::from(lines))?;
            row += 2;
        }

        let sigs = &self.model.signatures;
        row = self.signature_lines(
            sheet,
            row,
            &[
                (
                    format!("{supplier}: {}", labels.get("inspected_by")?),
                    &sigs.inspected_by.name,
                    &sigs.inspected_by.date,
                ),
                (
                    format!("{supplier}: {}", labels.get("approved_by")?),
                    &sigs.approved_by.name,
                    &sigs.approved_by.date,
                ),
                (format!("{customer}: {}", self.isr("decided_by")?), "", ""),
            ],
        )?;
        self.note(sheet, row)?;
        self.print_setup(sheet, title, None)
    }

    /// Reason for submission, results by test area and the customer decision of the cover
    /// sheet; returns the next free row.
    fn cover_checks(&self, sheet: &mut Worksheet, mut row: u32) -> Result<u32, ReportError> {
        let labels = self.labels;
        // Reason for submission: an empty box to tick in front of each reason.
        sheet.write_string_with_format(row, 0, self.isr("reason")?, &bold())?;
        row += 1;
        for key in [
            "new_part",
            "product_change",
            "process_change",
            "supplier_change",
            "tool",
            "interruption",
            "other",
        ] {
            sheet.write_blank(row, 0, &bordered())?;
            sheet.write_string(row, 1, labels_nested2(labels, "isr", "reasons", key)?)?;
            row += 1;
        }
        row += 1;

        // Results by test area.
        sheet.write_string_with_format(row, 0, self.isr("results")?, &bold())?;
        row += 1;
        for (col, key) in (0u16..).zip(["area", "supplier_result", "customer_result"]) {
            sheet.write_string_with_format(row, col, self.isr(key)?, &head())?;
        }
        sheet.write_string_with_format(row, 3, labels.get("comment")?, &head())?;
        row += 1;
        for key in [
            "dimensions",
            "material",
            "function",
            "appearance",
            "reliability",
            "process",
            "documents",
        ] {
            let area = labels_nested2(labels, "isr", "areas", key)?;
            sheet.write_string_with_format(row, 0, area, &text_cell().set_bold())?;
            if key == "dimensions" {
                let (text, format) = self.group_verdict(self.model.summary.verdict)?;
                sheet.write_string_with_format(row, 1, &text, &format)?;
                sheet.write_string_with_format(row, 3, self.isr("see_results")?, &text_cell())?;
            } else {
                sheet.write_blank(row, 1, &bordered())?;
                sheet.write_blank(row, 3, &bordered())?;
            }
            sheet.write_blank(row, 2, &bordered())?;
            row += 1;
        }
        if self.model.flags.open_results {
            sheet.write_string(row, 1, labels.get("open_note")?)?;
            row += 1;
        }
        row += 1;

        // Customer decision.
        sheet.write_string_with_format(row, 0, self.isr("decision")?, &bold())?;
        row += 1;
        for key in ["approved", "conditional", "rejected"] {
            sheet.write_blank(row, 0, &bordered())?;
            sheet.write_string(row, 1, self.isr(key)?)?;
            row += 1;
        }
        Ok(row + 1)
    }

    fn dimensional(&self, sheet: &mut Worksheet, title: &str) -> Result<(), ReportError> {
        let labels = self.labels;
        let model = self.model;
        sheet.set_name(sheet_name(self.isr("sheet_results")?))?;
        let samples = &model.samples;
        let first_sample: u16 = 8;
        let count = u16::try_from(samples.len()).unwrap_or(u16::MAX - first_sample - 2);
        let verdict_col = first_sample + count;
        let customer_col = verdict_col + 1;
        for (col, width) in [
            (0, 6.0),
            (1, 34.0),
            (2, 11.0),
            (3, 11.0),
            (4, 11.0),
            (5, 6.0),
            (6, 16.0),
            (7, 20.0),
        ] {
            sheet.set_column_width(col, width)?;
        }
        for col in first_sample..verdict_col {
            sheet.set_column_width(col, 12.0)?;
        }
        sheet.set_column_width(verdict_col, 14.0)?;
        sheet.set_column_width(customer_col, 20.0)?;
        let mut row = self.title_rows(sheet, title, self.isr("dimensional")?)?;
        let head_row = row;
        for (col, key) in (0u16..).zip([
            "number",
            "requirement",
            "nominal",
            "lower_limit",
            "upper_limit",
            "unit",
            "rule",
            "method",
        ]) {
            sheet.write_string_with_format(row, col, labels.get(key)?, &head())?;
        }
        for (col, sample) in (first_sample..).zip(samples) {
            let text = join(
                "\n",
                [
                    format!("{} {}", labels.get("part")?, sample.index),
                    sample.serial.clone(),
                ],
            );
            sheet.write_string_with_format(row, col, &text, &head())?;
        }
        sheet.write_string_with_format(row, verdict_col, labels.get("result")?, &head())?;
        sheet.write_string_with_format(row, customer_col, self.isr("customer_remark")?, &head())?;
        sheet.set_row_height(row, 32.0)?;
        row += 1;
        let text = text_cell();
        for r in &model.rows {
            let data = &r.row;
            sheet.write_string_with_format(row, 0, &data.number, &text.clone().set_bold())?;
            sheet.write_string_with_format(row, 1, &data.requirement, &text)?;
            self.limits(sheet, row, 2, data)?;
            sheet.write_string_with_format(row, 6, rule(labels, data)?, &text)?;
            sheet.write_string_with_format(
                row,
                7,
                join(" / ", [&data.method, &data.gauge]),
                &text,
            )?;
            for (col, cell) in (first_sample..).zip(&data.cells) {
                self.result(sheet, row, col, cell)?;
            }
            let (verdict, format) = self.group_verdict(data.verdict)?;
            sheet.write_string_with_format(row, verdict_col, &verdict, &format)?;
            sheet.write_blank(row, customer_col, &bordered())?;
            row += 1;
        }
        row += 1;
        if model.rows.is_empty() {
            sheet.write_string(row, 1, labels.get("no_rows")?)?;
            row += 1;
        }
        let row = self.notes(sheet, row)?;
        self.note(sheet, row + 1)?;
        sheet.set_freeze_panes(head_row + 1, 2)?;
        self.print_setup(sheet, title, Some((head_row, head_row)))
    }
}

/// A label of a table nested two levels deep, such as `isr.reasons.tool`.
fn labels_nested2<'a>(
    labels: &'a Labels,
    table: &str,
    inner: &str,
    key: &str,
) -> Result<&'a str, ReportError> {
    labels
        .table
        .get(table)
        .and_then(toml::Value::as_table)
        .and_then(|t| t.get(inner))
        .and_then(toml::Value::as_table)
        .and_then(|t| t.get(key))
        .and_then(toml::Value::as_str)
        .ok_or_else(|| labels.missing(&format!("{table}.{inner}.{key}")))
}

/// The code of the classification of a row, as in the data (`none` if not classified).
fn classification_code(row: &Row) -> &'static str {
    use dimo_core::Classification as C;
    match row.classification {
        C::Critical => "critical",
        C::Major => "major",
        C::Minor => "minor",
        C::Key => "key",
        C::None => "none",
    }
}

/// Sheet and zone of a row, such as `Sheet 1, B3`.
fn location(labels: &Labels, r: &FormRow) -> Result<String, ReportError> {
    let sheet = if r.sheet.is_empty() {
        String::new()
    } else {
        format!("{} {}", labels.nested("forms", "sheet")?, r.sheet)
    };
    Ok(join(", ", [sheet.as_str(), r.zone.as_str()]))
}

/// Rule label with its detail and the draft marker.
fn rule(labels: &Labels, row: &Row) -> Result<String, ReportError> {
    let mut text = match row.rule {
        Some(code) => join(
            " ",
            [labels.nested("rules", &code.code())?, &row.rule_detail],
        ),
        None => String::new(),
    };
    if row.draft {
        text.push('*');
    }
    Ok(text)
}

/// Requirement text with the rule on a second line.
fn requirement(labels: &Labels, row: &Row) -> Result<String, ReportError> {
    Ok(join("\n", [row.requirement.clone(), rule(labels, row)?]))
}
