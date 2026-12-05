//! Commands: the only way to change a project (05 Architecture, principle 1, ADR 0001).
//!
//! A [`Command`] says what the user wants. [`execute`] checks it against the project and
//! compiles it into primitive [`Change`]s, applying each one as it goes. If any step fails,
//! the changes made so far are rolled back and the project is unchanged.
//!
//! Handlers live in one submodule per area (characteristics, proposals, balloons, sheets,
//! revisions, numbering, settings, measurement, reports). Numbering rules (D-21, D-23) live in
//! `command::numbering`: see [`Numbering`](crate::project::Numbering).

mod balloons;
mod characteristics;
mod image;
mod measurement;
mod numbering;
mod proposals;
mod reject;
mod reports;
mod revisions;
mod settings;
mod sheets;

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::balloon::{BalloonStyle, BalloonStyleOverride};
use crate::characteristic::{CharacteristicStatus, FieldError, FieldValue, SourceRegion};
use crate::env::Environment;
use crate::geometry::{OrientedBox, Point};
use crate::id::{BalloonId, CharId, ProposalId, RevisionId, SampleId, SheetId};
use crate::measurement::{
    ImportedResult, ImportedSample, MAX_SAMPLES, MAX_SAMPLES_PER_ADD, ResultCell, ResultEntry,
    ResultParseError, ResultType, SampleField, SerialError,
};
use crate::patch::{Change, ChangeError, invert};
use crate::profile::Profile;
use crate::project::{
    DecimalPlaceRule, LockReason, NumberingSettings, NumberingStrategy, Project, ProjectInfoField,
    TableClass, ToleranceField, ToleranceSettings,
};
use crate::proposal::{BalloonPlacement, Proposal, ProposalLink};
use crate::report::{ReportFormat, ReportInfoField, ReportKind, TemplateRef};
use crate::sheet::{
    DrawingRevision, IgnoredRegion, Sha256Hex, SheetField, SheetView, TitleBlock, TitleBlockField,
    ZoneGrid,
};
use crate::sheet_map::SheetMap;
use crate::source::ImageEdit;

pub use image::off_sheet_balloons;
pub use reject::RejectReason;

/// New position of one balloon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct BalloonMove {
    /// The balloon.
    pub id: BalloonId,
    /// New center.
    pub position: Point,
    /// New leader anchor; `null` keeps the current one.
    pub anchor: Option<Point>,
}

/// A balloon moved to a sheet, used by [`Command::TransferBalloons`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct BalloonTransfer {
    /// The balloon.
    pub id: BalloonId,
    /// The sheet it moves to, in any revision.
    pub sheet: SheetId,
    /// New center on that sheet.
    pub position: Point,
    /// New leader anchor on that sheet.
    pub anchor: Point,
}

