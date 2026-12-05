//! Validated tolerance tables and range lookup (T2.2, D-43, FR-TOL-02, FR-TOL-03, FR-TOL-05,
//! FR-TOL-07).
//!
//! A [`Table`] can only be built by [`Table::parse`], which validates the whole file, so every
//! loaded table satisfies the rules listed there.

use std::collections::HashSet;
use std::fmt;

use rust_decimal::Decimal;

use crate::designation::{Fit, Grade};
use crate::error::TableError;
use crate::format::{
    AppliesTo, Bounds, DATE_PATTERN, Deviation, Feature, GeometricCharacteristic, Part, PartKind,
    RangeOf, Row, Status, TableFile, TableHeader, TableKind, ValueUnit,
};

/// One end of a size range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Bound {
    /// The bound value in the table's size unit.
    pub value: Decimal,
    /// Whether the bound itself belongs to the range.
    pub inclusive: bool,
}

/// A size range of a table row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Range {
    /// Lower bound; `None` means the range starts above zero.
    pub min: Option<Bound>,
    /// Upper bound; `None` means the range is open ended.
    pub max: Option<Bound>,
}

impl Range {
    /// Whether `size` lies in this range. Sizes of zero or below lie in no range.
    pub fn contains(&self, size: Decimal) -> bool {
        if size <= Decimal::ZERO {
            return false;
        }
        let above_min = match self.min {
            None => true,
            Some(Bound {
                value,
                inclusive: true,
            }) => size >= value,
            Some(Bound { value, .. }) => size > value,
        };
        let below_max = match self.max {
            None => true,
            Some(Bound {
                value,
                inclusive: true,
            }) => size <= value,
            Some(Bound { value, .. }) => size < value,
        };
        above_min && below_max
    }

    /// The sizes that lie in both ranges. Both ranges must overlap.
    #[must_use]
    pub fn intersect(&self, other: &Range) -> Range {
        // For equal values an exclusive bound is the stricter one.
        let pick = |a: Option<Bound>, b: Option<Bound>, larger: bool| match (a, b) {
            (None, x) | (x, None) => x,
            (Some(a), Some(b)) if a.value == b.value => Some(Bound {
                value: a.value,
                inclusive: a.inclusive && b.inclusive,
            }),
            (Some(a), Some(b)) => Some(if (a.value > b.value) == larger { a } else { b }),
        };
        Range {
            min: pick(self.min, other.min, true),
            max: pick(self.max, other.max, false),
        }
    }

    fn of_row(row: &Row) -> Self {
        Self::of_bounds(&Bounds {
            min_inclusive: row.min_inclusive,
            min_exclusive: row.min_exclusive,
            max_inclusive: row.max_inclusive,
            max_exclusive: row.max_exclusive,
        })
    }

    fn of_bounds(bounds: &Bounds) -> Self {
        let bound = |inclusive: Option<Decimal>, exclusive: Option<Decimal>| {
            inclusive
                .map(|value| Bound {
                    value,
                    inclusive: true,
                })
                .or(exclusive.map(|value| Bound {
                    value,
                    inclusive: false,
                }))
        };
        Self {
            min: bound(bounds.min_inclusive, bounds.min_exclusive),
            max: bound(bounds.max_inclusive, bounds.max_exclusive),
        }
    }

    /// Whether the range has no bounds: it holds for any size.
    pub fn is_unbounded(&self) -> bool {
        self.min.is_none() && self.max.is_none()
    }
}

impl fmt::Display for Range {
    /// Stable English form, e.g. `over 30 up to and including 120`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        match self.min {
            Some(Bound {
                value,
                inclusive: true,
            }) => parts.push(format!("from {value}")),
            Some(Bound { value, .. }) => parts.push(format!("over {value}")),
            None => {}
        }
        match self.max {
            Some(Bound {
                value,
                inclusive: true,
            }) => parts.push(format!("up to and including {value}")),
            Some(Bound { value, .. }) => parts.push(format!("below {value}")),
            None => {}
        }
        if parts.is_empty() {
            parts.push("any size".to_owned());
        }
        f.write_str(&parts.join(" "))
    }
}

