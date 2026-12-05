//! The review queue (FR-REV-01, FR-REV-02, FR-REV-04, FR-REV-07, spec 08 stage 10, ADR 0006).
//!
//! The queue lists what still needs a look: pending proposals of detection jobs, which become
//! characteristics only through an explicit accept, and characteristics that are not verified
//! yet. It is a query on the project and stores nothing: every state lives in the project
//! (`Project::proposals` with their `rejected` mark, `Characteristic::status`), so a review
//! survives saving, undo and redo, and the frontend only shows the answer (rule 2).
//!
//! # States
//!
//! Every entry has one of the four review states of FR-REV-01
//! ([`CharacteristicStatus`]):
//!
//! - a pending proposal is `proposed`, or `rejected` when the user rejected it;
//! - a characteristic has its own `status` (`accepted` after an accept or a placement by hand,
//!   `verified` after the second look, `rejected` when kept but not inspected).
//!
//! The default filter [`ReviewStateFilter::Open`] shows what is not finished: proposed and
//! accepted entries.
//!
//! # Order (FR-REV-02)
//!
//! Lowest overall confidence first. An entry without a confidence (a proposal of an engine that
//! gives none, a characteristic placed by hand) counts as `0`: what nobody rated is looked at
//! first. Ties go by sheet (page order of the current revision, other sheets last), then by
//! position on the sheet (top to bottom, then left to right, entries without a position last),
//! then proposals before characteristics, then by ID, so the order never depends on the order
//! of the lists in the project.

use serde::{Deserialize, Serialize};

use crate::characteristic::{Characteristic, CharacteristicKind, CharacteristicStatus};
use crate::command::Command;
use crate::confidence::{Confidence, ConfidenceField, Permille};
use crate::geometry::{OrientedBox, Point};
use crate::id::{CharId, ProposalId, SheetId};
use crate::project::Project;
use crate::proposal::{ParseHint, ParseIssue, PendingProposal};

/// Fields whose confidence is below this are marked on the review card as "check this"
/// (FR-REC-10). Not stored; a decision of A.10 until spec 12 names a value.
pub const LOW_CONFIDENCE: Permille = Permille::saturating(800);

/// The threshold the batch accept offers first: proposals with an overall confidence of at
/// least 900 permille. Spec 12 has no binding default for it (A.10 decision); the user can
/// change it before accepting.
pub const DEFAULT_ACCEPT_THRESHOLD: Permille = Permille::saturating(900);

/// What a queue entry stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReviewItem {
    /// A pending proposal of the project.
    Proposal {
        /// The proposal.
        id: ProposalId,
    },
    /// A characteristic of the project.
    Characteristic {
        /// The characteristic.
        id: CharId,
    },
}

/// Which entries the queue lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ReviewStateFilter {
    /// Proposed and accepted: everything that is not verified or rejected yet.
    #[default]
    Open,
    /// Pending proposals and characteristics with the state proposed.
    Proposed,
    /// Accepted characteristics.
    Accepted,
    /// Verified characteristics.
    Verified,
    /// Rejected proposals and rejected characteristics.
    Rejected,
    /// Every entry.
    All,
}

impl ReviewStateFilter {
    fn admits(self, state: CharacteristicStatus) -> bool {
        use CharacteristicStatus as S;
        match self {
            Self::Open => matches!(state, S::Proposed | S::Accepted),
            Self::Proposed => state == S::Proposed,
            Self::Accepted => state == S::Accepted,
            Self::Verified => state == S::Verified,
            Self::Rejected => state == S::Rejected,
            Self::All => true,
        }
    }
}

/// The filter of the queue: a sheet and a state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ReviewFilter {
    /// Only entries on this sheet; `null` for all sheets.
    pub sheet: Option<SheetId>,
    /// Only entries in these states.
    pub state: ReviewStateFilter,
}