/// A change the user asks for. Every command is undoable as one step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// Adds a characteristic with one balloon (FR-BAL-01). Unlocked: at the end of the
    /// placement order, numbered by it (D-21). Locked: numbered by the insert policy and placed
    /// in number order (D-23, FR-BAL-11).
    AddCharacteristic {
        /// Sheet the balloon and region are on.
        sheet: SheetId,
        /// Balloon center.
        position: Point,
        /// Leader anchor on the feature.
        anchor: Point,
        /// Region the user drew around the callout, if any (FR-CHR-09).
        region: Option<OrientedBox>,
        /// Initial field values.
        values: Vec<FieldValue>,
        /// Anchor of the sub-number and letter insert policies while locked: the new number
        /// follows this characteristic. `null` uses the highest number. Not used while unlocked
        /// and by the next free policy, but it must name an existing characteristic.
        insert_after: Option<CharId>,
    },
    /// Turns proposals into accepted characteristics with one balloon each, as one undo step
    /// (ADR 0006, FR-REC-02). Numbered like [`Command::AddCharacteristic`], in the given order.
    AcceptProposals {
        /// Proposals to accept, possibly edited by the user.
        proposals: Vec<Proposal>,
        /// Anchor of the locked insert policies, as for [`Command::AddCharacteristic`].
        insert_after: Option<CharId>,
    },
    /// Sets field values on one or more characteristics (FR-CHR-02). While unlocked, a copy of a
    /// repeated feature whose kind or text changes leaves its sub-number group (D-22).
    UpdateFields {
        /// Characteristics to change.
        ids: Vec<CharId>,
        /// Values, applied in order.
        values: Vec<FieldValue>,
    },
    /// Moves balloons and optionally their leader anchors (FR-BAL-12 group move).
    MoveBalloons {
        /// One entry per balloon.
        moves: Vec<BalloonMove>,
    },
    /// Deletes characteristics with their balloons (FR-BAL-12 group delete).
    DeleteCharacteristics {
        /// Characteristics to delete.
        ids: Vec<CharId>,
    },
    /// Sets style overrides on balloons; fields left `null` keep their current override
    /// (FR-BAL-12 group restyle).
    RestyleBalloons {
        /// Balloons to restyle.
        ids: Vec<BalloonId>,
        /// Overrides to set.
        style: BalloonStyleOverride,
    },
    /// Removes all style overrides, so the balloons use the project default again.
    ResetBalloonStyle {
        /// Balloons to reset.
        ids: Vec<BalloonId>,
    },
    /// Moves characteristics in the placement order and renumbers (renumber by drag, D-21).
    /// The moved characteristics keep their relative order. Refused while numbering is locked.
    MoveCharacteristics {
        /// Characteristics to move.
        ids: Vec<CharId>,
        /// Insert them before this characteristic; `null` moves them to the end.
        before: Option<CharId>,
    },
    /// Sets view settings of a sheet: rotation, unit, scale parts (FR-DOC-05), and its kind
    /// from sheet classification (FR-DOC-03). Only the given fields change, applied in order to
    /// the current sheet (MF F4).
    UpdateSheet {
        /// The sheet.
        sheet: SheetId,
        /// Values, applied in order.
        values: Vec<SheetField>,
    },
    /// Sets or removes the zone grid of a sheet (M2 decision 1, D-21).
    SetZoneGrid {
        /// The sheet.
        sheet: SheetId,
        /// New grid; `null` removes it.
        grid: Option<ZoneGrid>,
    },
    /// Replaces the view rectangles of a sheet (M2 decision 1).
    SetViews {
        /// The sheet.
        sheet: SheetId,
        /// All views of the sheet, in order.
        views: Vec<SheetView>,
    },
    /// Sets the numbering strategy, multi-instance numbering and locked insert policy
    /// (FR-BAL-04, FR-BAL-07, FR-BAL-11). The order does not change. While unlocked, a change of
    /// multi-instance numbering renumbers groups as sub-numbers or plain numbers (D-22).
    SetNumberingSettings {
        /// New settings.
        settings: NumberingSettings,
    },
    /// Replaces the tolerance rules of the project (M2 decision 2, FR-TOL-06, FR-TOL-09).
    /// Limits of existing characteristics do not change. Rust builds it from the current
    /// settings (custom table import); edits of single settings use
    /// [`Command::UpdateToleranceSettings`], [`Command::AddDecimalRule`] and
    /// [`Command::RemoveDecimalRule`] (MF F4).
    SetToleranceSettings {
        /// New settings.
        settings: ToleranceSettings,
    },
    /// Sets single tolerance settings: general tolerance, drawing rule, unit rounding (FR-TOL-02,
    /// FR-TOL-09, MF F4). Only the given fields change; the result is checked as a whole.
    /// Limits of existing characteristics do not change.
    UpdateToleranceSettings {
        /// Values, applied in order.
        values: Vec<ToleranceField>,
    },
    /// Adds a decimal place rule (FR-TOL-06, MF F4). Refused if there is a rule for the same
    /// number of places; a batch of [`Command::RemoveDecimalRule`] and this command changes the
    /// tolerance of a rule. Limits of existing characteristics do not change.
    AddDecimalRule {
        /// The rule.
        rule: DecimalPlaceRule,
    },
    /// Removes the decimal place rule for this number of places; no change if there is none
    /// (FR-TOL-06, MF F4).
    RemoveDecimalRule {
        /// Decimal places of the rule.
        places: u32,
    },
    /// Reorders and renumbers all characteristics by a numbering strategy as one undo step, and
    /// makes it the strategy of the project (FR-BAL-04, D-21). The result equals
    /// [`numbering::preview`](crate::numbering::preview) (FR-BAL-05). Refused while numbering is
    /// locked (D-23).
    ApplyNumbering {
        /// The strategy.
        strategy: NumberingStrategy,
    },
    /// Locks numbering (FR-BAL-10). No change if already locked.
    LockNumbering {
        /// Why.
        reason: LockReason,
    },
    /// Unlocks numbering and renumbers by placement order. No change if not locked.
    UnlockNumbering,
    /// Sets the project default balloon style.
    SetDefaultBalloonStyle {
        /// New default.
        style: BalloonStyle,
    },
    /// Sets part and order data. Only the given fields change (MF F4).
    UpdateProjectInfo {
        /// Values, applied in order.
        values: Vec<ProjectInfoField>,
    },
    /// Adds `count` samples (1 to 100) at the end of the sample order (FR-MEA-01, M3
    /// decision 6). Serials continue the highest plain number, the inspector is the audit user
    /// (D-27), other fields are empty. Refused above 500 samples per project.
    AddSamples {
        /// How many samples to add.
        count: u32,
    },
    /// Sets serial, date, inspector, gauges or comment of a sample; only the given fields
    /// change (MF F4). The serial is trimmed, must not be empty and must be unique; the date is
    /// `YYYY-MM-DD` or empty (M3 decision 6).
    UpdateSample {
        /// The sample.
        sample: SampleId,
        /// Values, applied in order.
        values: Vec<SampleField>,
    },
    /// Deletes samples with their results (M3 decision 16).
    DeleteSamples {
        /// Samples to delete.
        ids: Vec<SampleId>,
    },
    /// Moves samples in the column order. The moved samples keep their relative order.
    MoveSamples {
        /// Samples to move.
        ids: Vec<SampleId>,
        /// Insert them before this sample; `null` moves them to the end.
        before: Option<SampleId>,
    },
    /// Sets the results of cells from typed or pasted text, as one undo step (FR-MEA-02, M3
    /// decisions 7 and 8). Each text is parsed by the effective result type of its
    /// characteristic; empty text clears the cell. Refused as a whole if one text is invalid.
    /// A result on an `auto` characteristic pins it to the effective type in the same step.
    SetResults {
        /// Cells in order; a later entry for the same cell wins.
        results: Vec<ResultEntry>,
    },
    /// Clears the results of cells. Cells without a result are left as they are.
    ClearResults {
        /// Cells to clear.
        cells: Vec<ResultCell>,
    },
    /// Sets how characteristics are measured (FR-MEA-06, M3 decision 4). Refused while a
    /// characteristic has results of the other type, and for `auto` on a characteristic that
    /// has results (owner decision 2026-10-12); nothing is converted. Clear the results first.
    SetResultType {
        /// Characteristics to change.
        ids: Vec<CharId>,
        /// New result type.
        result_type: ResultType,
    },
    /// Sets report header and approval data (M3 decision 1); only the given fields change
    /// (MF F4). The report date is `YYYY-MM-DD` or empty.
    UpdateReportInfo {
        /// Values, applied in order.
        values: Vec<ReportInfoField>,
    },
    /// Sets the label of a drawing revision, trimmed (FR-RVC-04).
    UpdateRevisionLabel {
        /// The revision.
        revision: RevisionId,
        /// New label; empty if unknown.
        label: String,
    },
    /// Replaces the image edit settings of one page of an image drawing revision: rotation,
    /// fine angle, corners, trim, paper format and clean up (R01 decisions 8 to 11, MF F1).
    /// Refused for a PDF revision. With `geometry` the page's sheet gets the new size and
    /// resolution, and balloons, anchors, source regions, views and the zone grid on it move
    /// with the map, so they stay on their features (R.20, R01 decision 10); points that would
    /// leave the sheet are put on its edge (the app asks first). Rust derives the geometry from
    /// the image (rule 2); the desktop app never takes it from the frontend.
    SetImageEdit {
        /// The revision.
        revision: RevisionId,
        /// Zero based page, the index of its sheet.
        page: u32,
        /// New settings.
        edit: Box<ImageEdit>,
        /// The sheet the new settings give and the map from the old sheet to it; `null`
        /// changes only the settings (entries written before R.20).
        #[serde(default)]
        geometry: Option<Box<SheetMap>>,
    },
    /// Records a report exported as issued (D-23, M3 decision 17). Revision and drawing hash
    /// are those of the current revision, the time comes from the environment clock. Exports
    /// send it in a batch with [`Command::LockNumbering`], so lock and record are one undo
    /// step.
    RecordIssuedReport {
        /// Which document.
        kind: ReportKind,
        /// The template it was rendered with.
        template: TemplateRef,
        /// File format.
        format: ReportFormat,
        /// SHA-256 of the written file.
        output_sha256: Sha256Hex,
    },
    /// Sets the review state of characteristics (FR-REV-01): proposed, accepted, verified or
    /// rejected. The same as [`Command::UpdateFields`] with one status value; a command of its
    /// own so the review queue and the audit log name the step.
    SetStatus {
        /// Characteristics to change.
        ids: Vec<CharId>,
        /// New review state.
        status: CharacteristicStatus,
    },
    /// Stores the proposals of a detection job in the project as pending proposals, at the
    /// end of `Project::proposals`, in the given order (ADR 0006, data model
    /// `PROJECT ||--o{ PROPOSAL`). Each gets a new ID and is not rejected. Job ID and engine
    /// versions travel in each [`Proposal`]. Nothing else in the project changes (FR-REV-06).
    ///
    /// Refused as a whole if a proposal sits on an unknown sheet, breaks
    /// [`Proposal::validate`], or has a link that names nothing in the project.
    AddProposals {
        /// The proposals. Their `parent` and `flag_note` may name characteristics or pending
        /// proposals that exist already.
        proposals: Vec<Proposal>,
        /// Links between proposals of this command, by position (FR-CHR-03, FR-CHR-06). A
        /// link replaces what the proposal at `from` holds for that kind.
        links: Vec<ProposalLink>,
    },
    /// Edits one pending proposal in the review queue (FR-REV-04). Only the given fields
    /// change, with the rules of [`Command::UpdateFields`] ([`Proposal::set_values`]).
    UpdateProposal {
        /// The proposal.
        id: ProposalId,
        /// Field values, applied in order. Fields a proposal does not have are refused.
        values: Vec<FieldValue>,
        /// New source region and text; `null` keeps the current one.
        source: Option<SourceRegion>,
        /// New balloon placement; `null` keeps the current one (automatic balloon placement,
        /// FR-BAL-08).
        placement: Option<BalloonPlacement>,
    },
    /// Turns pending proposals into accepted characteristics with one balloon each and removes
    /// them from the pending list, as one undo step (ADR 0006, FR-REV-01, FR-REV-04). Works
    /// like [`Command::AcceptProposals`]: same numbering, same splitting of multi-instance
    /// callouts, and the characteristics get origin, confidence, frame, role, classification
    /// and links of their proposal. Rejected proposals can be accepted too.
    ///
    /// Links: see [`LinkTarget`](crate::proposal::LinkTarget). Existing characteristics never
    /// change, except for renumbering as after every insert (FR-REV-06).
    AcceptPending {
        /// Proposals to accept, in this order.
        ids: Vec<ProposalId>,
        /// Anchor of the locked insert policies, as for [`Command::AddCharacteristic`].
        insert_after: Option<CharId>,
    },
    /// Marks pending proposals as rejected or takes the mark back (FR-REV-01, FR-REV-04).
    /// Rejected proposals stay in the project.
    SetProposalsRejected {
        /// Proposals to change.
        ids: Vec<ProposalId>,
        /// True to reject, false to put them back into the queue.
        rejected: bool,
    },
    /// Removes pending proposals from the project, for example the leftovers of an older
    /// detection run. Links of other pending proposals to them are cleared in the same step.
    DiscardProposals {
        /// Proposals to remove.
        ids: Vec<ProposalId>,
    },
    /// Sets or removes the detected title block of a sheet: region and fields (FR-DOC-08).
    /// Sent with the result of layout analysis; project settings do not change (FR-REV-06).
    SetTitleBlock {
        /// The sheet.
        sheet: SheetId,
        /// The title block; `null` removes it.
        title_block: Option<Box<TitleBlock>>,
    },
    /// Sets single fields of the title block of a sheet, for corrections by the user
    /// (FR-DOC-08, MF F4). A field with empty text is removed. A sheet without a title block
    /// gets one without a region.
    UpdateTitleBlock {
        /// The sheet.
        sheet: SheetId,
        /// Fields to set, applied in order.
        values: Vec<TitleBlockField>,
    },
    /// Marks regions of drawing text as ignored for the coverage view (FR-REV-05). Regions
    /// that are already ignored are skipped.
    IgnoreRegions {
        /// The sheet.
        sheet: SheetId,
        /// Regions to add, in order.
        regions: Vec<IgnoredRegion>,
    },
    /// Takes ignored regions back: every entry of the sheet equal to one of `regions` is
    /// removed (FR-REV-05).
    UnignoreRegions {
        /// The sheet.
        sheet: SheetId,
        /// Regions to remove, as stored.
        regions: Vec<IgnoredRegion>,
    },
    /// Stores results read from a file, as one undo step (FR-MEA-04). New samples are added at
    /// the end of the sample order; each value is parsed like typed text
    /// ([`Command::SetResults`]) and stored with the source `import` (file name and row). A
    /// value for a cell that has a result replaces it; the comment of the cell is kept.
    /// Refused as a whole if one serial, date or value is invalid.
    ImportResults {
        /// File name without directories, 1 to 255 bytes.
        file_name: String,
        /// Samples to create, in column order.
        samples: Vec<ImportedSample>,
        /// The values; a later entry for the same cell wins.
        results: Vec<ImportedResult>,
    },
    /// Adds a drawing revision with its sheets at the end of `Project::revisions` (FR-RVC-01).
    /// IDs of the revision and its sheets must be new, the sheets numbered `0..n` in order.
    /// With `make_current` it becomes the current revision in the same step. Characteristics
    /// and balloons do not change: the revision import maps them in the same batch with
    /// [`Command::TransferBalloons`] and [`Command::UpdateFields`] (`sources`,
    /// `revision_state`, `origin`).
    ///
    /// The project session refuses the command while the drawing file of the revision is not
    /// stored with the project (`ProjectSession::insert_drawing`).
    AddRevision {
        /// The revision, as built by the drawing import.
        revision: Box<DrawingRevision>,
        /// Whether it becomes the current revision.
        make_current: bool,
    },
    /// Makes another revision the current one (FR-RVC-01). Nothing else changes.
    SetCurrentRevision {
        /// The revision.
        revision: RevisionId,
    },
    /// Removes a drawing revision that nothing refers to: not the current one, no balloon,
    /// source region or pending proposal on its sheets, no issued report made from it.
    RemoveRevision {
        /// The revision.
        revision: RevisionId,
    },
    /// Moves balloons to a sheet with a new position and anchor (FR-RVC-03): the revision
    /// import puts the balloons of carried over characteristics on the sheets of the new
    /// revision. [`Command::MoveBalloons`] moves on the same sheet only.
    TransferBalloons {
        /// One entry per balloon.
        moves: Vec<BalloonTransfer>,
    },
    /// Applies a customer profile to the project and keeps it as the project's profile
    /// snapshot, as one undo step (FR-SET-01). Sets what
    /// [`Profile::apply_to`] names; limits of existing characteristics do not change. While
    /// unlocked, a change of multi-instance numbering renumbers as in
    /// [`Command::SetNumberingSettings`]. While the numbering is locked, strategy and
    /// multi-instance numbering of the project stay ([`Profile::settings_after`]).
    ///
    /// `dimo-core` does not know tolerance tables, so the caller resolves the profile's
    /// `tolerance.default_general` text (such as `ISO 2768-mK`) with the tolerance engine and
    /// passes the result.
    ApplyProfile {
        /// The profile.
        profile: Box<Profile>,
        /// General tolerance for sizes and angles from the profile; `null` keeps the
        /// project's setting.
        general: Option<TableClass>,
        /// General geometric tolerance from the profile; `null` keeps the project's setting.
        general_geometric: Option<TableClass>,
    },
    /// Removes the profile snapshot of the project. Settings stay as they are.
    ClearProfile,
    /// Several commands as one undo step. If one fails, none is applied.
    Batch {
        /// Commands in order.
        commands: Vec<Command>,
    },
}

