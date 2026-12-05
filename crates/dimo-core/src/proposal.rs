//! Proposals: what automation suggests before the user accepts it (data model `Proposal`,
//! ADR 0006, FR-REC-02).
//!
//! Recognition (box select in M2, auto detection in M4) never changes characteristics. It
//! returns [`Proposal`]s. There are two ways from a proposal to a characteristic, both one undo
//! step:
//!
//! - Box select shows its proposals on a card and sends them back with
//!   [`Command::AcceptProposals`](crate::command::Command::AcceptProposals). They are never
//!   stored.
//! - A detection job stores its proposals in the project as [`PendingProposal`]s with
//!   [`Command::AddProposals`](crate::command::Command::AddProposals) (data model
//!   `PROJECT ||--o{ PROPOSAL`). The review queue edits them with
//!   [`Command::UpdateProposal`](crate::command::Command::UpdateProposal), accepts them with
//!   [`Command::AcceptPending`](crate::command::Command::AcceptPending), marks them rejected
//!   with [`Command::SetProposalsRejected`](crate::command::Command::SetProposalsRejected) or
//!   removes them with [`Command::DiscardProposals`](crate::command::Command::DiscardProposals).
//!
//! Commands on proposals change proposals only; accepting adds new characteristics and never
//! changes existing ones (FR-REV-06).

use rust_decimal::Decimal;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::characteristic::{
    Characteristic, CharacteristicKind, Classification, DimensionRole, FieldError, FieldValue,
    Length, Origin, SourceRegion, Unit,
};
use crate::confidence::Confidence;
use crate::decimal::decimal_option_schema;
use crate::derivation::ToleranceDerivation;
use crate::geometric::GeometricFrame;
use crate::geometry::Point;
use crate::id::{CharId, ProposalId};
use crate::number::DisplayNumber;

/// Where the balloon of an accepted proposal goes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct BalloonPlacement {
    /// Balloon center in sheet space.
    pub position: Point,
    /// Leader anchor on the feature in sheet space.
    pub anchor: Point,
}

/// A callout text that could not be parsed (spec 08 stage 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ParseIssue {
    /// Byte position in the raw text where parsing stopped.
    pub position: u32,
    /// What the parser expected there, in English.
    pub expected: String,
}

/// Something the parser assumed that the user should check (spec 08 stage 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ParseHint {
    /// The unit inch was read from the notation (fraction or no leading zero), not from an
    /// explicit unit marker (D-20).
    InchFromNotation,
    /// Tolerance lines stacked above each other were joined.
    StackedLinesJoined,
    /// A decimal comma was read as decimal point.
    DecimalComma,
}

/// Engine name of the revision comparison (FR-RVC-03). A pending proposal whose `engines`
/// name it was found as new text on a new drawing revision; accepting it gives a
/// characteristic with revision state `new`.
pub const REVISION_ENGINE: &str = "dimo-revision";

/// Name and version of an engine that took part in making a proposal (data model `Proposal`:
/// "job ID and engine versions"), for example the callout parser or the tolerance engine.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct EngineVersion {
    /// Engine name, such as `dimo-notation`.
    pub name: String,
    /// Engine version, such as the crate version.
    pub version: String,
}

impl EngineVersion {
    /// An engine version from name and version.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
        }
    }
}

/// What a link of a proposal points at (FR-CHR-03, FR-CHR-06): a characteristic of the
/// project, or another pending proposal that is not a characteristic yet.
///
/// When proposals are accepted, a link to a proposal accepted in the same command becomes a
/// link to its new characteristic; a link to a proposal that stays pending is dropped. Pending
/// proposals that point at an accepted proposal are changed to point at its characteristic, so
/// accepting the parent first and the child later keeps the link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LinkTarget {
    /// A characteristic of the project.
    Characteristic {
        /// The characteristic.
        id: CharId,
    },
    /// A pending proposal of the project.
    Proposal {
        /// The proposal.
        id: ProposalId,
    },
}

/// Which link of a proposal a [`ProposalLink`] sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// `parent`: `from` is a part of `to` (FR-CHR-03).
    Parent,
    /// `flag_note`: `from` carries the flag of the note `to` (FR-CHR-06).
    FlagNote,
}

