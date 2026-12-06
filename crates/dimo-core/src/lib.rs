//! Domain model of a DimoMark project: characteristics, balloons, commands with undo and redo, numbering and validation. Pure logic without IO.
//!
//! - [`project::Project`] is the state stored in `project.json`.
//! - [`document::Document`] wraps a project, executes [`command::Command`]s, keeps unlimited
//!   undo and redo, and records [`document::AuditEntry`]s (NFR-REL-02).
//! - Every command returns a [`patch::Patch`] of primitive [`patch::Change`]s for the frontend.
//! - IDs, time and the audit user come from an [`env::Environment`], so the same commands
//!   give the same project (rule 11).
//! - Automation returns [`proposal::Proposal`]s; only an accept command turns them into
//!   characteristics (ADR 0006).
//! - Samples and results ([`measurement`]) and report data ([`report`]) are part of the
//!   project (M3); verdicts are computed by [`evaluation`], never stored.
//! - [`history::characteristic_history`] reads the change history of one characteristic from
//!   the audit log (FR-CHR-10).
//!
//! The `specta` feature derives `specta::Type` on every IPC facing type.

pub mod balloon;
pub mod characteristic;
pub mod command;
pub mod confidence;
pub mod decimal;
pub mod derivation;
pub mod document;
pub mod env;
pub mod evaluation;
pub mod geometric;
pub mod geometry;
pub mod guide;
pub mod hash;
pub mod history;
pub mod id;
pub mod language;
pub mod measurement;
pub mod number;
pub mod numbering;
pub mod patch;
pub mod profile;
pub mod project;
pub mod proposal;
pub mod report;
pub mod result_import;
pub mod review;
pub mod sheet;
pub mod sheet_map;
pub mod source;
pub mod truth;
pub mod zip_host;
pub mod zones;

pub use balloon::{
    BALLOON_METRICS, Balloon, BalloonLayout, BalloonMetrics, BalloonShape, BalloonStyle,
    BalloonStyleOverride, Color, UNITS_PER_MM,
};
pub use characteristic::{
    Characteristic, CharacteristicKind, CharacteristicStatus, Classification, DimensionRole,
    FieldError, FieldValue, Inspection, InvalidLength, Length, Origin, RevisionState, SourceRegion,
    TextSource, ToleranceRule, Unit,
};
pub use command::{
    BalloonMove, BalloonTransfer, Command, CommandError, RejectReason, off_sheet_balloons,
};
pub use confidence::{Confidence, ConfidenceField, FieldConfidence, Permille};
pub use derivation::{
    DerivationHint, DerivationRule, GeometricDerivation, GeometricLength, RangeBound, SizeRange,
    TableLookup, TableRef, ToleranceDerivation, UnitConversion,
};
pub use document::{AuditAction, AuditEntry, Document};
pub use env::{Environment, FixedEnvironment, Timestamp};
pub use evaluation::{
    LimitPosition, MeasurementState, OverallVerdict, RowState, SampleState, Verdict, VerdictCounts,
    evaluate, limit_position, measured_characteristics, measurement_state,
};
pub use geometric::{
    DatumModifier, DatumReference, FrameKind, FrameSegment, GeometricFrame, GeometricSymbol,
    ToleranceModifier, ZoneShape,
};
pub use geometry::{OrientedBox, Point, Rect, Size};
pub use guide::{GuideProgress, GuideStep, GuideStepState, guide_progress};
pub use history::{
    ChangeSource, CharacteristicField, HistoryAction, HistoryEntry, changed_since_issued_report,
    characteristic_history,
};
pub use id::{BalloonId, CharId, ProposalId, RevisionId, SampleId, SheetId};
pub use language::Language;
pub use measurement::{
    AttributeValue, ImportSample, ImportedResult, ImportedSample, MAX_SAMPLES, MAX_SAMPLES_PER_ADD,
    MeasurementResult, ResultCell, ResultEntry, ResultParseError, ResultSource, ResultType,
    ResultValue, Sample, SampleField, SerialError,
};
pub use number::DisplayNumber;
pub use numbering::{NumberedCharacteristic, NumberingPreview};
pub use patch::{Change, Patch};
pub use profile::{
    Profile, ProfileBalloon, ProfileClassification, ProfileDecimalRule, ProfileExport,
    ProfileHeader, ProfileNumbering, ProfilePreview, ProfileSetting, ProfileSkip, ProfileTolerance,
    SkipReason,
};
pub use project::{
    CustomTable, DecimalPlaceRule, DeleteCheck, InsertPolicy, LockReason, MultiInstance, Numbering,
    NumberingLock, NumberingSettings, NumberingStrategy, Project, ProjectInfo, ProjectInfoField,
    ProjectSettings, TableClass, ToleranceField, ToleranceSettings, UnitRounding,
};
pub use proposal::{
    BalloonPlacement, EngineVersion, LinkKind, LinkTarget, ParseHint, ParseIssue, PendingProposal,
    Proposal, ProposalLink, REVISION_ENGINE,
};
pub use report::{
    IssuedReport, ReportFormat, ReportInfo, ReportInfoField, ReportKind, TemplateRef,
};
pub use result_import::{
    ConflictPolicy, DecimalSign, ImportConflict, ImportIssue, ImportIssueReason, ImportLayout,
    ImportMapping, ImportPlan, ImportPreview, ImportProfile, MappingProblem, ProfileNameError,
    ResultTable, check_profile_name, detect_decimal, normalize_number, plan_import,
    suggest_mapping,
};
pub use review::{
    ReviewBacklog, ReviewBatch, ReviewCounts, ReviewEntry, ReviewFilter, ReviewItem, ReviewQueue,
    ReviewStateFilter, review_backlog, review_queue,
};
pub use sheet::{
    DrawingRevision, IgnoredRegion, Rotation, Scale, Sha256Hex, Sheet, SheetField, SheetKind,
    SheetView, TitleBlock, TitleBlockField, TitleBlockKey, ZoneGrid,
};
pub use sheet_map::{Homography, SheetMap};
pub use source::{
    DrawingSource, ImageEdit, ImageFormat, ImagePoint, Orientation, Paper, PaperSize, SheetCorners,
    Trim,
};
pub use zones::{AxisScheme, LabelKind, ZoneAxis, ZoneGridEdit, ZoneGridForm, zone_grid_form};

/// The JSON schema of `project.json` content ([`Project`]), with object keys sorted.
pub fn project_schema() -> serde_json::Value {
    truth::sort_keys(schemars::schema_for!(Project).to_value())
}
