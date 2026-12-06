//! Reading a result file into a table of text cells (FR-MEA-04, A.4).
//!
//! Two kinds of file are read, told apart by their first bytes, not by the extension:
//!
//! - CSV or text: UTF-8 with or without a byte order mark, UTF-16 with one, or else Windows-1252
//!   (what German spreadsheet programs write as "CSV"). The delimiter is found from the first
//!   lines: semicolon, tab or comma, fields may be quoted (RFC 4180).
//! - A spreadsheet (`.xlsx`): the first sheet, with shared and inline strings. A number cell is
//!   read as the number the file stores, so its digits are the stored ones (`10` for a cell
//!   shown as `10.00`); formulas are read as their last result. No macros, no links, nothing is
//!   run, and a document type declaration is refused.
//!
//! A QIF document (FR-MEA-05, A.26) is told apart by its first character, `<`. It is read by
//! [`crate::qif`] into one row per measurement, so every kind of file reaches the same import
//! plan.
//!
//! What is in the table is decided by `dimo_core::result_import`; this module only reads.
//! Limits: [`MAX_FILE_BYTES`], [`MAX_ROWS`] rows and [`MAX_COLUMNS`] columns.

use std::io::Read;

use dimo_core::ResultTable;
use dimo_core::result_import::{MAX_COLUMNS, MAX_ROWS};

use crate::qif::{self, QifError, QifTargets};

/// Largest file read, as for tolerance tables.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Most bytes one part of a spreadsheet may unpack to; a larger one is refused (compression
/// bomb).
const MAX_PART_BYTES: u64 = 64 * 1024 * 1024;

/// Lines looked at to find the delimiter.
const DELIMITER_LINES: usize = 30;

/// Namespace of the relationship attributes in `workbook.xml`.
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// What kind of file was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// Delimited text, with the delimiter found.
    Text {
        /// The delimiter: `,`, `;` or a tab.
        delimiter: char,
        /// How the bytes were decoded.
        encoding: TextEncoding,
    },
    /// The first sheet of an `.xlsx` workbook.
    Spreadsheet,
    /// A QIF document: one row per measurement (characteristic, serial, value).
    Qif,
}

/// How the bytes of a text file were turned into text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    /// UTF-8, with or without a byte order mark.
    Utf8,
    /// UTF-16 with a byte order mark.
    Utf16,
    /// Not UTF-8: read as Windows-1252.
    Windows1252,
}

/// A file read into cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultFile {
    /// The cells.
    pub table: ResultTable,
    /// What kind of file it was.
    pub kind: FileKind,
}

/// Why a file cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResultFileError {
    /// Larger than [`MAX_FILE_BYTES`], or it unpacks to more than a spreadsheet may.
    #[error("the file is too large")]
    TooLarge,
    /// More rows than [`MAX_ROWS`].
    #[error("the file has more than {MAX_ROWS} rows")]
    TooManyRows,
    /// Neither text nor a spreadsheet: binary data.
    #[error("the file is not text and not a spreadsheet")]
    NotText,
    /// An old binary spreadsheet (`.xls`) or another format that is not read.
    #[error("this spreadsheet format is not supported, save it as .xlsx or CSV")]
    Unsupported,
    /// The spreadsheet is damaged or not what it says.
    #[error("the spreadsheet cannot be read: {0}")]
    Damaged(String),
    /// A QIF document that cannot be read.
    #[error("the QIF document cannot be read: {0}")]
    Qif(QifError),
}

/// Reads `bytes` as a result file. A QIF document is read without a project, so its
/// measurements are matched by item name only; see [`read_result_file_for`].
pub fn read_result_file(bytes: &[u8]) -> Result<ResultFile, ResultFileError> {
    read_result_file_for(bytes, &QifTargets::default())
}

/// Reads `bytes` as a result file; a QIF document is matched against `targets`, the
/// characteristics of the open project.
pub fn read_result_file_for(
    bytes: &[u8],
    targets: &QifTargets,
) -> Result<ResultFile, ResultFileError> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FILE_BYTES {
        return Err(ResultFileError::TooLarge);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return Ok(ResultFile {
            table: read_spreadsheet(bytes)?,
            kind: FileKind::Spreadsheet,
        });
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(ResultFileError::Unsupported);
    }
    if is_xml(bytes) {
        return Ok(ResultFile {
            table: read_qif(bytes, targets)?,
            kind: FileKind::Qif,
        });
    }
    let (text, encoding) = decode_text(bytes)?;
    let delimiter = find_delimiter(&text);
    Ok(ResultFile {
        table: read_delimited(&text, delimiter)?,
        kind: FileKind::Text {
            delimiter,
            encoding,
        },
    })
}

// ---------------------------------------------------------------------------------------------
// QIF

/// True if the first character after a byte order mark and white space is `<`.
fn is_xml(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    bytes
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| *b == b'<')
}

