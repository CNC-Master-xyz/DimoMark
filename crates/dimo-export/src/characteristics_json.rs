//! The characteristic list as JSON for other systems (FR-AUT-02, FR-EXP-11).
//!
//! One document per project: the format name and version, the part and the current drawing
//! revision, and every characteristic that is not rejected, in display number order, with its
//! values, limits, tolerance rule, geometric frame, location and review state. Decimals are
//! strings, exactly as in `project.json`, so no number is rounded on the way. The text depends
//! on the project only: no clock, no random values (rule 11). The format is described in
//! `docs/user/en/cli.md` and published as `docs/schema/characteristics.schema.json`
//! ([`schema_json`]).

use dimo_core::characteristic::{
    Characteristic, CharacteristicKind, CharacteristicStatus, Classification, DimensionRole,
    Inspection, Origin, RevisionState, SourceRegion, TextSource, Unit,
};
use dimo_core::decimal::{decimal_option_schema, serde_str_nullable};
use dimo_core::{
    CharId, Confidence, DisplayNumber, GeometricFrame, OrientedBox, Point, Project, ResultType,
    Sha256Hex, Sheet, ZoneGrid,
};
use dimo_io::export::{list_rows, list_sheet_number};
use rust_decimal::Decimal;
use schemars::JsonSchema;
use serde::Serialize;

/// The `format` value of the document.
pub const FORMAT: &str = "dimo.characteristics";

/// The `format_version` of the document. Raised when a key is removed or changes its meaning;
/// a new key does not raise it.
pub const FORMAT_VERSION: u32 = 1;

/// The characteristic list of a project.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct CharacteristicList {
    /// Always `dimo.characteristics`.
    #[schemars(extend("const" = "dimo.characteristics"))]
    pub format: String,
    /// Version of this format, currently 1.
    pub format_version: u32,
    /// The part the drawing describes.
    pub project: ListProject,
    /// The current drawing revision.
    pub drawing: ListDrawing,
    /// The characteristics in display number order, rejected ones left out. Equal numbers keep
    /// the placement order.
    pub characteristics: Vec<ListCharacteristic>,
}

/// Part data of the project. Empty text means not set.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct ListProject {
    /// Part number.
    pub part_number: String,
    /// Part name.
    pub part_name: String,
    /// Customer.
    pub customer: String,
    /// Order or purchase reference.
    pub order_reference: String,
}

/// The current drawing revision of the project.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct ListDrawing {
    /// File name at import, without directories.
    pub file_name: String,
    /// SHA-256 of the imported file, 64 lowercase hex digits.
    #[schemars(with = "String")]
    pub sha256: Sha256Hex,
    /// Revision label of the drawing, for example `B`. Empty if unknown.
    pub revision: String,
    /// The sheets of the revision in page order.
    pub sheets: Vec<ListSheet>,
}

/// One sheet of the current drawing revision.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct ListSheet {
    /// Sheet number, starting at 1: the page of the file.
    pub number: u32,
    /// Width in PDF user units (1/72 inch), unrotated.
    pub width: f64,
    /// Height in PDF user units, unrotated.
    pub height: f64,
    /// Length unit of the dimensions on the sheet.
    pub unit: Unit,
}

