//! Spreadsheet templates with placeholders (FR-EXP-05, D-31).
//!
//! The user keeps a workbook of their own (`.xlsx`) with placeholders such as `{{part_number}}`
//! in cells. [`Template::open`] reads it and lists the placeholders it finds and the problems
//! ([`Template::scan`]); [`Template::fill`] writes a copy with the values of a project.
//!
//! - A placeholder is `{{name}}` in the text of a cell or in a page header or footer. The names
//!   are in [`catalogue`]. A cell that holds only a number placeholder gets a number cell with
//!   the exact digits (rule 5); every other cell gets text.
//! - A row with characteristic placeholders (`{{c.nominal}}`) is written once per characteristic
//!   in the numbering order of the reports, and the rows below move down. Directly following rows
//!   with such placeholders are repeated together. Without characteristics the row stays once,
//!   empty.
//! - Everything else is kept: parts that need no change are copied without unpacking, the
//!   changed sheets keep every byte outside the cells that were changed. Formulas, merged cells,
//!   conditional formats, validations, the print area and the anchors of pictures move with the
//!   rows. What cannot be moved (tables, comments, charts, form controls) is reported as a
//!   [`Problem`] that blocks the export.
//! - Placeholders this version does not know stay as they are and are reported
//!   ([`Problem::UnknownPlaceholder`]); the export does not stop.
//! - The same template and the same project give the same bytes (FR-EXP-11).
//!
//! No file is read or written here; the callers own the files.

mod formula;
mod names;
mod package;
mod rowmap;
mod sheet;
mod values;

use std::collections::{BTreeMap, BTreeSet};

use dimo_core::Language;
use serde::{Deserialize, Serialize};

use crate::Source;
use formula::{Maps, remap};
use package::Package;
use rowmap::RowMap;
use sheet::{Edits, FillContext, Shared, SheetScan, escape, fill_sheet, parse_xml};
use values::Values;

pub use names::{FieldDoc, MAX_SAMPLE_NUMBER, Scope, catalogue};

/// Largest template file read.
pub const MAX_TEMPLATE_BYTES: u64 = 16 * 1024 * 1024;

/// Most bytes the sheets of a template may unpack to together.
const MAX_SHEET_BYTES: usize = 128 * 1024 * 1024;

/// Last row of a sheet.
const MAX_ROW: u64 = 1_048_576;

const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Why a template could not be read or filled.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    /// The file or something in it is larger than allowed.
    #[error("the template is too large")]
    TooLarge,
    /// An old binary spreadsheet (`.xls`), a macro workbook, a binary workbook or a file with a
    /// password.
    #[error("this spreadsheet format is not supported, save it as a plain .xlsx file")]
    Unsupported,
    /// Not a spreadsheet at all.
    #[error("the file is not an .xlsx spreadsheet")]
    NotSpreadsheet,
    /// The spreadsheet is damaged or not what it says.
    #[error("the spreadsheet cannot be read: {0}")]
    Damaged(String),
    /// The template holds something that cannot be moved with the rows; the problems say what.
    #[error("the template cannot be filled")]
    Refused(Vec<Problem>),
    /// Repeating the rows would pass the last row of a sheet.
    #[error("the result would have more rows than a sheet can hold")]
    TooManyRows,
    /// The values of the project could not be built.
    #[error("report data: {0}")]
    Data(String),
    /// The result could not be written.
    #[error("the file could not be written: {0}")]
    Write(String),
}

/// A place in the template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Location {
    /// The sheet name.
    pub sheet: String,
    /// The cell such as `B7`, or `header/footer`.
    pub cell: String,
}

/// Something in a sheet that cannot be moved with repeated rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    /// An Excel table.
    Table,
    /// Cell comments.
    Comments,
    /// Form controls or embedded objects.
    Objects,
    /// Conditional formats, validations or sparklines of the extended kind.
    ExtendedRules,
    /// Merged cells that start or end inside the repeated rows and reach outside.
    MergedRows,
    /// Hyperlinks in the repeated rows.
    Hyperlinks,
    /// An array formula in the repeated rows.
    ArrayFormula,
    /// A chart or another drawing object that refers to cells.
    Chart,
}

/// What is wrong with a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "problem", rename_all = "snake_case")]
pub enum Problem {
    /// A name this version does not know, or a characteristic name outside the rows. The text
    /// stays as it is.
    UnknownPlaceholder {
        /// The name as written, lower case.
        name: String,
        /// Where it is.
        at: Location,
    },
    /// `{{` without a closing `}}`, or with something that is no name. The text stays.
    BadPlaceholder {
        /// The text from the opening braces.
        text: String,
        /// Where it is.
        at: Location,
    },
    /// A placeholder cut by a change of font inside the cell. The cell stays as it is.
    SplitPlaceholder {
        /// Where it is.
        at: Location,
    },
    /// The sheet has characteristic rows and something that cannot be moved with them. The
    /// export is refused.
    Unsupported {
        /// The sheet.
        sheet: String,
        /// What it holds.
        feature: Feature,
    },
}