/// One entry of the review queue (FR-REV-02, FR-REV-03). The fields themselves are read from
/// the proposal or characteristic the entry names; the entry carries what the queue shows and
/// sorts by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ReviewEntry {
    /// The proposal or characteristic.
    pub item: ReviewItem,
    /// Review state (FR-REV-01).
    pub state: CharacteristicStatus,
    /// The sheet the entry is on: the sheet of its source region, else the sheet of its first
    /// balloon on the current drawing; `null` if it has neither.
    pub sheet: Option<SheetId>,
    /// The source region the text was read from, if any (FR-CHR-09). The queue pans and zooms
    /// the viewport to it, the card shows its crop.
    pub region: Option<OrientedBox>,
    /// Display number of a characteristic; `null` for a proposal.
    pub number: Option<String>,
    /// Kind.
    pub kind: CharacteristicKind,
    /// The text as read.
    pub requirement_text: String,
    /// Confidence overall and per field; `null` if none was given.
    pub confidence: Option<Confidence>,
    /// Fields with a confidence below [`LOW_CONFIDENCE`], in field order.
    pub low_fields: Vec<ConfidenceField>,
    /// Why the text could not be parsed (proposals only).
    pub parse_error: Option<ParseIssue>,
    /// Assumptions of the parser to check (proposals only).
    pub parse_hints: Vec<ParseHint>,
}

/// Number of entries per review state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ReviewCounts {
    /// Pending proposals not rejected, and characteristics with the state proposed.
    pub proposed: u32,
    /// Accepted characteristics.
    pub accepted: u32,
    /// Verified characteristics.
    pub verified: u32,
    /// Rejected proposals and rejected characteristics.
    pub rejected: u32,
}

impl ReviewCounts {
    fn add(&mut self, state: CharacteristicStatus) {
        let slot = match state {
            CharacteristicStatus::Proposed => &mut self.proposed,
            CharacteristicStatus::Accepted => &mut self.accepted,
            CharacteristicStatus::Verified => &mut self.verified,
            CharacteristicStatus::Rejected => &mut self.rejected,
        };
        *slot = slot.saturating_add(1);
    }

    /// Proposed and accepted: what the default filter shows.
    pub const fn open(self) -> u32 {
        self.proposed.saturating_add(self.accepted)
    }
}

/// The review queue for one filter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ReviewQueue {
    /// The entries that pass the filter, in review order (lowest confidence first).
    pub entries: Vec<ReviewEntry>,
    /// Entries per state on the filtered sheet (or all sheets), whatever the state filter.
    pub counts: ReviewCounts,
    /// Entries per state of the whole project.
    pub total: ReviewCounts,
}

/// What is left to review before export (FR-REV-07).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ReviewBacklog {
    /// Characteristics that are proposed or accepted, not verified (and not rejected).
    pub unverified: u32,
    /// Pending proposals that are not rejected.
    pub pending: u32,
}

impl ReviewBacklog {
    /// True if nothing is left.
    pub const fn is_empty(self) -> bool {
        self.unverified == 0 && self.pending == 0
    }
}

/// Sort and place data of an entry.
struct Placed {
    entry: ReviewEntry,
    sheet_index: Option<usize>,
    position: Option<Point>,
}

/// Index of `sheet` in the current revision.
fn sheet_index(project: &Project, sheet: SheetId) -> Option<usize> {
    project
        .current_revision()
        .and_then(|r| r.sheets.iter().position(|s| s.id == sheet))
}

fn low_fields(confidence: Option<&Confidence>) -> Vec<ConfidenceField> {
    confidence.map_or_else(Vec::new, |c| {
        c.fields
            .iter()
            .filter(|f| f.value < LOW_CONFIDENCE)
            .map(|f| f.field)
            .collect()
    })
}

fn proposal_entry(project: &Project, pending: &PendingProposal) -> Placed {
    let p = &pending.proposal;
    let state = if pending.rejected {
        CharacteristicStatus::Rejected
    } else {
        CharacteristicStatus::Proposed
    };
    Placed {
        sheet_index: sheet_index(project, p.source.sheet),
        position: Some(p.source.region.center),
        entry: ReviewEntry {
            item: ReviewItem::Proposal { id: pending.id },
            state,
            sheet: Some(p.source.sheet),
            region: Some(p.source.region),
            number: None,
            kind: p.kind,
            requirement_text: p.requirement_text.clone(),
            low_fields: low_fields(p.confidence.as_ref()),
            confidence: p.confidence.clone(),
            parse_error: p.parse_error.clone(),
            parse_hints: p.parse_hints.clone(),
        },
    }
}

