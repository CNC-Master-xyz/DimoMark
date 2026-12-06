//! Auto detect over a whole drawing (FR-REC-03, FR-CHR-03 to FR-CHR-08): the one entry point
//! of a detection job.
//!
//! [`detect_document`] runs, for a list of sheets of an open PDF:
//!
//! 1. **Read** (per sheet): text runs, line work, layout analysis ([`crate::layout`]) and the
//!    annotations of the sheet ([`AnnotationStage::annotate`]: frames, basic dimensions, notes,
//!    title block statements, flag marks).
//! 2. **Link** (once): [`link_annotations`] over all sheets. A flag finds the note of its
//!    number on its own sheet first, else on another sheet (FR-CHR-06).
//! 3. **Detect** (per sheet): [`detect_tokens`] with the annotations of the sheet as its
//!    special stage: plain dimensions from the runs no annotation claimed, nothing proposed
//!    twice, nothing proposed that [`DocumentContext::existing`] covers.
//! 4. **Number the links** (once): every link, also across sheets, as positions in the list of
//!    all proposals.
//!
//! A caller with the runs, line work and layout at hand (tests, OCR later) uses
//! [`prepare_sheet`] and [`detect_prepared`] for steps 1 to 4 without a PDF.
//!
//! # Into the project
//!
//! Nothing here changes a project (ADR 0006). The caller stores the result as pending
//! proposals with one command, one undo step:
//!
//! ```ignore
//! let found = detect_document(&doc, &sheets, &context, &mut |_| {}, &|| false)?;
//! if let Some(command) = found.add_proposals() {
//!     session.execute(command, env)?; // Command::AddProposals { proposals, links }
//! }
//! ```
//!
//! [`DocumentDetection::add_proposals`] puts the proposals of all sheets in sheet order (per
//! sheet: the annotations first, then the dimensions top to bottom) and
//! [`DocumentDetection::links`] names them by position in that order. The notes of the
//! interpreter ([`Proposed::notes`]) are for the review queue and are not stored.
//!
//! Per sheet [`SheetOutcome`] also holds the layout (the title block for `SetTitleBlock`, the
//! views for a view scope; small grids that are feature control frames are taken out of its
//! tables), the uncovered text for the coverage view (FR-REV-05) and the ruled tables with
//! the variable table (FR-CHR-04).

use std::collections::HashMap;
use std::sync::OnceLock;

use dimo_core::characteristic::{Length, SourceRegion, Unit};
use dimo_core::command::Command;
use dimo_core::geometry::{OrientedBox, Size};
use dimo_core::id::SheetId;
use dimo_core::project::Project;
use dimo_core::proposal::{Proposal, ProposalLink};
use dimo_core::sheet::Sheet;
use dimo_pdf::{Document, PdfError, RegionRun, TextRun, VectorPaths};

use crate::annotations::{SheetAnnotations, UnmatchedFlag, link_annotations};
use crate::box_select::Proposed;
use crate::interpret::Interpreter;
use crate::layout::{LayoutInput, LayoutOptions, SheetLayout, analyze_layout};
use crate::tables::{TableContent, VariableLookup};

use super::annotation::{AnnotationStage, End, SheetPart, document_links};
use super::confidence::SourceKind;
use super::placement::{PlacedBalloon, PlacementContext, default_balloon_size};
use super::special::{SpecialInput, SpecialOutput, SpecialStage};
use super::{
    DetectContext, DetectScope, DetectionResult, SheetInput, box_contains, detect_tokens,
    remove_tables, whole_sheet,
};

/// One sheet a detection job looks at.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentSheet {
    /// The ID of the sheet in the project; the proposals name it.
    pub id: SheetId,
    /// Zero based page index in the PDF.
    pub index: usize,
    /// Unit of the sheet, for callouts that write none (D-20).
    pub unit: Unit,
    /// Regions of the sheet the user ignored (`Sheet::ignored_regions`).
    pub ignored: Vec<OrientedBox>,
    /// What part of the sheet is looked at. [`DetectScope::Sheet`] for a whole sheet.
    pub scope: DetectScope,
    /// Balloons that stand on the sheet already: obstacles for the balloons of the new
    /// proposals (FR-BAL-08). [`placed_balloons`] of the project.
    pub balloons: Vec<PlacedBalloon>,
}

