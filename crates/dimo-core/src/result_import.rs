//! Planning of a result import from a table of text cells (FR-MEA-04, FR-MEA-01, FR-MEA-06).
//!
//! The shell reads a CSV or spreadsheet file into a [`ResultTable`] (`dimo_io::results_file`);
//! everything after that is pure and lives here, so the rules are tested without files:
//!
//! - An [`ImportMapping`] says how the table is laid out. Two layouts exist
//!   ([`ImportLayout`]): one row per characteristic with one column per part, or one row per
//!   measurement with columns for characteristic, part and value.
//! - [`plan_import`] matches rows to characteristics by display number, parses the values like
//!   typed text (decision 8 of M3, exact decimals, rule 5), finds cells that would overwrite an
//!   existing result and returns an [`ImportPreview`] together with the data of one
//!   [`Command::ImportResults`], so an import is one undo step.
//! - [`suggest_mapping`] reads the header row with a small English and German word list, so the
//!   common case needs no set up. [`detect_decimal`] looks at the numbers of the table.
//!
//! Nothing here overwrites a result silently: [`ConflictPolicy`] says whether a cell that holds
//! a different result is skipped or replaced, and the preview counts both.

use std::collections::{HashMap, HashSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::characteristic::Characteristic;
use crate::command::Command;
use crate::evaluation::is_measured;
use crate::id::{CharId, SampleId};
use crate::measurement::{
    ImportSample, ImportedResult, ImportedSample, MAX_SAMPLES, ResultCell, ResultType, ResultValue,
    parse_result,
};
use crate::project::Project;

/// Most issues and conflicts a preview lists; the counts are always complete.
pub const MAX_LISTED: usize = 200;

/// Highest column a mapping may name (zero based, exclusive): a spreadsheet sheet is read up
/// to this width.
pub const MAX_COLUMNS: u32 = 1024;

/// Most rows of a table the planner reads.
pub const MAX_ROWS: usize = 100_000;

/// Longest cell text a preview shows; longer text is cut.
const SHOWN_CELL_CHARS: usize = 40;

/// Most profiles a user keeps.
pub const MAX_PROFILES: usize = 50;

/// Longest profile name in characters.
pub const MAX_PROFILE_NAME: usize = 60;

/// The cells of a result file as text, row by row. Rows may differ in length; a missing cell
/// reads as empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultTable {
    rows: Vec<Vec<String>>,
}

impl ResultTable {
    /// A table of these rows.
    pub fn new(rows: Vec<Vec<String>>) -> Self {
        Self { rows }
    }

    /// Number of rows.
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Number of columns of the widest row.
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// The rows.
    pub fn rows(&self) -> &[Vec<String>] {
        &self.rows
    }

    /// The text of a cell by zero based row and column; empty outside the table.
    pub fn cell(&self, row: usize, column: usize) -> &str {
        self.rows
            .get(row)
            .and_then(|r| r.get(column))
            .map_or("", String::as_str)
    }

    /// True if every cell of the row is empty or white space.
    fn is_blank(&self, row: usize) -> bool {
        self.rows
            .get(row)
            .is_none_or(|r| r.iter().all(|c| c.trim().is_empty()))
    }

    /// The first `rows` rows and `columns` columns with long cells cut, for a preview of the
    /// file itself.
    pub fn excerpt(&self, rows: usize, columns: usize) -> Vec<Vec<String>> {
        self.rows
            .iter()
            .take(rows)
            .map(|r| r.iter().take(columns).map(|c| shown(c)).collect())
            .collect()
    }
}

/// How the table is laid out (FR-MEA-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ImportLayout {
    /// One row per characteristic, one column per part. The header row holds the serial
    /// numbers, the first column the characteristic numbers.
    CharacteristicRows,
    /// One row per measurement: a column for the characteristic number, one for the serial
    /// number of the part and one for the value.
    MeasurementRows,
}

/// The decimal sign of the numbers in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum DecimalSign {
    /// A number has one separator, point or comma, as in typed text. With both, the last one is
    /// the decimal sign.
    Auto,
    /// Point: a comma in a number is a thousands separator.
    Point,
    /// Comma: a point in a number is a thousands separator.
    Comma,
}

/// What to do with a cell that holds a different result already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    /// Keep the result in the project.
    Skip,
    /// Replace it with the value of the file; one undo step brings it back.
    Replace,
}

