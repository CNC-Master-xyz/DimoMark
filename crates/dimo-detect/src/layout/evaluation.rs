//! Layout evaluation (spec 08 Evaluation): the layout found on a sheet compared with what is
//! expected, item by item.
//!
//! The expectation of a drawing is a layout truth file, `<name>.layout.json` next to the
//! truth file of the characteristics: per sheet the kind, the zone grid, the title block
//! region and the title block fields. It lists everything that is on the sheet: a field that
//! is not listed is expected to be absent, so a field read from an empty cell counts as wrong.
//! Like every truth file it is written from the drawing, never from the analysis.
//!
//! Tables and views have no expectation yet; their counts are reported as information.

use std::fmt::Write as _;

use dimo_core::Rect;
use dimo_core::characteristic::Unit;
use dimo_core::sheet::{SheetKind, ZoneGrid};
use serde::{Deserialize, Serialize};

use super::{
    Projection, SheetLayout, TitleBlockField, TitleFieldKind, TitleFieldValue, bottom, right,
};

/// Version of the layout truth file format.
pub const LAYOUT_TRUTH_FORMAT_VERSION: u32 = 1;
/// A found rectangle matches the expected one if every edge is within this distance.
pub const RECT_TOLERANCE: f64 = 3.0;

/// A layout truth file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct LayoutTruth {
    /// [`LAYOUT_TRUTH_FORMAT_VERSION`].
    pub format_version: u32,
    /// One entry per sheet.
    pub sheets: Vec<SheetExpectation>,
    /// How the values were obtained.
    pub notes: Vec<String>,
}

/// The expected layout of one sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct SheetExpectation {
    /// Zero based sheet index.
    pub index: u32,
    /// The sheet kind.
    pub kind: SheetKind,
    /// The zone grid, `null` if the sheet has none.
    pub zone_grid: Option<ZoneGrid>,
    /// The title block region, `null` if the sheet has none.
    pub title_block: Option<Rect>,
    /// Every title block field with a value on the sheet.
    pub fields: Vec<ExpectedField>,
}

/// An expected title block field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ExpectedField {
    /// Which field.
    pub kind: TitleFieldKind,
    /// The value in the form of [`field_value`]: the printed text for text fields, `mm` or
    /// `in` for units, `first_angle` or `third_angle` for the projection, `1:2` for a scale,
    /// `ISO 2768-mK` for a general tolerance.
    pub value: String,
}

/// Why a layout truth file was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LayoutTruthError {
    /// The file has a format version this build cannot read.
    #[error("layout truth has format version {found}, this version reads {expected}")]
    Version {
        /// Version in the file.
        found: u32,
        /// Version this build reads.
        expected: u32,
    },
    /// A zone grid in the file is invalid.
    #[error("layout truth sheet {sheet}: {message}")]
    ZoneGrid {
        /// Sheet index.
        sheet: u32,
        /// What is wrong.
        message: String,
    },
}

impl LayoutTruth {
    /// Checks the version and the zone grids.
    pub fn validate(&self) -> Result<(), LayoutTruthError> {
        if self.format_version != LAYOUT_TRUTH_FORMAT_VERSION {
            return Err(LayoutTruthError::Version {
                found: self.format_version,
                expected: LAYOUT_TRUTH_FORMAT_VERSION,
            });
        }
        for sheet in &self.sheets {
            if let Some(grid) = &sheet.zone_grid {
                grid.validate()
                    .map_err(|message| LayoutTruthError::ZoneGrid {
                        sheet: sheet.index,
                        message: message.to_owned(),
                    })?;
            }
        }
        Ok(())
    }
}