/// A link between two proposals of one
/// [`Command::AddProposals`](crate::command::Command::AddProposals), by their positions in the
/// command. Proposal IDs are given when the command runs, so a detection job cannot name them
/// before; it names positions and the command stores the link as a [`LinkTarget::Proposal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProposalLink {
    /// Zero based position of the proposal that gets the link.
    pub from: u32,
    /// Zero based position of the proposal it points at. Not `from`.
    pub to: u32,
    /// Which link.
    pub kind: LinkKind,
}

/// A proposal stored in the project until the user accepts or discards it (data model
/// `PROJECT ||--o{ PROPOSAL`, ADR 0006, FR-REV-01).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct PendingProposal {
    /// Stable ID, given when the proposal is stored.
    pub id: ProposalId,
    /// True if the user rejected the proposal (FR-REV-01, FR-REV-04). A rejected proposal
    /// stays in the project, out of the review queue, so a later detection run can skip what
    /// the user already refused, and the coverage view counts its text as handled (FR-REV-05).
    pub rejected: bool,
    /// The proposed characteristic, with job ID and engine versions.
    pub proposal: Proposal,
}

/// A suggested characteristic (data model `Proposal`, ADR 0006): characteristic fields plus
/// source region, origin, balloon placement, parse hints, confidence, job ID and engine
/// versions.
///
/// The frontend may change the fields before accepting, like any typed value. Limits are stored
/// as proposed, they are not derived again from nominal and deviations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Proposal {
    /// What the characteristic describes.
    pub kind: CharacteristicKind,
    /// Text as read from the drawing.
    pub requirement_text: String,
    /// Nominal value.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub nominal: Option<Decimal>,
    /// Unit of nominal, deviations and limits.
    pub unit: Option<Unit>,
    /// Upper deviation.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub upper_dev: Option<Decimal>,
    /// Lower deviation.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub lower_dev: Option<Decimal>,
    /// Upper limit.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub upper_limit: Option<Decimal>,
    /// Lower limit.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub lower_limit: Option<Decimal>,
    /// Fit designation such as `H7`.
    pub fit: Option<String>,
    /// Which rule produced the limits (FR-TOL-08).
    pub derivation: Option<ToleranceDerivation>,
    /// Number of features, from `4X` or `2 PL`. At least 1.
    pub quantity: u32,
    /// False for reference and basic dimensions (D-25, FR-CHR-08).
    pub inspect: bool,
    /// Region and text the proposal was read from (FR-CHR-09).
    pub source: SourceRegion,
    /// How the proposal was made, e.g. `box_select`.
    pub origin: Origin,
    /// Where the balloon goes when accepted.
    pub placement: BalloonPlacement,
    /// Why the text could not be parsed, if it could not. Such a proposal has no limits.
    pub parse_error: Option<ParseIssue>,
    /// Assumptions of the parser to check.
    pub parse_hints: Vec<ParseHint>,
    /// The recognition job that made the proposal, if it ran as a job or was numbered like one.
    /// Proposals of one box selection share it. Missing in audit entries written before T2.6,
    /// which read as `null`.
    #[serde(default)]
    pub job_id: Option<u32>,
    /// Engines that made the proposal, in pipeline order (parser, then interpreter). Missing in
    /// audit entries written before T2.6, which read as empty.
    #[serde(default)]
    pub engines: Vec<EngineVersion>,
    /// Shorter leg of an angle entered on the card (T2.9a), in the unit of the sheet. Stored on
    /// the accepted characteristic. Missing in audit entries written before T2.9a, which read
    /// as `null`.
    #[serde(default)]
    pub shorter_leg: Option<Length>,
    /// Toleranced, basic or reference dimension (FR-CHR-08).
    pub role: DimensionRole,
    /// Importance class, proposed from a marker symbol of the profile (D-26); `none` if no
    /// marker was found.
    pub classification: Classification,
    /// The feature control frame of a geometric tolerance (FR-REC-06).
    pub geometric: Option<GeometricFrame>,
    /// The characteristic or proposal this one is a part of (FR-CHR-03).
    pub parent: Option<LinkTarget>,
    /// The flag note this one carries the flag of (FR-CHR-06).
    pub flag_note: Option<LinkTarget>,
    /// Confidence of recognition, overall and per field (FR-REC-10, spec 08 stage 8); `null`
    /// if the engine gives none (box select before M4).
    pub confidence: Option<Confidence>,
}