/// One characteristic of the list.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct ListCharacteristic {
    /// Stable ID of the characteristic, a UUID. Never changes, unlike the number.
    #[schemars(with = "String")]
    pub id: CharId,
    /// Display number such as `12`, `12.1` or `12A`, as a string.
    pub number: DisplayNumber,
    /// What the characteristic describes.
    pub kind: CharacteristicKind,
    /// `normal`, `basic` or `reference`.
    pub role: DimensionRole,
    /// Text as it appears on the drawing.
    pub requirement_text: String,
    /// Nominal value as an exact decimal string, or null.
    #[serde(with = "serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    pub nominal: Option<Decimal>,
    /// Upper deviation as an exact decimal string, or null.
    #[serde(with = "serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    pub upper_deviation: Option<Decimal>,
    /// Lower deviation as an exact decimal string, or null.
    #[serde(with = "serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    pub lower_deviation: Option<Decimal>,
    /// Upper limit as an exact decimal string, or null.
    #[serde(with = "serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    pub upper_limit: Option<Decimal>,
    /// Lower limit as an exact decimal string, or null.
    #[serde(with = "serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    pub lower_limit: Option<Decimal>,
    /// Unit of nominal, deviations and limits, or null.
    pub unit: Option<Unit>,
    /// Fit designation such as `H7`, or null.
    pub fit: Option<String>,
    /// Code of the rule that produced the limits: `explicit`, `fit`, `drawing_rule`, `general`,
    /// `decimal_rule`, `custom_table`, `manual`, `no_tolerance_defined`, or null if none was
    /// recorded.
    pub tolerance_rule: Option<String>,
    /// True if the limits came from a tolerance table that is still a draft.
    pub tolerance_draft: bool,
    /// The feature control frame of a geometric tolerance, as in `project.json`, or null.
    pub geometric: Option<GeometricFrame>,
    /// Number of features the characteristic stands for. At least 1.
    pub quantity: u32,
    /// `critical`, `major`, `minor`, `key` or `none`.
    pub classification: Classification,
    /// Inspection method, gauge, sampling and frequency. Empty text means not set.
    pub inspection: Inspection,
    /// How the characteristic is measured: `variable` (a value against limits) or `attribute`
    /// (ok or not ok).
    pub result_type: ResultType,
    /// False for reference and basic dimensions unless the user switched it on.
    pub inspect: bool,
    /// `proposed`, `accepted` or `verified`.
    pub status: CharacteristicStatus,
    /// How the characteristic came into the project.
    pub origin: Origin,
    /// What the current drawing revision did to the characteristic.
    pub revision_state: RevisionState,
    /// The characteristic this one is a part of, or null.
    #[schemars(with = "Option<String>")]
    pub parent: Option<CharId>,
    /// Free text.
    pub comment: String,
    /// Sheet number (from 1) of the region the characteristic was read from, else of its first
    /// balloon; null if it has neither.
    pub sheet: Option<u32>,
    /// Zone of the first balloon on the drawing frame, else of the center of the source
    /// region; null without a zone grid or outside it.
    pub zone: Option<ListZone>,
    /// The balloons of the characteristic in placement order.
    pub balloons: Vec<ListBalloon>,
    /// The first region of the drawing the characteristic was read from, or null.
    pub source: Option<ListSource>,
    /// Confidence of recognition, overall and per field, or null for a characteristic made by
    /// hand.
    pub confidence: Option<Confidence>,
}

/// A zone of the drawing frame.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct ListZone {
    /// Row label then column label as printed on the frame, for example `C4`.
    pub label: String,
    /// Column label, for example `4`.
    pub column: String,
    /// Row label, for example `C`.
    pub row: String,
}

/// A balloon on a sheet.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct ListBalloon {
    /// Sheet number, starting at 1.
    pub sheet: u32,
    /// Zone of the balloon, or null.
    pub zone: Option<ListZone>,
    /// Center of the balloon in sheet space (PDF user units, origin top left).
    pub position: Point,
    /// End of the leader line on the feature, in sheet space.
    pub anchor: Point,
}

/// The region of the drawing a characteristic was read from.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct ListSource {
    /// Sheet number, starting at 1.
    pub sheet: u32,
    /// Oriented box in sheet space: center, size before rotation and the angle in degrees.
    pub region: OrientedBox,
    /// `manual`, `pdf_text` or `ocr` with the engine and its model version.
    pub text_source: TextSource,
    /// Raw recognized text, or null.
    pub raw_text: Option<String>,
}

impl CharacteristicList {
    /// The list of `project`: its current revision and the characteristics that are not
    /// rejected.
    pub fn of(project: &Project) -> Self {
        let revision = project.current_revision();
        let sheets = revision.map(|r| r.sheets.as_slice()).unwrap_or_default();
        Self {
            format: FORMAT.to_owned(),
            format_version: FORMAT_VERSION,
            project: ListProject {
                part_number: project.info.part_number.clone(),
                part_name: project.info.part_name.clone(),
                customer: project.info.customer.clone(),
                order_reference: project.info.order_reference.clone(),
            },
            drawing: ListDrawing {
                file_name: revision.map(|r| r.file_name.clone()).unwrap_or_default(),
                sha256: revision.map_or_else(|| Sha256Hex::of(b""), |r| r.sha256),
                revision: revision.map(|r| r.label.clone()).unwrap_or_default(),
                sheets: sheets
                    .iter()
                    .map(|s| ListSheet {
                        number: s.index + 1,
                        width: s.size.width,
                        height: s.size.height,
                        unit: s.unit,
                    })
                    .collect(),
            },
            characteristics: list_rows(project)
                .into_iter()
                .map(|c| ListCharacteristic::of(project, c))
                .collect(),
        }
    }