/// How a result file is read: the layout and the columns. Columns are zero based, rows one
/// based as the user sees them. Fields of the other layout are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ImportMapping {
    /// The layout.
    pub layout: ImportLayout,
    /// Row of the header, one based. Needed for [`ImportLayout::CharacteristicRows`] (it holds
    /// the serial numbers); for [`ImportLayout::MeasurementRows`] `null` means the data starts
    /// in row 1.
    pub header_row: Option<u32>,
    /// Column of the characteristic number.
    pub characteristic_column: u32,
    /// First column that holds a part ([`ImportLayout::CharacteristicRows`]).
    pub first_value_column: u32,
    /// Last column that holds a part, `null` for every column to the right of the first. Columns
    /// without a header text and the characteristic column are not parts.
    pub last_value_column: Option<u32>,
    /// Column of the serial number ([`ImportLayout::MeasurementRows`]).
    pub serial_column: u32,
    /// Column of the value ([`ImportLayout::MeasurementRows`]).
    pub value_column: u32,
    /// Decimal sign of the values.
    pub decimal: DecimalSign,
}

impl Default for ImportMapping {
    fn default() -> Self {
        Self {
            layout: ImportLayout::CharacteristicRows,
            header_row: Some(1),
            characteristic_column: 0,
            first_value_column: 1,
            last_value_column: None,
            serial_column: 1,
            value_column: 2,
            decimal: DecimalSign::Auto,
        }
    }
}

impl ImportMapping {
    /// True if no column is beyond [`MAX_COLUMNS`] and a header row is not 0. A mapping read
    /// from a file of the user that fails this is dropped.
    pub fn is_sane(&self) -> bool {
        let columns = [
            self.characteristic_column,
            self.first_value_column,
            self.serial_column,
            self.value_column,
        ];
        columns.iter().all(|c| *c < MAX_COLUMNS)
            && self.last_value_column.is_none_or(|c| c < MAX_COLUMNS)
            && self.header_row.is_none_or(|r| r >= 1)
    }
}

/// A saved mapping of a user (FR-MEA-04): a name and the mapping. Stored per user, not in the
/// project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ImportProfile {
    /// Name, unique in the list of the user.
    pub name: String,
    /// The mapping.
    pub mapping: ImportMapping,
}

/// Why a profile name is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProfileNameError {
    /// Empty or white space only.
    #[error("the name must not be empty")]
    Empty,
    /// Longer than [`MAX_PROFILE_NAME`] characters.
    #[error("the name is longer than {MAX_PROFILE_NAME} characters")]
    TooLong,
}

/// The profile name as stored: trimmed, not empty, at most [`MAX_PROFILE_NAME`] characters, no
/// line breaks.
pub fn check_profile_name(name: &str) -> Result<String, ProfileNameError> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(ProfileNameError::Empty);
    }
    if name.chars().count() > MAX_PROFILE_NAME {
        return Err(ProfileNameError::TooLong);
    }
    Ok(name.to_owned())
}

/// Why a mapping cannot be applied to the table at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MappingProblem {
    /// The table has no rows.
    EmptyFile,
    /// The layout needs a header row and the mapping has none.
    NoHeaderRow,
    /// The header row is not in the table.
    HeaderRowOutOfRange,
    /// A chosen column is not in the table.
    ColumnOutOfRange,
    /// Two roles use the same column.
    SameColumn,
    /// The part columns hold no header text, so no part is named.
    NoPartColumns,
    /// The import would give the project more parts than it can hold.
    TooManyParts,
}

/// Why a row or cell of the file is not imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ImportIssueReason {
    /// No characteristic of the project has this number.
    UnknownCharacteristic,
    /// The characteristic exists but is not measured (not inspected or rejected).
    NotMeasured,
    /// The characteristic number is empty although the row has other cells.
    EmptyNumber,
    /// The serial number is empty.
    EmptySerial,
    /// The value is not a number, for a characteristic with a measured value.
    NotANumber,
    /// The value is not an OK or not OK word, for a characteristic with an attribute result.
    NotAnAttribute,
    /// The same part and characteristic occur twice in the file; the first one counts.
    DuplicateCell,
    /// Two columns of the header hold the same serial number; the first column counts.
    DuplicateSerial,
}

/// One row or cell that is not imported, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ImportIssue {
    /// Why.
    pub reason: ImportIssueReason,
    /// Row of the file, one based.
    pub row: u32,
    /// Column of the cell, zero based; `null` if the whole row is meant.
    pub column: Option<u32>,
    /// The text of the cell, cut if long.
    pub text: String,
}