/// Why a cell lookup found no value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LookupError {
    /// The table has no part for this dimension type.
    #[error("table {table} has no part for {applies_to:?} dimensions")]
    NoPart {
        /// Table id.
        table: String,
        /// Requested dimension type.
        applies_to: AppliesTo,
    },
    /// The part has no such column (class, grade or letter).
    #[error("part {part} of table {table} has no column {column:?}")]
    UnknownColumn {
        /// Table id.
        table: String,
        /// Part id.
        part: String,
        /// Requested column.
        column: String,
    },
    /// The size is zero or negative.
    #[error("size {size} is not positive")]
    SizeNotPositive {
        /// Requested size.
        size: Decimal,
    },
    /// No row covers the size.
    #[error("size {size} is outside the ranges of part {part} of table {table}")]
    OutOfRange {
        /// Table id.
        table: String,
        /// Part id.
        part: String,
        /// Requested size.
        size: Decimal,
    },
    /// The row covers the size, but the source defines no value for this column.
    #[error("table {table} defines no value for {column} in part {part}, range {range}")]
    NotDefined {
        /// Table id.
        table: String,
        /// Part id.
        part: String,
        /// Requested column.
        column: String,
        /// Range of the row that covers the size.
        range: Range,
    },
    /// The table has no part for this geometric characteristic.
    #[error("table {table} has no part for {characteristic}")]
    NoGeometricPart {
        /// Table id.
        table: String,
        /// Requested characteristic.
        characteristic: GeometricCharacteristic,
    },
    /// The values of the part depend on a length, and none was given.
    #[error("part {part} of table {table} needs a length")]
    LengthRequired {
        /// Table id.
        table: String,
        /// Part id.
        part: String,
    },
    /// The values of the table depend on the workpiece thickness, and none was given.
    #[error("table {table} needs the workpiece thickness")]
    ThicknessRequired {
        /// Table id.
        table: String,
    },
    /// No part covers the workpiece thickness.
    #[error("thickness {thickness} is outside the thickness ranges of table {table}")]
    ThicknessOutOfRange {
        /// Table id.
        table: String,
        /// Requested thickness.
        thickness: Decimal,
    },
}

/// A value found in a part, with the row it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellValue {
    /// The value in the part's value unit.
    pub value: Decimal,
    /// Range of the row the value came from.
    pub range: Range,
}

/// A general tolerance found by [`Table::general`] (FR-TOL-02, FR-TOL-07).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneralTolerance {
    /// Table id.
    pub table: String,
    /// Table version.
    pub version: u32,
    /// Whether the table is still a draft (D-43 badge).
    pub draft: bool,
    /// Part id, e.g. `linear`.
    pub part: String,
    /// Class (column), e.g. `m`.
    pub class: String,
    /// Which size selected the row.
    pub range_of: RangeOf,
    /// Range of the row that covers the size.
    pub range: Range,
    /// The tolerance: deviations are `+value` and `-value`.
    pub value: Decimal,
    /// Unit of `value`.
    pub unit: ValueUnit,
    /// Thickness range of the part, for tables by workpiece thickness (FR-TOL-05).
    pub thickness: Option<Range>,
}

/// A general geometric tolerance found by [`Table::geometric`] (FR-TOL-03, FR-TOL-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeometricTolerance {
    /// Table id.
    pub table: String,
    /// Table version.
    pub version: u32,
    /// Whether the table is still a draft (D-43 badge).
    pub draft: bool,
    /// Part id, e.g. `perpendicularity`.
    pub part: String,
    /// The characteristic asked for.
    pub characteristic: GeometricCharacteristic,
    /// Class (column), e.g. `K`.
    pub class: String,
    /// Which length selected the row.
    pub range_of: RangeOf,
    /// Range of the row that covers the length. Without bounds the value holds for any length.
    pub range: Range,
    /// Width of the tolerance zone in mm.
    pub value: Decimal,
}

/// A validated part, see [`Table::parse`].
#[derive(Debug, Clone, PartialEq)]
pub struct TablePart {
    part: Part,
    ranges: Vec<Range>,
    thickness: Option<Range>,
}