/// The value of a found field in the form the truth file uses (see [`ExpectedField::value`]).
pub fn field_value(field: &TitleBlockField) -> String {
    match &field.value {
        TitleFieldValue::Text => field.text.clone(),
        TitleFieldValue::Unit(unit) => match unit {
            Unit::Mm => "mm".to_owned(),
            Unit::In => "in".to_owned(),
            Unit::Deg => "deg".to_owned(),
        },
        TitleFieldValue::Projection(Projection::FirstAngle) => "first_angle".to_owned(),
        TitleFieldValue::Projection(Projection::ThirdAngle) => "third_angle".to_owned(),
        TitleFieldValue::Scale(scale) => scale.to_string(),
        TitleFieldValue::GeneralTolerance(t) => {
            let classes = format!(
                "{}{}",
                t.linear_class.as_deref().unwrap_or_default(),
                t.geometric_class.as_deref().unwrap_or_default()
            );
            if classes.is_empty() {
                t.standard.clone()
            } else {
                format!("{}-{classes}", t.standard)
            }
        }
    }
}

/// What is compared on a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Item {
    /// The sheet kind.
    SheetKind,
    /// The zone grid: rectangle and labels.
    ZoneGrid,
    /// The title block region.
    TitleBlock,
    /// A title block field.
    Field(TitleFieldKind),
}

impl Item {
    /// Every item, in report order.
    pub fn all() -> Vec<Self> {
        let mut items = vec![Self::SheetKind, Self::ZoneGrid, Self::TitleBlock];
        items.extend(TitleFieldKind::ALL.map(Self::Field));
        items
    }

    /// Name in the report.
    pub fn label(self) -> String {
        match self {
            Self::SheetKind => "sheet kind".to_owned(),
            Self::ZoneGrid => "zone grid".to_owned(),
            Self::TitleBlock => "title block region".to_owned(),
            Self::Field(kind) => format!("field {}", kind.as_str()),
        }
    }
}

/// One compared item of one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    /// What was compared.
    pub item: Item,
    /// The expectation, `-` for nothing.
    pub expected: String,
    /// What was found, `-` for nothing.
    pub found: String,
    /// Whether they match.
    pub correct: bool,
    /// Confidence of what was found, if something was found.
    pub confidence: Option<f64>,
}

/// The comparison of one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetResult {
    /// Drawing name.
    pub drawing: String,
    /// Zero based sheet index.
    pub sheet: u32,
    /// One check per [`Item`].
    pub checks: Vec<Check>,
    /// Number of tables found (not compared).
    pub tables: usize,
    /// Number of views found (not compared).
    pub views: usize,
}

const NOTHING: &str = "-";

fn rect_text(r: &Rect) -> String {
    format!(
        "{:.1} {:.1} {:.1} {:.1}",
        r.origin.x, r.origin.y, r.size.width, r.size.height
    )
}

fn grid_text(grid: &ZoneGrid) -> String {
    format!(
        "[{}] x [{}] in {}",
        grid.column_labels.join(" "),
        grid.row_labels.join(" "),
        rect_text(&grid.frame)
    )
}

fn rects_match(a: &Rect, b: &Rect) -> bool {
    (a.origin.x - b.origin.x).abs() <= RECT_TOLERANCE
        && (a.origin.y - b.origin.y).abs() <= RECT_TOLERANCE
        && (right(a) - right(b)).abs() <= RECT_TOLERANCE
        && (bottom(a) - bottom(b)).abs() <= RECT_TOLERANCE
}