/// A cell of the file that would overwrite a different result of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ImportConflict {
    /// Serial number of the part.
    pub serial: String,
    /// Display number of the characteristic.
    pub number: String,
    /// Row of the file, one based.
    pub row: u32,
    /// The result in the project.
    pub current: ResultValue,
    /// The value in the file.
    pub incoming: ResultValue,
}

/// What an import would do, for the preview before it is applied (FR-MEA-04).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ImportPreview {
    /// Why nothing can be imported with this mapping, `null` if the mapping fits the table.
    pub problem: Option<MappingProblem>,
    /// Rows below the header that hold data (blank rows are not counted).
    pub rows: u32,
    /// Rows whose characteristic number matched a measured characteristic.
    pub matched_rows: u32,
    /// Rows left out: unknown or unmeasured characteristic, empty number or serial.
    pub unmatched_rows: u32,
    /// Values that are not a number or an OK word for their characteristic.
    pub invalid_values: u32,
    /// Cells left out because the same part and characteristic came earlier in the file.
    pub duplicates: u32,
    /// Cells that hold a different result in the project. Replaced or kept by the policy.
    pub conflicts: u32,
    /// Cells that hold the same result in the project already; nothing to do.
    pub unchanged: u32,
    /// Results the import writes: new cells, and the conflicts if the policy replaces.
    pub results: u32,
    /// Serial numbers of the parts the import creates, in order.
    pub new_parts: Vec<String>,
    /// The first rows and cells that are not imported ([`MAX_LISTED`]).
    pub issues: Vec<ImportIssue>,
    /// Number of issues in all.
    pub issues_total: u32,
    /// The first conflicts ([`MAX_LISTED`]).
    pub conflict_cells: Vec<ImportConflict>,
}

/// The data of an import and its preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    /// Parts to create, in order.
    pub samples: Vec<ImportedSample>,
    /// Values to store.
    pub results: Vec<ImportedResult>,
    /// What the user sees before applying.
    pub preview: ImportPreview,
}

impl ImportPlan {
    /// The command that carries the import out as one undo step; `None` if nothing would be
    /// written. `file_name` is the name of the file without directories.
    pub fn command(&self, file_name: &str) -> Option<Command> {
        if self.results.is_empty() {
            return None;
        }
        Some(Command::ImportResults {
            file_name: file_name.to_owned(),
            samples: self.samples.clone(),
            results: self.results.clone(),
        })
    }
}

/// Cuts a cell text for display.
fn shown(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= SHOWN_CELL_CHARS {
        return text.to_owned();
    }
    let cut: String = text.chars().take(SHOWN_CELL_CHARS).collect();
    format!("{cut}…")
}

fn row_u32(index: usize) -> u32 {
    u32::try_from(index.saturating_add(1)).unwrap_or(u32::MAX)
}