fn characteristic_entry(project: &Project, c: &Characteristic) -> Placed {
    // A source on the current revision first, then a balloon on it, and only then a source of
    // an older revision (its sheet is not shown, but the entry keeps its text region).
    let source = c.sources.iter().find(|s| project.is_current_sheet(s.sheet));
    let balloon = project
        .balloons_of(c.id)
        .find(|b| project.is_current_sheet(b.sheet));
    let (sheet, region, position) = match (source, balloon, c.sources.first()) {
        (Some(s), _, _) => (Some(s.sheet), Some(s.region), Some(s.region.center)),
        (None, Some(b), _) => (Some(b.sheet), None, Some(b.position)),
        (None, None, Some(old)) => (Some(old.sheet), Some(old.region), Some(old.region.center)),
        (None, None, None) => (None, None, None),
    };
    Placed {
        sheet_index: sheet.and_then(|s| sheet_index(project, s)),
        position,
        entry: ReviewEntry {
            item: ReviewItem::Characteristic { id: c.id },
            state: c.status,
            sheet,
            region,
            number: Some(c.number.to_string()),
            kind: c.kind,
            requirement_text: c.requirement_text.clone(),
            low_fields: low_fields(c.confidence.as_ref()),
            confidence: c.confidence.clone(),
            parse_error: None,
            parse_hints: Vec::new(),
        },
    }
}

fn overall(entry: &ReviewEntry) -> Permille {
    entry
        .confidence
        .as_ref()
        .map_or(Permille::MIN, |c| c.overall)
}

/// Reading order on the sheets: sheet index, then top to bottom, then left to right; missing
/// values last.
fn reading_order(a: &Placed, b: &Placed) -> std::cmp::Ordering {
    let sheet = |p: &Placed| p.sheet_index.unwrap_or(usize::MAX);
    sheet(a)
        .cmp(&sheet(b))
        .then_with(|| match (a.position, b.position) {
            (Some(pa), Some(pb)) => pa.y.total_cmp(&pb.y).then(pa.x.total_cmp(&pb.x)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        })
        .then_with(|| a.entry.item.cmp(&b.entry.item))
}

/// Every entry of the project, sheet filter applied, in review order.
fn placed(project: &Project, sheet: Option<SheetId>) -> Vec<Placed> {
    let mut all: Vec<Placed> = project
        .proposals
        .iter()
        .map(|p| proposal_entry(project, p))
        .chain(
            project
                .characteristics
                .iter()
                .map(|c| characteristic_entry(project, c)),
        )
        .filter(|p| sheet.is_none() || p.entry.sheet == sheet)
        .collect();
    all.sort_by(|a, b| {
        overall(&a.entry)
            .cmp(&overall(&b.entry))
            .then_with(|| reading_order(a, b))
    });
    all
}

/// The review queue of `project` for `filter` (FR-REV-01, FR-REV-02). See the module docs for
/// the states and the order.
pub fn review_queue(project: &Project, filter: &ReviewFilter) -> ReviewQueue {
    let mut total = ReviewCounts::default();
    for p in &project.proposals {
        total.add(proposal_entry(project, p).entry.state);
    }
    for c in &project.characteristics {
        total.add(c.status);
    }
    let mut counts = ReviewCounts::default();
    let entries = placed(project, filter.sheet)
        .into_iter()
        .inspect(|p| counts.add(p.entry.state))
        .filter(|p| filter.state.admits(p.entry.state))
        .map(|p| p.entry)
        .collect();
    ReviewQueue {
        entries,
        counts,
        total,
    }
}

/// What is left to review in `project` (FR-REV-07): unverified characteristics and pending
/// proposals that are not rejected.
pub fn review_backlog(project: &Project) -> ReviewBacklog {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    ReviewBacklog {
        unverified: count(
            project
                .characteristics
                .iter()
                .filter(|c| {
                    matches!(
                        c.status,
                        CharacteristicStatus::Proposed | CharacteristicStatus::Accepted
                    )
                })
                .count(),
        ),
        pending: count(project.proposals.iter().filter(|p| !p.rejected).count()),
    }
}

/// Pending proposals that are not rejected, on `sheet` if given, in reading order.
fn pending_in_reading_order(
    project: &Project,
    sheet: Option<SheetId>,
    keep: impl Fn(&PendingProposal) -> bool,
) -> Vec<ProposalId> {
    let mut list: Vec<Placed> = project
        .proposals
        .iter()
        .filter(|p| sheet.is_none_or(|s| p.proposal.source.sheet == s) && keep(p))
        .map(|p| proposal_entry(project, p))
        .collect();
    list.sort_by(reading_order);
    list.into_iter()
        .filter_map(|p| match p.entry.item {
            ReviewItem::Proposal { id } => Some(id),
            ReviewItem::Characteristic { .. } => None,
        })
        .collect()
}

/// A batch step of the review queue, built by Rust from the project (rule 2) and run as one
/// undo step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReviewBatch {
    /// Accepts every pending proposal that is not rejected and has an overall confidence of at
    /// least `threshold`, on `sheet` or on all sheets, in reading order (the numbering order of
    /// the new balloons). Proposals without a confidence are never accepted this way.
    AcceptAbove {
        /// Lowest overall confidence that is accepted.
        threshold: Permille,
        /// Only this sheet; `null` for all.
        sheet: Option<SheetId>,
    },
    /// Rejects every pending proposal on `sheet` that is not rejected yet.
    RejectSheet {
        /// The sheet.
        sheet: SheetId,
    },
    /// Removes the rejected proposals, on `sheet` or on all sheets.
    DiscardRejected {
        /// Only this sheet; `null` for all.
        sheet: Option<SheetId>,
    },
}

