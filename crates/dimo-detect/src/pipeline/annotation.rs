//! The special stage of auto detect (task A.3 joined to A.2): feature control frames, basic
//! dimensions, notes, title block statements and flag notes from [`crate::annotations`].
//!
//! [`AnnotationStage`] runs [`detect_annotations`] on the sheet, links its flags with
//! [`link_annotations`] and hands the pipeline:
//!
//! - the proposals of the sheet (frames, basic dimensions, notes, statements, then the flag
//!   marks that stand alone),
//! - the runs they are made of, which dimension grouping skips,
//! - the `flag_note` links between them, and links to the dimension proposals the pipeline
//!   makes from text runs: `parent` from a frame to the dimension it hangs on (FR-CHR-03),
//!   `flag_note` from a dimension to the note of the flag next to it (FR-CHR-06),
//! - the small ruled grids of the layout that are feature control frames, basic dimension
//!   boxes or datum feature labels and no tables.
//!
//! On one sheet a flag only finds the notes of that sheet. A detection job over a drawing uses
//! [`detect_document`](super::document::detect_document), which runs the same steps on all
//! sheets before it links them.
//!
//! Runs in regions the user ignored are read as empty text, so nothing is found in them.

use std::collections::HashMap;
use std::sync::OnceLock;

use dimo_core::characteristic::{CharacteristicKind, DimensionRole};
use dimo_core::geometry::Rect;
use dimo_core::proposal::{LinkKind, ProposalLink};
use dimo_pdf::TextRun;

use crate::annotations::{
    AnnotationContext, DocumentAnnotations, SheetAnnotations, SheetInput as AnnotationInput,
    SheetRun, detect_annotations, link_annotations,
};
use crate::box_select::Proposed;
use crate::layout::{SheetLayout, TableKind};
use crate::notes::NoteWords;
use crate::symbols::SymbolSets;

use super::special::{RunLink, SpecialInput, SpecialOutput, SpecialStage};

/// A ruled grid with more rows and more columns than this is a table, never a feature control
/// frame (as in [`crate::frames`]).
const MAX_FRAME_ROWS: u32 = 4;

/// The special stage that proposes the annotations of [`crate::annotations`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotationStage {
    symbols: SymbolSets,
    words: NoteWords,
}

impl AnnotationStage {
    /// A stage with these symbol sets and note words (the shipped ones plus the user's,
    /// FR-REC-12).
    pub fn new(symbols: SymbolSets, words: NoteWords) -> Self {
        Self { symbols, words }
    }

    /// The stage with the shipped symbol sets and note words, read once.
    pub fn shipped() -> &'static Self {
        static STAGE: OnceLock<AnnotationStage> = OnceLock::new();
        STAGE.get_or_init(|| Self::new(SymbolSets::shipped(), NoteWords::shipped()))
    }

    /// The annotations of one sheet, before any linking: [`detect_annotations`] on the runs
    /// of `input`, with ignored runs read as empty text.
    pub fn annotate(&self, input: &SpecialInput<'_>) -> SheetAnnotations {
        let runs: Vec<TextRun> = input
            .runs
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut run = r.run.clone();
                if input.ignored.get(i).copied().unwrap_or(false) {
                    run.text.clear();
                }
                run
            })
            .collect();
        detect_annotations(
            AnnotationInput {
                sheet: input.sheet,
                runs: &runs,
                paths: input.paths,
                layout: input.layout,
            },
            &AnnotationContext {
                interpreter: input.interpreter,
                drawing_unit: input.drawing_unit,
                thickness: input.thickness,
                job_id: Some(input.job_id),
                symbols: &self.symbols,
                words: &self.words,
            },
        )
    }
}

impl SpecialStage for AnnotationStage {
    fn detect(&self, input: &SpecialInput<'_>) -> SpecialOutput {
        let annotations = self.annotate(input);
        let linked = link_annotations(std::slice::from_ref(&annotations));
        let part = SheetPart::of(&linked, 0, &annotations, input.layout);
        let local: HashMap<usize, u32> = part
            .document_index
            .iter()
            .enumerate()
            .filter_map(|(local, &doc)| Some((doc, u32::try_from(local).ok()?)))
            .collect();
        let mut output = part.output;
        for link in document_links(&linked) {
            match (link.from, link.to) {
                (End::Proposal(from), End::Proposal(to)) => {
                    if let (Some(&from), Some(&to)) = (local.get(&from), local.get(&to)) {
                        output.links.push(ProposalLink {
                            from,
                            to,
                            kind: link.kind,
                        });
                    }
                }
                (End::Proposal(own), End::Dimension(run))
                | (End::Dimension(run), End::Proposal(own)) => {
                    if let Some(&proposal) = local.get(&own) {
                        output.run_links.push(RunLink {
                            proposal,
                            run: run.run,
                            kind: link.kind,
                            from_dimension: matches!(link.from, End::Dimension(_)),
                        });
                    }
                }
                (End::Dimension(_), End::Dimension(_)) => {}
            }
        }
        output
    }
}