fn column_u32(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

/// True for `1`, `12`, `123` followed by groups of three digits, joined by `group`.
fn is_grouped(integer: &str, group: char) -> bool {
    let mut parts = integer.split(group);
    let first_ok = parts
        .next()
        .is_some_and(|p| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    first_ok && parts.all(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The number in `text` with a point as decimal sign and no thousands separators, ready for
/// [`parse_variable`], or `None` if the separators do not fit `sign`.
///
/// With [`DecimalSign::Point`] a comma must be a thousands separator (`1,234.5`); with
/// [`DecimalSign::Comma`] a point must be one (`1.234,5`). With [`DecimalSign::Auto`] a number
/// with one kind of separator is left to [`parse_variable`], and with both the last one is the
/// decimal sign.
pub fn normalize_number(text: &str, sign: DecimalSign) -> Option<String> {
    let text = text.trim();
    let digits_at = text
        .strip_prefix('-')
        .or_else(|| text.strip_prefix('\u{2212}'))
        .map_or(0, |rest| text.len() - rest.len());
    let (prefix, digits) = text.split_at(digits_at);
    let (decimal, group) = match sign {
        DecimalSign::Point => ('.', ','),
        DecimalSign::Comma => (',', '.'),
        DecimalSign::Auto => match (digits.rfind('.'), digits.rfind(',')) {
            (Some(point), Some(comma)) if point > comma => ('.', ','),
            (Some(_), Some(_)) => (',', '.'),
            _ => return Some(text.to_owned()),
        },
    };
    let (integer, fraction) = match digits.split_once(decimal) {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (digits, None),
    };
    if fraction.is_some_and(|f| f.contains(group)) {
        return None;
    }
    if integer.contains(group) && !is_grouped(integer, group) {
        return None;
    }
    let integer = integer.replace(group, "");
    Some(match fraction {
        Some(fraction) => format!("{prefix}{integer}.{fraction}"),
        None => format!("{prefix}{integer}"),
    })
}

/// The decimal sign the numbers of the table suggest: [`DecimalSign::Comma`] if cells with a
/// fraction use a comma only, [`DecimalSign::Point`] if they use a point only, else
/// [`DecimalSign::Auto`]. Only cells that are numbers with one separator are looked at.
pub fn detect_decimal(table: &ResultTable) -> DecimalSign {
    let (mut points, mut commas) = (0usize, 0usize);
    for row in table.rows().iter().take(2000) {
        for cell in row {
            let cell = cell.trim();
            let digits = cell
                .strip_prefix('-')
                .or_else(|| cell.strip_prefix('\u{2212}'))
                .unwrap_or(cell);
            let Some((integer, fraction)) = digits.split_once(['.', ',']) else {
                continue;
            };
            let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            if !all_digits(integer) || !all_digits(fraction) {
                continue;
            }
            if digits.contains(',') {
                commas += 1;
            } else {
                points += 1;
            }
        }
    }
    match (points, commas) {
        (0, c) if c > 0 => DecimalSign::Comma,
        (p, 0) if p > 0 => DecimalSign::Point,
        _ => DecimalSign::Auto,
    }
}

/// Lower case, separators turned into spaces, so `Serial-No.` and `serial no` read the same.
fn header_key(cell: &str) -> String {
    let lower = cell.trim().to_lowercase();
    let spaced: String = lower
        .chars()
        .map(|c| {
            if matches!(c, '.' | '-' | '_' | ':' | '/') {
                ' '
            } else {
                c
            }
        })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Header words of a characteristic number column (English, German).
const NUMBER_WORDS: &[&str] = &[
    "no",
    "nr",
    "number",
    "nummer",
    "char",
    "characteristic",
    "characteristic no",
    "characteristic number",
    "feature",
    "item",
    "merkmal",
    "merkmal nr",
    "merkmalsnummer",
    "merkmal nummer",
    "pos",
    "position",
    "balloon",
    "ballon",
    "ballon nr",
    "#",
    "id",
];

/// Header words of a serial number column.
const SERIAL_WORDS: &[&str] = &[
    "serial",
    "serial no",
    "serial number",
    "serial nr",
    "sn",
    "s n",
    "seriennummer",
    "serien nr",
    "seriennr",
    "part",
    "part no",
    "part nr",
    "teil",
    "teil nr",
    "teilenummer",
    "sample",
    "probe",
    "piece",
];

/// Header words of a value column.
const VALUE_WORDS: &[&str] = &[
    "value",
    "wert",
    "messwert",
    "measured",
    "measured value",
    "actual",
    "actual value",
    "ist",
    "istwert",
    "result",
    "ergebnis",
    "measurement",
    "messung",
];

/// Header words of columns that describe the characteristic and hold no part.
const DESCRIPTIVE_WORDS: &[&str] = &[
    "nominal",
    "nenn",
    "nennmass",
    "nennmaß",
    "soll",
    "target",
    "tolerance",
    "toleranz",
    "tol",
    "upper",
    "lower",
    "upper limit",
    "lower limit",
    "obere grenze",
    "untere grenze",
    "usl",
    "lsl",
    "ut",
    "lt",
    "min",
    "max",
    "unit",
    "einheit",
    "description",
    "bezeichnung",
    "beschreibung",
    "requirement",
    "anforderung",
    "gauge",
    "prüfmittel",
    "kind",
    "art",
    "comment",
    "kommentar",
    "bemerkung",
    "remarks",
];

fn is_word(cell: &str, words: &[&str]) -> bool {
    words.contains(&header_key(cell).as_str())
}

/// A mapping for `table` from its header row (FR-MEA-04): the first of the top 10 rows that
/// names a characteristic number column. With a serial and a value word beside it the layout is
/// one row per measurement, otherwise one row per characteristic with the parts to the right of
/// the last descriptive column (nominal, tolerance, unit and so on). Without a recognized
/// header the mapping is the default: header in row 1, numbers in column A, parts to the right.
/// The decimal sign comes from [`detect_decimal`].
pub fn suggest_mapping(table: &ResultTable) -> ImportMapping {
    let decimal = detect_decimal(table);
    let found = (0..table.row_count().min(10)).find_map(|row| {
        let cells = &table.rows()[row];
        let number = cells.iter().position(|c| is_word(c, NUMBER_WORDS))?;
        Some((row, number, cells))
    });
    let Some((row, number, cells)) = found else {
        return ImportMapping {
            decimal,
            ..ImportMapping::default()
        };
    };
    let position = |words: &[&str]| cells.iter().position(|c| is_word(c, words));
    if let (Some(serial), Some(value)) = (position(SERIAL_WORDS), position(VALUE_WORDS))
        && serial != number
        && value != number
        && serial != value
    {
        return ImportMapping {
            layout: ImportLayout::MeasurementRows,
            header_row: Some(row_u32(row)),
            characteristic_column: column_u32(number),
            serial_column: column_u32(serial),
            value_column: column_u32(value),
            decimal,
            ..ImportMapping::default()
        };
    }
    let last_descriptive = cells
        .iter()
        .enumerate()
        .filter(|(i, c)| *i == number || is_word(c, DESCRIPTIVE_WORDS))
        .map(|(i, _)| i)
        .max()
        .unwrap_or(number);
    ImportMapping {
        layout: ImportLayout::CharacteristicRows,
        header_row: Some(row_u32(row)),
        characteristic_column: column_u32(number),
        first_value_column: column_u32(last_descriptive + 1),
        decimal,
        ..ImportMapping::default()
    }
}

/// A value of the file that passed parsing, before it is checked against the project.
struct Candidate {
    serial: String,
    characteristic: CharId,
    number: String,
    text: String,
    value: ResultValue,
    row: u32,
}

struct Planner<'p> {
    project: &'p Project,
    policy: ConflictPolicy,
    decimal: DecimalSign,
    by_number: HashMap<String, &'p Characteristic>,
    samples: HashMap<&'p str, SampleId>,
    seen: HashSet<(String, CharId)>,
    new_index: HashMap<String, u32>,
    new_samples: Vec<ImportedSample>,
    results: Vec<ImportedResult>,
    preview: ImportPreview,
}

impl<'p> Planner<'p> {
    fn new(project: &'p Project, policy: ConflictPolicy, decimal: DecimalSign) -> Self {
        let mut by_number: HashMap<String, &Characteristic> = HashMap::new();
        for c in &project.characteristics {
            let slot = by_number.entry(c.number.to_string()).or_insert(c);
            // Of equal numbers (a revision may hold both) the measured one is the target.
            if !is_measured(slot) && is_measured(c) {
                *slot = c;
            }
        }
        Self {
            project,
            policy,
            decimal,
            by_number,
            samples: project
                .samples
                .iter()
                .map(|s| (s.serial.as_str(), s.id))
                .collect(),
            seen: HashSet::new(),
            new_index: HashMap::new(),
            new_samples: Vec::new(),
            results: Vec::new(),
            preview: ImportPreview::default(),
        }
    }

    fn issue(&mut self, reason: ImportIssueReason, row: usize, column: Option<usize>, text: &str) {
        self.preview.issues_total = self.preview.issues_total.saturating_add(1);
        if self.preview.issues.len() < MAX_LISTED {
            self.preview.issues.push(ImportIssue {
                reason,
                row: row_u32(row),
                column: column.map(column_u32),
                text: shown(text),
            });
        }
    }

    /// The characteristic of a number cell: exact text, or with a comma for the point.
    fn find(&self, text: &str) -> Option<&'p Characteristic> {
        let text = text.trim();
        self.by_number
            .get(text)
            .or_else(|| self.by_number.get(&text.replace(',', ".")))
            .copied()
    }

    /// Looks up a characteristic cell; reports why a row is left out.
    fn characteristic(
        &mut self,
        table: &ResultTable,
        row: usize,
        column: usize,
    ) -> Option<&'p Characteristic> {
        let text = table.cell(row, column);
        if text.trim().is_empty() {
            self.preview.unmatched_rows += 1;
            self.issue(ImportIssueReason::EmptyNumber, row, Some(column), text);
            return None;
        }
        let Some(found) = self.find(text) else {
            self.preview.unmatched_rows += 1;
            self.issue(
                ImportIssueReason::UnknownCharacteristic,
                row,
                Some(column),
                text,
            );
            return None;
        };
        if !is_measured(found) {
            self.preview.unmatched_rows += 1;
            self.issue(ImportIssueReason::NotMeasured, row, Some(column), text);
            return None;
        }
        Some(found)
    }

    /// Parses one value cell for `characteristic` and offers it for the part `serial`.
    fn value(
        &mut self,
        characteristic: &Characteristic,
        serial: &str,
        text: &str,
        row: usize,
        column: usize,
    ) {
        let effective = characteristic.effective_result_type();
        let parsed = match effective {
            ResultType::Attribute => parse_result(text, ResultType::Attribute)
                .ok()
                .map(|value| (text.trim().to_owned(), value)),
            _ => normalize_number(text, self.decimal).and_then(|number| {
                parse_result(&number, ResultType::Variable)
                    .ok()
                    .map(|value| (number, value))
            }),
        };
        let Some((normalized, value)) = parsed else {
            let reason = if effective == ResultType::Attribute {
                ImportIssueReason::NotAnAttribute
            } else {
                ImportIssueReason::NotANumber
            };
            self.preview.invalid_values += 1;
            self.issue(reason, row, Some(column), text);
            return;
        };
        let candidate = Candidate {
            serial: serial.to_owned(),
            characteristic: characteristic.id,
            number: characteristic.number.to_string(),
            text: normalized,
            value,
            row: row_u32(row),
        };
        if !self
            .seen
            .insert((candidate.serial.clone(), candidate.characteristic))
        {
            self.preview.duplicates += 1;
            self.issue(ImportIssueReason::DuplicateCell, row, Some(column), text);
            return;
        }
        self.offer(candidate);
    }

    /// Compares with the project and queues the result unless the policy keeps the old one.
    fn offer(&mut self, c: Candidate) {
        let existing = self.samples.get(c.serial.as_str()).copied();
        if let Some(sample) = existing {
            let cell = ResultCell {
                sample,
                characteristic: c.characteristic,
            };
            if let Some(current) = self.project.result(cell) {
                if current.value.same_as(&c.value) {
                    self.preview.unchanged += 1;
                    return;
                }
                self.preview.conflicts += 1;
                if self.preview.conflict_cells.len() < MAX_LISTED {
                    self.preview.conflict_cells.push(ImportConflict {
                        serial: c.serial.clone(),
                        number: c.number.clone(),
                        row: c.row,
                        current: current.value,
                        incoming: c.value,
                    });
                }
                if self.policy == ConflictPolicy::Skip {
                    return;
                }
            }
        }
        let sample = if let Some(id) = existing {
            ImportSample::Existing { id }
        } else {
            let next = u32::try_from(self.new_samples.len()).unwrap_or(u32::MAX);
            let index = *self.new_index.entry(c.serial.clone()).or_insert(next);
            if index == next {
                self.new_samples.push(ImportedSample {
                    serial: c.serial.clone(),
                    date: String::new(),
                    inspector: String::new(),
                    gauges: String::new(),
                });
                self.preview.new_parts.push(c.serial.clone());
            }
            ImportSample::New { index }
        };
        self.results.push(ImportedResult {
            sample,
            characteristic: c.characteristic,
            text: c.text,
            row: c.row,
        });
        self.preview.results += 1;
    }

    fn finish(mut self, problem: Option<MappingProblem>) -> ImportPlan {
        let too_many = self
            .project
            .samples
            .len()
            .saturating_add(self.new_samples.len())
            > MAX_SAMPLES;
        let problem = problem.or(too_many.then_some(MappingProblem::TooManyParts));
        if problem.is_some() {
            self.new_samples.clear();
            self.results.clear();
            self.preview.results = 0;
            self.preview.new_parts.clear();
        }
        self.preview.problem = problem;
        ImportPlan {
            samples: self.new_samples,
            results: self.results,
            preview: self.preview,
        }
    }
}

fn problem_plan(problem: MappingProblem) -> ImportPlan {
    ImportPlan {
        samples: Vec::new(),
        results: Vec::new(),
        preview: ImportPreview {
            problem: Some(problem),
            ..ImportPreview::default()
        },
    }
}

/// Plans the import of `table` into `project` with `mapping` (FR-MEA-04): what would be
/// written, what is left out and why, and which cells would overwrite a different result.
/// Pure: nothing changes until the command of the plan is executed.
pub fn plan_import(
    project: &Project,
    table: &ResultTable,
    mapping: &ImportMapping,
    policy: ConflictPolicy,
) -> ImportPlan {
    if table.row_count() == 0 {
        return problem_plan(MappingProblem::EmptyFile);
    }
    let width = table.width();
    let column = |c: u32| usize::try_from(c).unwrap_or(usize::MAX);
    let header = match (mapping.layout, mapping.header_row) {
        (ImportLayout::CharacteristicRows, None) => {
            return problem_plan(MappingProblem::NoHeaderRow);
        }
        (_, Some(0)) => return problem_plan(MappingProblem::HeaderRowOutOfRange),
        (_, Some(row)) => {
            let index = column(row) - 1;
            if index >= table.row_count() {
                return problem_plan(MappingProblem::HeaderRowOutOfRange);
            }
            Some(index)
        }
        (_, None) => None,
    };
    let first_data = header.map_or(0, |h| h + 1);
    let number_column = column(mapping.characteristic_column);
    if number_column >= width {
        return problem_plan(MappingProblem::ColumnOutOfRange);
    }
    let mut planner = Planner::new(project, policy, mapping.decimal);
    let data_rows = (first_data..table.row_count().min(MAX_ROWS)).filter(|r| !table.is_blank(*r));
    match mapping.layout {
        ImportLayout::CharacteristicRows => {
            let Some(header) = header else {
                return problem_plan(MappingProblem::NoHeaderRow);
            };
            let first = column(mapping.first_value_column);
            let last = mapping
                .last_value_column
                .map_or(width.saturating_sub(1), column)
                .min(width.saturating_sub(1));
            // Part columns: (column, serial). A second column of the same serial is left out.
            let mut parts: Vec<(usize, String)> = Vec::new();
            for c in first..=last {
                let serial = table.cell(header, c).trim();
                if c == number_column || serial.is_empty() {
                    continue;
                }
                if parts.iter().any(|(_, s)| s == serial) {
                    planner.issue(ImportIssueReason::DuplicateSerial, header, Some(c), serial);
                    continue;
                }
                parts.push((c, serial.to_owned()));
            }
            if parts.is_empty() {
                return problem_plan(MappingProblem::NoPartColumns);
            }
            for row in data_rows {
                planner.preview.rows += 1;
                let Some(characteristic) = planner.characteristic(table, row, number_column) else {
                    continue;
                };
                planner.preview.matched_rows += 1;
                for (c, serial) in &parts {
                    let text = table.cell(row, *c);
                    if !text.trim().is_empty() {
                        planner.value(characteristic, serial, text, row, *c);
                    }
                }
            }
        }
        ImportLayout::MeasurementRows => {
            let serial_column = column(mapping.serial_column);
            let value_column = column(mapping.value_column);
            if serial_column >= width || value_column >= width {
                return problem_plan(MappingProblem::ColumnOutOfRange);
            }
            if number_column == serial_column
                || number_column == value_column
                || serial_column == value_column
            {
                return problem_plan(MappingProblem::SameColumn);
            }
            for row in data_rows {
                planner.preview.rows += 1;
                let Some(characteristic) = planner.characteristic(table, row, number_column) else {
                    continue;
                };
                let serial = table.cell(row, serial_column).trim();
                if serial.is_empty() {
                    planner.preview.unmatched_rows += 1;
                    planner.issue(ImportIssueReason::EmptySerial, row, Some(serial_column), "");
                    continue;
                }
                planner.preview.matched_rows += 1;
                let text = table.cell(row, value_column);
                if !text.trim().is_empty() {
                    planner.value(characteristic, serial, text, row, value_column);
                }
            }
        }
    }
    planner.finish(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_normalize_by_decimal_sign() {
        use DecimalSign::{Auto, Comma, Point};
        let cases: [(&str, DecimalSign, Option<&str>); 22] = [
            ("12.10", Point, Some("12.10")),
            ("12,10", Comma, Some("12.10")),
            ("12,10", Auto, Some("12,10")),
            ("12.10", Auto, Some("12.10")),
            ("12,10", Point, None),
            ("12.10", Comma, None),
            ("1,234.50", Point, Some("1234.50")),
            ("1.234,50", Comma, Some("1234.50")),
            ("1,234.50", Auto, Some("1234.50")),
            ("1.234,50", Auto, Some("1234.50")),
            ("1,234", Point, Some("1234")),
            ("1.234", Comma, Some("1234")),
            ("12,34,5", Point, None),
            ("1,2345.6", Point, None),
            ("1,234,5", Auto, Some("1,234,5")),
            ("-0,02", Comma, Some("-0.02")),
            ("\u{2212}1.234,5", Comma, Some("\u{2212}1234.5")),
            (" 7 ", Point, Some("7")),
            (".5", Point, Some(".5")),
            (",5", Comma, Some(".5")),
            ("1.2,3.4", Auto, None),
            ("abc", Point, Some("abc")),
        ];
        for (text, sign, want) in cases {
            assert_eq!(
                normalize_number(text, sign).as_deref(),
                want,
                "{text:?} {sign:?}"
            );
        }
    }

    fn table(rows: &[&[&str]]) -> ResultTable {
        ResultTable::new(
            rows.iter()
                .map(|r| r.iter().map(|c| (*c).to_owned()).collect())
                .collect(),
        )
    }

    #[test]
    fn the_decimal_sign_comes_from_the_numbers() {
        let cases: [(&[&[&str]], DecimalSign); 6] = [
            (
                &[&["No", "1"], &["1", "10,05"], &["2", "7,3"]],
                DecimalSign::Comma,
            ),
            (
                &[&["No", "1"], &["1", "10.05"], &["2", "7"]],
                DecimalSign::Point,
            ),
            (
                &[&["No", "1"], &["1", "10.05"], &["2", "7,3"]],
                DecimalSign::Auto,
            ),
            (
                &[&["No", "1"], &["1", "10"], &["2", "7"]],
                DecimalSign::Auto,
            ),
            (&[&["1.2.3", "a,b"], &["1,234.5", "x"]], DecimalSign::Auto),
            (&[], DecimalSign::Auto),
        ];
        for (rows, want) in cases {
            assert_eq!(detect_decimal(&table(rows)), want, "{rows:?}");
        }
    }

    #[test]
    fn the_mapping_is_suggested_from_the_header() {
        // One row per characteristic, descriptive columns first.
        let a = suggest_mapping(&table(&[
            &["Merkmal-Nr.", "Nennmaß", "Toleranz", "SN-1", "SN-2"],
            &["1", "10", "0,1", "10,01", "9,98"],
        ]));
        assert_eq!(a.layout, ImportLayout::CharacteristicRows);
        assert_eq!(a.header_row, Some(1));
        assert_eq!(a.characteristic_column, 0);
        assert_eq!(a.first_value_column, 3);
        assert_eq!(a.decimal, DecimalSign::Comma);

        // A title line above the header, one row per measurement.
        let b = suggest_mapping(&table(&[
            &["Prüfprotokoll"],
            &["Teil", "Merkmal", "Messwert"],
            &["SN-1", "1", "10.01"],
        ]));
        assert_eq!(b.layout, ImportLayout::MeasurementRows);
        assert_eq!(b.header_row, Some(2));
        assert_eq!(
            (b.characteristic_column, b.serial_column, b.value_column),
            (1, 0, 2)
        );
        assert_eq!(b.decimal, DecimalSign::Point);

        // No known header word: the default.
        let c = suggest_mapping(&table(&[&["x", "y"], &["1", "2"]]));
        assert_eq!(c, ImportMapping::default());
        assert_eq!(
            suggest_mapping(&ResultTable::default()),
            ImportMapping::default()
        );
    }

    #[test]
    fn profile_names_are_trimmed_and_limited() {
        assert_eq!(check_profile_name("  CMM run "), Ok("CMM run".to_owned()));
        assert_eq!(check_profile_name("   "), Err(ProfileNameError::Empty));
        assert_eq!(check_profile_name("a\nb"), Err(ProfileNameError::Empty));
        assert_eq!(
            check_profile_name(&"x".repeat(MAX_PROFILE_NAME + 1)),
            Err(ProfileNameError::TooLong)
        );
        assert!(check_profile_name(&"ä".repeat(MAX_PROFILE_NAME)).is_ok());
    }

    #[test]
    fn mappings_survive_json_and_insane_ones_are_found() {
        let mapping = ImportMapping::default();
        let json = serde_json::to_string(&mapping).unwrap_or_default();
        assert_eq!(
            serde_json::from_str::<ImportMapping>(&json).ok(),
            Some(mapping.clone())
        );
        assert!(mapping.is_sane());
        assert!(
            !ImportMapping {
                header_row: Some(0),
                ..mapping.clone()
            }
            .is_sane()
        );
        assert!(
            !ImportMapping {
                serial_column: MAX_COLUMNS,
                ..mapping
            }
            .is_sane()
        );
    }
}