impl TablePart {
    /// Workpiece thickness range the part holds for, if the table goes by thickness.
    pub fn thickness(&self) -> Option<&Range> {
        self.thickness.as_ref()
    }

    fn holds(&self, characteristic: GeometricCharacteristic) -> bool {
        self.part.kind == PartKind::Geometric
            && self
                .part
                .characteristics
                .as_ref()
                .is_some_and(|c| c.contains(&characteristic))
    }

    /// The part as written in the file.
    pub fn data(&self) -> &Part {
        &self.part
    }

    /// Ranges of the rows, in row order.
    pub fn ranges(&self) -> &[Range] {
        &self.ranges
    }

    /// Index of a column.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.part.columns.iter().position(|c| c == name)
    }

    /// Index of the row that covers `size`.
    pub fn row_for(&self, size: Decimal) -> Option<usize> {
        self.ranges.iter().position(|r| r.contains(size))
    }

    /// The value of `column` for `size`, with the range of the row that covers the size.
    pub fn lookup(
        &self,
        table: &str,
        column: &str,
        size: Decimal,
    ) -> Result<CellValue, LookupError> {
        let col = self
            .column(column)
            .ok_or_else(|| LookupError::UnknownColumn {
                table: table.to_owned(),
                part: self.part.id.clone(),
                column: column.to_owned(),
            })?;
        if size <= Decimal::ZERO {
            return Err(LookupError::SizeNotPositive { size });
        }
        let row = self.row_for(size).ok_or_else(|| LookupError::OutOfRange {
            table: table.to_owned(),
            part: self.part.id.clone(),
            size,
        })?;
        let range = self.ranges[row];
        match self.part.rows[row].values[col].0 {
            Some(value) => Ok(CellValue { value, range }),
            None => Err(LookupError::NotDefined {
                table: table.to_owned(),
                part: self.part.id.clone(),
                column: column.to_owned(),
                range,
            }),
        }
    }

    /// Like [`TablePart::lookup`], but the range is widened over the neighbouring rows that hold
    /// the same value in this column. Parts that share one row grid for many columns (the
    /// fundamental deviations of ISO 286) then report the step in which the value is constant.
    pub fn lookup_span(
        &self,
        table: &str,
        column: &str,
        size: Decimal,
    ) -> Result<CellValue, LookupError> {
        let found = self.lookup(table, column, size)?;
        // lookup succeeded, so the column and the row exist.
        let (Some(col), Some(row)) = (self.column(column), self.row_for(size)) else {
            return Ok(found);
        };
        let same = |r: usize| self.part.rows[r].values[col].0 == Some(found.value);
        let mut first = row;
        while first > 0 && same(first - 1) {
            first -= 1;
        }
        let mut last = row;
        while last + 1 < self.part.rows.len() && same(last + 1) {
            last += 1;
        }
        Ok(CellValue {
            value: found.value,
            range: Range {
                min: self.ranges[first].min,
                max: self.ranges[last].max,
            },
        })
    }
}

/// A validated tolerance table.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    origin: String,
    header: TableHeader,
    parts: Vec<TablePart>,
}

impl Table {
    /// Parse and validate a table file. `origin` names the file in error messages, e.g.
    /// `shipped:iso-2768-1.toml` or a path.
    ///
    /// Rules checked here (D-43, FR-TOL-07):
    /// - the TOML matches the format (unknown keys and TOML numbers are refused);
    /// - ids match their patterns, `version` is at least 1, `title` and `source` are not empty;
    /// - a draft has no verification fields, a verified table has both;
    /// - part ids and column names are unique, each row has one value per column;
    /// - rows are ascending and contiguous: a row starts where the previous one ends, with the
    ///   bound belonging to exactly one of them; only the first row may lack a lower bound and
    ///   only the last row may lack an upper bound;
    /// - general and custom tables hold only `symmetric` and `geometric` parts with non
    ///   negative values; one `symmetric` part per dimension type, or one per workpiece
    ///   thickness range, ascending and contiguous like rows; each geometric characteristic in
    ///   at most one part; fit tables hold the parts that the fit expansion needs.
    pub fn parse(origin: &str, text: &str) -> Result<Self, TableError> {
        let file: TableFile = toml::from_str(text).map_err(|e| TableError::Parse {
            origin: origin.to_owned(),
            message: e.to_string().trim_end().to_owned(),
            line: e.span().map(|span| line_of(text, span.start)),
        })?;
        Self::validate(origin, file)
    }

