//! Characteristics (data model 07, FR-CHR-01, FR-CHR-02, FR-CHR-03, FR-CHR-06, FR-CHR-08,
//! FR-CHR-09).
//!
//! The enums [`CharacteristicKind`], [`Unit`] and [`ToleranceRule`] are shared with the corpus
//! truth format (T0.10). [`Characteristic`] is the entity stored in `project.json`.

use rust_decimal::Decimal;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::confidence::Confidence;
use crate::decimal::{OptionalDecimal, decimal_option_schema, decimal_schema};
use crate::derivation::ToleranceDerivation;
use crate::geometric::GeometricFrame;
use crate::geometry::OrientedBox;
use crate::id::{CharId, SheetId};
use crate::measurement::ResultType;
use crate::number::DisplayNumber;

/// What a characteristic describes (data model `Characteristic.kind`, FR-CHR-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CharacteristicKind {
    /// Linear size or distance.
    Linear,
    /// Diameter (`Ø`, `⌀`, `DIA`).
    Diameter,
    /// Radius (`R`).
    Radius,
    /// Spherical radius (`SR`).
    SphericalRadius,
    /// Angle.
    Angle,
    /// Chamfer, e.g. `1x45°`.
    Chamfer,
    /// Thread, e.g. `M8x1.25-6H`.
    Thread,
    /// Counterbore.
    Counterbore,
    /// Countersink.
    Countersink,
    /// Depth of a hole or pocket.
    Depth,
    /// Surface texture requirement.
    SurfaceTexture,
    /// Geometric tolerance (feature control frame).
    Geometric,
    /// Text note with an inspectable requirement.
    Note,
    /// Flag note, linked from a flag symbol.
    FlagNote,
    /// Material or process requirement, e.g. hardness or coating.
    MaterialProcess,
    /// Anything else. Default for a characteristic placed by hand before its kind is known.
    Other,
}

/// Unit of a nominal value and its limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// Millimeter.
    Mm,
    /// Inch.
    In,
    /// Degree of angle (decimal degrees).
    Deg,
}

impl Unit {
    /// True for length units.
    pub fn is_length(self) -> bool {
        matches!(self, Self::Mm | Self::In)
    }
}

/// Millimetres per inch, exact.
const MM_PER_INCH: Decimal = Decimal::from_parts(254, 0, 0, false, 1);

/// A length with its unit, such as the shorter leg of an angle (T2.9a). Serialized as
/// `{ "value": "40", "unit": "mm" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Length {
    /// The value in `unit`.
    #[serde(with = "crate::decimal::serde_str")]
    #[schemars(schema_with = "decimal_schema")]
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub value: Decimal,
    /// A length unit: `mm` or `in`.
    pub unit: Unit,
}

impl Length {
    /// The length in mm, exact (inch times 25.4). `None` for a unit that is not a length.
    pub fn to_mm(self) -> Option<Decimal> {
        match self.unit {
            Unit::Mm => Some(self.value),
            Unit::In => self.value.checked_mul(MM_PER_INCH),
            Unit::Deg => None,
        }
    }

    /// A length typed by the user in `unit` (the sheet unit): a positive decimal number with a
    /// decimal point or comma, such as `40`, `12,5` or `.75`. `None` for anything else.
    pub fn parse(text: &str, unit: Unit) -> Option<Self> {
        if !unit.is_length() {
            return None;
        }
        let text = text.trim().replace(',', ".");
        let text = if text.starts_with('.') {
            format!("0{text}")
        } else {
            text
        };
        let value = crate::decimal::parse_decimal(&text)?;
        (value > Decimal::ZERO).then_some(Self { value, unit })
    }

    /// A length typed into an optional field such as the shorter leg of an angle (T2.9a), in
    /// `unit` (the sheet unit): empty or blank text is no length, any other text must parse
    /// with [`Self::parse`].
    pub fn parse_optional(text: &str, unit: Unit) -> Result<Option<Self>, InvalidLength> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        Self::parse(text, unit)
            .map(Some)
            .ok_or_else(|| InvalidLength(text.to_owned()))
    }
}