impl Problem {
    /// True if the problem stops the export.
    pub const fn blocking(&self) -> bool {
        matches!(self, Self::Unsupported { .. })
    }
}

/// A placeholder name used in the template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct PlaceholderUse {
    /// The name in lower case.
    pub name: String,
    /// True if this version knows the name and it can be used where it is.
    pub known: bool,
    /// How often it appears.
    pub count: u32,
    /// Where it first appears.
    pub first: Location,
}

/// A group of characteristic rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct RowBlock {
    /// The sheet.
    pub sheet: String,
    /// The first row, from 1.
    pub first_row: u32,
    /// How many rows are repeated together.
    pub rows: u32,
}

/// What a template holds, independent of any project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Scan {
    /// The worksheet names in order.
    pub sheets: Vec<String>,
    /// The placeholders in order of first appearance.
    pub placeholders: Vec<PlaceholderUse>,
    /// The repeated rows.
    pub blocks: Vec<RowBlock>,
    /// What is wrong, in the order it was found.
    pub problems: Vec<Problem>,
}

impl Scan {
    /// True if a problem stops the export.
    pub fn blocked(&self) -> bool {
        self.problems.iter().any(Problem::blocking)
    }
}

/// A filled copy of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filled {
    /// The `.xlsx` file.
    pub bytes: Vec<u8>,
    /// The problems of the template that did not stop the export, for the caller to tell.
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone)]
struct SheetInfo {
    name: String,
    path: String,
    text: String,
    scan: SheetScan,
    /// The drawing part of the sheet.
    drawing: Option<String>,
}

/// A template workbook read into memory.
#[derive(Debug, Clone)]
pub struct Template {
    package: Package,
    shared: Shared,
    sheets: Vec<SheetInfo>,
    scan: Scan,
}

/// The part name `target` stands for when written in the relationships of a part in `dir`.
fn resolve(dir: &str, target: &str) -> String {
    let joined = match target.strip_prefix('/') {
        Some(absolute) => absolute.to_owned(),
        None => format!("{dir}/{target}"),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// The relationships of a part as (id, type, target).
fn relationships(
    package: &Package,
    part: &str,
) -> Result<Vec<(String, String, String)>, TemplateError> {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let name = format!("{dir}/_rels/{file}.rels");
    let Some(text) = package.text(&name)? else {
        return Ok(Vec::new());
    };
    let doc = parse_xml(&text)?;
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name("Relationship"))
        .filter_map(|n| {
            Some((
                n.attribute("Id")?.to_owned(),
                n.attribute("Type")?.to_owned(),
                n.attribute("Target")?.to_owned(),
            ))
        })
        .collect())
}