    fn validate(origin: &str, file: TableFile) -> Result<Self, TableError> {
        let invalid = |location: &str, message: String| TableError::Invalid {
            origin: origin.to_owned(),
            location: location.to_owned(),
            message,
        };
        let header = file.table;
        check_header(&header).map_err(|m| invalid("table", m))?;

        let mut ids = HashSet::new();
        let mut roles = HashSet::new();
        let mut characteristics = HashSet::new();
        let mut parts: Vec<TablePart> = Vec::with_capacity(file.parts.len());
        for part in file.parts {
            let location = format!("part {}", part.id);
            if !ids.insert(part.id.clone()) {
                return Err(invalid(&location, "part id is used twice".to_owned()));
            }
            check_part(header.kind, &part).map_err(|m| invalid(&location, m))?;
            if let Some(b) = &part.thickness {
                check_bound_keys(
                    b.min_inclusive,
                    b.min_exclusive,
                    b.max_inclusive,
                    b.max_exclusive,
                )
                .map_err(|m| invalid(&location, format!("thickness: {m}")))?;
            }
            let thickness = part.thickness.as_ref().map(Range::of_bounds);
            if let Some(range) = &thickness {
                check_range(range).map_err(|m| invalid(&location, format!("thickness: {m}")))?;
                // Parts by thickness follow each other like rows.
                let previous = parts
                    .iter()
                    .rev()
                    .find(|p| p.part.applies_to == part.applies_to);
                if let Some(previous) = previous {
                    let follows = previous
                        .thickness
                        .as_ref()
                        .ok_or_else(|| {
                            "the previous part for this dimension type has no thickness".to_owned()
                        })
                        .and_then(|prev| check_follows(prev, range, "part"));
                    follows.map_err(|m| invalid(&location, format!("thickness: {m}")))?;
                }
            } else {
                let role = (part.kind, part.applies_to, part.feature, part.deviation);
                let taken = part.kind != PartKind::Geometric && !roles.insert(role);
                let after_thickness = parts
                    .iter()
                    .any(|p| p.thickness.is_some() && p.part.applies_to == part.applies_to);
                if taken || after_thickness {
                    return Err(invalid(
                        &location,
                        "another part has the same kind, applies_to, feature and deviation"
                            .to_owned(),
                    ));
                }
            }
            for characteristic in part.characteristics.iter().flatten() {
                if !characteristics.insert(*characteristic) {
                    return Err(invalid(
                        &location,
                        format!("{characteristic} is used twice in the table"),
                    ));
                }
            }
            let ranges = check_rows(&part).map_err(|m| invalid(&location, m))?;
            parts.push(TablePart {
                part,
                ranges,
                thickness,
            });
        }
        let table = Self {
            origin: origin.to_owned(),
            header,
            parts,
        };
        if table.header.kind == TableKind::Fit {
            for (kind, feature, deviation) in FIT_PARTS {
                if table.part_by_role(kind, feature, deviation).is_none() {
                    return Err(invalid(
                        "table",
                        format!(
                            "a fit table needs a {kind:?} part{}",
                            match (feature, deviation) {
                                (Some(f), Some(d)) => format!(" for {f:?} {d:?}"),
                                _ => String::new(),
                            }
                        ),
                    ));
                }
            }
        }
        Ok(table)
    }

    /// Where the table was loaded from.
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The `[table]` header.
    pub fn header(&self) -> &TableHeader {
        &self.header
    }

    /// Table id.
    pub fn id(&self) -> &str {
        &self.header.id
    }

    /// Whether the table is still a draft (D-43).
    pub fn is_draft(&self) -> bool {
        self.header.status == Status::Draft
    }