impl Proposal {
    /// A proposal for the callout in `source` with nothing read yet: kind `other`, no values,
    /// quantity 1, inspected, no hints, no job, no engines, no links, no confidence. Engines
    /// start here and fill in what they read.
    pub fn new(source: SourceRegion, origin: Origin, placement: BalloonPlacement) -> Self {
        Self {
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
            inspect: true,
            source,
            origin,
            placement,
            parse_error: None,
            parse_hints: Vec::new(),
            job_id: None,
            engines: Vec::new(),
            shorter_leg: None,
            role: DimensionRole::Normal,
            classification: Classification::None,
            geometric: None,
            parent: None,
            flag_note: None,
            confidence: None,
        }
    }

    /// Sets field values in the given order, with the rules of
    /// [`Characteristic::set_values`]: limits follow nominal and deviations, text is trimmed,
    /// a frame and a confidence are checked. Used by
    /// [`Command::UpdateProposal`](crate::command::Command::UpdateProposal).
    ///
    /// `parent` and `flag_note` values point at characteristics
    /// ([`LinkTarget::Characteristic`]). Fields a proposal does not have are refused with
    /// [`FieldError::NotOnProposal`]: inspection method, gauge, sampling, frequency, status,
    /// comment, revision state and sources (the source region changes with the command's own
    /// `source`).
    pub fn set_values(&mut self, values: &[FieldValue]) -> Result<(), FieldError> {
        use FieldValue as V;
        if values.iter().any(|v| {
            matches!(
                v,
                V::InspectionMethod(_)
                    | V::Gauge(_)
                    | V::Sampling(_)
                    | V::Frequency(_)
                    | V::Status(_)
                    | V::Comment(_)
                    | V::RevisionState(_)
                    | V::Sources(_)
            )
        }) {
            return Err(FieldError::NotOnProposal);
        }
        // One rule set for both: the values pass through a characteristic.
        let nil = CharId::from_uuid(uuid::Uuid::nil());
        let mut c = Characteristic::manual(nil, DisplayNumber::plain(1));
        c.kind = self.kind;
        c.requirement_text.clone_from(&self.requirement_text);
        c.nominal = self.nominal;
        c.unit = self.unit;
        c.upper_dev = self.upper_dev;
        c.lower_dev = self.lower_dev;
        c.upper_limit = self.upper_limit;
        c.lower_limit = self.lower_limit;
        c.fit.clone_from(&self.fit);
        c.derivation.clone_from(&self.derivation);
        c.quantity = self.quantity;
        c.inspect = self.inspect;
        c.origin = self.origin;
        c.shorter_leg = self.shorter_leg;
        c.role = self.role;
        c.classification = self.classification;
        c.geometric.clone_from(&self.geometric);
        c.confidence.clone_from(&self.confidence);
        c.set_values(values)?;
        self.kind = c.kind;
        self.requirement_text = c.requirement_text;
        self.nominal = c.nominal;
        self.unit = c.unit;
        self.upper_dev = c.upper_dev;
        self.lower_dev = c.lower_dev;
        self.upper_limit = c.upper_limit;
        self.lower_limit = c.lower_limit;
        self.fit = c.fit;
        self.derivation = c.derivation;
        self.quantity = c.quantity;
        self.inspect = c.inspect;
        self.origin = c.origin;
        self.shorter_leg = c.shorter_leg;
        self.role = c.role;
        self.classification = c.classification;
        self.geometric = c.geometric;
        self.confidence = c.confidence;
        for value in values {
            match value {
                V::Parent(id) => self.parent = id.map(|id| LinkTarget::Characteristic { id }),
                V::FlagNote(id) => {
                    self.flag_note = id.map(|id| LinkTarget::Characteristic { id });
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Checks what can be checked without the project: quantity at least 1, a valid source
    /// region, finite placement, a valid frame and confidence.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.quantity == 0 {
            return Err("quantity must be at least 1");
        }
        if !self.source.region.is_valid() {
            return Err("the source region needs a finite position and a positive size");
        }
        let finite = |p: Point| p.x.is_finite() && p.y.is_finite();
        if !finite(self.placement.position) || !finite(self.placement.anchor) {
            return Err("balloon position and anchor must be finite");
        }
        if let Some(frame) = &self.geometric {
            frame.validate()?;
        }
        if self.confidence.as_ref().is_some_and(|c| !c.is_valid()) {
            return Err("confidence fields must be sorted, one entry per field");
        }
        Ok(())
    }
}