/// Why a command was refused. The project is unchanged.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CommandError {
    /// No characteristic with this ID.
    #[error("unknown characteristic {0}")]
    UnknownCharacteristic(CharId),
    /// No balloon with this ID.
    #[error("unknown balloon {0}")]
    UnknownBalloon(BalloonId),
    /// No sheet with this ID.
    #[error("unknown sheet {0}")]
    UnknownSheet(SheetId),
    /// The command would change locked numbers (D-23).
    #[error("numbering is locked")]
    NumberingLocked,
    /// A position or region is not finite, or a region has no positive size.
    #[error("invalid geometry: {0}")]
    InvalidGeometry(&'static str),
    /// A style size is not finite and positive.
    #[error("balloon sizes must be finite and positive")]
    InvalidStyle,
    /// A sheet unit that is not a length, a scale with a zero part, or an invalid zone grid or
    /// view.
    #[error("invalid sheet setting: {0}")]
    InvalidSheetSetting(&'static str),
    /// Project settings that break their rules, e.g. unsorted decimal rules.
    #[error("invalid project setting: {0}")]
    InvalidProjectSetting(&'static str),
    /// `MoveCharacteristics` target is one of the moved characteristics.
    #[error("cannot move characteristics before one of themselves")]
    InvalidMoveTarget,
    /// A field value cannot be stored.
    #[error(transparent)]
    Field(#[from] FieldError),
    /// No sample with this ID.
    #[error("unknown sample {0}")]
    UnknownSample(SampleId),
    /// No drawing revision with this ID.
    #[error("unknown drawing revision {0}")]
    UnknownRevision(RevisionId),
    /// The revision is not an image, so it has no image edit settings (MF F1).
    #[error("drawing revision {0} is not an image")]
    NotAnImage(RevisionId),
    /// Image edit settings out of range.
    #[error("invalid image edit: {0}")]
    InvalidImageEdit(&'static str),
    /// A serial that is empty or used by another sample (M3 decision 6).
    #[error(transparent)]
    Serial(#[from] SerialError),
    /// The project would hold more than [`MAX_SAMPLES`] samples (M3 decision 6).
    #[error("a project holds at most {MAX_SAMPLES} samples")]
    TooManySamples,
    /// Samples are added 1 to [`MAX_SAMPLES_PER_ADD`] at once.
    #[error("add 1 to {MAX_SAMPLES_PER_ADD} samples at once")]
    InvalidSampleCount,
    /// A date that is neither empty nor a calendar date `YYYY-MM-DD`.
    #[error("invalid date {0:?}, expected YYYY-MM-DD")]
    InvalidDate(String),
    /// A typed result that does not fit the result type of its characteristic.
    #[error("invalid result for characteristic {characteristic}: {error}")]
    InvalidResult {
        /// The characteristic of the cell.
        characteristic: CharId,
        /// Why the text was not accepted.
        error: ResultParseError,
    },
    /// The result type cannot change while results of the other type exist (M3 decision 4).
    #[error("characteristic {0} has results of the other result type; clear them first")]
    ResultTypeConflict(CharId),
    /// The command lists a custom tolerance table whose file is not stored in the project
    /// (M2 decision 4); the project could not be saved. Checked by the project session, which
    /// holds the table files.
    #[error("custom tolerance table {0} is not stored in the project")]
    MissingTable(String),
    /// No pending proposal with this ID.
    #[error("unknown proposal {0}")]
    UnknownProposal(ProposalId),
    /// A proposal that breaks [`Proposal::validate`].
    #[error("invalid proposal: {0}")]
    InvalidProposal(&'static str),
    /// A parent or flag note link that names nothing, names the item itself, or would nest
    /// composite characteristics deeper than one level (FR-CHR-03, FR-CHR-06).
    #[error("invalid link: {0}")]
    InvalidLink(&'static str),
    /// A drawing revision that cannot be added: IDs in use, no sheets, wrong sheet numbers.
    #[error("invalid drawing revision: {0}")]
    InvalidRevision(&'static str),
    /// The revision is the current one or something still refers to it.
    #[error("drawing revision {0} is in use")]
    RevisionInUse(RevisionId),
    /// A profile that breaks [`Profile::validate`].
    #[error("invalid profile: {0}")]
    InvalidProfile(&'static str),
    /// A result import with a bad file name, sample position or row, or an empty value.
    #[error("invalid result import: {0}")]
    InvalidImport(&'static str),
    /// The command adds a drawing revision whose file is not stored with the project; the
    /// project could not be saved. Checked by the project session, which holds the files.
    #[error("drawing {0} is not stored in the project")]
    MissingDrawing(Sha256Hex),
    /// Undo with an empty undo history.
    #[error("nothing to undo")]
    NothingToUndo,
    /// Redo with an empty redo history.
    #[error("nothing to redo")]
    NothingToRedo,
    /// Internal inconsistency; a bug if it ever happens.
    #[error(transparent)]
    Change(#[from] ChangeError),
}

/// Changes applied to a project so far, rolled back on error.
struct Tx<'a> {
    project: &'a mut Project,
    changes: Vec<Change>,
}

impl Tx<'_> {
    fn push(&mut self, change: Change) -> Result<(), CommandError> {
        self.project.apply_change(&change)?;
        self.changes.push(change);
        Ok(())
    }

    fn rollback(self) {
        for change in invert(&self.changes) {
            // Cannot fail: each inverse fits the state its forward change produced.
            let _ = self.project.apply_change(&change);
        }
    }
}

/// Applies `command` to `project` and returns the changes in application order.
/// On error the project is unchanged. An empty list means the command changed nothing.
pub fn execute(
    project: &mut Project,
    command: &Command,
    env: &mut dyn Environment,
) -> Result<Vec<Change>, CommandError> {
    let mut tx = Tx {
        project,
        changes: Vec::new(),
    };
    match run(&mut tx, command, env) {
        Ok(()) => Ok(tx.changes),
        Err(err) => {
            tx.rollback();
            Err(err)
        }
    }
}

/// Sends each command to its handler. Handlers live in one submodule per area.
#[allow(clippy::too_many_lines, reason = "one arm per command")]
fn run(tx: &mut Tx<'_>, command: &Command, env: &mut dyn Environment) -> Result<(), CommandError> {
    use Command as C;
    match command {
        C::AddCharacteristic {
            sheet,
            position,
            anchor,
            region,
            values,
            insert_after,
        } => {
            let placement = BalloonPlacement {
                position: *position,
                anchor: *anchor,
            };
            let region = region.as_ref();
            characteristics::add(tx, *sheet, placement, region, values, *insert_after, env)
        }
        C::AcceptProposals {
            proposals,
            insert_after,
        } => characteristics::accept_proposals(tx, proposals, *insert_after, env),
        C::UpdateFields { ids, values } => characteristics::update_fields(tx, ids, values),
        C::DeleteCharacteristics { ids } => characteristics::delete(tx, ids),
        C::MoveCharacteristics { ids, before } => characteristics::move_to(tx, ids, *before),
        C::MoveBalloons { moves } => balloons::move_balloons(tx, moves),
        C::RestyleBalloons { ids, style } => balloons::restyle(tx, ids, style),
        C::ResetBalloonStyle { ids } => balloons::reset_style(tx, ids),
        C::UpdateSheet { sheet, values } => sheets::update(tx, *sheet, values),
        C::SetZoneGrid { sheet, grid } => sheets::set_zone_grid(tx, *sheet, grid.as_ref()),
        C::SetViews { sheet, views } => sheets::set_views(tx, *sheet, views),
        C::SetNumberingSettings { settings } => numbering::set_settings(tx, *settings),
        C::ApplyNumbering { strategy } => numbering::apply(tx, *strategy),
        C::LockNumbering { reason } => numbering::lock(tx, *reason, env),
        C::UnlockNumbering => numbering::unlock(tx),
        C::SetToleranceSettings { settings } => settings::set_tolerance(tx, settings),
        C::UpdateToleranceSettings { values } => settings::update_tolerance(tx, values),
        C::AddDecimalRule { rule } => settings::add_decimal_rule(tx, *rule),
        C::RemoveDecimalRule { places } => settings::remove_decimal_rule(tx, *places),
        C::SetDefaultBalloonStyle { style } => settings::set_default_balloon_style(tx, style),
        C::UpdateProjectInfo { values } => settings::update_project_info(tx, values),
        C::AddSamples { count } => measurement::add_samples(tx, *count, env),
        C::UpdateSample { sample, values } => measurement::update_sample(tx, *sample, values),
        C::DeleteSamples { ids } => measurement::delete_samples(tx, ids),
        C::MoveSamples { ids, before } => measurement::move_samples(tx, ids, *before),
        C::SetResults { results } => measurement::set_results(tx, results),
        C::ClearResults { cells } => measurement::clear_results(tx, cells),
        C::SetResultType { ids, result_type } => {
            measurement::set_result_type(tx, ids, *result_type)
        }
        C::UpdateReportInfo { values } => reports::update_report_info(tx, values),
        C::UpdateRevisionLabel { revision, label } => {
            reports::update_revision_label(tx, *revision, label)
        }
        C::SetImageEdit {
            revision,
            page,
            edit,
            geometry,
        } => image::set_image_edit(tx, *revision, *page, edit, geometry.as_deref()),
        C::RecordIssuedReport {
            kind,
            template,
            format,
            output_sha256,
        } => reports::record_issued_report(tx, *kind, template, *format, output_sha256, env),
        C::SetStatus { ids, status } => {
            characteristics::update_fields(tx, ids, &[FieldValue::Status(*status)])
        }
        C::AddProposals { proposals, links } => proposals::add(tx, proposals, links, env),
        C::UpdateProposal {
            id,
            values,
            source,
            placement,
        } => proposals::update(tx, *id, values, source.as_ref(), *placement),
        C::AcceptPending { ids, insert_after } => {
            proposals::accept_pending(tx, ids, *insert_after, env)
        }
        C::SetProposalsRejected { ids, rejected } => proposals::set_rejected(tx, ids, *rejected),
        C::DiscardProposals { ids } => proposals::discard(tx, ids),
        C::SetTitleBlock { sheet, title_block } => {
            sheets::set_title_block(tx, *sheet, title_block.as_deref())
        }
        C::UpdateTitleBlock { sheet, values } => sheets::update_title_block(tx, *sheet, values),
        C::IgnoreRegions { sheet, regions } => sheets::ignore_regions(tx, *sheet, regions),
        C::UnignoreRegions { sheet, regions } => sheets::unignore_regions(tx, *sheet, regions),
        C::ImportResults {
            file_name,
            samples,
            results,
        } => measurement::import_results(tx, file_name, samples, results, env),
        C::AddRevision {
            revision,
            make_current,
        } => revisions::add(tx, revision, *make_current),
        C::SetCurrentRevision { revision } => revisions::set_current(tx, *revision),
        C::RemoveRevision { revision } => revisions::remove(tx, *revision),
        C::TransferBalloons { moves } => balloons::transfer(tx, moves),
        C::ApplyProfile {
            profile,
            general,
            general_geometric,
        } => settings::apply_profile(tx, profile, general.as_ref(), general_geometric.as_ref()),
        C::ClearProfile => settings::clear_profile(tx),
        C::Batch { commands } => commands.iter().try_for_each(|c| run(tx, c, env)),
    }
}

fn finite(p: Point) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn index_u32(index: usize) -> u32 {
    // Projects never hold more than u32::MAX items; saturate instead of panicking.
    u32::try_from(index).unwrap_or(u32::MAX)
}

/// Distinct IDs in first seen order, all checked to exist.
fn known_chars(project: &Project, ids: &[CharId]) -> Result<Vec<CharId>, CommandError> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for &id in ids {
        if project.characteristic(id).is_none() {
            return Err(CommandError::UnknownCharacteristic(id));
        }
        if seen.insert(id) {
            out.push(id);
        }
    }
    Ok(out)
}
