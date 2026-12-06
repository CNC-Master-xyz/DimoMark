//! Auto detect (FR-REC-03, FR-REC-09, FR-REC-10; spec 08 stages 3 to 8 for sheets with PDF
//! text): the callouts of a sheet, a view or a region become proposals.
//!
//! [`detect_sheet`] reads a sheet of an open PDF and runs the pipeline; [`detect_tokens`] is
//! the pure part for callers that already hold the text runs, the line work and the layout.
//!
//! # Steps
//!
//! 1. **Layout** ([`crate::layout`]). Runs inside the title block, tables and zone labels take
//!    no part in dimension detection. Runs inside regions the user ignored take no part in
//!    anything.
//! 2. **Special callouts** ([`special`]). One stage may claim runs and return proposals of its
//!    own (feature control frames, notes, tables: task A.3). The default claims nothing.
//! 3. **Token grouping** ([`crate::grouping::group_tokens`], stage 5). The remaining runs
//!    become callout candidates whose text parses.
//! 4. **Scope and duplicates.** Candidates outside the [`DetectScope`] are dropped. Candidates
//!    that an existing characteristic or proposal already covers ([`DetectContext::existing`])
//!    are skipped, so running detection twice does not double anything.
//! 5. **Reading** ([`crate::read::read_callout`], stages 6 and 7). The same parse and
//!    interpretation as box select and typed text, with the caller's [`Interpreter`].
//! 6. **Confidence** ([`confidence`], stage 8), per field and overall.
//! 7. **Placement** ([`placement`], stage 9). Every proposal gets its balloon next to the callout,
//!    clear of text, line work and other balloons, once all proposals are known.
//!
//! Text that does not parse as a dimension is never turned into a proposal here. It is
//! returned in [`DetectionResult::uncovered`], which the coverage view shows (FR-REV-05).
//!
//! Nothing here changes a project: the result are proposals (ADR 0006). The caller stores them
//! with `Command::AddProposals { proposals, links }`.
//!
//! Sheets without PDF text (outlined or raster) have no runs and give an empty result until
//! OCR feeds runs into the same pipeline (task A.30).

pub mod confidence;
pub mod evaluation;
pub mod evidence;
pub mod placement;
pub mod special;

use dimo_core::characteristic::{DimensionRole, Length, Origin, SourceRegion, TextSource, Unit};
use dimo_core::geometry::{OrientedBox, Point, Rect, Size};
use dimo_core::id::SheetId;
use dimo_core::proposal::{ParseHint, Proposal, ProposalLink};
use dimo_pdf::{Document, PdfError, RegionRun, TextRun, VectorPaths};
use dimo_tolerance::Measures;

use crate::box_select::Proposed;
use crate::grouping::{TokenGroup, cluster_tokens, group_tokens};
use crate::interpret::Interpreter;
use crate::layout::{LayoutInput, LayoutOptions, SheetLayout, analyze_layout};
use crate::read::read_callout;

use confidence::{Evidence, SourceKind, score};
use evidence::{LINE_REACH_EM, LineIndex};
use placement::{PlacementContext, fixed_offset_placement, place_proposals};
use special::{SpecialInput, SpecialStage, default_stage};

/// Engine name of the auto detect pipeline, stored on its proposals after the parser and the
/// interpreter.
pub const DETECT_ENGINE: &str = "dimo-detect/auto";

/// A region counts as covering a point up to this distance outside it, in sheet units
/// (regions drawn by hand and regions measured from text differ by a little).
const COVER_MARGIN: f64 = 1.0;

/// What part of the sheet detection looks at (FR-REC-03).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DetectScope {
    /// The whole sheet.
    Sheet,
    /// One view: an axis aligned rectangle in sheet space, such as
    /// [`ViewCluster::rect`](crate::layout::ViewCluster::rect).
    View(Rect),
    /// A region drawn by the user.
    Region(OrientedBox),
}

impl DetectScope {
    /// Whether the point lies in the scope.
    pub fn contains(&self, p: Point) -> bool {
        match self {
            Self::Sheet => true,
            Self::View(rect) => crate::layout::contains(rect, p.x, p.y, 0.0),
            Self::Region(region) => box_contains(region, p, 0.0),
        }
    }
}