    /// All parts in file order.
    pub fn parts(&self) -> &[TablePart] {
        &self.parts
    }

    /// Class columns of the symmetric parts (general and custom tables), in first seen order,
    /// for choosing a class in the project settings (M2 decision 2).
    pub fn classes(&self) -> Vec<String> {
        let mut classes: Vec<String> = Vec::new();
        for part in &self.parts {
            if part.part.kind != PartKind::Symmetric {
                continue;
            }
            for column in &part.part.columns {
                if !classes.contains(column) {
                    classes.push(column.clone());
                }
            }
        }
        classes
    }

    /// A part by id.
    pub fn part(&self, id: &str) -> Option<&TablePart> {
        self.parts.iter().find(|p| p.part.id == id)
    }

    pub(crate) fn part_by_role(
        &self,
        kind: PartKind,
        feature: Option<Feature>,
        deviation: Option<Deviation>,
    ) -> Option<&TablePart> {
        self.parts.iter().find(|p| {
            p.part.kind == kind && p.part.feature == feature && p.part.deviation == deviation
        })
    }

    /// The general tolerance for a dimension type, class and size (FR-TOL-02, FR-TOL-07).
    ///
    /// `size` is the nominal size, or the shorter leg length for parts with
    /// `range_of = "shorter_leg"` (angles in ISO 2768-1).
    ///
    /// A table by workpiece thickness ([`Table::needs_thickness`]) gives no value here, see
    /// [`Table::general_at`].
    pub fn general(
        &self,
        applies_to: AppliesTo,
        class: &str,
        size: Decimal,
    ) -> Result<GeneralTolerance, LookupError> {
        self.general_at(applies_to, class, size, None)
    }

    /// Whether the general tolerances for this dimension type depend on the workpiece
    /// thickness (thermal cutting, FR-TOL-05).
    pub fn needs_thickness(&self, applies_to: AppliesTo) -> bool {
        self.symmetric_parts(applies_to)
            .next()
            .is_some_and(|p| p.thickness.is_some())
    }

    fn symmetric_parts(&self, applies_to: AppliesTo) -> impl Iterator<Item = &TablePart> {
        self.parts.iter().filter(move |p| {
            p.part.kind == PartKind::Symmetric && p.part.applies_to == Some(applies_to)
        })
    }

    /// [`Table::general`] with the workpiece thickness in mm, which selects the part of a
    /// table by thickness (FR-TOL-05). Other tables ignore it.
    pub fn general_at(
        &self,
        applies_to: AppliesTo,
        class: &str,
        size: Decimal,
        thickness: Option<Decimal>,
    ) -> Result<GeneralTolerance, LookupError> {
        let table = || self.header.id.clone();
        let part = if self.needs_thickness(applies_to) {
            let thickness =
                thickness.ok_or_else(|| LookupError::ThicknessRequired { table: table() })?;
            self.symmetric_parts(applies_to)
                .find(|p| p.thickness.is_some_and(|r| r.contains(thickness)))
                .ok_or_else(|| LookupError::ThicknessOutOfRange {
                    table: table(),
                    thickness,
                })?
        } else {
            self.symmetric_parts(applies_to)
                .next()
                .ok_or_else(|| LookupError::NoPart {
                    table: table(),
                    applies_to,
                })?
        };
        let found = part.lookup(&self.header.id, class, size)?;
        Ok(GeneralTolerance {
            table: self.header.id.clone(),
            version: self.header.version,
            draft: self.is_draft(),
            part: part.part.id.clone(),
            class: class.to_owned(),
            range_of: part.part.range_of,
            range: found.range,
            value: found.value,
            unit: part.part.value_unit,
            thickness: part.thickness,
        })
    }

    /// Class columns of the geometric parts, in first seen order (FR-TOL-03).
    pub fn geometric_classes(&self) -> Vec<String> {
        let mut classes: Vec<String> = Vec::new();
        for part in &self.parts {
            if part.part.kind != PartKind::Geometric {
                continue;
            }
            for column in &part.part.columns {
                if !classes.contains(column) {
                    classes.push(column.clone());
                }
            }
        }
        classes
    }