/// The proposals one sheet contributes to the special stage, out of the linked annotations of
/// a document.
pub(crate) struct SheetPart {
    /// Per proposal of `output`: its position in [`DocumentAnnotations::proposals`].
    pub document_index: Vec<usize>,
    /// Proposals, claimed runs and the regions that are no tables. No links.
    pub output: SpecialOutput,
}

impl SheetPart {
    /// The part of the sheet at `position` in the list given to [`link_annotations`]:
    /// its own proposals (with the kinds the linking set) and the flag marks of the sheet that
    /// stand alone.
    pub fn of(
        linked: &DocumentAnnotations,
        position: usize,
        annotations: &SheetAnnotations,
        layout: &SheetLayout,
    ) -> Self {
        let start = linked.sheet_offsets.get(position).copied().unwrap_or(0);
        let mut document_index: Vec<usize> = (start..start + annotations.proposals.len()).collect();
        // Flag marks that stand alone: the proposals the linking added, `from` of a flag link.
        for link in &linked.flag_links {
            let from = link.from as usize;
            if linked
                .proposals
                .get(from)
                .is_some_and(|p| p.source.sheet == annotations.sheet)
                && !document_index.contains(&from)
            {
                document_index.push(from);
            }
        }
        let proposals: Vec<Proposed> = document_index
            .iter()
            .filter_map(|&i| linked.proposals.get(i))
            .map(|proposal| Proposed {
                proposal: proposal.clone(),
                notes: Vec::new(),
            })
            .collect();
        let not_tables = frame_tables(layout, annotations, &proposals);
        Self {
            document_index,
            output: SpecialOutput {
                claimed: annotations.claimed_runs.clone(),
                proposals,
                links: Vec::new(),
                run_links: Vec::new(),
                not_tables,
            },
        }
    }
}

/// The small ruled grids of the layout that hold a feature control frame, a basic dimension
/// box or a datum feature label: they are no tables.
fn frame_tables(
    layout: &SheetLayout,
    annotations: &SheetAnnotations,
    proposals: &[Proposed],
) -> Vec<Rect> {
    let centers: Vec<_> = proposals
        .iter()
        .map(|p| &p.proposal)
        .filter(|p| p.kind == CharacteristicKind::Geometric || p.role == DimensionRole::Basic)
        .map(|p| p.source.region.center)
        .chain(annotations.datum_features.iter().map(|d| d.region.center))
        .collect();
    layout
        .tables
        .iter()
        .filter(|t| t.kind == TableKind::Other && t.rows.min(t.columns) <= MAX_FRAME_ROWS)
        .filter(|t| {
            centers
                .iter()
                .any(|c| crate::layout::contains(&t.region, c.x, c.y, 0.0))
        })
        .map(|t| t.region)
        .collect()
}

/// One end of a link of the linked annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// A proposal, by position in [`DocumentAnnotations::proposals`].
    Proposal(usize),
    /// The dimension proposal the pipeline makes from a text run.
    Dimension(SheetRun),
}

/// A link of the linked annotations, before the positions in the result are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Link {
    pub from: End,
    pub to: End,
    pub kind: LinkKind,
}

/// Every link of the linked annotations: flag marks to their notes, frames to the dimension
/// they hang on, dimensions to the note of their flag.
pub(crate) fn document_links(linked: &DocumentAnnotations) -> Vec<Link> {
    let mut links: Vec<Link> = linked
        .flag_links
        .iter()
        .map(|l| Link {
            from: End::Proposal(l.from as usize),
            to: End::Proposal(l.to as usize),
            kind: l.kind,
        })
        .collect();
    links.extend(linked.frame_attachments.iter().map(|a| Link {
        from: End::Proposal(a.proposal),
        to: End::Dimension(a.dimension),
        kind: LinkKind::Parent,
    }));
    links.extend(linked.flag_attachments.iter().map(|a| Link {
        from: End::Dimension(a.dimension),
        to: End::Proposal(a.proposal),
        kind: LinkKind::FlagNote,
    }));
    links
}