/// What auto detect needs besides the sheet.
#[derive(Clone, Copy)]
pub struct DetectContext<'a> {
    /// The sheet of the project the proposals belong to.
    pub sheet: SheetId,
    /// Turns parsed callouts into limits: the tolerance engine with the project's settings
    /// ([`crate::ToleranceEngine::of_project`]), or [`crate::CalloutOnly`].
    pub interpreter: &'a dyn Interpreter,
    /// Unit of the sheet, for callouts that write none (D-20).
    pub drawing_unit: Unit,
    /// Workpiece thickness of the project, for general tolerances that depend on it
    /// (`ToleranceSettings::thickness`, FR-TOL-05).
    pub thickness: Option<Length>,
    /// Job ID stored on the proposals. The caller numbers its jobs.
    pub job_id: u32,
    /// Source regions that are already handled: those of the project's characteristics and
    /// of its pending and rejected proposals. Regions of other sheets are ignored. A callout
    /// one of them covers is not proposed again and its text is not reported as uncovered.
    pub existing: &'a [SourceRegion],
    /// Regions of this sheet the user ignored (`Sheet::ignored_regions`). Text inside is
    /// neither proposed nor reported as uncovered.
    pub ignored: &'a [OrientedBox],
    /// The stage for callouts that are not plain dimensions. [`special::default_stage`] unless
    /// the caller has another.
    pub special: &'a dyn SpecialStage,
    /// Balloons that stand on the sheet already and the size of new ones (FR-BAL-08).
    pub placement: PlacementContext<'a>,
}

impl<'a> DetectContext<'a> {
    /// A context for a sheet with nothing on it yet: no thickness, no existing or ignored
    /// regions, the default special stage.
    pub fn new(
        sheet: SheetId,
        interpreter: &'a dyn Interpreter,
        drawing_unit: Unit,
        job_id: u32,
    ) -> Self {
        Self {
            sheet,
            interpreter,
            drawing_unit,
            thickness: None,
            job_id,
            existing: &[],
            ignored: &[],
            special: default_stage(),
            placement: PlacementContext::new(),
        }
    }
}

/// What a sheet holds, as [`detect_tokens`] reads it.
#[derive(Clone, Copy)]
pub struct SheetInput<'a> {
    /// Sheet size in sheet units.
    pub size: Size,
    /// The text runs of the sheet with their boxes in the reading direction
    /// ([`Document::region_text`] of the whole sheet).
    pub runs: &'a [RegionRun],
    /// Line work of the sheet.
    pub paths: &'a VectorPaths,
    /// The layout of the sheet.
    pub layout: &'a SheetLayout,
    /// Where the runs came from.
    pub source: SourceKind,
}

/// Why a text is covered by no proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UncoveredReason {
    /// The text is not a dimension callout the grammar reads: a note, a label, a symbol.
    NotACallout,
    /// The text lies in a region dimension detection skips: title block, table, zone label.
    LayoutRegion,
}

/// A text run of the scope that no proposal and no existing characteristic covers
/// (FR-REV-05).
#[derive(Debug, Clone, PartialEq)]
pub struct UncoveredText {
    /// The text of the run.
    pub text: String,
    /// The box of the run in its reading direction.
    pub region: OrientedBox,
    /// Why it is uncovered.
    pub reason: UncoveredReason,
}

/// The result of auto detect on one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct DetectionResult {
    /// The proposals with the notes of the interpreter: those of the special stage first, then
    /// the dimensions top to bottom and left to right. Origin `auto_detect`.
    pub proposals: Vec<Proposed>,
    /// Links between the proposals, by position in `proposals`.
    pub links: Vec<ProposalLink>,
    /// Text of the scope covered by nothing, in content order.
    pub uncovered: Vec<UncoveredText>,
    /// Number of callouts skipped because [`DetectContext::existing`] covers them.
    pub skipped_existing: usize,
    /// Number of text runs of the sheet.
    pub runs: usize,
}

impl DetectionResult {
    /// The proposals without the notes, as `Command::AddProposals` takes them.
    pub fn into_proposals(self) -> (Vec<Proposal>, Vec<ProposalLink>) {
        (
            self.proposals.into_iter().map(|p| p.proposal).collect(),
            self.links,
        )
    }
}