/// Text typed as a length that is not a positive number in a length unit.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a positive number")]
pub struct InvalidLength(pub String);

/// Which rule produced the limits of a characteristic (data model `ToleranceDerivation`,
/// precedence FR-TOL-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ToleranceRule {
    /// Explicit tolerance on the callout (deviations, `±`, limits). Wins over a fit table.
    Explicit,
    /// Fit designation expanded with the ISO 286 tables.
    Fit,
    /// Drawing specific rule such as a variable table or a local note.
    DrawingRule,
    /// General tolerance standard from the title block.
    General,
    /// Decimal place rule from the title block.
    DecimalRule,
    /// Custom tolerance table.
    CustomTable,
    /// The callout has no tolerance and the drawing declares no general tolerance.
    /// The characteristic is flagged for review and has no limits.
    NoToleranceDefined,
}

impl ToleranceRule {
    /// True if this rule produces upper and lower limits.
    pub fn yields_limits(self) -> bool {
        !matches!(self, Self::NoToleranceDefined)
    }
}

/// Importance class of a characteristic (FR-CHR-02). Default `none` (D-26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    /// Critical characteristic.
    Critical,
    /// Major characteristic.
    Major,
    /// Minor characteristic.
    Minor,
    /// Key characteristic.
    Key,
    /// Not classified.
    #[default]
    None,
}

/// Whether a dimension is toleranced, basic or for reference (FR-CHR-08, D-25).
///
/// Independent of the kind: a diameter can be basic. Recognition sets it from the frame around
/// a basic dimension or the parentheses of a reference dimension, together with
/// `inspect = false`; the user may switch `inspect` back on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum DimensionRole {
    /// An ordinary requirement with a tolerance of its own or a general one. Also the value
    /// for notes and everything that is not a dimension.
    #[default]
    Normal,
    /// Basic (theoretically exact) dimension: no tolerance of its own, the tolerance is in a
    /// feature control frame.
    Basic,
    /// Reference dimension: for information, no tolerance.
    Reference,
}

impl DimensionRole {
    /// The role a tolerance derivation states with its reference or basic hint (D-25);
    /// `normal` without a derivation or hint.
    pub fn of(derivation: Option<&ToleranceDerivation>) -> Self {
        use crate::derivation::DerivationHint as H;
        let hints = derivation.map_or(&[][..], |d| d.hints.as_slice());
        if hints.contains(&H::BasicDimension) {
            Self::Basic
        } else if hints.contains(&H::ReferenceDimension) {
            Self::Reference
        } else {
            Self::Normal
        }
    }
}

/// What a new drawing revision did to a characteristic (FR-RVC-03).
///
/// Set by the revision import when it maps the characteristics of the old revision onto the
/// new one, and cleared back to `unchanged` by the user after review. In a project with one
/// revision every characteristic is `unchanged`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RevisionState {
    /// Found unchanged on the current revision, or never compared.
    #[default]
    Unchanged,
    /// Found on the current revision with a different requirement; to be reviewed.
    Changed,
    /// Not found on the current revision. The characteristic is kept with its number and
    /// results; its balloons stay on the sheets of the old revision.
    Removed,
    /// First seen on the current revision.
    New,
}

/// Review state of a characteristic (data model `status`, FR-REV-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CharacteristicStatus {
    /// Suggested by automation, not yet reviewed.
    Proposed,
    /// Accepted by the user. Characteristics placed by hand start here.
    Accepted,
    /// Checked by a second look.
    Verified,
    /// Kept for traceability but not inspected.
    Rejected,
}

/// How a characteristic came into the project (data model `origin`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Placed by hand.
    Manual,
    /// Read from a box the user drew (M2).
    BoxSelect,
    /// Accepted from automatic detection (M4).
    AutoDetect,
    /// Carried over from an earlier drawing revision by the revision import (M6, FR-RVC-03).
    CarriedOver,
}