/// Compares the layout found on a sheet with its expectation.
pub fn compare(drawing: &str, found: &SheetLayout, expected: &SheetExpectation) -> SheetResult {
    let kind_text = |kind: SheetKind| format!("{kind:?}");
    let mut checks = vec![Check {
        item: Item::SheetKind,
        expected: kind_text(expected.kind),
        found: kind_text(found.kind),
        correct: expected.kind == found.kind,
        confidence: None,
    }];
    let found_grid = found.zone_grid.as_ref();
    checks.push(Check {
        item: Item::ZoneGrid,
        expected: expected
            .zone_grid
            .as_ref()
            .map_or(NOTHING.to_owned(), grid_text),
        found: found_grid.map_or(NOTHING.to_owned(), |z| grid_text(&z.grid)),
        correct: match (&expected.zone_grid, found_grid) {
            (Some(e), Some(f)) => {
                e.column_labels == f.grid.column_labels
                    && e.row_labels == f.grid.row_labels
                    && rects_match(&e.frame, &f.grid.frame)
            }
            (None, None) => true,
            _ => false,
        },
        confidence: found_grid.map(|z| z.confidence),
    });
    let found_block = found.title_block.as_ref();
    checks.push(Check {
        item: Item::TitleBlock,
        expected: expected
            .title_block
            .as_ref()
            .map_or(NOTHING.to_owned(), rect_text),
        found: found_block.map_or(NOTHING.to_owned(), |b| rect_text(&b.region)),
        correct: match (&expected.title_block, found_block) {
            (Some(e), Some(f)) => rects_match(e, &f.region),
            (None, None) => true,
            _ => false,
        },
        confidence: found_block.map(|b| b.confidence),
    });
    for kind in TitleFieldKind::ALL {
        let expected_value = expected
            .fields
            .iter()
            .find(|field| field.kind == kind)
            .map(|field| field.value.clone());
        let found_field = found.field(kind);
        let found_value = found_field.map(field_value);
        checks.push(Check {
            item: Item::Field(kind),
            correct: expected_value == found_value,
            expected: expected_value.unwrap_or_else(|| NOTHING.to_owned()),
            found: found_value.unwrap_or_else(|| NOTHING.to_owned()),
            confidence: found_field.map(|field| field.confidence),
        });
    }
    SheetResult {
        drawing: drawing.to_owned(),
        sheet: expected.index,
        checks,
        tables: found.tables.len(),
        views: found.views.len(),
    }
}

/// All results of one layout evaluation run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutEvaluation {
    /// One result per sheet, in run order.
    pub sheets: Vec<SheetResult>,
}

/// Counts of one item over all sheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ItemTally {
    /// Sheets where the item is expected.
    pub expected: usize,
    /// Of those, sheets where the right value was found.
    pub found: usize,
    /// Of those, sheets where nothing was found.
    pub missed: usize,
    /// Sheets where a wrong value was found, or a value where none is expected.
    pub wrong: usize,
    /// Sheets where the item is not expected and nothing was found.
    pub rightly_absent: usize,
}

impl LayoutEvaluation {
    /// The tally of one item.
    pub fn tally(&self, item: Item) -> ItemTally {
        let mut tally = ItemTally::default();
        for check in self
            .sheets
            .iter()
            .flat_map(|sheet| sheet.checks.iter())
            .filter(|check| check.item == item)
        {
            let expected = check.expected != NOTHING;
            let found = check.found != NOTHING;
            tally.expected += usize::from(expected);
            match (expected, found, check.correct) {
                (true, _, true) => tally.found += 1,
                (true, false, false) => tally.missed += 1,
                (false, false, _) => tally.rightly_absent += 1,
                _ => tally.wrong += 1,
            }
        }
        tally
    }

    /// Checks that failed, with their sheet.
    pub fn failures(&self) -> Vec<(&SheetResult, &Check)> {
        self.sheets
            .iter()
            .flat_map(|sheet| sheet.checks.iter().map(move |check| (sheet, check)))
            .filter(|(_, check)| !check.correct)
            .collect()
    }

    /// True when nothing wrong was found: every found value is the expected one. Missed items
    /// do not fail the run; they are reported.
    pub fn nothing_wrong(&self) -> bool {
        Item::all()
            .into_iter()
            .all(|item| self.tally(item).wrong == 0)
    }

    /// True when every check of every sheet is correct.
    pub fn all_correct(&self) -> bool {
        self.failures().is_empty()
    }

    /// The report as plain text: totals per item, then found against expected per sheet.
    /// With `details` false only sheets with a failed check are listed.
    pub fn report(&self, details: bool) -> String {
        self.report_with(&|_| details)
    }

