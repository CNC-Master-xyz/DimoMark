//! The extension point for callouts that are not plain dimensions (spec 08 stage 4, task A.3):
//! feature control frames, basic dimension boxes, notes, flag notes and tables.
//!
//! [`detect_tokens`](super::detect_tokens) calls one [`SpecialStage`] after the layout analysis
//! and before the plain dimension grouping. The stage sees every text run of the sheet, the
//! clusters of runs that lie together, the line work and the layout. It returns proposals of
//! its own, links between them, and the runs it **claims**. Claimed runs take no part in the
//! dimension grouping and are not reported as uncovered text.
//!
//! [`default_stage`] is the stage of task A.3: [`AnnotationStage`](super::annotation::AnnotationStage)
//! with the shipped symbol sets and note words. [`NoSpecial`] claims nothing (plain dimensions
//! only). A caller can also pass any stage in
//! [`DetectContext::special`](super::DetectContext::special).
//!
//! # Contract
//!
//! - Run indices (in [`SpecialOutput::claimed`], in [`TokenCluster::members`]) are positions in
//!   [`SpecialInput::runs`].
//! - [`SpecialOutput::links`] name proposals by their position in
//!   [`SpecialOutput::proposals`]. The pipeline puts the proposals of the stage first in its
//!   result, drops those outside the scope or already covered by a characteristic, and renumbers
//!   the links to match (a link to or from a dropped proposal is dropped).
//! - [`SpecialOutput::run_links`] link a proposal of the stage with the dimension proposal the
//!   pipeline makes from a text run (a frame that hangs on a dimension, a flag next to a
//!   dimension). If the pipeline makes no proposal from that run, the link is dropped.
//! - [`SpecialOutput::not_tables`] are regions of [`SheetLayout::tables`] the stage found to be
//!   no table (a feature control frame is a small ruled grid). The pipeline no longer skips
//!   their runs and leaves them out of the layout it returns.
//! - A plain dimension whose region is covered by a proposal of the stage (the centre of one
//!   lies in the other) is not proposed again: the two stages never propose one text twice.
//! - The stage sets `origin`, `source`, `job_id`, `engines`, `confidence` and `placement` of
//!   its proposals itself ([`fixed_offset_placement`](super::placement::fixed_offset_placement)
//!   for the placement, until A.11).
//! - Runs inside layout regions that dimension detection skips (title block, tables, zone
//!   labels) are in the input, marked in [`SpecialInput::excluded`]: a note that must be
//!   inspected can stand in the title block (spec 08 stage 3). Runs in regions the user
//!   ignored are marked in [`SpecialInput::ignored`]; a stage should leave them alone.
//! - The stage must not change the project (ADR 0006) and must be deterministic.

use dimo_core::characteristic::{Length, Unit};
use dimo_core::geometry::{Rect, Size};
use dimo_core::id::SheetId;
use dimo_core::proposal::{LinkKind, ProposalLink};
use dimo_pdf::{RegionRun, VectorPaths};

use crate::box_select::Proposed;
use crate::grouping::TokenCluster;
use crate::interpret::Interpreter;
use crate::layout::SheetLayout;

/// What a [`SpecialStage`] reads.
#[derive(Clone, Copy)]
pub struct SpecialInput<'a> {
    /// The sheet the proposals belong to.
    pub sheet: SheetId,
    /// Sheet size in sheet units.
    pub size: Size,
    /// Every text run of the sheet with its box in the reading direction.
    pub runs: &'a [RegionRun],
    /// Per run: it lies in a region dimension detection skips (title block, table, zone label).
    pub excluded: &'a [bool],
    /// Per run: it lies in a region the user ignored.
    pub ignored: &'a [bool],
    /// Runs that lie together (rule 2 of [`crate::grouping`]), before any grammar. Ignored runs
    /// are in no cluster.
    pub clusters: &'a [TokenCluster],
    /// Line work of the sheet.
    pub paths: &'a VectorPaths,
    /// The layout of the sheet.
    pub layout: &'a SheetLayout,
    /// Unit of the sheet, for callouts that write none (D-20).
    pub drawing_unit: Unit,
    /// Turns parsed callouts into limits.
    pub interpreter: &'a dyn Interpreter,
    /// Workpiece thickness of the project (FR-TOL-05).
    pub thickness: Option<Length>,
    /// Job ID to store on the proposals.
    pub job_id: u32,
}

/// What a [`SpecialStage`] found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpecialOutput {
    /// Indices of the runs the stage used. They take no part in dimension grouping.
    pub claimed: Vec<usize>,
    /// Proposals of the stage, with the notes of the interpreter.
    pub proposals: Vec<Proposed>,
    /// Links between the proposals, by position in `proposals`.
    pub links: Vec<ProposalLink>,
    /// Links between a proposal and the dimension proposal of a text run.
    pub run_links: Vec<RunLink>,
    /// Regions of [`SheetLayout::tables`] that are no tables (feature control frames).
    pub not_tables: Vec<Rect>,
}

/// A link between a proposal of the stage and the dimension proposal the pipeline makes from
/// a text run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunLink {
    /// Position of the proposal in [`SpecialOutput::proposals`].
    pub proposal: u32,
    /// Index of the text run in [`SpecialInput::runs`]. The link goes to or from the dimension
    /// proposal whose callout holds this run.
    pub run: usize,
    /// Which link.
    pub kind: LinkKind,
    /// True for a link from the dimension to the proposal (a dimension that carries a flag
    /// note), false for a link from the proposal to the dimension (a frame that is a part of
    /// the dimension).
    pub from_dimension: bool,
}

/// A detection stage that runs before plain dimension grouping. See the module docs.
pub trait SpecialStage {
    /// Proposals for the special callouts of the sheet and the runs they use.
    fn detect(&self, input: &SpecialInput<'_>) -> SpecialOutput;
}

/// The stage that finds nothing and claims nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoSpecial;

impl SpecialStage for NoSpecial {
    fn detect(&self, _: &SpecialInput<'_>) -> SpecialOutput {
        SpecialOutput::default()
    }
}

/// The stage auto detect uses when the caller names none: the annotation stage of task A.3
/// with the shipped symbol sets and note words.
pub fn default_stage() -> &'static dyn SpecialStage {
    super::annotation::AnnotationStage::shipped()
}