/// How a characteristic is inspected (FR-CHR-02). Empty text means not set.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Inspection {
    /// Inspection method, e.g. `CMM` or `visual`.
    pub method: String,
    /// Gauge or measuring instrument.
    pub gauge: String,
    /// Sampling plan, e.g. `100%` or `5 per lot`.
    pub sampling: String,
    /// Inspection frequency.
    pub frequency: String,
}

/// Where the text of a source region came from (data model `SourceRegion`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TextSource {
    /// Region drawn by the user; no text was read.
    Manual,
    /// Text objects of the PDF.
    PdfText,
    /// Optical character recognition.
    Ocr {
        /// OCR engine name.
        engine: String,
        /// Model version of the engine.
        model_version: String,
    },
}

/// The region of a sheet a characteristic was read from (FR-CHR-09).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct SourceRegion {
    /// Sheet that holds the region.
    pub sheet: SheetId,
    /// Oriented box in sheet space.
    pub region: OrientedBox,
    /// Where the text came from.
    pub text_source: TextSource,
    /// Raw recognized text, if any text was read.
    pub raw_text: Option<String>,
}

/// One inspectable characteristic (data model 07, FR-CHR-01, FR-CHR-02).
///
/// Optional values are written as `null` in `project.json`, so every key is always present.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Characteristic {
    /// Stable ID, never changes (FR-BAL-09).
    pub id: CharId,
    /// Display number such as `12`, `12.1` or `12A`. Follows the placement order while
    /// numbering is unlocked (D-21); kept when numbering is locked, where added characteristics
    /// are numbered by the insert policy (D-23, FR-BAL-11).
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub number: DisplayNumber,
    /// What the characteristic describes.
    pub kind: CharacteristicKind,
    /// Text as it appears on the drawing.
    pub requirement_text: String,
    /// Nominal value.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub nominal: Option<Decimal>,
    /// Unit of nominal, deviations and limits.
    pub unit: Option<Unit>,
    /// Upper deviation, kept for display.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub upper_dev: Option<Decimal>,
    /// Lower deviation, kept for display.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub lower_dev: Option<Decimal>,
    /// Upper limit, always stored explicitly.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub upper_limit: Option<Decimal>,
    /// Lower limit, always stored explicitly.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub lower_limit: Option<Decimal>,
    /// Fit designation such as `H7`.
    pub fit: Option<String>,
    /// Which rule produced the limits (FR-TOL-08). `null` if no rule was recorded, e.g. for a
    /// characteristic without values.
    pub derivation: Option<ToleranceDerivation>,
    /// Number of features the characteristic stands for, from `4X` or `2 PL` (D-22). At least 1.
    pub quantity: u32,
    /// Importance class.
    pub classification: Classification,
    /// How the characteristic is inspected.
    pub inspection: Inspection,
    /// False for reference and basic dimensions (D-25).
    pub inspect: bool,
    /// Review state.
    pub status: CharacteristicStatus,
    /// How the characteristic came into the project.
    pub origin: Origin,
    /// Regions of the drawing the characteristic was read from (FR-CHR-09).
    pub sources: Vec<SourceRegion>,
    /// Free text.
    pub comment: String,
    /// Length of the shorter leg of an angle, as entered in the unit of its sheet (T2.9a). It
    /// selects the ISO 2768-1 angular general tolerance and is kept for re-interpretation.
    /// Written as `null` when absent (files of schema version 2 without the key get `null` from
    /// the migration to version 3).
    pub shorter_leg: Option<Length>,
    /// How the characteristic is measured (FR-MEA-06, M3 decision 4). Changed only with
    /// [`Command::SetResultType`](crate::command::Command::SetResultType).
    pub result_type: ResultType,
    /// Toleranced, basic or reference dimension (FR-CHR-08, D-25).
    pub role: DimensionRole,
    /// The feature control frame of a geometric tolerance (FR-REC-06, FR-CHR-03); `null` for
    /// everything else.
    pub geometric: Option<GeometricFrame>,
    /// The characteristic this one is a part of (FR-CHR-03), for example the dimension a
    /// feature control frame is attached to. One level only: a parent has no parent. Cleared
    /// when the parent is deleted.
    pub parent: Option<CharId>,
    /// The flag note this characteristic carries the flag of (FR-CHR-06), normally a
    /// characteristic of kind `flag_note`, on any sheet. Cleared when the note is deleted.
    pub flag_note: Option<CharId>,
    /// Confidence of recognition, overall and per field (FR-REC-10); `null` for
    /// characteristics made by hand.
    pub confidence: Option<Confidence>,
    /// What the current drawing revision did to the characteristic (FR-RVC-03).
    pub revision_state: RevisionState,
}