impl DocumentSheet {
    /// The whole sheet of the project, with its unit and ignored regions, without balloons.
    pub fn of(sheet: &Sheet) -> Self {
        Self {
            id: sheet.id,
            index: sheet.index as usize,
            unit: sheet.unit,
            ignored: sheet.ignored_regions.iter().map(|r| r.region).collect(),
            scope: DetectScope::Sheet,
            balloons: Vec::new(),
        }
    }
}

/// The sheets of the current revision of `project`, whole, in page order, each with the
/// balloons that stand on it ([`placed_balloons`]).
pub fn document_sheets(project: &Project) -> Vec<DocumentSheet> {
    project
        .current_revision()
        .map(|r| {
            r.sheets
                .iter()
                .map(|sheet| DocumentSheet {
                    balloons: placed_balloons(project, sheet.id),
                    ..DocumentSheet::of(sheet)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The balloons that stand on `sheet` of `project` (FR-BAL-08, A.12): those of the
/// characteristics, each with its own size, and the ghost balloons of the pending proposals
/// that are not rejected (the review layer draws those), with the size of
/// [`balloon_size`]. Rejected proposals are not drawn and are no obstacle.
pub fn placed_balloons(project: &Project, sheet: SheetId) -> Vec<PlacedBalloon> {
    let style = &project.settings.balloon_style;
    let characteristics = project
        .balloons
        .iter()
        .filter(|b| b.sheet == sheet)
        .map(|b| {
            let number = project
                .characteristic(b.characteristic)
                .map(|c| c.number.to_string())
                .unwrap_or_default();
            let layout = style.with_override(&b.style).layout(&number);
            PlacedBalloon {
                position: b.position,
                anchor: b.anchor,
                size: Size {
                    width: layout.width,
                    height: layout.height,
                },
            }
        });
    let size = balloon_size(project);
    let pending = project
        .proposals
        .iter()
        .filter(|p| !p.rejected && p.proposal.source.sheet == sheet)
        .map(|p| PlacedBalloon {
            position: p.proposal.placement.position,
            anchor: p.proposal.placement.anchor,
            size,
        });
    characteristics.chain(pending).collect()
}

/// Number text the size of a new balloon is measured with: a balloon gets its number only when
/// its proposal is accepted, and two digits cover most drawings.
const SIZE_TEXT: &str = "88";

/// Size of the balloon of a new proposal in sheet units: the project's default balloon style
/// (D-24) with a two digit number.
pub fn balloon_size(project: &Project) -> Size {
    let layout = project.settings.balloon_style.layout(SIZE_TEXT);
    Size {
        width: layout.width,
        height: layout.height,
    }
}

/// The source regions a new detection must not propose again: those of the characteristics
/// and of the pending and rejected proposals of `project` (all sheets; each sheet uses its
/// own).
pub fn existing_regions(project: &Project) -> Vec<SourceRegion> {
    project
        .characteristics
        .iter()
        .flat_map(|c| c.sources.iter().cloned())
        .chain(project.proposals.iter().map(|p| p.proposal.source.clone()))
        .collect()
}

/// What a detection job needs besides the sheets.
#[derive(Clone, Copy)]
pub struct DocumentContext<'a> {
    /// Turns parsed callouts into limits: the tolerance engine with the project's settings
    /// ([`crate::ToleranceEngine::of_project`]), or [`crate::CalloutOnly`].
    pub interpreter: &'a dyn Interpreter,
    /// Workpiece thickness of the project (`ToleranceSettings::thickness`, FR-TOL-05).
    pub thickness: Option<Length>,
    /// Job ID stored on the proposals. The caller numbers its jobs.
    pub job_id: u32,
    /// Source regions already handled, of all sheets: [`existing_regions`] of the project.
    pub existing: &'a [SourceRegion],
    /// Critical markers of the project profile (FR-SET-01, D-26); empty without a profile.
    pub critical_markers: &'a [String],
    /// The annotation stage: [`AnnotationStage::shipped`] or one with the user's symbol sets
    /// and note words.
    pub stage: &'a AnnotationStage,
    /// Settings of the layout analysis.
    pub layout: &'a LayoutOptions,
    /// Size of the balloons of the new proposals: [`balloon_size`] of the project.
    pub balloon_size: Size,
}

impl<'a> DocumentContext<'a> {
    /// A context with nothing in the project yet: no thickness, no existing regions, no
    /// critical markers, the shipped annotation stage and layout settings, balloons of the
    /// default style (D-24).
    pub fn new(interpreter: &'a dyn Interpreter, job_id: u32) -> Self {
        static LAYOUT: OnceLock<LayoutOptions> = OnceLock::new();
        Self {
            interpreter,
            thickness: None,
            job_id,
            existing: &[],
            critical_markers: &[],
            stage: AnnotationStage::shipped(),
            layout: LAYOUT.get_or_init(LayoutOptions::default),
            balloon_size: default_balloon_size(),
        }
    }
}

/// The step a [`DetectProgress`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DetectStep {
    /// A sheet was read: text, line work, layout, annotations.
    Read,
    /// The proposals of a sheet are made.
    Detect,
}

/// Progress of a detection job, reported after each sheet of each step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DetectProgress {
    /// The step that is done for the sheet.
    pub step: DetectStep,
    /// Position of the sheet in the list of the job, from 0.
    pub sheet: usize,
    /// Number of sheets of the job.
    pub sheets: usize,
}

impl DetectProgress {
    /// Sheet steps done so far, of [`DetectProgress::total`].
    pub fn done(&self) -> usize {
        let before = match self.step {
            DetectStep::Read => 0,
            DetectStep::Detect => self.sheets,
        };
        before + self.sheet + 1
    }

    /// All sheet steps of the job: two per sheet.
    pub fn total(&self) -> usize {
        2 * self.sheets
    }
}

/// Why a detection job ended without a result.
#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    /// A sheet could not be read.
    #[error("sheet {}: {source}", .sheet + 1)]
    Pdf {
        /// Zero based page index of the sheet.
        sheet: usize,
        /// What went wrong.
        #[source]
        source: PdfError,
    },
    /// The caller cancelled the job. Nothing was proposed.
    #[error("detection was cancelled")]
    Cancelled,
}

/// A sheet read for detection, with its annotations.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedSheet {
    /// The sheet.
    pub sheet: DocumentSheet,
    /// Sheet size in sheet units.
    pub size: Size,
    /// Text runs with their boxes in the reading direction.
    pub runs: Vec<RegionRun>,
    /// Line work.
    pub paths: VectorPaths,
    /// The layout.
    pub layout: SheetLayout,
    /// Where the runs came from.
    pub source: SourceKind,
    /// What [`AnnotationStage::annotate`] found, before linking.
    pub annotations: SheetAnnotations,
}