/// A [`DetectionResult`] with the layout it was made with.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetDetection {
    /// Proposals and uncovered text.
    pub result: DetectionResult,
    /// The layout of the sheet (frame, zone grid, title block fields, tables, views), for the
    /// title block proposal and the view scopes.
    pub layout: SheetLayout,
}

/// The box around the whole sheet.
pub fn whole_sheet(size: Size) -> OrientedBox {
    OrientedBox {
        center: Point {
            x: size.width / 2.0,
            y: size.height / 2.0,
        },
        size,
        angle: 0.0,
    }
}

/// Auto detect on one sheet of an open PDF (FR-REC-03): reads the text runs and the line work,
/// analyzes the layout and runs [`detect_tokens`]. `sheet` is the index of the sheet in the
/// document, `context.sheet` its ID in the project.
pub fn detect_sheet(
    document: &Document,
    sheet: usize,
    context: &DetectContext<'_>,
    scope: &DetectScope,
) -> Result<SheetDetection, PdfError> {
    detect_sheet_with(document, sheet, context, scope, &LayoutOptions::default())
}

/// [`detect_sheet`] with other layout settings (title block corner, label words).
pub fn detect_sheet_with(
    document: &Document,
    sheet: usize,
    context: &DetectContext<'_>,
    scope: &DetectScope,
    layout_options: &LayoutOptions,
) -> Result<SheetDetection, PdfError> {
    let size = document.sheet_size(sheet)?;
    let kind = document.analyze_sheet(sheet)?.kind;
    let text = document.region_text(sheet, whole_sheet(size))?;
    let paths = document.vector_paths(sheet)?;
    let plain: Vec<TextRun> = text.runs.iter().map(|r| r.run.clone()).collect();
    let layout = analyze_layout(
        &LayoutInput {
            size,
            kind,
            runs: &plain,
            paths: &paths,
        },
        layout_options,
    );
    let result = detect_tokens(
        &SheetInput {
            size,
            runs: &text.runs,
            paths: &paths,
            layout: &layout,
            source: SourceKind::PdfText,
        },
        context,
        scope,
    );
    Ok(SheetDetection { result, layout })
}

/// Whether `p` lies in the oriented box grown by `margin` on every side.
fn box_contains(b: &OrientedBox, p: Point, margin: f64) -> bool {
    let (sin, cos) = b.angle.to_radians().sin_cos();
    let (dx, dy) = (p.x - b.center.x, p.y - b.center.y);
    let (x, y) = (dx * cos - dy * sin, dx * sin + dy * cos);
    x.abs() <= b.size.width / 2.0 + margin && y.abs() <= b.size.height / 2.0 + margin
}

/// Whether one of `regions` covers the callout `bounds`: the centre of one lies in the other.
fn covered(bounds: &OrientedBox, regions: &[&OrientedBox]) -> bool {
    regions.iter().any(|r| {
        box_contains(r, bounds.center, COVER_MARGIN) || box_contains(bounds, r.center, COVER_MARGIN)
    })
}