impl Characteristic {
    /// A characteristic placed by hand: kind `other`, no values, quantity 1, inspected,
    /// accepted.
    pub fn manual(id: CharId, number: DisplayNumber) -> Self {
        Self {
            id,
            number,
            kind: CharacteristicKind::Other,
            requirement_text: String::new(),
            nominal: None,
            unit: None,
            upper_dev: None,
            lower_dev: None,
            upper_limit: None,
            lower_limit: None,
            fit: None,
            derivation: None,
            quantity: 1,
            classification: Classification::None,
            inspection: Inspection::default(),
            inspect: true,
            status: CharacteristicStatus::Accepted,
            origin: Origin::Manual,
            sources: Vec::new(),
            comment: String::new(),
            shorter_leg: None,
            result_type: ResultType::Auto,
            role: DimensionRole::Normal,
            geometric: None,
            parent: None,
            flag_note: None,
            confidence: None,
            revision_state: RevisionState::Unchanged,
        }
    }

    /// The result type in effect: [`ResultType::Variable`] or [`ResultType::Attribute`], never
    /// [`ResultType::Auto`]. Auto is variable if the characteristic has an upper or lower
    /// limit, otherwise attribute (M3 decision 4).
    pub fn effective_result_type(&self) -> ResultType {
        match self.result_type {
            ResultType::Auto if self.upper_limit.is_some() || self.lower_limit.is_some() => {
                ResultType::Variable
            }
            ResultType::Auto => ResultType::Attribute,
            other => other,
        }
    }