/// What detection made of one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetOutcome {
    /// The ID of the sheet.
    pub sheet: SheetId,
    /// Zero based page index.
    pub index: usize,
    /// Proposals, uncovered text, skipped count. `result.links` is empty: the links of the
    /// whole document are in [`DocumentDetection::links`].
    pub result: DetectionResult,
    /// The layout, without the small grids that are feature control frames.
    pub layout: SheetLayout,
    /// The ruled tables of the sheet that are no revision tables and no frames.
    pub tables: Vec<TableContent>,
    /// The variable dimension table of the sheet (FR-CHR-04).
    pub variables: VariableLookup,
    /// The line work was cut off at the limit of the PDF reader; frames and flags may be
    /// missing.
    pub truncated: bool,
}

/// The result of a detection job.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentDetection {
    /// One outcome per sheet, in the order of the job.
    pub sheets: Vec<SheetOutcome>,
    /// Links between the proposals of all sheets (FR-CHR-03, FR-CHR-06), by position in the
    /// list [`DocumentDetection::add_proposals`] stores.
    pub links: Vec<ProposalLink>,
    /// Flag marks without a note. Nothing was proposed for them.
    pub unmatched_flags: Vec<UnmatchedFlag>,
}

impl DocumentDetection {
    /// Number of proposals of all sheets.
    pub fn proposal_count(&self) -> usize {
        self.sheets.iter().map(|s| s.result.proposals.len()).sum()
    }