/// The pure part of auto detect: proposals and uncovered text from the runs, line work and
/// layout of a sheet. See the module docs for the steps.
#[allow(
    clippy::too_many_lines,
    reason = "the steps of the module docs in order"
)]
pub fn detect_tokens(
    input: &SheetInput<'_>,
    context: &DetectContext<'_>,
    scope: &DetectScope,
) -> DetectionResult {
    let runs = input.runs;
    let existing: Vec<&OrientedBox> = context
        .existing
        .iter()
        .filter(|s| s.sheet == context.sheet)
        .map(|s| &s.region)
        .collect();

    // Step 1: runs in layout regions and in ignored regions.
    let skip_regions = input.layout.excluded_regions();
    let excluded: Vec<bool> = runs
        .iter()
        .map(|r| {
            let c = r.frame.center;
            skip_regions
                .iter()
                .any(|rect| crate::layout::contains(rect, c.x, c.y, 0.0))
        })
        .collect();
    let ignored: Vec<bool> = runs
        .iter()
        .map(|r| {
            context
                .ignored
                .iter()
                .any(|b| box_contains(b, r.frame.center, 0.0))
        })
        .collect();

    // Step 2: the special stage.
    let not_ignored: Vec<bool> = ignored.iter().map(|i| !i).collect();
    let clusters = cluster_tokens(runs, &not_ignored);
    let special = context.special.detect(&SpecialInput {
        sheet: context.sheet,
        size: input.size,
        runs,
        excluded: &excluded,
        ignored: &ignored,
        clusters: &clusters,
        paths: input.paths,
        layout: input.layout,
        drawing_unit: context.drawing_unit,
        interpreter: context.interpreter,
        thickness: context.thickness,
        job_id: context.job_id,
    });
    // handled[i]: run i is in a proposal, in an existing characteristic or ignored.
    let mut handled = ignored.clone();
    let mut claimed = vec![false; runs.len()];
    for &i in &special.claimed {
        if let Some(slot) = claimed.get_mut(i) {
            *slot = true;
            handled[i] = true;
        }
    }
    let mut skipped_existing = 0;
    let mut proposals: Vec<Proposed> = Vec::new();
    // Position of each special proposal in the result, `None` when it was dropped.
    let mut kept: Vec<Option<u32>> = Vec::with_capacity(special.proposals.len());
    for proposed in special.proposals {
        let region = proposed.proposal.source.region;
        if !scope.contains(region.center) {
            kept.push(None);
        } else if covered(&region, &existing) {
            skipped_existing += 1;
            kept.push(None);
        } else {
            kept.push(u32::try_from(proposals.len()).ok());
            proposals.push(proposed);
        }
    }
    let position = |i: u32| kept.get(i as usize).copied().flatten();
    let links: Vec<ProposalLink> = special
        .links
        .iter()
        .filter_map(|link| {
            Some(ProposalLink {
                from: position(link.from)?,
                to: position(link.to)?,
                kind: link.kind,
            })
        })
        .collect();

    // Step 3: grouping of what is left.
    let active: Vec<bool> = (0..runs.len())
        .map(|i| !(excluded[i] || ignored[i] || claimed[i]))
        .collect();
    let grouping = group_tokens(runs, &active);
    let line_work = LineIndex::new(&input.paths.segments, input.size);
    let measures = Measures::default().with_thickness(context.thickness);

    for group in &grouping.groups {
        // Step 4: scope and duplicates.
        if !scope.contains(group.bounds.center) {
            continue;
        }
        if covered(&group.bounds, &existing) {
            skipped_existing += 1;
            for &i in &group.members {
                handled[i] = true;
            }
            continue;
        }
        // Steps 5 to 7.
        if let Some(proposed) = propose(group, input, context, &line_work, &measures) {
            for &i in &group.members {
                handled[i] = true;
            }
            proposals.push(proposed);
        }
    }

    // Uncovered text of the scope.
    let uncovered = runs
        .iter()
        .enumerate()
        .filter(|(i, r)| {
            !handled[*i]
                && scope.contains(r.frame.center)
                && !existing
                    .iter()
                    .any(|b| box_contains(b, r.frame.center, COVER_MARGIN))
        })
        .map(|(i, r)| UncoveredText {
            text: r.run.text.clone(),
            region: r.frame,
            reason: if excluded[i] {
                UncoveredReason::LayoutRegion
            } else {
                UncoveredReason::NotACallout
            },
        })
        .collect();

    // Step 7: balloons, now that every callout and every obstacle is known.
    place_proposals(&mut proposals, input, context);

    DetectionResult {
        proposals,
        links,
        uncovered,
        skipped_existing,
        runs: runs.len(),
    }
}