    /// The general geometric tolerance for a characteristic and class (FR-TOL-03, FR-TOL-05).
    ///
    /// `length` in mm selects the row: the length the part's `range_of` names (the feature
    /// length, the shorter side of a right angle, the longer side of a surface). A part with
    /// one row without bounds needs no length (circular run-out in ISO 2768-2).
    pub fn geometric(
        &self,
        characteristic: GeometricCharacteristic,
        class: &str,
        length: Option<Decimal>,
    ) -> Result<GeometricTolerance, LookupError> {
        let part = self
            .parts
            .iter()
            .find(|p| p.holds(characteristic))
            .ok_or_else(|| LookupError::NoGeometricPart {
                table: self.header.id.clone(),
                characteristic,
            })?;
        let any_length = part.ranges.len() == 1 && part.ranges[0].is_unbounded();
        let length = match length {
            Some(length) => length,
            None if any_length => Decimal::ONE,
            None => {
                return Err(LookupError::LengthRequired {
                    table: self.header.id.clone(),
                    part: part.part.id.clone(),
                });
            }
        };
        let found = part.lookup(&self.header.id, class, length)?;
        Ok(GeometricTolerance {
            table: self.header.id.clone(),
            version: self.header.version,
            draft: self.is_draft(),
            part: part.part.id.clone(),
            characteristic,
            class: class.to_owned(),
            range_of: part.part.range_of,
            range: found.range,
            value: found.value,
        })
    }
}

/// Line (from 1) of byte offset `at` in `text`.
fn line_of(text: &str, at: usize) -> u32 {
    let before = text.get(..at.min(text.len())).unwrap_or(text);
    let breaks = before.bytes().filter(|&b| b == b'\n').count();
    u32::try_from(breaks).unwrap_or(u32::MAX).saturating_add(1)
}

/// Parts every fit table needs (FR-TOL-04).
const FIT_PARTS: [(PartKind, Option<Feature>, Option<Deviation>); 6] = [
    (PartKind::StandardTolerance, None, None),
    (PartKind::Delta, None, None),
    (
        PartKind::FundamentalDeviation,
        Some(Feature::Shaft),
        Some(Deviation::Upper),
    ),
    (
        PartKind::FundamentalDeviation,
        Some(Feature::Shaft),
        Some(Deviation::Lower),
    ),
    (
        PartKind::FundamentalDeviation,
        Some(Feature::Hole),
        Some(Deviation::Upper),
    ),
    (
        PartKind::FundamentalDeviation,
        Some(Feature::Hole),
        Some(Deviation::Lower),
    ),
];

fn matches_pattern(text: &str, allowed: impl Fn(char) -> bool, sep: char) -> bool {
    !text.is_empty()
        && text
            .split(sep)
            .all(|g| !g.is_empty() && g.chars().all(&allowed))
}

fn is_lower_alnum(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit()
}