/// The text of an XML file: UTF-8, else Windows-1252 as for text files.
fn xml_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes
            .iter()
            .map(|&b| match b {
                0x80..=0x9F => CP1252_HIGH[usize::from(b - 0x80)],
                _ => char::from(b),
            })
            .collect(),
    }
}

fn read_qif(bytes: &[u8], targets: &QifTargets) -> Result<ResultTable, ResultFileError> {
    qif::read_results(&xml_text(bytes), targets).map_err(|e| match e {
        QifError::TooManyRows => ResultFileError::TooManyRows,
        other => ResultFileError::Qif(other),
    })
}

// ---------------------------------------------------------------------------------------------
// Text

/// Windows-1252 characters of the bytes 0x80 to 0x9F; the five undefined bytes stay controls.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

fn decode_text(bytes: &[u8]) -> Result<(String, TextEncoding), ResultFileError> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Ok((decode_utf16(rest, u16::from_le_bytes)?, TextEncoding::Utf16));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Ok((decode_utf16(rest, u16::from_be_bytes)?, TextEncoding::Utf16));
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if bytes.contains(&0) {
        return Err(ResultFileError::NotText);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((text.to_owned(), TextEncoding::Utf8));
    }
    let text = bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => CP1252_HIGH[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect();
    Ok((text, TextEncoding::Windows1252))
}

fn decode_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<String, ResultFileError> {
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| unit(*pair));
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .map_err(|_| ResultFileError::NotText)
}

/// The delimiter of delimited text: of semicolon, tab and comma the one that splits most of
/// the first lines into the same number of fields (outside quotes); comma if none does.
fn find_delimiter(text: &str) -> char {
    let candidates = [';', '\t', ','];
    let mut counts = [[0usize; DELIMITER_LINES]; 3];
    let (mut line, mut quoted) = (0usize, false);
    for ch in text.chars() {
        match ch {
            '"' => quoted = !quoted,
            '\n' if !quoted => {
                line += 1;
                if line == DELIMITER_LINES {
                    break;
                }
            }
            c if !quoted => {
                if let Some(k) = candidates.iter().position(|d| *d == c) {
                    counts[k][line] += 1;
                }
            }
            _ => {}
        }
    }
    // Score: how many lines have the most common non zero count, then that count.
    let score = |lines: &[usize; DELIMITER_LINES]| {
        let mut best = (0usize, 0usize);
        for &count in lines.iter().filter(|c| **c > 0) {
            let same = lines.iter().filter(|c| **c == count).count();
            best = best.max((same, count));
        }
        best
    };
    let mut chosen = (0usize, (0usize, 0usize));
    for (k, lines) in counts.iter().enumerate() {
        let s = score(lines);
        if s > chosen.1 {
            chosen = (k, s);
        }
    }
    if chosen.1 == (0, 0) {
        ','
    } else {
        candidates[chosen.0]
    }
}

fn read_delimited(text: &str, delimiter: char) -> Result<ResultTable, ResultFileError> {
    let delimiter = u8::try_from(delimiter).unwrap_or(b',');
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut rows: Vec<Vec<String>> = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| ResultFileError::Damaged(e.to_string()))?;
        if rows.len() >= MAX_ROWS {
            return Err(ResultFileError::TooManyRows);
        }
        rows.push(
            record
                .iter()
                .take(max_columns())
                .map(str::to_owned)
                .collect(),
        );
    }
    Ok(ResultTable::new(rows))
}

fn max_columns() -> usize {
    usize::try_from(MAX_COLUMNS).unwrap_or(usize::MAX)
}

// ---------------------------------------------------------------------------------------------
// Spreadsheet

fn damaged(what: impl std::fmt::Display) -> ResultFileError {
    ResultFileError::Damaged(what.to_string())
}

type Archive<'a> = zip::ZipArchive<std::io::Cursor<&'a [u8]>>;

/// The text of one part of the workbook, `None` if it is not there.
fn part(archive: &mut Archive<'_>, name: &str) -> Result<Option<String>, ResultFileError> {
    let file = match archive.by_name(name) {
        Ok(file) => file,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(damaged(e)),
    };
    let mut bytes = Vec::new();
    file.take(MAX_PART_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(damaged)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_PART_BYTES {
        return Err(ResultFileError::TooLarge);
    }
    String::from_utf8(bytes).map(Some).map_err(damaged)
}

fn parse_xml(text: &str) -> Result<roxmltree::Document<'_>, ResultFileError> {
    if qif::nested_too_deep(text) {
        return Err(damaged("the XML is nested too deeply"));
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: 8_000_000,
        ..roxmltree::ParsingOptions::default()
    };
    roxmltree::Document::parse_with_options(text, options).map_err(damaged)
}