/// The proposal of one callout candidate: read, scored and placed. `None` if the text does
/// not parse after all (the grouping only makes candidates that parse).
fn propose(
    group: &TokenGroup,
    input: &SheetInput<'_>,
    context: &DetectContext<'_>,
    lines: &LineIndex<'_>,
    measures: &Measures,
) -> Option<Proposed> {
    let reading = read_callout(
        &group.text,
        group.framed,
        context.drawing_unit,
        context.interpreter,
        measures,
    );
    if reading.parse_error.is_some() {
        return None;
    }
    let font_size = group
        .members
        .iter()
        .filter_map(|&i| input.runs.get(i))
        .map(|r| r.run.font_size)
        .fold(0.0, f64::max);
    let confidence = score(&Evidence {
        reading: &reading,
        quality: group.quality,
        framed: group.framed,
        source: input.source,
        near_line: lines.line_within(&group.bounds, LINE_REACH_EM * font_size),
    });
    // The role as the interpreter states it. An interpreter that gives no derivation (the
    // fallback) still leaves the inspect flag: a frame makes a basic dimension, parentheses or
    // `REF` a reference dimension.
    let role = match DimensionRole::of(reading.derivation.as_ref()) {
        DimensionRole::Normal if !reading.inspect && group.framed => DimensionRole::Basic,
        DimensionRole::Normal if !reading.inspect => DimensionRole::Reference,
        role => role,
    };
    let mut parse_hints = reading.parse_hints;
    if group.quality.stacked {
        parse_hints.push(ParseHint::StackedLinesJoined);
    }
    let mut engines = reading.engines;
    engines.push(dimo_core::proposal::EngineVersion::new(
        DETECT_ENGINE,
        env!("CARGO_PKG_VERSION"),
    ));
    let source = SourceRegion {
        sheet: context.sheet,
        region: group.bounds,
        text_source: TextSource::PdfText,
        raw_text: Some(group.text.clone()),
    };
    let proposal = Proposal {
        role,
        confidence: Some(confidence),
        kind: reading.kind,
        requirement_text: reading.requirement_text,
        nominal: reading.nominal,
        unit: reading.unit,
        upper_dev: reading.upper_dev,
        lower_dev: reading.lower_dev,
        upper_limit: reading.upper_limit,
        lower_limit: reading.lower_limit,
        fit: reading.fit,
        derivation: reading.derivation,
        quantity: reading.quantity,
        inspect: reading.inspect,
        parse_hints,
        job_id: Some(context.job_id),
        engines,
        shorter_leg: reading.shorter_leg,
        ..Proposal::new(
            source,
            Origin::AutoDetect,
            fixed_offset_placement(&group.bounds),
        )
    };
    Some(Proposed {
        proposal,
        notes: reading.notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpret::CalloutOnly;
    use dimo_core::Permille;
    use dimo_core::characteristic::CharacteristicKind;
    use dimo_core::proposal::LinkKind;
    use dimo_core::sheet::SheetKind;
    use dimo_core::{Environment as _, FixedEnvironment};
    use dimo_pdf::LineSegment;
    use special::SpecialOutput;

    const SIZE: Size = Size {
        width: 842.0,
        height: 595.0,
    };

    /// A run of `text` starting at `x` on the line centred at `y`, 10 high.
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

    fn empty_layout() -> SheetLayout {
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

    fn sheet_id() -> SheetId {
        SheetId::from_uuid(FixedEnvironment::new().new_uuid())
    }

    struct Fixture {
        runs: Vec<RegionRun>,
        paths: VectorPaths,
        layout: SheetLayout,
    }

    impl Fixture {
        fn new(runs: Vec<RegionRun>) -> Self {
            Self {
                runs,
                paths: VectorPaths::default(),
                layout: empty_layout(),
            }
        }

        fn detect(&self, context: &DetectContext<'_>, scope: &DetectScope) -> DetectionResult {
            detect_tokens(
                &SheetInput {
                    size: SIZE,
                    runs: &self.runs,
                    paths: &self.paths,
                    layout: &self.layout,
                    source: SourceKind::PdfText,
                },
                context,
                scope,
            )
        }
    }

    fn texts(result: &DetectionResult) -> Vec<&str> {
        result
            .proposals
            .iter()
            .map(|p| p.proposal.requirement_text.as_str())
            .collect()
    }

    fn sample() -> Fixture {
        Fixture::new(vec![
            run("Ø30 H7", 100.0, 100.0),
            run("+0.1", 138.0, 96.0),
            run("-0.2", 138.0, 104.0),
            run("50", 400.0, 100.0),
            run("BREAK ALL SHARP EDGES", 100.0, 300.0),
            run("(42)", 400.0, 300.0),
        ])
    }

    // FR-REC-03, FR-REC-09, FR-REC-10: proposals with origin, source, engines, job,
    // placement and confidence; text that is no callout is uncovered, not a note.
    #[test]
    fn a_sheet_gives_proposals_and_uncovered_text() {
        let mut fixture = sample();
        // A dimension line under the 50.
        fixture.paths.segments.push(LineSegment {
            from: Point { x: 380.0, y: 108.0 },
            to: Point { x: 440.0, y: 108.0 },
        });
        let sheet = sheet_id();
        let context = DetectContext::new(sheet, &CalloutOnly, Unit::Mm, 7);
        let result = fixture.detect(&context, &DetectScope::Sheet);
        assert_eq!(texts(&result), ["Ø30 H7 +0.1 -0.2", "50", "(42)"]);
        assert_eq!(result.links.len(), 0);
        assert_eq!(result.runs, 6);
        assert_eq!(result.skipped_existing, 0);

        let first = &result.proposals[0].proposal;
        assert_eq!(first.origin, Origin::AutoDetect);
        assert_eq!(first.kind, CharacteristicKind::Diameter);
        assert_eq!(first.job_id, Some(7));
        assert_eq!(first.source.sheet, sheet);
        assert_eq!(first.source.text_source, TextSource::PdfText);
        assert_eq!(first.source.raw_text.as_deref(), Some("Ø30 H7 +0.1 -0.2"));
        assert_eq!(first.parse_hints, [ParseHint::StackedLinesJoined]);
        // Stage 9: the balloons stand clear of every run and of each other.
        assert_balloons_clear(&result, &fixture.runs);
        assert!(first.validate().is_ok());
        let names: Vec<&str> = first.engines.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                crate::PARSER_ENGINE,
                crate::CALLOUT_ONLY_ENGINE,
                DETECT_ENGINE
            ]
        );
        // The source region spans the main text and both deviations.
        assert!((first.source.region.size.width - 62.0).abs() < 1e-9);

        // The 50 has a line near it, the confidence of every proposal is valid.
        for p in &result.proposals {
            assert!(
                p.proposal
                    .confidence
                    .as_ref()
                    .is_some_and(dimo_core::Confidence::is_valid)
            );
        }
        let kind_of = |i: usize| {
            result.proposals[i]
                .proposal
                .confidence
                .as_ref()
                .and_then(|c| c.field(dimo_core::ConfidenceField::Kind))
                .map(Permille::get)
        };
        assert_eq!(kind_of(1), Some(confidence::WEIGHTS.kind_bare_at_line));
        assert_eq!(kind_of(0), Some(confidence::WEIGHTS.kind_marked));
        // Reference dimension.
        let reference = &result.proposals[2].proposal;
        assert_eq!(reference.role, DimensionRole::Reference);
        assert!(!reference.inspect);

        assert_eq!(result.uncovered.len(), 1);
        assert_eq!(result.uncovered[0].text, "BREAK ALL SHARP EDGES");
        assert_eq!(result.uncovered[0].reason, UncoveredReason::NotACallout);
    }

    // FR-REC-03: a view or a region limits what is looked at.
    #[test]
    fn scope_limits_proposals_and_uncovered_text() {
        let fixture = sample();
        let context = DetectContext::new(sheet_id(), &CalloutOnly, Unit::Mm, 1);
        let view = DetectScope::View(Rect::new(0.0, 0.0, 300.0, 200.0));
        let result = fixture.detect(&context, &view);
        assert_eq!(texts(&result), ["Ø30 H7 +0.1 -0.2"]);
        assert_eq!(result.uncovered.len(), 0);
        let region = DetectScope::Region(OrientedBox {
            center: Point { x: 300.0, y: 300.0 },
            size: Size {
                width: 500.0,
                height: 40.0,
            },
            angle: 0.0,
        });
        let result = fixture.detect(&context, &region);
        assert_eq!(texts(&result), ["(42)"]);
        assert_eq!(result.uncovered.len(), 1);
    }

    // A second run proposes nothing that the project already has.
    #[test]
    fn existing_characteristics_are_not_proposed_again() {
        let fixture = sample();
        let sheet = sheet_id();
        let first = fixture.detect(
            &DetectContext::new(sheet, &CalloutOnly, Unit::Mm, 1),
            &DetectScope::Sheet,
        );
        let mut existing: Vec<SourceRegion> = first
            .proposals
            .iter()
            .map(|p| p.proposal.source.clone())
            .collect();
        // A region on another sheet covers nothing here.
        let mut other = existing[1].clone();
        other.sheet = other_sheet();
        let second = fixture.detect(
            &DetectContext {
                existing: &existing,
                ..DetectContext::new(sheet, &CalloutOnly, Unit::Mm, 2)
            },
            &DetectScope::Sheet,
        );
        assert_eq!(second.proposals.len(), 0);
        assert_eq!(second.skipped_existing, 3);
        assert_eq!(second.uncovered.len(), 1);

        // A characteristic placed by hand around the main text only still covers the callout.
        existing.clear();
        existing.push(SourceRegion {
            sheet,
            region: fixture.runs[0].frame,
            text_source: TextSource::Manual,
            raw_text: None,
        });
        existing.push(other);
        let third = fixture.detect(
            &DetectContext {
                existing: &existing,
                ..DetectContext::new(sheet, &CalloutOnly, Unit::Mm, 3)
            },
            &DetectScope::Sheet,
        );
        assert_eq!(texts(&third), ["50", "(42)"]);
        assert_eq!(third.skipped_existing, 1);
        assert_eq!(third.uncovered.len(), 1);
    }

    /// No balloon box covers a run or another balloon, and every balloon lies on the sheet.
    fn assert_balloons_clear(result: &DetectionResult, runs: &[RegionRun]) {
        let half = placement::default_balloon_size().width / 2.0;
        let boxes: Vec<Rect> = result
            .proposals
            .iter()
            .map(|p| {
                let c = p.proposal.placement.position;
                Rect::new(c.x - half, c.y - half, 2.0 * half, 2.0 * half)
            })
            .collect();
        let apart = |a: &Rect, b: &Rect| {
            a.origin.x + a.size.width <= b.origin.x
                || b.origin.x + b.size.width <= a.origin.x
                || a.origin.y + a.size.height <= b.origin.y
                || b.origin.y + b.size.height <= a.origin.y
        };
        for (i, a) in boxes.iter().enumerate() {
            assert!(a.origin.x >= 0.0 && a.origin.y >= 0.0);
            assert!(a.origin.x + a.size.width <= SIZE.width);
            assert!(a.origin.y + a.size.height <= SIZE.height);
            for r in runs {
                assert!(apart(a, &r.run.bbox), "balloon {i} covers {:?}", r.run.text);
            }
            for b in &boxes[i + 1..] {
                assert!(apart(a, b), "balloon {i} touches another");
            }
        }
    }

    // FR-BAL-08: an existing balloon on the sheet is an obstacle for the new ones.
    #[test]
    fn existing_balloons_are_obstacles() {
        let fixture = sample();
        let sheet = sheet_id();
        let free = fixture.detect(
            &DetectContext::new(sheet, &CalloutOnly, Unit::Mm, 1),
            &DetectScope::Sheet,
        );
        let existing: Vec<placement::PlacedBalloon> = free
            .proposals
            .iter()
            .map(|p| placement::PlacedBalloon {
                position: p.proposal.placement.position,
                anchor: p.proposal.placement.anchor,
                size: placement::default_balloon_size(),
            })
            .collect();
        let again = fixture.detect(
            &DetectContext {
                placement: PlacementContext {
                    balloons: &existing,
                    ..PlacementContext::new()
                },
                ..DetectContext::new(sheet, &CalloutOnly, Unit::Mm, 2)
            },
            &DetectScope::Sheet,
        );
        assert_eq!(again.proposals.len(), free.proposals.len());
        for (a, b) in again.proposals.iter().zip(&free.proposals) {
            assert_ne!(a.proposal.placement.position, b.proposal.placement.position);
        }
        assert_balloons_clear(&again, &fixture.runs);
    }

    fn other_sheet() -> SheetId {
        let mut env = FixedEnvironment::new();
        let _ = env.new_uuid();
        SheetId::from_uuid(env.new_uuid())
    }

    // Layout regions are skipped for dimensions and reported with their own reason; ignored
    // regions are silent.
    #[test]
    fn layout_and_ignored_regions_are_skipped() {
        let mut fixture = Fixture::new(vec![
            run("50", 100.0, 100.0),
            run("1:1", 700.0, 550.0),
            run("12", 700.0, 570.0),
            run("99", 100.0, 400.0),
        ]);
        fixture.layout.title_block = Some(crate::layout::TitleBlock {
            region: Rect::new(600.0, 500.0, 242.0, 95.0),
            confidence: 1.0,
            fields: Vec::new(),
        });
        let ignored = [OrientedBox {
            center: Point { x: 106.0, y: 400.0 },
            size: Size {
                width: 30.0,
                height: 20.0,
            },
            angle: 0.0,
        }];
        let context = DetectContext {
            ignored: &ignored,
            ..DetectContext::new(sheet_id(), &CalloutOnly, Unit::Mm, 1)
        };
        let result = fixture.detect(&context, &DetectScope::Sheet);
        assert_eq!(texts(&result), ["50"]);
        let uncovered: Vec<(&str, UncoveredReason)> = result
            .uncovered
            .iter()
            .map(|u| (u.text.as_str(), u.reason))
            .collect();
        assert_eq!(
            uncovered,
            [
                ("1:1", UncoveredReason::LayoutRegion),
                ("12", UncoveredReason::LayoutRegion)
            ]
        );
    }

    /// A stage that claims the run `NOTE` and everything in the title block, and links its
    /// two proposals.
    struct Notes;

    impl SpecialStage for Notes {
        fn detect(&self, input: &SpecialInput<'_>) -> SpecialOutput {
            let mut out = SpecialOutput::default();
            for (i, r) in input.runs.iter().enumerate() {
                if r.run.text.starts_with("NOTE") || input.excluded[i] {
                    out.claimed.push(i);
                    let source = SourceRegion {
                        sheet: input.sheet,
                        region: r.frame,
                        text_source: TextSource::PdfText,
                        raw_text: Some(r.run.text.clone()),
                    };
                    out.proposals.push(Proposed {
                        proposal: Proposal {
                            kind: CharacteristicKind::Note,
                            requirement_text: r.run.text.clone(),
                            job_id: Some(input.job_id),
                            ..Proposal::new(
                                source,
                                Origin::AutoDetect,
                                fixed_offset_placement(&r.frame),
                            )
                        },
                        notes: Vec::new(),
                    });
                }
            }
            if out.proposals.len() == 2 {
                out.links.push(ProposalLink {
                    from: 1,
                    to: 0,
                    kind: LinkKind::Parent,
                });
            }
            out
        }
    }

    // The seam of A.3: claimed runs take no part in grouping, the stage's proposals come
    // first, links follow dropped proposals.
    #[test]
    fn a_special_stage_claims_runs_and_adds_proposals() {
        let mut fixture = Fixture::new(vec![
            run("NOTE 1", 100.0, 100.0),
            run("12", 140.0, 100.0),
            run("50", 400.0, 100.0),
            run("TUMBLE", 700.0, 550.0),
        ]);
        fixture.layout.title_block = Some(crate::layout::TitleBlock {
            region: Rect::new(600.0, 500.0, 242.0, 95.0),
            confidence: 1.0,
            fields: Vec::new(),
        });
        let context = DetectContext {
            special: &Notes,
            ..DetectContext::new(sheet_id(), &CalloutOnly, Unit::Mm, 4)
        };
        let result = fixture.detect(&context, &DetectScope::Sheet);
        assert_eq!(texts(&result), ["NOTE 1", "TUMBLE", "12", "50"]);
        assert_eq!(
            result.links,
            [ProposalLink {
                from: 1,
                to: 0,
                kind: LinkKind::Parent
            }]
        );
        assert_eq!(result.uncovered.len(), 0);
        // Without its neighbour the 12 is a callout of one run with nothing left over.
        let twelve = result.proposals[2].proposal.confidence.as_ref().unwrap();
        assert_eq!(
            twelve
                .field(dimo_core::ConfidenceField::Region)
                .map(Permille::get),
            Some(confidence::WEIGHTS.region_single)
        );

        // In a scope that drops the first special proposal the link goes too.
        let scope = DetectScope::View(Rect::new(300.0, 0.0, 542.0, 595.0));
        let result = fixture.detect(&context, &scope);
        assert_eq!(texts(&result), ["TUMBLE", "50"]);
        assert_eq!(result.links.len(), 0);
    }
}