/// The proposals `batch` acts on, in reading order.
fn batch_ids(project: &Project, batch: ReviewBatch) -> Vec<ProposalId> {
    match batch {
        ReviewBatch::AcceptAbove { threshold, sheet } => {
            pending_in_reading_order(project, sheet, |p| {
                !p.rejected
                    && p.proposal
                        .confidence
                        .as_ref()
                        .is_some_and(|c| c.overall >= threshold)
            })
        }
        ReviewBatch::RejectSheet { sheet } => {
            pending_in_reading_order(project, Some(sheet), |p| !p.rejected)
        }
        ReviewBatch::DiscardRejected { sheet } => {
            pending_in_reading_order(project, sheet, |p| p.rejected)
        }
    }
}

/// The document command of `batch`, or `None` when it would change nothing.
pub fn batch_command(project: &Project, batch: ReviewBatch) -> Option<Command> {
    let ids = batch_ids(project, batch);
    if ids.is_empty() {
        return None;
    }
    Some(match batch {
        ReviewBatch::AcceptAbove { .. } => Command::AcceptPending {
            ids,
            insert_after: None,
        },
        ReviewBatch::RejectSheet { .. } => Command::SetProposalsRejected {
            ids,
            rejected: true,
        },
        ReviewBatch::DiscardRejected { .. } => Command::DiscardProposals { ids },
    })
}

/// How many proposals each batch step would act on, for the labels and the disabled state of
/// its buttons. The same selection as [`batch_command`], so a button never names a count the
/// step does not act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ReviewBatchSizes {
    /// [`ReviewBatch::AcceptAbove`] with the given threshold and sheet filter.
    pub accept_above: u32,
    /// [`ReviewBatch::RejectSheet`] on the given sheet; 0 without one.
    pub reject_sheet: u32,
    /// [`ReviewBatch::DiscardRejected`] with the sheet filter.
    pub discard_rejected: u32,
}

/// The sizes of the batch steps for accept `threshold`, the queue's sheet filter `sheet` and
/// the sheet "reject sheet" acts on.
pub fn batch_sizes(
    project: &Project,
    threshold: Permille,
    sheet: Option<SheetId>,
    reject_sheet: Option<SheetId>,
) -> ReviewBatchSizes {
    let size = |batch| u32::try_from(batch_ids(project, batch).len()).unwrap_or(u32::MAX);
    ReviewBatchSizes {
        accept_above: size(ReviewBatch::AcceptAbove { threshold, sheet }),
        reject_sheet: reject_sheet.map_or(0, |sheet| size(ReviewBatch::RejectSheet { sheet })),
        discard_rejected: size(ReviewBatch::DiscardRejected { sheet }),
    }
}