/// The path of the first sheet in the archive.
fn first_sheet_path(archive: &mut Archive<'_>) -> Result<String, ResultFileError> {
    let fallback = || "xl/worksheets/sheet1.xml".to_owned();
    let Some(workbook) = part(archive, "xl/workbook.xml")? else {
        return Ok(fallback());
    };
    let workbook = parse_xml(&workbook)?;
    let relation_id = workbook
        .descendants()
        .find(|n| n.has_tag_name("sheet"))
        .and_then(|sheet| {
            sheet
                .attributes()
                .find(|a| a.name() == "id" && a.namespace() == Some(REL_NS))
                .map(|a| a.value().to_owned())
        });
    let Some(relation_id) = relation_id else {
        return Ok(fallback());
    };
    let Some(rels) = part(archive, "xl/_rels/workbook.xml.rels")? else {
        return Ok(fallback());
    };
    let rels = parse_xml(&rels)?;
    let target = rels
        .descendants()
        .find(|n| n.has_tag_name("Relationship") && n.attribute("Id") == Some(relation_id.as_str()))
        .and_then(|n| n.attribute("Target"));
    Ok(match target {
        Some(target) => match target.strip_prefix('/') {
            Some(absolute) => absolute.to_owned(),
            None => format!("xl/{target}"),
        },
        None => fallback(),
    })
}

/// The text of a `<si>` or `<is>` element: its `<t>` texts, rich text runs joined, phonetic
/// hints left out.
fn rich_text(node: roxmltree::Node<'_, '_>) -> String {
    let mut out = String::new();
    for child in node.children().filter(roxmltree::Node::is_element) {
        match child.tag_name().name() {
            "t" => out.push_str(child.text().unwrap_or("")),
            "r" => {
                for t in child.children().filter(|n| n.has_tag_name("t")) {
                    out.push_str(t.text().unwrap_or(""));
                }
            }
            _ => {}
        }
    }
    out
}

fn shared_strings(archive: &mut Archive<'_>) -> Result<Vec<String>, ResultFileError> {
    let Some(text) = part(archive, "xl/sharedStrings.xml")? else {
        return Ok(Vec::new());
    };
    let doc = parse_xml(&text)?;
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name("si"))
        .map(rich_text)
        .collect())
}

/// Zero based column of the letters of a cell reference (`B3` is 1), and its row (3).
fn cell_position(reference: &str) -> Option<(usize, usize)> {
    let letters = reference
        .bytes()
        .take_while(u8::is_ascii_alphabetic)
        .count();
    let (column, row) = reference.split_at(letters);
    if column.is_empty() || column.len() > 3 {
        return None;
    }
    let column = column.bytes().fold(0usize, |n, b| {
        n * 26 + usize::from(b.to_ascii_uppercase() - b'A' + 1)
    });
    Some((column - 1, row.parse::<usize>().ok()?.checked_sub(1)?))
}

fn read_spreadsheet(bytes: &[u8]) -> Result<ResultTable, ResultFileError> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(damaged)?;
    let sheet_path = first_sheet_path(&mut archive)?;
    let shared = shared_strings(&mut archive)?;
    let Some(sheet) = part(&mut archive, &sheet_path)? else {
        return Err(damaged("the workbook has no sheet"));
    };
    let doc = parse_xml(&sheet)?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut next_row = 0usize;
    for row in doc.descendants().filter(|n| n.has_tag_name("row")) {
        let row_index = row
            .attribute("r")
            .and_then(|r| r.parse::<usize>().ok())
            .and_then(|r| r.checked_sub(1))
            .unwrap_or(next_row);
        next_row = row_index + 1;
        if row_index >= MAX_ROWS {
            return Err(ResultFileError::TooManyRows);
        }
        let mut next_column = 0usize;
        for cell in row.children().filter(|n| n.has_tag_name("c")) {
            let column = cell
                .attribute("r")
                .and_then(cell_position)
                .map_or(next_column, |(column, _)| column);
            next_column = column + 1;
            if column >= max_columns() {
                continue;
            }
            let text = cell_text(cell, &shared);
            if text.is_empty() {
                continue;
            }
            if rows.len() <= row_index {
                rows.resize_with(row_index + 1, Vec::new);
            }
            let cells = &mut rows[row_index];
            if cells.len() <= column {
                cells.resize(column + 1, String::new());
            }
            cells[column] = text;
        }
    }
    Ok(ResultTable::new(rows))
}

/// The text of one `<c>` element by its type.
fn cell_text(cell: roxmltree::Node<'_, '_>, shared: &[String]) -> String {
    let value = || {
        cell.children()
            .find(|n| n.has_tag_name("v"))
            .and_then(|n| n.text())
            .unwrap_or("")
            .trim()
    };
    match cell.attribute("t") {
        Some("s") => value()
            .parse::<usize>()
            .ok()
            .and_then(|i| shared.get(i))
            .cloned()
            .unwrap_or_default(),
        Some("inlineStr") => cell
            .children()
            .find(|n| n.has_tag_name("is"))
            .map(rich_text)
            .unwrap_or_default(),
        Some("b") => match value() {
            "1" => "TRUE".to_owned(),
            "0" => "FALSE".to_owned(),
            other => other.to_owned(),
        },
        Some("e") => String::new(),
        _ => value().to_owned(),
    }
}