fn is_date(text: &str) -> bool {
    // DATE_PATTERN: four digits, '-', two digits, '-', two digits.
    debug_assert_eq!(DATE_PATTERN, r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$");
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
}

fn check_header(header: &TableHeader) -> Result<(), String> {
    if !matches_pattern(&header.id, is_lower_alnum, '-') {
        return Err(format!(
            "id {:?} must be lowercase letters and digits joined by '-'",
            header.id
        ));
    }
    if header.version == 0 {
        return Err("version starts at 1".to_owned());
    }
    if header.title.trim().is_empty() {
        return Err("title is empty".to_owned());
    }
    if header.source.trim().is_empty() {
        return Err("source is empty, name the standard, edition and table".to_owned());
    }
    // D-43: the verification fields go with the status, nothing else.
    match header.status {
        Status::Draft => {
            if header.verified_by.is_some() || header.verified_date.is_some() {
                return Err("a draft table has no verification name or date".to_owned());
            }
        }
        Status::Verified => {
            let by = header.verified_by.as_deref().unwrap_or("").trim();
            let date = header.verified_date.as_deref().unwrap_or("");
            if by.is_empty() || !is_date(date) {
                return Err(
                    "a verified table needs the name of the verifier and a date YYYY-MM-DD"
                        .to_owned(),
                );
            }
        }
    }
    Ok(())
}

fn is_grade_column(name: &str) -> bool {
    name.strip_prefix("IT").and_then(Grade::parse).is_some()
}

fn check_part(kind: TableKind, part: &Part) -> Result<(), String> {
    if !matches_pattern(&part.id, is_lower_alnum, '_') {
        return Err("id must be lowercase letters and digits joined by '_'".to_owned());
    }
    if part.source.trim().is_empty() {
        return Err("source is empty".to_owned());
    }
    let mut columns = HashSet::new();
    for column in &part.columns {
        if column.is_empty() || !columns.insert(column.as_str()) {
            return Err(format!("column {column:?} is empty or used twice"));
        }
    }
    let symmetric = part.kind == PartKind::Symmetric;
    let geometric = part.kind == PartKind::Geometric;
    match kind {
        TableKind::General | TableKind::Custom if !symmetric && !geometric => {
            return Err(
                "general and custom tables hold only symmetric and geometric parts".to_owned(),
            );
        }
        TableKind::Fit if symmetric || geometric => {
            return Err("fit tables hold no symmetric parts and no geometric parts".to_owned());
        }
        _ => {}
    }
    if symmetric != part.applies_to.is_some() {
        return Err("applies_to is required for symmetric parts and absent otherwise".to_owned());
    }
    if geometric != part.characteristics.as_ref().is_some_and(|c| !c.is_empty())
        || (!geometric && part.characteristics.is_some())
    {
        return Err(
            "characteristics is required for geometric parts and absent otherwise".to_owned(),
        );
    }
    if part.thickness.is_some() && !symmetric {
        return Err("thickness is only for symmetric parts".to_owned());
    }
    let fundamental = part.kind == PartKind::FundamentalDeviation;
    if fundamental != (part.feature.is_some() && part.deviation.is_some())
        || (!fundamental && (part.feature.is_some() || part.deviation.is_some()))
    {
        return Err(
            "feature and deviation are required for fundamental_deviation parts and absent otherwise"
                .to_owned(),
        );
    }
    let arcmin = part.value_unit == ValueUnit::Arcmin;
    if arcmin != (part.applies_to == Some(AppliesTo::Angular)) {
        return Err("angular parts use value_unit arcmin, all others mm".to_owned());
    }
    match part.kind {
        PartKind::StandardTolerance | PartKind::Delta => {
            if let Some(c) = part.columns.iter().find(|c| !is_grade_column(c)) {
                return Err(format!(
                    "column {c:?} is not a grade IT01, IT0, IT1 to IT18"
                ));
            }
        }
        PartKind::Override => {
            if let Some(c) = part.columns.iter().find(|c| Fit::parse(c).is_none()) {
                return Err(format!("column {c:?} is not a tolerance class such as M6"));
            }
        }
        PartKind::Symmetric | PartKind::FundamentalDeviation | PartKind::Geometric => {}
    }
    if part.range_of == RangeOf::ShorterLeg && part.applies_to != Some(AppliesTo::Angular) {
        return Err("range_of shorter_leg is only for angular parts".to_owned());
    }
    if matches!(part.range_of, RangeOf::ShorterSide | RangeOf::LongerSide) && !geometric {
        return Err(
            "range_of shorter_side and longer_side are only for geometric parts".to_owned(),
        );
    }
    Ok(())
}

/// At most one key per end of a range.
fn check_bound_keys(
    min_inclusive: Option<Decimal>,
    min_exclusive: Option<Decimal>,
    max_inclusive: Option<Decimal>,
    max_exclusive: Option<Decimal>,
) -> Result<(), &'static str> {
    if min_inclusive.is_some() && min_exclusive.is_some() {
        return Err("min_inclusive and min_exclusive together");
    }
    if max_inclusive.is_some() && max_exclusive.is_some() {
        return Err("max_inclusive and max_exclusive together");
    }
    Ok(())
}