    /// The proposals of all sheets in the order the links count them.
    pub fn proposals(&self) -> impl Iterator<Item = &Proposed> {
        self.sheets.iter().flat_map(|s| s.result.proposals.iter())
    }

    /// The proposals and links as `Command::AddProposals` takes them.
    pub fn to_parts(&self) -> (Vec<Proposal>, Vec<ProposalLink>) {
        (
            self.proposals().map(|p| p.proposal.clone()).collect(),
            self.links.clone(),
        )
    }

    /// The command that stores every proposal as pending (one undo step), `None` if nothing
    /// was found.
    pub fn add_proposals(&self) -> Option<Command> {
        let (proposals, links) = self.to_parts();
        (!proposals.is_empty()).then_some(Command::AddProposals { proposals, links })
    }
}

/// Reads one sheet of `document` and finds its annotations (step 1).
pub fn read_sheet(
    document: &Document,
    sheet: &DocumentSheet,
    context: &DocumentContext<'_>,
) -> Result<PreparedSheet, PdfError> {
    let index = sheet.index;
    let size = document.sheet_size(index)?;
    let kind = document.analyze_sheet(index)?.kind;
    let text = document.region_text(index, whole_sheet(size))?;
    let paths = document.vector_paths(index)?;
    let plain: Vec<TextRun> = text.runs.iter().map(|r| r.run.clone()).collect();
    let layout = analyze_layout(
        &LayoutInput {
            size,
            kind,
            runs: &plain,
            paths: &paths,
        },
        context.layout,
    );
    Ok(prepare_sheet(
        sheet.clone(),
        size,
        text.runs,
        paths,
        layout,
        SourceKind::PdfText,
        context,
    ))
}

/// Step 1 for runs, line work and layout at hand: finds the annotations of the sheet. Pure.
pub fn prepare_sheet(
    sheet: DocumentSheet,
    size: Size,
    runs: Vec<RegionRun>,
    paths: VectorPaths,
    layout: SheetLayout,
    source: SourceKind,
    context: &DocumentContext<'_>,
) -> PreparedSheet {
    let ignored: Vec<bool> = runs
        .iter()
        .map(|r| {
            sheet
                .ignored
                .iter()
                .any(|b| box_contains(b, r.frame.center, 0.0))
        })
        .collect();
    let annotations = context.stage.annotate(&SpecialInput {
        sheet: sheet.id,
        size,
        runs: &runs,
        excluded: &[],
        ignored: &ignored,
        clusters: &[],
        paths: &paths,
        layout: &layout,
        drawing_unit: sheet.unit,
        interpreter: context.interpreter,
        thickness: context.thickness,
        job_id: context.job_id,
    });
    PreparedSheet {
        sheet,
        size,
        runs,
        paths,
        layout,
        source,
        annotations,
    }
}

/// A special stage that hands over what was found before.
struct Prepared(SpecialOutput);

impl SpecialStage for Prepared {
    fn detect(&self, _: &SpecialInput<'_>) -> SpecialOutput {
        self.0.clone()
    }
}

/// Auto detect over the sheets of a drawing: see the module docs. `progress` is called after
/// each sheet of each step; `cancelled` is asked before each sheet, and a job it stops returns
/// [`DocumentError::Cancelled`] with nothing proposed.
pub fn detect_document(
    document: &Document,
    sheets: &[DocumentSheet],
    context: &DocumentContext<'_>,
    progress: &mut dyn FnMut(DetectProgress),
    cancelled: &dyn Fn() -> bool,
) -> Result<DocumentDetection, DocumentError> {
    let mut prepared = Vec::with_capacity(sheets.len());
    for (position, sheet) in sheets.iter().enumerate() {
        if cancelled() {
            return Err(DocumentError::Cancelled);
        }
        let read = read_sheet(document, sheet, context).map_err(|source| DocumentError::Pdf {
            sheet: sheet.index,
            source,
        })?;
        prepared.push(read);
        progress(DetectProgress {
            step: DetectStep::Read,
            sheet: position,
            sheets: sheets.len(),
        });
    }
    detect_prepared(&prepared, context, progress, cancelled)
}