    /// Like [`Self::report`]; `details` decides per sheet whether all its checks are listed
    /// or only the failed ones.
    pub fn report_with(&self, details: &dyn Fn(&SheetResult) -> bool) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "Layout evaluation (FR-DOC-03, FR-DOC-06, FR-DOC-08; spec 08 stages 1 and 3)"
        );
        let _ = writeln!(
            out,
            "Compared per sheet: sheet kind, zone grid (labels as printed, rectangle within {RECT_TOLERANCE} units), title block region, title block fields. A field that is not expected must not be found."
        );
        let _ = writeln!(
            out,
            "Tables and views are counted only. Confidences are rule based, not calibrated."
        );
        let _ = writeln!(out, "Sheets: {}", self.sheets.len());
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "{:<26} {:>8} {:>6} {:>6} {:>6} {:>14}",
            "item", "expected", "found", "missed", "wrong", "rightly absent"
        );
        for item in Item::all() {
            let t = self.tally(item);
            let _ = writeln!(
                out,
                "{:<26} {:>8} {:>6} {:>6} {:>6} {:>14}",
                item.label(),
                t.expected,
                t.found,
                t.missed,
                t.wrong,
                t.rightly_absent
            );
        }
        let _ = writeln!(out);
        let failures = self.failures().len();
        let _ = writeln!(
            out,
            "Result: {} ({failures} of {} checks differ)",
            if failures == 0 {
                "all found as expected"
            } else if self.nothing_wrong() {
                "nothing wrong found, some items missed"
            } else {
                "wrong values found"
            },
            self.sheets.iter().map(|s| s.checks.len()).sum::<usize>()
        );
        for sheet in &self.sheets {
            let failed = sheet.checks.iter().any(|check| !check.correct);
            let details = details(sheet);
            if !details && !failed {
                continue;
            }
            let _ = writeln!(out);
            let _ = writeln!(
                out,
                "{} sheet {}: {} tables, {} views",
                sheet.drawing,
                sheet.sheet + 1,
                sheet.tables,
                sheet.views
            );
            for check in &sheet.checks {
                if !details && check.correct {
                    continue;
                }
                let confidence = check
                    .confidence
                    .map_or(String::new(), |c| format!(" ({c:.2})"));
                let _ = writeln!(
                    out,
                    "  {} {:<24} expected {} | found {}{confidence}",
                    if check.correct { "ok  " } else { "FAIL" },
                    check.item.label(),
                    check.expected,
                    check.found
                );
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{DetectedZoneGrid, GeneralTolerance, TitleBlock};
    use dimo_core::sheet::Scale;

    fn field(kind: TitleFieldKind, text: &str, value: TitleFieldValue) -> TitleBlockField {
        TitleBlockField {
            kind,
            text: text.to_owned(),
            value,
            region: Rect::new(0.0, 0.0, 10.0, 5.0),
            confidence: 0.85,
        }
    }

    fn layout() -> SheetLayout {
        SheetLayout {
            kind: SheetKind::VectorText,
            frame: None,
            zone_grid: Some(DetectedZoneGrid {
                grid: ZoneGrid {
                    frame: Rect::new(0.0, 0.0, 800.0, 600.0),
                    column_labels: vec!["2".to_owned(), "1".to_owned()],
                    row_labels: vec!["B".to_owned(), "A".to_owned()],
                },
                confidence: 0.95,
                label_regions: Vec::new(),
            }),
            title_block: Some(TitleBlock {
                region: Rect::new(500.0, 500.0, 280.0, 80.0),
                confidence: 0.95,
                fields: vec![
                    field(TitleFieldKind::Material, "S235JR", TitleFieldValue::Text),
                    field(
                        TitleFieldKind::GeneralTolerance,
                        "ISO 2768 - mK",
                        TitleFieldValue::GeneralTolerance(GeneralTolerance {
                            standard: "ISO 2768".to_owned(),
                            linear_class: Some("m".to_owned()),
                            geometric_class: Some("K".to_owned()),
                        }),
                    ),
                    field(
                        TitleFieldKind::Scale,
                        "1 : 2",
                        TitleFieldValue::Scale(Scale {
                            drawing: 1,
                            actual: 2,
                        }),
                    ),
                ],
            }),
            loose_fields: vec![field(
                TitleFieldKind::Units,
                "ALL DIMENSIONS IN MM",
                TitleFieldValue::Unit(Unit::Mm),
            )],
            tables: Vec::new(),
            views: Vec::new(),
        }
    }

    fn expectation() -> SheetExpectation {
        let expect = |kind, value: &str| ExpectedField {
            kind,
            value: value.to_owned(),
        };
        SheetExpectation {
            index: 0,
            kind: SheetKind::VectorText,
            zone_grid: Some(ZoneGrid {
                frame: Rect::new(0.0, 0.0, 800.0, 600.0),
                column_labels: vec!["2".to_owned(), "1".to_owned()],
                row_labels: vec!["B".to_owned(), "A".to_owned()],
            }),
            title_block: Some(Rect::new(501.0, 499.0, 279.0, 81.0)),
            fields: vec![
                expect(TitleFieldKind::Material, "S235JR"),
                expect(TitleFieldKind::GeneralTolerance, "ISO 2768-mK"),
                expect(TitleFieldKind::Scale, "1:2"),
                expect(TitleFieldKind::Units, "mm"),
            ],
        }
    }

    #[test]
    fn matching_layout_has_no_failures() {
        let result = compare("d", &layout(), &expectation());
        assert_eq!(result.checks.len(), Item::all().len());
        let evaluation = LayoutEvaluation {
            sheets: vec![result],
        };
        assert!(evaluation.all_correct(), "{}", evaluation.report(true));
        assert_eq!(
            evaluation
                .tally(Item::Field(TitleFieldKind::Material))
                .found,
            1
        );
        assert_eq!(
            evaluation
                .tally(Item::Field(TitleFieldKind::Revision))
                .rightly_absent,
            1
        );
    }

    #[test]
    fn missed_and_wrong_are_told_apart() {
        let mut expected = expectation();
        // The sheet has a revision the analysis did not find: missed.
        expected.fields.push(ExpectedField {
            kind: TitleFieldKind::Revision,
            value: "B".to_owned(),
        });
        // The material differs, and the scale is not on the sheet at all: wrong.
        expected.fields[0].value = "1.4301".to_owned();
        expected.fields.retain(|f| f.kind != TitleFieldKind::Scale);
        // The grid labels differ: wrong.
        if let Some(grid) = expected.zone_grid.as_mut() {
            grid.column_labels = vec!["1".to_owned(), "2".to_owned()];
        }
        let evaluation = LayoutEvaluation {
            sheets: vec![compare("d", &layout(), &expected)],
        };
        assert_eq!(evaluation.failures().len(), 4);
        assert_eq!(
            evaluation
                .tally(Item::Field(TitleFieldKind::Revision))
                .missed,
            1
        );
        assert_eq!(
            evaluation
                .tally(Item::Field(TitleFieldKind::Material))
                .wrong,
            1
        );
        assert_eq!(
            evaluation.tally(Item::Field(TitleFieldKind::Scale)).wrong,
            1
        );
        assert_eq!(evaluation.tally(Item::ZoneGrid).wrong, 1);
        assert!(!evaluation.nothing_wrong());
        let report = evaluation.report(false);
        assert!(report.contains("FAIL field revision"), "{report}");
        assert!(!report.contains("ok  "), "{report}");
    }

    #[test]
    fn truth_file_round_trips_and_is_validated() {
        let truth = LayoutTruth {
            format_version: LAYOUT_TRUTH_FORMAT_VERSION,
            sheets: vec![expectation()],
            notes: vec!["test".to_owned()],
        };
        let json = serde_json::to_string(&truth).unwrap_or_else(|e| panic!("{e}"));
        let back: LayoutTruth = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(back, truth);
        assert_eq!(back.validate(), Ok(()));
        let mut bad = truth;
        bad.format_version = 9;
        assert!(matches!(
            bad.validate(),
            Err(LayoutTruthError::Version { found: 9, .. })
        ));
    }
}