/// A range on its own: no negative lower bound, lower bound below the upper bound.
fn check_range(range: &Range) -> Result<(), &'static str> {
    if let Some(min) = range.min
        && min.value < Decimal::ZERO
    {
        return Err("negative lower bound");
    }
    if let (Some(min), Some(max)) = (range.min, range.max)
        && min.value >= max.value
    {
        return Err("lower bound is not below the upper bound");
    }
    Ok(())
}

/// `range` continues `prev` without a gap or an overlap. `what` is `row` or `part`.
fn check_follows(prev: &Range, range: &Range, what: &str) -> Result<(), String> {
    let Some(end) = prev.max else {
        return Err(format!("only the last {what} may omit the upper bound"));
    };
    let Some(start) = range.min else {
        return Err(format!("only the first {what} may omit the lower bound"));
    };
    if end.value != start.value || end.inclusive == start.inclusive {
        return Err(format!(
            "the {what} must start where the previous one ends, with the bound in exactly one of them"
        ));
    }
    Ok(())
}

fn check_rows(part: &Part) -> Result<Vec<Range>, String> {
    let mut ranges: Vec<Range> = Vec::with_capacity(part.rows.len());
    let last = part.rows.len().saturating_sub(1);
    for (i, row) in part.rows.iter().enumerate() {
        let at = |m: &str| format!("row {}: {m}", i + 1);
        check_bound_keys(
            row.min_inclusive,
            row.min_exclusive,
            row.max_inclusive,
            row.max_exclusive,
        )
        .map_err(at)?;
        if row.values.len() != part.columns.len() {
            return Err(at(&format!(
                "{} values for {} columns",
                row.values.len(),
                part.columns.len()
            )));
        }
        let range = Range::of_row(row);
        check_range(&range).map_err(at)?;
        if range.max.is_none() && i != last {
            return Err(at("only the last row may omit the upper bound"));
        }
        if let Some(prev) = ranges.last() {
            check_follows(prev, &range, "row").map_err(|m| at(&m))?;
        }
        let non_negative = matches!(
            part.kind,
            PartKind::Symmetric
                | PartKind::StandardTolerance
                | PartKind::Delta
                | PartKind::Geometric
        );
        if non_negative
            && row
                .values
                .iter()
                .any(|c| c.0.is_some_and(|v| v < Decimal::ZERO))
        {
            return Err(at("negative value in a part that holds magnitudes"));
        }
        if part.kind == PartKind::StandardTolerance
            && row.values.iter().any(|c| c.0 == Some(Decimal::ZERO))
        {
            return Err(at("a standard tolerance is never zero"));
        }
        ranges.push(range);
    }
    Ok(ranges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn d(text: &str) -> Decimal {
        Decimal::from_str(text).unwrap()
    }

    #[test]
    fn range_bounds_follow_inclusivity() {
        let r = Range {
            min: Some(Bound {
                value: d("30"),
                inclusive: false,
            }),
            max: Some(Bound {
                value: d("120"),
                inclusive: true,
            }),
        };
        assert!(!r.contains(d("30")));
        assert!(r.contains(d("30.0001")));
        assert!(r.contains(d("120")));
        assert!(!r.contains(d("120.0001")));
        assert_eq!(r.to_string(), "over 30 up to and including 120");
        let open = Range {
            min: None,
            max: None,
        };
        assert!(!open.contains(d("0")));
        assert!(open.contains(d("0.001")));
    }

    #[test]
    fn intersection_keeps_the_stricter_bound() {
        let b = |v: &str, inclusive| {
            Some(Bound {
                value: d(v),
                inclusive,
            })
        };
        let a = Range {
            min: b("10", false),
            max: b("18", true),
        };
        let c = Range {
            min: None,
            max: b("14", true),
        };
        let both = a.intersect(&c);
        assert_eq!(both.to_string(), "over 10 up to and including 14");
        let open = Range {
            min: b("10", true),
            max: None,
        };
        assert_eq!(a.intersect(&open), a);
    }

    #[test]
    fn date_check() {
        assert!(is_date("2026-10-09"));
        assert!(!is_date("2026-1-09"));
        assert!(!is_date("2026/10/09"));
    }
}