/// Steps 2 to 4 for sheets read before ([`read_sheet`], [`prepare_sheet`]). Pure.
pub fn detect_prepared(
    sheets: &[PreparedSheet],
    context: &DocumentContext<'_>,
    progress: &mut dyn FnMut(DetectProgress),
    cancelled: &dyn Fn() -> bool,
) -> Result<DocumentDetection, DocumentError> {
    let annotations: Vec<SheetAnnotations> = sheets.iter().map(|s| s.annotations.clone()).collect();
    let linked = link_annotations(&annotations);

    // Where each annotation proposal went: (sheet position, position in the stage output).
    let mut location: HashMap<usize, (usize, usize)> = HashMap::new();
    let mut outcomes: Vec<SheetOutcome> = Vec::with_capacity(sheets.len());
    for (position, prepared) in sheets.iter().enumerate() {
        if cancelled() {
            return Err(DocumentError::Cancelled);
        }
        let part = SheetPart::of(&linked, position, &prepared.annotations, &prepared.layout);
        for (local, &document_index) in part.document_index.iter().enumerate() {
            location.insert(document_index, (position, local));
        }
        let stage = Prepared(part.output);
        let sheet = &prepared.sheet;
        let detect = DetectContext {
            sheet: sheet.id,
            interpreter: context.interpreter,
            drawing_unit: sheet.unit,
            thickness: context.thickness,
            job_id: context.job_id,
            existing: context.existing,
            ignored: &sheet.ignored,
            special: &stage,
            critical_markers: context.critical_markers,
            placement: PlacementContext {
                balloons: &sheet.balloons,
                size: context.balloon_size,
            },
        };
        let result = detect_tokens(
            &SheetInput {
                size: prepared.size,
                runs: &prepared.runs,
                paths: &prepared.paths,
                layout: &prepared.layout,
                source: prepared.source,
            },
            &detect,
            &sheet.scope,
        );
        let mut layout = prepared.layout.clone();
        remove_tables(&mut layout, &result.not_tables);
        outcomes.push(SheetOutcome {
            sheet: sheet.id,
            index: sheet.index,
            result,
            layout,
            tables: prepared.annotations.tables.clone(),
            variables: prepared.annotations.variables.clone(),
            truncated: prepared.annotations.truncated,
        });
        progress(DetectProgress {
            step: DetectStep::Detect,
            sheet: position,
            sheets: sheets.len(),
        });
    }

    let mut bases: Vec<u32> = Vec::with_capacity(outcomes.len());
    let mut total: u32 = 0;
    for outcome in &outcomes {
        bases.push(total);
        total = total.saturating_add(u32::try_from(outcome.result.proposals.len()).unwrap_or(0));
    }
    let resolve = |end: End| -> Option<u32> {
        let (sheet, local) = match end {
            End::Proposal(index) => {
                let (sheet, local) = *location.get(&index)?;
                let at = outcomes.get(sheet)?.result.stage_positions.get(local)?;
                (sheet, (*at)?)
            }
            End::Dimension(run) => {
                let at = outcomes
                    .get(run.sheet)?
                    .result
                    .dimension_of_run
                    .get(run.run)?;
                (run.sheet, (*at)?)
            }
        };
        Some(bases.get(sheet)? + local)
    };
    let mut links: Vec<ProposalLink> = Vec::new();
    for link in document_links(&linked) {
        let (Some(from), Some(to)) = (resolve(link.from), resolve(link.to)) else {
            continue;
        };
        let link = ProposalLink {
            from,
            to,
            kind: link.kind,
        };
        if from != to && !links.contains(&link) {
            links.push(link);
        }
    }
    Ok(DocumentDetection {
        sheets: outcomes,
        links,
        unmatched_flags: linked.unmatched_flags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::{FlagUse, NumberedNote, RunAttachment};
    use crate::flags::FlagShape;
    use crate::interpret::CalloutOnly;
    use dimo_core::characteristic::{CharacteristicKind, Origin, TextSource};
    use dimo_core::geometry::{Point, Rect};
    use dimo_core::proposal::LinkKind;
    use dimo_core::sheet::SheetKind;
    use dimo_core::{Environment as _, FixedEnvironment};

    const SIZE: Size = Size {
        width: 842.0,
        height: 595.0,
    };

    fn run(text: &str, x: f64, y: f64) -> RegionRun {
        #[allow(clippy::cast_precision_loss)]
        let width = 6.0 * text.chars().count() as f64;
        RegionRun {
            run: TextRun {
                text: text.to_owned(),
                bbox: Rect::new(x, y - 5.0, width, 10.0),
                rotation: 0.0,
                font_name: "Sans".to_owned(),
                font_size: 10.0,
            },
            frame: OrientedBox {
                center: Point {
                    x: x + width / 2.0,
                    y,
                },
                size: Size {
                    width,
                    height: 10.0,
                },
                angle: 0.0,
            },
            framed: false,
        }
    }

    fn layout() -> SheetLayout {
        SheetLayout {
            kind: SheetKind::VectorText,
            frame: None,
            zone_grid: None,
            title_block: None,
            loose_fields: Vec::new(),
            tables: Vec::new(),
            views: Vec::new(),
        }
    }

    fn proposal(sheet: SheetId, kind: CharacteristicKind, text: &str, at: &RegionRun) -> Proposal {
        Proposal {
            kind,
            requirement_text: text.to_owned(),
            ..Proposal::new(
                SourceRegion {
                    sheet,
                    region: at.frame,
                    text_source: TextSource::PdfText,
                    raw_text: Some(text.to_owned()),
                },
                Origin::AutoDetect,
                super::super::placement::fixed_offset_placement(&at.frame),
            )
        }
    }

    fn annotations(sheet: SheetId) -> SheetAnnotations {
        SheetAnnotations {
            sheet,
            proposals: Vec::new(),
            frame_attachments: Vec::new(),
            numbered_notes: Vec::new(),
            flag_uses: Vec::new(),
            claimed_runs: Vec::new(),
            datum_features: Vec::new(),
            tables: Vec::new(),
            variables: VariableLookup::None,
            truncated: false,
        }
    }

    fn prepared(
        id: SheetId,
        index: usize,
        runs: Vec<RegionRun>,
        found: SheetAnnotations,
    ) -> PreparedSheet {
        PreparedSheet {
            sheet: DocumentSheet {
                id,
                index,
                unit: Unit::Mm,
                ignored: Vec::new(),
                scope: DetectScope::Sheet,
                balloons: Vec::new(),
            },
            size: SIZE,
            runs,
            paths: VectorPaths::default(),
            layout: layout(),
            source: SourceKind::PdfText,
            annotations: found,
        }
    }

    /// Sheet 1: note 1 of the note list and a dimension. Sheet 2: a frame under the dimension
    /// 50, a flag 1 next to it, a flag 1 alone. Both flags mean note 1 of sheet 1.
    fn two_sheets() -> Vec<PreparedSheet> {
        let mut env = FixedEnvironment::new();
        let (first, second) = (
            SheetId::from_uuid(env.new_uuid()),
            SheetId::from_uuid(env.new_uuid()),
        );
        let runs = vec![
            run("1 DEBURR ALL EDGES", 100.0, 500.0),
            run("30", 300.0, 100.0),
        ];
        let mut one = annotations(first);
        one.proposals.push(proposal(
            first,
            CharacteristicKind::Note,
            "DEBURR ALL EDGES",
            &runs[0],
        ));
        one.numbered_notes.push(NumberedNote {
            number: 1,
            proposal: 0,
            flagged: true,
        });
        one.claimed_runs.push(0);
        let sheet_one = prepared(first, 0, runs, one);

        let runs = vec![
            run("50", 100.0, 100.0),
            run("1", 130.0, 100.0),
            run("1", 400.0, 300.0),
            run("⌖ Ø0.1 A", 100.0, 120.0),
        ];
        let mut two = annotations(second);
        two.proposals.push(proposal(
            second,
            CharacteristicKind::Geometric,
            "⌖ Ø0.1 A",
            &runs[3],
        ));
        two.frame_attachments.push(RunAttachment {
            proposal: 0,
            run: 0,
        });
        let flag = |run: usize, x: f64, y: f64, attached_run| FlagUse {
            number: 1,
            shape: FlagShape::Triangle,
            run,
            region: Rect::new(x - 4.0, y - 8.0, 14.0, 16.0),
            attached_run,
        };
        two.flag_uses.push(flag(1, 130.0, 100.0, Some(0)));
        two.flag_uses.push(flag(2, 400.0, 300.0, None));
        two.claimed_runs.extend([1, 2, 3]);
        let sheet_two = prepared(second, 1, runs, two);
        vec![sheet_one, sheet_two]
    }

    fn texts(found: &DocumentDetection) -> Vec<&str> {
        found
            .proposals()
            .map(|p| p.proposal.requirement_text.as_str())
            .collect()
    }

    fn link(from: u32, to: u32, kind: LinkKind) -> ProposalLink {
        ProposalLink { from, to, kind }
    }

    // FR-CHR-03, FR-CHR-06, A.3w: links across sheets, numbered by position in the list of all
    // proposals in sheet order (per sheet the annotations first, then the dimensions).
    #[test]
    fn links_are_numbered_across_sheets() {
        let sheets = two_sheets();
        let context = DocumentContext::new(&CalloutOnly, 5);
        let mut steps = Vec::new();
        let found =
            detect_prepared(&sheets, &context, &mut |p| steps.push(p.done()), &|| false).unwrap();
        assert_eq!(
            texts(&found),
            [
                "DEBURR ALL EDGES",
                "30",
                "⌖ Ø0.1 A",
                "DEBURR ALL EDGES",
                "50"
            ]
        );
        // The note is a flag note now; the flag alone is a note with the text of the note.
        let kinds: Vec<CharacteristicKind> = found.proposals().map(|p| p.proposal.kind).collect();
        assert_eq!(
            kinds,
            [
                CharacteristicKind::FlagNote,
                CharacteristicKind::Linear,
                CharacteristicKind::Geometric,
                CharacteristicKind::Note,
                CharacteristicKind::Linear
            ]
        );
        assert_eq!(
            found.links,
            [
                link(3, 0, LinkKind::FlagNote),
                link(2, 4, LinkKind::Parent),
                link(4, 0, LinkKind::FlagNote),
            ]
        );
        assert_eq!(steps, [3, 4]);
        assert_eq!(found.unmatched_flags.len(), 0);
        let Some(Command::AddProposals { proposals, links }) = found.add_proposals() else {
            panic!("no command");
        };
        assert_eq!(proposals.len(), 5);
        assert_eq!(links, found.links);
        assert!(proposals.iter().all(|p| p.validate().is_ok()));
    }

    // What the project has already is not proposed again, and links to it are left out; the
    // numbers of the rest close up.
    #[test]
    fn existing_regions_drop_proposals_and_their_links() {
        let sheets = two_sheets();
        let existing = vec![SourceRegion {
            sheet: sheets[0].sheet.id,
            region: sheets[0].runs[0].frame,
            text_source: TextSource::Manual,
            raw_text: None,
        }];
        let context = DocumentContext {
            existing: &existing,
            ..DocumentContext::new(&CalloutOnly, 5)
        };
        let found = detect_prepared(&sheets, &context, &mut |_| {}, &|| false).unwrap();
        assert_eq!(texts(&found), ["30", "⌖ Ø0.1 A", "DEBURR ALL EDGES", "50"]);
        assert_eq!(found.links, [link(1, 3, LinkKind::Parent)]);
        assert_eq!(found.sheets[0].result.skipped_existing, 1);
    }

    #[test]
    fn a_cancelled_job_proposes_nothing() {
        let sheets = two_sheets();
        let context = DocumentContext::new(&CalloutOnly, 1);
        let result = detect_prepared(&sheets, &context, &mut |_| {}, &|| true);
        assert!(matches!(result, Err(DocumentError::Cancelled)));
    }

    fn overlaps(a: Point, b: Point, size: Size) -> bool {
        (a.x - b.x).abs() < size.width && (a.y - b.y).abs() < size.height
    }

    // A.12, FR-BAL-08: the balloon of a new proposal keeps clear of the balloons that stand on
    // the sheet already.
    #[test]
    fn new_balloons_keep_clear_of_existing_ones() {
        let mut env = FixedEnvironment::new();
        let id = SheetId::from_uuid(env.new_uuid());
        let sheet = |balloons: Vec<PlacedBalloon>| {
            let mut s = prepared(id, 0, vec![run("30", 300.0, 300.0)], annotations(id));
            s.sheet.balloons = balloons;
            vec![s]
        };
        let context = DocumentContext::new(&CalloutOnly, 1);
        let free = detect_prepared(&sheet(Vec::new()), &context, &mut |_| {}, &|| false).unwrap();
        let first = free.proposals().next().unwrap().proposal.placement;
        let size = context.balloon_size;
        let standing = PlacedBalloon {
            position: first.position,
            anchor: first.anchor,
            size,
        };
        let found =
            detect_prepared(&sheet(vec![standing]), &context, &mut |_| {}, &|| false).unwrap();
        let placed = found.proposals().next().unwrap().proposal.placement;
        assert_eq!(texts(&found), ["30"]);
        assert!(
            !overlaps(placed.position, standing.position, size),
            "{placed:?} on {standing:?}"
        );
    }

    // The helpers read the balloons of a project: characteristics with their own size and
    // pending proposals that are not rejected; the default size for new balloons.
    #[test]
    fn placed_balloons_of_a_project() {
        use dimo_core::ProposalId;
        use dimo_core::proposal::PendingProposal;
        let sheets = two_sheets();
        let first = sheets[0].sheet.id;
        let mut env = FixedEnvironment::new();
        let revision = dimo_core::DrawingRevision {
            id: dimo_core::RevisionId::from_uuid(env.new_uuid()),
            label: "A".into(),
            file_name: "part.pdf".into(),
            sha256: dimo_core::Sha256Hex::parse(&"0".repeat(64)).unwrap(),
            source: dimo_core::DrawingSource::Pdf,
            imported_at: dimo_core::Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
            sheets: Vec::new(),
        };
        let mut project = Project::new(dimo_core::ProjectInfo::default(), revision);
        let proposal_of = proposal;
        let mut proposal = |text: &str, at: &RegionRun| PendingProposal {
            id: ProposalId::from_uuid(env.new_uuid()),
            rejected: false,
            proposal: proposal_of(first, CharacteristicKind::Linear, text, at),
        };
        let shown = proposal("30", &sheets[0].runs[1]);
        let mut rejected = proposal("31", &sheets[0].runs[0]);
        rejected.rejected = true;
        project.proposals = vec![shown.clone(), rejected];
        let balloons = placed_balloons(&project, first);
        assert_eq!(balloons.len(), 1);
        assert_eq!(balloons[0].position, shown.proposal.placement.position);
        assert_eq!(balloons[0].size, balloon_size(&project));
        assert_eq!(placed_balloons(&project, sheets[1].sheet.id), []);
        // The default style is a circle of 7 mm whatever the number.
        assert_eq!(balloon_size(&project), default_balloon_size());
    }

    #[test]
    fn progress_counts_both_steps() {
        let read = DetectProgress {
            step: DetectStep::Read,
            sheet: 1,
            sheets: 3,
        };
        assert_eq!((read.done(), read.total()), (2, 6));
        let detect = DetectProgress {
            step: DetectStep::Detect,
            sheet: 2,
            sheets: 3,
        };
        assert_eq!((detect.done(), detect.total()), (6, 6));
    }
}