    /// Sets field values in the given order (FR-CHR-02).
    ///
    /// Limits follow the deviations when the values change the nominal or a deviation but no
    /// limit: with nominal and both deviations present, the limits become nominal plus
    /// deviation; with a deviation missing, limits derived from deviations are cleared, so no
    /// stale limit stays. Limits set explicitly in the same values are kept as given, and
    /// explicit limits of a characteristic without deviations survive nominal edits.
    ///
    /// If the limits change and the values set no derivation, the derivation becomes `manual`,
    /// or `null` when both limits are cleared (FR-TOL-08).
    pub fn set_values(&mut self, values: &[FieldValue]) -> Result<(), FieldError> {
        let limits_before = (self.upper_limit, self.lower_limit);
        let mut derivation_set = false;
        let mut nominal_touched = false;
        let mut deviation_touched = false;
        let mut limit_touched = false;
        for value in values {
            match value {
                FieldValue::Kind(kind) => self.kind = *kind,
                FieldValue::RequirementText(text) => self.requirement_text = text.trim().into(),
                FieldValue::Nominal(v) => (self.nominal, nominal_touched) = (v.0, true),
                FieldValue::Unit(unit) => self.unit = *unit,
                FieldValue::UpperDev(v) => (self.upper_dev, deviation_touched) = (v.0, true),
                FieldValue::LowerDev(v) => (self.lower_dev, deviation_touched) = (v.0, true),
                FieldValue::UpperLimit(v) => (self.upper_limit, limit_touched) = (v.0, true),
                FieldValue::LowerLimit(v) => (self.lower_limit, limit_touched) = (v.0, true),
                FieldValue::Fit(fit) => {
                    self.fit = fit
                        .as_deref()
                        .map(str::trim)
                        .filter(|f| !f.is_empty())
                        .map(str::to_owned);
                }
                FieldValue::Quantity(0) => return Err(FieldError::ZeroQuantity),
                FieldValue::Quantity(q) => self.quantity = *q,
                FieldValue::Classification(c) => self.classification = *c,
                FieldValue::InspectionMethod(text) => self.inspection.method.clone_from(text),
                FieldValue::Gauge(text) => self.inspection.gauge.clone_from(text),
                FieldValue::Sampling(text) => self.inspection.sampling.clone_from(text),
                FieldValue::Frequency(text) => self.inspection.frequency.clone_from(text),
                FieldValue::Inspect(inspect) => self.inspect = *inspect,
                FieldValue::Status(status) => self.status = *status,
                FieldValue::Comment(text) => self.comment.clone_from(text),
                FieldValue::ShorterLeg(leg) => self.shorter_leg = *leg,
                FieldValue::Derivation(derivation) => {
                    (self.derivation, derivation_set) = (derivation.clone(), true);
                }
                FieldValue::Role(role) => self.role = *role,
                FieldValue::Geometric(frame) => {
                    if let Some(frame) = frame {
                        frame.validate().map_err(FieldError::InvalidGeometric)?;
                    }
                    self.geometric.clone_from(frame);
                }
                FieldValue::Parent(parent) => self.parent = *parent,
                FieldValue::FlagNote(note) => self.flag_note = *note,
                FieldValue::Confidence(confidence) => {
                    if confidence.as_ref().is_some_and(|c| !c.is_valid()) {
                        return Err(FieldError::InvalidConfidence);
                    }
                    self.confidence.clone_from(confidence);
                }
                FieldValue::RevisionState(state) => self.revision_state = *state,
                FieldValue::Origin(origin) => self.origin = *origin,
                FieldValue::Sources(sources) => self.sources.clone_from(sources),
            }
        }
        if (nominal_touched || deviation_touched) && !limit_touched {
            match (self.nominal, self.upper_dev, self.lower_dev) {
                (Some(nominal), Some(upper), Some(lower)) => {
                    self.upper_limit = nominal.checked_add(upper);
                    self.lower_limit = nominal.checked_add(lower);
                }
                // Limits that came from deviations would be stale.
                (_, upper, lower) if deviation_touched || upper.is_some() || lower.is_some() => {
                    self.upper_limit = None;
                    self.lower_limit = None;
                }
                // Only explicit limits, no deviations: keep them.
                _ => {}
            }
        }
        // FR-TOL-08: limits changed by hand come from no rule any more.
        if !derivation_set && (self.upper_limit, self.lower_limit) != limits_before {
            self.derivation = if self.upper_limit.is_none() && self.lower_limit.is_none() {
                None
            } else {
                Some(ToleranceDerivation::manual())
            };
        }
        Ok(())
    }
}

/// One field value of a characteristic, used by commands that create or edit characteristics.
///
/// Serialized as `{ "field": "nominal", "value": "12.5" }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "field", content = "value", rename_all = "snake_case")]
pub enum FieldValue {
    /// Kind.
    Kind(CharacteristicKind),
    /// Requirement text; leading and trailing white space is removed.
    RequirementText(String),
    /// Nominal value.
    Nominal(OptionalDecimal),
    /// Unit.
    Unit(Option<Unit>),
    /// Upper deviation.
    UpperDev(OptionalDecimal),
    /// Lower deviation.
    LowerDev(OptionalDecimal),
    /// Upper limit.
    UpperLimit(OptionalDecimal),
    /// Lower limit.
    LowerLimit(OptionalDecimal),
    /// Fit designation; empty text clears it.
    Fit(Option<String>),
    /// Quantity, at least 1.
    Quantity(u32),
    /// Classification.
    Classification(Classification),
    /// Inspection method.
    InspectionMethod(String),
    /// Gauge.
    Gauge(String),
    /// Sampling plan.
    Sampling(String),
    /// Inspection frequency.
    Frequency(String),
    /// Whether the characteristic is inspected.
    Inspect(bool),
    /// Review state.
    Status(CharacteristicStatus),
    /// Comment.
    Comment(String),
    /// Which rule produced the limits (FR-TOL-08), set together with the limits it explains.
    Derivation(Option<ToleranceDerivation>),
    /// Shorter leg of an angle (T2.9a), set together with the limits it gives.
    ShorterLeg(Option<Length>),
    /// Toleranced, basic or reference dimension (FR-CHR-08). Does not change `inspect`; set
    /// both in one command.
    Role(DimensionRole),
    /// Feature control frame (FR-REC-06); `null` removes it. Checked with
    /// [`GeometricFrame::validate`].
    Geometric(Option<GeometricFrame>),
    /// Parent of a composite characteristic (FR-CHR-03); `null` removes the link. The command
    /// checks that the parent exists, is another characteristic and has no parent itself, and
    /// that this characteristic is no parent of others.
    Parent(Option<CharId>),
    /// Flag note the characteristic carries the flag of (FR-CHR-06); `null` removes the link.
    /// The command checks that it exists and is another characteristic.
    FlagNote(Option<CharId>),
    /// Confidence of recognition (FR-REC-10); `null` removes it.
    Confidence(Option<Confidence>),
    /// What the current drawing revision did to the characteristic (FR-RVC-03).
    RevisionState(RevisionState),
    /// How the characteristic came into the project. For the revision import, which marks
    /// what it carried over as `carried_over` (FR-RVC-03).
    Origin(Origin),
    /// The regions the characteristic was read from, replaced as a whole (FR-CHR-09). For
    /// the revision import, which moves a characteristic to the sheets of the new revision.
    /// The command checks that every sheet exists and every region is valid.
    Sources(Vec<SourceRegion>),
}