    /// The document as text: pretty printed with two spaces, keys in the order of the structs,
    /// a final newline. Same project, same text.
    pub fn to_json(&self) -> String {
        // Serializing these types cannot fail: no maps with non text keys, finite numbers
        // (a non finite sheet size would be written as null).
        let mut text = serde_json::to_string_pretty(self).unwrap_or_default();
        text.push('\n');
        text
    }
}

impl ListCharacteristic {
    fn of(project: &Project, c: &Characteristic) -> Self {
        let balloons: Vec<ListBalloon> = project
            .balloons_of(c.id)
            .filter_map(|b| {
                let sheet = project.sheet(b.sheet)?;
                Some(ListBalloon {
                    sheet: sheet.index + 1,
                    zone: zone_of(sheet, b.position),
                    position: b.position,
                    anchor: b.anchor,
                })
            })
            .collect();
        let source = c.sources.first().and_then(|s| source_of(project, s));
        let zone = balloons.first().and_then(|b| b.zone.clone()).or_else(|| {
            let source = c.sources.first()?;
            zone_of(project.sheet(source.sheet)?, source.region.center)
        });
        Self {
            id: c.id,
            number: c.number,
            kind: c.kind,
            role: c.role,
            requirement_text: c.requirement_text.clone(),
            nominal: c.nominal,
            upper_deviation: c.upper_dev,
            lower_deviation: c.lower_dev,
            upper_limit: c.upper_limit,
            lower_limit: c.lower_limit,
            unit: c.unit,
            fit: c.fit.clone(),
            tolerance_rule: c.derivation.as_ref().map(|d| d.rule.id()),
            tolerance_draft: c.derivation.as_ref().is_some_and(|d| d.draft),
            geometric: c.geometric.clone(),
            quantity: c.quantity,
            classification: c.classification,
            inspection: c.inspection.clone(),
            result_type: c.effective_result_type(),
            inspect: c.inspect,
            status: c.status,
            origin: c.origin,
            revision_state: c.revision_state,
            parent: c.parent,
            comment: c.comment.clone(),
            sheet: list_sheet_number(project, c),
            zone,
            balloons,
            source,
            confidence: c.confidence.clone(),
        }
    }
}

fn source_of(project: &Project, source: &SourceRegion) -> Option<ListSource> {
    Some(ListSource {
        sheet: project.sheet(source.sheet)?.index + 1,
        region: source.region,
        text_source: source.text_source.clone(),
        raw_text: source.raw_text.clone(),
    })
}

/// The zone of `at` on `sheet`: `None` without a valid grid or outside its frame.
fn zone_of(sheet: &Sheet, at: Point) -> Option<ListZone> {
    let grid: &ZoneGrid = sheet.zone_grid.as_ref().filter(|g| g.validate().is_ok())?;
    let frame = grid.frame;
    let cell = |value: f64, start: f64, length: f64, count: usize| -> Option<usize> {
        if !(value >= start && value <= start + length) {
            return None;
        }
        let steps = (0..count)
            .take_while(|i| {
                let edge = start
                    + length * f64::from(u32::try_from(*i + 1).unwrap_or(u32::MAX))
                        / f64::from(u32::try_from(count).unwrap_or(u32::MAX));
                value >= edge
            })
            .count();
        Some(steps.min(count - 1))
    };
    let column = cell(at.x, frame.origin.x, frame.size.width, grid.columns())?;
    let row = cell(at.y, frame.origin.y, frame.size.height, grid.rows())?;
    let (column, row) = (
        grid.column_labels.get(column)?.clone(),
        grid.row_labels.get(row)?.clone(),
    );
    Some(ListZone {
        label: format!("{row}{column}"),
        column,
        row,
    })
}

/// The JSON Schema of [`CharacteristicList`], keys sorted, pretty printed with a final newline,
/// as published in `docs/schema/characteristics.schema.json`.
pub fn schema_json() -> String {
    let schema = sort_keys(schemars::schema_for!(CharacteristicList).to_value());
    // Serializing a `Value` cannot fail: all keys are strings.
    let mut text = serde_json::to_string_pretty(&schema).unwrap_or_default();
    text.push('\n');
    text
}

/// Object keys sorted recursively, so the schema text does not depend on map ordering.
fn sort_keys(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k, sort_keys(v)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sort_keys).collect()),
        other => other,
    }
}