impl Template {
    /// Reads a template file.
    pub fn open(bytes: Vec<u8>) -> Result<Self, TemplateError> {
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_TEMPLATE_BYTES {
            return Err(TemplateError::TooLarge);
        }
        if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            return Err(TemplateError::Unsupported);
        }
        if !bytes.starts_with(b"PK\x03\x04") {
            return Err(TemplateError::NotSpreadsheet);
        }
        let package = Package::open(bytes)?;
        let workbook = package
            .text("xl/workbook.xml")?
            .ok_or(TemplateError::NotSpreadsheet)?;
        let macros = package.has("xl/vbaProject.bin") || package.has("xl/workbook.bin");
        let content_types = package.text("[Content_Types].xml")?.unwrap_or_default();
        if macros || content_types.contains("macroEnabled") {
            return Err(TemplateError::Unsupported);
        }
        let shared = match package.text("xl/sharedStrings.xml")? {
            Some(text) => Shared::parse(&text)?,
            None => Shared::default(),
        };
        let rels = relationships(&package, "xl/workbook.xml")?;
        let doc = parse_xml(&workbook)?;
        let mut sheets = Vec::new();
        let mut total = 0usize;
        for node in doc.descendants().filter(|n| n.has_tag_name("sheet")) {
            let Some(name) = node.attribute("name") else {
                continue;
            };
            let id = node
                .attributes()
                .find(|a| a.name() == "id" && a.namespace() == Some(REL_NS))
                .map(|a| a.value());
            let Some((_, kind, target)) = rels.iter().find(|(rid, ..)| Some(rid.as_str()) == id)
            else {
                continue;
            };
            // Chart sheets and the like have nothing to fill.
            if !kind.ends_with("/worksheet") {
                continue;
            }
            let path = resolve("xl", target);
            let text = package.text(&path)?.ok_or_else(|| {
                TemplateError::Damaged(format!("the sheet {name} has no part {path}"))
            })?;
            total = total.saturating_add(text.len());
            if total > MAX_SHEET_BYTES {
                return Err(TemplateError::TooLarge);
            }
            let scan = sheet::scan_sheet(name, &text, &shared)?;
            let (dir, _) = path.rsplit_once('/').unwrap_or(("", &path));
            let drawing = relationships(&package, &path)?
                .into_iter()
                .find(|(_, kind, _)| kind.ends_with("/drawing"))
                .map(|(_, _, target)| resolve(dir, &target));
            sheets.push(SheetInfo {
                name: name.to_owned(),
                path,
                text,
                scan,
                drawing,
            });
        }
        if sheets.is_empty() {
            return Err(TemplateError::Damaged(
                "the workbook has no sheet".to_owned(),
            ));
        }
        let scan = Self::summarize(&package, &mut sheets)?;
        Ok(Self {
            package,
            shared,
            sheets,
            scan,
        })
    }

    fn summarize(package: &Package, sheets: &mut [SheetInfo]) -> Result<Scan, TemplateError> {
        let mut placeholders: Vec<PlaceholderUse> = Vec::new();
        let mut blocks = Vec::new();
        let mut problems = Vec::new();
        for info in sheets.iter() {
            for found in &info.scan.found {
                match placeholders.iter_mut().find(|p| p.name == found.name) {
                    Some(existing) => {
                        existing.count += 1;
                        existing.known &= found.field.is_some();
                    }
                    None => placeholders.push(PlaceholderUse {
                        name: found.name.clone(),
                        known: found.field.is_some(),
                        count: 1,
                        first: found.at.clone(),
                    }),
                }
            }
            blocks.extend(info.scan.blocks.iter().map(|(first_row, rows)| RowBlock {
                sheet: info.name.clone(),
                first_row: *first_row,
                rows: *rows,
            }));
            problems.extend(info.scan.problems.iter().cloned());
            let has_objects = match (&info.drawing, info.scan.blocks.is_empty()) {
                (Some(path), false) => package
                    .text(path)?
                    .is_some_and(|text| sheet::drawing_has_objects(&text)),
                _ => false,
            };
            if has_objects {
                problems.push(Problem::Unsupported {
                    sheet: info.name.clone(),
                    feature: Feature::Chart,
                });
            }
        }
        Ok(Scan {
            sheets: sheets.iter().map(|s| s.name.clone()).collect(),
            placeholders,
            blocks,
            problems,
        })
    }

    /// What the template holds.
    pub fn scan(&self) -> &Scan {
        &self.scan
    }

    /// The row map of every sheet with characteristic rows, for `rows` characteristics.
    fn maps(&self, rows: usize) -> Result<Maps, TemplateError> {
        let copies = u32::try_from(rows).unwrap_or(u32::MAX);
        let mut maps = Maps::default();
        for info in &self.sheets {
            if info.scan.blocks.is_empty() {
                continue;
            }
            let blocks: Vec<(u32, u32, u32)> = info
                .scan
                .blocks
                .iter()
                .map(|(start, height)| (*start, *height, copies))
                .collect();
            let map = RowMap::new(&blocks);
            if u64::from(info.scan.last_row) + map.added_rows() > MAX_ROW {
                return Err(TemplateError::TooManyRows);
            }
            maps.insert(&info.name, map);
        }
        Ok(maps)
    }

    /// Fills a copy of the template with the values of `source`, in `language` (D-32).
    pub fn fill(&self, source: &Source<'_>, language: Language) -> Result<Filled, TemplateError> {
        let blocking: Vec<Problem> = self
            .scan
            .problems
            .iter()
            .filter(|p| p.blocking())
            .cloned()
            .collect();
        if !blocking.is_empty() {
            return Err(TemplateError::Refused(blocking));
        }
        let values = Values::new(source.project, language, source.modified)?;
        let maps = self.maps(values.row_count())?;
        let moves = !maps.is_identity();
        let mut replaced: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for info in &self.sheets {
            if !(info.scan.has_text || moves) {
                continue;
            }
            let context = FillContext {
                sheet: &info.name,
                text: &info.text,
                values: &values,
                shared: &self.shared,
                maps: &maps,
            };
            if let Some(text) = fill_sheet(&context)? {
                replaced.insert(info.path.clone(), text.into_bytes());
            }
            let map = maps.get(&info.name);
            if let (Some(drawing), Some(map)) = (&info.drawing, map)
                && !map.is_identity()
                && let Some(text) = self.package.text(drawing)?
                && let Some(moved) = sheet::shift_drawing(&text, map)?
            {
                replaced.insert(drawing.clone(), moved.into_bytes());
            }
        }
        let has_formulas = self.sheets.iter().any(|s| s.scan.has_formulas);
        let mut removed = BTreeSet::new();
        if moves {
            self.drop_calculation_chain(&mut replaced, &mut removed)?;
        }
        if let Some(workbook) = self.workbook(&maps, !replaced.is_empty() && has_formulas)? {
            replaced.insert("xl/workbook.xml".to_owned(), workbook.into_bytes());
        }
        let bytes = self.package.write(&replaced, &removed)?;
        Ok(Filled {
            bytes,
            problems: self.scan.problems.clone(),
        })
    }

    /// The workbook part with moved defined names and, if values changed under formulas, the
    /// request to calculate them when the file is opened. `None` if it stays.
    fn workbook(&self, maps: &Maps, recalc: bool) -> Result<Option<String>, TemplateError> {
        let Some(text) = self.package.text("xl/workbook.xml")? else {
            return Ok(None);
        };
        let doc = parse_xml(&text)?;
        let mut edits = Edits::default();
        if !maps.is_identity() {
            for name in doc.descendants().filter(|n| n.has_tag_name("definedName")) {
                if let (Some(a), Some(first), Some(last)) =
                    (name.text(), name.first_child(), name.last_child())
                {
                    let moved = remap(a, None, maps, None);
                    edits.replace(first.range().start..last.range().end, escape(&moved));
                }
            }
        }
        if recalc {
            let root = doc.root_element();
            if let Some(calc) = root.children().find(|n| n.has_tag_name("calcPr")) {
                match calc.attributes().find(|a| a.name() == "fullCalcOnLoad") {
                    Some(a) => edits.replace(a.range(), "fullCalcOnLoad=\"1\""),
                    None => edits.insert(
                        calc.range().start + "<calcPr".len(),
                        " fullCalcOnLoad=\"1\"",
                    ),
                }
            } else {
                // After the last of the elements that come before it in the schema order.
                let before = [
                    "sheets",
                    "functionGroups",
                    "externalReferences",
                    "definedNames",
                ];
                let at = root
                    .children()
                    .filter(|n| n.is_element() && before.contains(&n.tag_name().name()))
                    .map(|n| n.range().end)
                    .max();
                if let Some(at) = at {
                    edits.insert(at, "<calcPr fullCalcOnLoad=\"1\"/>");
                }
            }
        }
        if edits.is_empty() {
            return Ok(None);
        }
        Ok(Some(edits.apply(&text, 0..text.len())))
    }

    /// Leaves out the calculation chain, which names cells that moved; the spreadsheet program
    /// builds it again.
    fn drop_calculation_chain(
        &self,
        replaced: &mut BTreeMap<String, Vec<u8>>,
        removed: &mut BTreeSet<String>,
    ) -> Result<(), TemplateError> {
        const CHAIN: &str = "xl/calcChain.xml";
        if !self.package.has(CHAIN) {
            return Ok(());
        }
        removed.insert(CHAIN.to_owned());
        if let Some(text) = self.package.text("[Content_Types].xml")? {
            let doc = parse_xml(&text)?;
            let mut edits = Edits::default();
            for node in doc.descendants().filter(|n| {
                n.has_tag_name("Override") && n.attribute("PartName") == Some("/xl/calcChain.xml")
            }) {
                edits.replace(node.range(), "");
            }
            if !edits.is_empty() {
                replaced.insert(
                    "[Content_Types].xml".to_owned(),
                    edits.apply(&text, 0..text.len()).into_bytes(),
                );
            }
        }
        let rels_name = "xl/_rels/workbook.xml.rels";
        if let Some(text) = self.package.text(rels_name)? {
            let doc = parse_xml(&text)?;
            let mut edits = Edits::default();
            for node in doc.descendants().filter(|n| {
                n.has_tag_name("Relationship")
                    && n.attribute("Type")
                        .is_some_and(|t| t.ends_with("/calcChain"))
            }) {
                edits.replace(node.range(), "");
            }
            if !edits.is_empty() {
                replaced.insert(
                    rels_name.to_owned(),
                    edits.apply(&text, 0..text.len()).into_bytes(),
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_names_resolve() {
        assert_eq!(
            resolve("xl", "worksheets/sheet1.xml"),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(
            resolve("xl", "/xl/worksheets/sheet1.xml"),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(
            resolve("xl/worksheets", "../drawings/drawing1.xml"),
            "xl/drawings/drawing1.xml"
        );
        assert_eq!(resolve("xl", "./a.xml"), "xl/a.xml");
    }
}