/// A field value that cannot be stored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FieldError {
    /// Quantity 0.
    #[error("quantity must be at least 1")]
    ZeroQuantity,
    /// A feature control frame that breaks the rules of
    /// [`GeometricFrame::validate`](crate::geometric::GeometricFrame::validate).
    #[error("invalid feature control frame: {0}")]
    InvalidGeometric(&'static str),
    /// A confidence whose fields are not sorted or not unique.
    #[error("confidence fields must be sorted, one entry per field")]
    InvalidConfidence,
    /// A field that proposals do not have, in
    /// [`Command::UpdateProposal`](crate::command::Command::UpdateProposal).
    #[error("proposals have no such field")]
    NotOnProposal,
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn dec(text: &str) -> Option<Decimal> {
        crate::decimal::parse_decimal(text)
    }

    fn sample() -> Characteristic {
        Characteristic::manual(
            CharId::from_uuid(Uuid::from_u128(7)),
            crate::number::DisplayNumber::plain(1),
        )
    }

    #[test]
    fn limits_follow_nominal_and_deviations() {
        let mut c = sample();
        c.set_values(&[
            FieldValue::Nominal(dec("30").into()),
            FieldValue::UpperDev(dec("0.021").into()),
            FieldValue::LowerDev(dec("0").into()),
        ])
        .unwrap();
        assert_eq!((c.upper_limit, c.lower_limit), (dec("30.021"), dec("30")));

        // Changing the nominal later moves the limits with it, exactly.
        c.set_values(&[FieldValue::Nominal(dec("12.5").into())])
            .unwrap();
        assert_eq!(c.upper_limit.unwrap().to_string(), "12.521");
        assert_eq!(c.lower_limit.unwrap().to_string(), "12.5");
    }

    /// Regression: clearing a deviation left limits that later nominal edits never updated.
    #[test]
    fn clearing_a_deviation_clears_derived_limits() {
        let mut c = sample();
        c.set_values(&[
            FieldValue::Nominal(dec("30").into()),
            FieldValue::UpperDev(dec("0.021").into()),
            FieldValue::LowerDev(dec("0").into()),
        ])
        .unwrap();
        c.set_values(&[FieldValue::UpperDev(None.into())]).unwrap();
        assert_eq!((c.upper_limit, c.lower_limit), (None, None));
        c.set_values(&[FieldValue::Nominal(dec("12.5").into())])
            .unwrap();
        assert_eq!((c.upper_limit, c.lower_limit), (None, None));
    }

    #[test]
    fn explicit_limits_without_deviations_survive_nominal_edits() {
        let mut c = sample();
        c.set_values(&[
            FieldValue::Nominal(dec("10").into()),
            FieldValue::UpperLimit(dec("10.2").into()),
            FieldValue::LowerLimit(dec("9.9").into()),
        ])
        .unwrap();
        c.set_values(&[FieldValue::Nominal(dec("10.0").into())])
            .unwrap();
        assert_eq!((c.upper_limit, c.lower_limit), (dec("10.2"), dec("9.9")));
    }

    #[test]
    fn explicit_limits_win_over_deviations() {
        let mut c = sample();
        c.set_values(&[
            FieldValue::Nominal(dec("10").into()),
            FieldValue::UpperDev(dec("0.1").into()),
            FieldValue::LowerDev(dec("-0.1").into()),
            FieldValue::UpperLimit(dec("10.05").into()),
        ])
        .unwrap();
        assert_eq!(c.upper_limit, dec("10.05"));
        assert_eq!(c.lower_limit, None);
    }

    #[test]
    fn rejects_zero_quantity_and_trims_text() {
        let mut c = sample();
        assert_eq!(
            c.set_values(&[FieldValue::Quantity(0)]),
            Err(FieldError::ZeroQuantity)
        );
        c.set_values(&[
            FieldValue::RequirementText("  Ø8 H7 ".into()),
            FieldValue::Fit(Some(" ".into())),
        ])
        .unwrap();
        assert_eq!(c.requirement_text, "Ø8 H7");
        assert_eq!(c.fit, None);
    }

    // T2.9a: the shorter leg as typed in the sheet unit, and its exact value in mm.
    #[test]
    fn lengths_parse_and_convert_exactly() {
        let cases = [
            ("40", Unit::Mm, Some(("40", "40"))),
            (" 12,5 ", Unit::Mm, Some(("12.5", "12.5"))),
            (".75", Unit::In, Some(("0.75", "19.050"))),
            ("1.5", Unit::In, Some(("1.5", "38.10"))),
            ("0.3937", Unit::In, Some(("0.3937", "9.99998"))),
            ("0", Unit::Mm, None),
            ("-5", Unit::Mm, None),
            ("4o", Unit::Mm, None),
            ("", Unit::Mm, None),
            ("1 1/2", Unit::In, None),
            ("40", Unit::Deg, None),
        ];
        for (text, unit, want) in cases {
            let got = Length::parse(text, unit).map(|l| (l.value, l.to_mm()));
            let want = want.map(|(v, mm)| (dec(v).unwrap(), dec(mm)));
            assert_eq!(got, want, "{text:?} {unit:?}");
        }
        let deg = Length {
            value: Decimal::ONE,
            unit: Unit::Deg,
        };
        assert_eq!(deg.to_mm(), None);
    }

    /// MF F2: the empty rule of optional length fields such as the shorter leg (T2.9a).
    #[test]
    fn optional_lengths_are_empty_or_positive() {
        assert_eq!(Length::parse_optional("", Unit::Mm), Ok(None));
        assert_eq!(Length::parse_optional("  ", Unit::In), Ok(None));
        assert_eq!(
            Length::parse_optional(" 40 ", Unit::Mm),
            Ok(Length::parse("40", Unit::Mm))
        );
        for bad in ["0", "-1", "x", "40"] {
            let unit = if bad == "40" { Unit::Deg } else { Unit::Mm };
            assert_eq!(
                Length::parse_optional(bad, unit),
                Err(InvalidLength(bad.to_owned())),
                "{bad}"
            );
        }
    }

    #[test]
    fn field_values_use_adjacent_tags_and_decimal_strings() {
        let value = FieldValue::Nominal(dec("12.50").into());
        let json = serde_json::to_value(&value).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "field": "nominal", "value": "12.50" })
        );
        assert_eq!(serde_json::from_value::<FieldValue>(json).unwrap(), value);
        let cleared = serde_json::json!({ "field": "upper_limit", "value": null });
        assert_eq!(
            serde_json::from_value::<FieldValue>(cleared).unwrap(),
            FieldValue::UpperLimit(None.into())
        );
        let float = serde_json::json!({ "field": "nominal", "value": 12.5 });
        assert!(serde_json::from_value::<FieldValue>(float).is_err());
    }
}
