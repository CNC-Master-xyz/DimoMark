//! Proposals for everything on a sheet that is not a plain dimension: feature control frames,
//! basic dimensions, notes, title block statements and flag notes (spec 08 stages 3 to 7,
//! FR-REC-06, FR-CHR-03 to FR-CHR-08).
//!
//! This module joins the detectors [`frames`](crate::frames), [`flags`](crate::flags),
//! [`notes`](crate::notes) and [`tables`](crate::tables) and turns what they find into
//! [`Proposal`]s. Nothing here changes a project (ADR 0006), and nothing reads a file: every
//! function is pure.
//!
//! # How a detection job uses it
//!
//! 1. Per sheet: [`detect_annotations`] with the text runs, the line work and the layout of
//!    the sheet. The result holds the proposals of the sheet, the text runs they are made of
//!    ([`SheetAnnotations::claimed_runs`], which the dimension detection must skip) and what
//!    is still open: frames that hang on a dimension text and flag marks.
//! 2. Once per document: [`link_annotations`] with the results of all sheets, in sheet order.
//!    It joins the proposals, links every flag mark to its note (FR-CHR-06, across sheets) and
//!    says which links need a dimension proposal the caller makes.
//! 3. The caller puts [`DocumentAnnotations::proposals`] into its
//!    `Command::AddProposals` and asks [`DocumentAnnotations::links`] for the links, telling it
//!    where its own dimension proposals stand.
//!
//! # What becomes a proposal
//!
//! | Found | Kind | Inspect | Notes |
//! |---|---|---|---|
//! | Feature control frame, read | `geometric` | yes | `geometric` filled, upper limit is the tolerance of the first segment, lower limit zero. A multi-segment or composite frame is one proposal with several segments (FR-CHR-03). |
//! | Feature control frame, not read | `geometric` | yes | `parse_error` set, no frame, low confidence. A symbol drawn as line work cannot be read without the symbol classifier. |
//! | Basic dimension box | as the callout | no | role `basic` (FR-CHR-08). A boxed text that is no dimension gives nothing. |
//! | Note of a note block | `note`, or `flag_note` if a flag carries its number | yes | one per requirement (FR-CHR-05) |
//! | Title block material | `material_process` | yes | FR-CHR-07 |
//! | Title block surface finish | `surface_texture` | yes | |
//! | Title block general tolerance | `note` | no | it is the rule for other characteristics |
//! | Requirement phrase outside a block | `note` | yes | from the words file |
//! | Flag mark that stands alone | `note` with the text of its note | yes | `flag_note` link to the note |
//!
//! A flag mark next to a dimension text makes no proposal of its own: the dimension carries
//! the flag ([`DocumentAnnotations::flag_attachments`]). A flag mark without a note of its number gives nothing and
//! is listed in [`DocumentAnnotations::unmatched_flags`].
//!
//! Confidence values are rules, not measurements: they say how complete the reading is and are
//! not calibrated against a corpus yet.

use dimo_core::characteristic::{
    CharacteristicKind, DimensionRole, Length, Origin, SourceRegion, TextSource, Unit,
};
use dimo_core::confidence::{Confidence, ConfidenceField, FieldConfidence, Permille};
use dimo_core::derivation::{DerivationRule, ToleranceDerivation};
use dimo_core::geometry::{OrientedBox, Point, Rect};
use dimo_core::id::SheetId;
use dimo_core::proposal::{
    BalloonPlacement, EngineVersion, LinkKind, ParseIssue, Proposal, ProposalLink,
};
use dimo_notation::parse_callout;
use dimo_pdf::{TextRun, VectorPaths};
use dimo_tolerance::Measures;
use rust_decimal::Decimal;

use crate::flags::{FlagMark, FlagShape, detect_flags_with};
use crate::frames::{BoxedText, DetectedFrame, detect_frames_with};
use crate::interpret::Interpreter;
use crate::layout::{SheetLayout, TitleFieldKind};
use crate::notes::{NoteItem, NoteWords, Statement, StatementSource, detect_notes};
use crate::read::{PARSER_ENGINE, read_callout};
use crate::spatial::SegmentGrid;
use crate::symbols::SymbolSets;
use crate::tables::{TableContent, VariableLookup, find_variable_table, read_tables};

/// Engine name of the annotation detection, stored on its proposals.
pub const ANNOTATION_ENGINE: &str = "dimo-detect/annotations";

/// The balloon of a proposal stands this far left of its text, in sheet units. The placement
/// is provisional; the placement step of the pipeline moves it.
const BALLOON_OFFSET: f64 = 14.0;
/// A flag mark belongs to a dimension text on its line that is at most this many font sizes
/// away.
const FLAG_REACH_EM: f64 = 3.0;

/// What the annotation detection needs besides the sheet.
pub struct AnnotationContext<'a> {
    /// Turns parsed callouts into limits (the tolerance engine in the app).
    pub interpreter: &'a dyn Interpreter,
    /// Unit of the sheet, for callouts that write none (D-20).
    pub drawing_unit: Unit,
    /// Workpiece thickness of the project (FR-TOL-05).
    pub thickness: Option<Length>,
    /// Job ID stored on the proposals.
    pub job_id: Option<u32>,
    /// Symbol fonts and tokens (FR-REC-12): [`SymbolSets::shipped`] plus the user's.
    pub symbols: &'a SymbolSets,
    /// Note headings and requirement phrases: [`NoteWords::shipped`] plus the user's.
    pub words: &'a NoteWords,
}

/// One sheet as the annotation detection reads it.
#[derive(Clone, Copy)]
pub struct SheetInput<'a> {
    /// The sheet the proposals point at.
    pub sheet: SheetId,
    /// The text runs of the sheet (`dimo_pdf::Document::text_runs`). Run indices in the
    /// results are positions in this slice.
    pub runs: &'a [TextRun],
    /// The line work of the sheet (`dimo_pdf::Document::vector_paths`).
    pub paths: &'a VectorPaths,
    /// The layout of the sheet (`analyze_layout`).
    pub layout: &'a SheetLayout,
}

/// A proposal of the sheet that hangs on a text run the annotation detection did not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunAttachment {
    /// Position of the proposal in [`SheetAnnotations::proposals`].
    pub proposal: usize,
    /// Index of the text run.
    pub run: usize,
}

/// A numbered note of a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberedNote {
    /// The number of the note.
    pub number: u32,
    /// Position of its proposal in [`SheetAnnotations::proposals`].
    pub proposal: usize,
    /// True if a flag shape is drawn around the number in the note list.
    pub flagged: bool,
}

/// A flag mark on a sheet that is not the number of a note in its list (FR-CHR-06).
#[derive(Debug, Clone, PartialEq)]
pub struct FlagUse {
    /// The number in the flag.
    pub number: u32,
    /// The outline of the flag.
    pub shape: FlagShape,
    /// Index of the text run that holds the number.
    pub run: usize,
    /// The rectangle around the flag, in sheet space.
    pub region: Rect,
    /// Index of the dimension text run the flag stands next to, if there is one. Then the
    /// characteristic of that text carries the flag.
    pub attached_run: Option<usize>,
}

impl FlagUse {
    fn of(flag: &FlagMark) -> Self {
        Self {
            number: flag.number,
            shape: flag.shape,
            run: flag.run,
            region: flag.region,
            attached_run: None,
        }
    }
}

/// What [`detect_annotations`] found on one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetAnnotations {
    /// The sheet.
    pub sheet: SheetId,
    /// The proposals: frames, basic dimensions, notes, statements, in this order. Each has
    /// origin `auto_detect`, a source region, a provisional balloon placement and a
    /// confidence.
    pub proposals: Vec<Proposal>,
    /// Frames that hang on a dimension text (FR-CHR-03): the frame is a part of the
    /// characteristic of that text.
    pub frame_attachments: Vec<RunAttachment>,
    /// The numbered notes among the proposals.
    pub numbered_notes: Vec<NumberedNote>,
    /// Flag marks outside the note lists, the title block and the tables.
    pub flag_uses: Vec<FlagUse>,
    /// Indices of the text runs the proposals are made of, with note headings, datum feature
    /// labels and flag numbers, ascending. The dimension detection must not read them again.
    pub claimed_runs: Vec<usize>,
    /// Datum feature labels (a letter in a box). They are no characteristics.
    pub datum_features: Vec<BoxedText>,
    /// The cells of the ruled tables of the sheet that are no revision tables.
    pub tables: Vec<TableContent>,
    /// The variable dimension table of the sheet, if exactly one was found (FR-CHR-04). The
    /// runs that use a variable are not claimed: they are dimension texts, read after
    /// [`VariableTable::substitute`](crate::tables::VariableTable::substitute) with the variant
    /// the user chose.
    pub variables: VariableLookup,
    /// True if the line work of the sheet was cut off at the limit of the PDF reader. Frames
    /// and flags may be missing then.
    pub truncated: bool,
}

fn permille(value: u16) -> Permille {
    Permille::saturating(value)
}

fn confidence(overall: u16, fields: &[(ConfidenceField, u16)]) -> Confidence {
    Confidence::new(
        permille(overall),
        fields.iter().map(|&(field, value)| FieldConfidence {
            field,
            value: permille(value),
        }),
    )
}

fn upright(rect: &Rect) -> OrientedBox {
    OrientedBox {
        center: rect.center(),
        size: rect.size,
        angle: 0.0,
    }
}

/// A provisional balloon left of the region, pointing at its middle.
fn placement(region: &OrientedBox) -> BalloonPlacement {
    let left = region
        .corners()
        .iter()
        .map(|p| p.x)
        .fold(f64::INFINITY, f64::min);
    BalloonPlacement {
        position: Point {
            x: (left - BALLOON_OFFSET).max(0.0),
            y: region.center.y,
        },
        anchor: region.center,
    }
}

fn blank(
    sheet: SheetId,
    region: OrientedBox,
    raw: &str,
    context: &AnnotationContext<'_>,
) -> Proposal {
    let mut proposal = Proposal::new(
        SourceRegion {
            sheet,
            region,
            text_source: TextSource::PdfText,
            raw_text: Some(raw.to_owned()),
        },
        Origin::AutoDetect,
        placement(&region),
    );
    proposal.job_id = context.job_id;
    proposal.engines = vec![EngineVersion::new(
        ANNOTATION_ENGINE,
        env!("CARGO_PKG_VERSION"),
    )];
    proposal
}

fn inside(outer: &Rect, p: Point) -> bool {
    p.x >= outer.origin.x
        && p.x <= outer.origin.x + outer.size.width
        && p.y >= outer.origin.y
        && p.y <= outer.origin.y + outer.size.height
}

/// The proposal of a feature control frame: with the frame and its limits if it was read,
/// else with the reason.
fn frame_proposal(
    sheet: SheetId,
    frame: &DetectedFrame,
    context: &AnnotationContext<'_>,
) -> Proposal {
    let mut proposal = blank(sheet, frame.region, &frame.text, context);
    proposal.kind = CharacteristicKind::Geometric;
    proposal.requirement_text.clone_from(&frame.text);
    proposal
        .engines
        .push(EngineVersion::new(PARSER_ENGINE, env!("CARGO_PKG_VERSION")));
    let read = match &frame.frame {
        Ok(read) => read,
        Err(error) => {
            proposal.parse_error = Some(ParseIssue {
                position: u32::try_from(error.position).unwrap_or(u32::MAX),
                expected: error.expected.clone(),
            });
            let geometric = if frame.symbol_unread { 250 } else { 200 };
            proposal.confidence = Some(confidence(
                300,
                &[
                    (ConfidenceField::Geometric, geometric),
                    (ConfidenceField::Region, 900),
                ],
            ));
            return proposal;
        }
    };
    // A frame whose tolerance value was not read (`?`) has no limits.
    let tolerance = read.segments.first().and_then(|s| s.tolerance);
    let fields: &[(ConfidenceField, u16)] = if tolerance.is_some() {
        &[
            (ConfidenceField::Geometric, 900),
            (ConfidenceField::Tolerance, 900),
            (ConfidenceField::Region, 950),
        ]
    } else {
        &[
            (ConfidenceField::Geometric, 500),
            (ConfidenceField::Region, 950),
        ]
    };
    proposal.confidence = Some(confidence(fields[0].1, fields));
    proposal.unit = Some(context.drawing_unit);
    proposal.upper_limit = tolerance;
    proposal.lower_limit = tolerance.map(|_| Decimal::ZERO);
    proposal.derivation = tolerance.map(|_| ToleranceDerivation::new(DerivationRule::Explicit));
    proposal.geometric = Some(read.clone());
    proposal
}

/// The proposal of a basic dimension box (FR-CHR-08); `None` if its text is no dimension.
fn basic_proposal(
    sheet: SheetId,
    boxed: &BoxedText,
    context: &AnnotationContext<'_>,
) -> Option<Proposal> {
    let reading = read_callout(
        &boxed.text,
        true,
        context.drawing_unit,
        context.interpreter,
        &Measures::default().with_thickness(context.thickness),
    );
    if reading.parse_error.is_some() || reading.geometric.is_some() {
        return None;
    }
    let mut proposal = blank(sheet, boxed.region, &boxed.text, context);
    proposal.kind = reading.kind;
    proposal.requirement_text = reading.requirement_text;
    proposal.nominal = reading.nominal;
    proposal.unit = reading.unit;
    proposal.upper_dev = reading.upper_dev;
    proposal.lower_dev = reading.lower_dev;
    proposal.upper_limit = reading.upper_limit;
    proposal.lower_limit = reading.lower_limit;
    proposal.fit = reading.fit;
    proposal.derivation = reading.derivation;
    proposal.quantity = reading.quantity;
    proposal.inspect = false;
    proposal.role = DimensionRole::Basic;
    proposal.parse_hints = reading.parse_hints;
    proposal.engines.extend(reading.engines);
    proposal.confidence = Some(confidence(
        900,
        &[
            (ConfidenceField::Nominal, 900),
            (ConfidenceField::Role, 900),
            (ConfidenceField::Region, 950),
        ],
    ));
    Some(proposal)
}

/// The proposal of one note of a note block (FR-CHR-05).
fn note_proposal(
    sheet: SheetId,
    item: &NoteItem,
    flagged: bool,
    context: &AnnotationContext<'_>,
) -> Proposal {
    let mut proposal = blank(sheet, upright(&item.region), &item.text, context);
    proposal.kind = if flagged {
        CharacteristicKind::FlagNote
    } else {
        CharacteristicKind::Note
    };
    proposal.requirement_text.clone_from(&item.text);
    // A list without numbers is split by lines, which is less sure.
    let overall = if item.number.is_some() { 800 } else { 650 };
    proposal.confidence = Some(confidence(
        overall,
        &[
            (ConfidenceField::Kind, overall),
            (ConfidenceField::Region, overall),
        ],
    ));
    proposal
}

/// The proposal of a single statement (FR-CHR-07).
fn statement_proposal(
    sheet: SheetId,
    statement: &Statement,
    context: &AnnotationContext<'_>,
) -> Proposal {
    let mut proposal = blank(sheet, upright(&statement.region), &statement.text, context);
    proposal.kind = statement.kind;
    proposal.requirement_text.clone_from(&statement.text);
    proposal.inspect = statement.inspect;
    let overall = match statement.source {
        StatementSource::Phrase => 750,
        StatementSource::Field(TitleFieldKind::Material) => 700,
        StatementSource::Field(_) => 650,
    };
    proposal.confidence = Some(confidence(
        overall,
        &[
            (ConfidenceField::Kind, overall),
            (ConfidenceField::Region, 800),
        ],
    ));
    proposal
}

/// Finds the annotations of one sheet and makes their proposals. Pure. See the module docs
/// for what is found and [`link_annotations`] for the step after it.
///
/// Cost: bounded by the limits of the detectors (cells per reading direction, lines per
/// table); linear in the line work apart from that.
pub fn detect_annotations(
    input: SheetInput<'_>,
    context: &AnnotationContext<'_>,
) -> SheetAnnotations {
    let (sheet, runs, paths, layout) = (input.sheet, input.runs, input.paths, input.layout);
    let grid = SegmentGrid::new(&paths.segments);
    let frames = detect_frames_with(runs, paths, layout, context.symbols, &grid);
    let flags = detect_flags_with(runs, paths, &grid);
    let notes = detect_notes(runs, layout, context.words);

    let mut proposals: Vec<Proposal> = Vec::new();
    let mut claimed: Vec<usize> = Vec::new();
    let mut frame_attachments = Vec::new();

    // Feature control frames.
    for frame in &frames.frames {
        if let Some(run) = frame.attached_run {
            frame_attachments.push(RunAttachment {
                proposal: proposals.len(),
                run,
            });
        }
        claimed.extend(&frame.runs);
        proposals.push(frame_proposal(sheet, frame, context));
    }

    // Basic dimensions.
    for boxed in &frames.basic_dimensions {
        if let Some(proposal) = basic_proposal(sheet, boxed, context) {
            claimed.extend(&boxed.runs);
            proposals.push(proposal);
        }
    }
    for label in &frames.datum_features {
        claimed.extend(&label.runs);
    }

    // Notes, one proposal per requirement.
    let mut numbered_notes = Vec::new();
    let mut note_numbers: Vec<usize> = Vec::new();
    for block in &notes.blocks {
        let mut used = false;
        for item in &block.items {
            if item.runs.iter().any(|run| claimed.contains(run)) {
                continue;
            }
            used = true;
            let flagged = item
                .number_run
                .is_some_and(|run| flags.iter().any(|flag| flag.run == run));
            let proposal = note_proposal(sheet, item, flagged, context);
            if let Some(number) = item.number {
                numbered_notes.push(NumberedNote {
                    number,
                    proposal: proposals.len(),
                    flagged,
                });
            }
            note_numbers.extend(item.number_run);
            claimed.extend(&item.runs);
            proposals.push(proposal);
        }
        if used {
            claimed.push(block.heading_run);
        }
    }

    // Single statements: title block fields and requirement phrases.
    for statement in &notes.statements {
        if statement.runs.iter().any(|run| claimed.contains(run)) {
            continue;
        }
        claimed.extend(&statement.runs);
        proposals.push(statement_proposal(sheet, statement, context));
    }

    // Flag marks that are not the number of a note in its list.
    let excluded = layout.excluded_regions();
    let mut flag_uses: Vec<FlagUse> = flags
        .iter()
        .filter(|flag| {
            !note_numbers.contains(&flag.run)
                && !claimed.contains(&flag.run)
                && !excluded.iter().any(|r| inside(r, flag.region.center()))
        })
        .map(FlagUse::of)
        .collect();
    claimed.extend(flag_uses.iter().map(|f| f.run));
    claimed.sort_unstable();
    claimed.dedup();
    for flag in &mut flag_uses {
        flag.attached_run = neighbour(runs, &flag.region, flag.run, &claimed, &excluded);
    }

    // The layout analysis lists a feature control frame as a small ruled table. It is none.
    let mut tables = read_tables(runs, paths, layout);
    let is_frame = |t: &TableContent| {
        frames
            .frames
            .iter()
            .any(|f| inside(&t.region, f.region.center))
    };
    tables.retain(|table| !is_frame(table));
    let variables = find_variable_table(&tables, runs, layout, &claimed);

    SheetAnnotations {
        sheet,
        proposals,
        frame_attachments,
        numbered_notes,
        flag_uses,
        claimed_runs: claimed,
        datum_features: frames.datum_features,
        tables,
        variables,
        truncated: paths.truncated,
    }
}

/// The dimension text a flag stands next to: the nearest upright run on the line of the flag
/// that reads as a callout, not claimed and outside the title block and tables.
fn neighbour(
    runs: &[TextRun],
    flag: &Rect,
    flag_run: usize,
    claimed: &[usize],
    excluded: &[Rect],
) -> Option<usize> {
    let (top, bottom) = (flag.origin.y, flag.origin.y + flag.size.height);
    let (left, right) = (flag.origin.x, flag.origin.x + flag.size.width);
    let mut best: Option<(f64, usize)> = None;
    for (index, run) in runs.iter().enumerate() {
        if index == flag_run
            || claimed.binary_search(&index).is_ok()
            || run.rotation.abs() > 1.0
            || parse_callout(run.text.trim()).is_err()
            || excluded.iter().any(|r| inside(r, run.bbox.center()))
        {
            continue;
        }
        let middle = run.bbox.center().y;
        if middle < top || middle > bottom {
            continue;
        }
        let (run_left, run_right) = (run.bbox.origin.x, run.bbox.origin.x + run.bbox.size.width);
        let gap = if run_left >= right {
            run_left - right
        } else if run_right <= left {
            left - run_right
        } else {
            0.0
        };
        if gap <= FLAG_REACH_EM * run.font_size.max(1.0)
            && best.is_none_or(|(least, _)| gap < least)
        {
            best = Some((gap, index));
        }
    }
    best.map(|(_, index)| index)
}

/// A text run of one sheet of the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SheetRun {
    /// Position of the sheet in the list given to [`link_annotations`].
    pub sheet: usize,
    /// Index of the text run on that sheet.
    pub run: usize,
}

/// A link from or to the proposal the caller makes for a dimension text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DimensionLink {
    /// The dimension text.
    pub dimension: SheetRun,
    /// Position of the annotation proposal in [`DocumentAnnotations::proposals`].
    pub proposal: usize,
}

/// A flag mark the document has no note for.
#[derive(Debug, Clone, PartialEq)]
pub struct UnmatchedFlag {
    /// Position of the sheet in the list given to [`link_annotations`].
    pub sheet: usize,
    /// The flag mark.
    pub flag: FlagUse,
    /// How many notes of the document have its number: 0, or more than one when it is not
    /// clear which is meant.
    pub candidates: usize,
}

/// The annotations of a whole document, linked (FR-CHR-03, FR-CHR-06).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DocumentAnnotations {
    /// All proposals: those of the sheets in sheet order, then one per flag mark that stands
    /// alone.
    pub proposals: Vec<Proposal>,
    /// Position in `proposals` of the first proposal of each sheet.
    pub sheet_offsets: Vec<usize>,
    /// `flag_note` links between proposals of `proposals`, by position.
    pub flag_links: Vec<ProposalLink>,
    /// Frames that are a part of a dimension (`parent` link from the frame to the dimension).
    pub frame_attachments: Vec<DimensionLink>,
    /// Dimensions that carry a flag (`flag_note` link from the dimension to the note).
    pub flag_attachments: Vec<DimensionLink>,
    /// Flag marks without a note. Nothing was proposed for them.
    pub unmatched_flags: Vec<UnmatchedFlag>,
}

impl DocumentAnnotations {
    /// The links for one `Command::AddProposals` that holds `proposals` from position
    /// `offset` on. `dimension_at` gives the position in the command of the proposal the
    /// caller made for a dimension text, or `None` if it made none; links to such a text are
    /// left out.
    pub fn links(
        &self,
        offset: u32,
        dimension_at: impl Fn(SheetRun) -> Option<u32>,
    ) -> Vec<ProposalLink> {
        let at = |position: usize| {
            u32::try_from(position)
                .ok()
                .map(|p| p.saturating_add(offset))
        };
        let mut links: Vec<ProposalLink> = self
            .flag_links
            .iter()
            .map(|link| ProposalLink {
                from: link.from.saturating_add(offset),
                to: link.to.saturating_add(offset),
                kind: link.kind,
            })
            .collect();
        for attachment in &self.frame_attachments {
            if let (Some(from), Some(to)) =
                (at(attachment.proposal), dimension_at(attachment.dimension))
            {
                links.push(ProposalLink {
                    from,
                    to,
                    kind: LinkKind::Parent,
                });
            }
        }
        for attachment in &self.flag_attachments {
            if let (Some(from), Some(to)) =
                (dimension_at(attachment.dimension), at(attachment.proposal))
            {
                links.push(ProposalLink {
                    from,
                    to,
                    kind: LinkKind::FlagNote,
                });
            }
        }
        links.retain(|link| link.from != link.to);
        links
    }
}

/// Joins the annotations of all sheets of a document and links every flag mark to its note
/// (FR-CHR-06). `sheets` are the results of [`detect_annotations`] in sheet order. Pure.
///
/// A flag with number `n` means the note `n` of its own sheet. If its sheet has no such note,
/// it means the note `n` of the document, if exactly one sheet has one. If several notes fit,
/// the one whose number is drawn in a flag wins; if that does not decide it, the flag stays
/// unmatched. A note that a flag points at gets the kind `flag_note`. A number in a circle
/// counts only for a note whose number is drawn in a flag in the note list, because item
/// balloons look the same.
///
/// A flag next to a dimension text ([`FlagUse::attached_run`]) makes no proposal of its own.
/// If the caller makes no proposal for that text, [`DocumentAnnotations::links`] leaves the
/// link out and the flag is not shown anywhere; the caller can find such flags in
/// [`DocumentAnnotations::flag_attachments`].
pub fn link_annotations(sheets: &[SheetAnnotations]) -> DocumentAnnotations {
    let mut out = DocumentAnnotations::default();
    // (sheet, number, position, flagged)
    let mut notes: Vec<(usize, u32, usize, bool)> = Vec::new();
    for (index, sheet) in sheets.iter().enumerate() {
        let offset = out.proposals.len();
        out.sheet_offsets.push(offset);
        out.proposals.extend(sheet.proposals.iter().cloned());
        notes.extend(
            sheet
                .numbered_notes
                .iter()
                .map(|n| (index, n.number, offset + n.proposal, n.flagged)),
        );
        out.frame_attachments
            .extend(sheet.frame_attachments.iter().map(|a| DimensionLink {
                dimension: SheetRun {
                    sheet: index,
                    run: a.run,
                },
                proposal: offset + a.proposal,
            }));
    }
    for (index, sheet) in sheets.iter().enumerate() {
        for flag in &sheet.flag_uses {
            let of_number = |own_sheet: bool| -> Vec<(usize, bool)> {
                notes
                    .iter()
                    .filter(|n| n.1 == flag.number && (!own_sheet || n.0 == index))
                    .map(|n| (n.2, n.3))
                    .collect()
            };
            let mut candidates = of_number(true);
            if candidates.is_empty() {
                candidates = of_number(false);
            }
            // A number in a circle is also an item balloon. It is a flag only where the note
            // list draws the number of the note in a flag as well.
            if flag.shape == FlagShape::Circle {
                candidates.retain(|c| c.1);
            }
            let note = match candidates.as_slice() {
                [(only, _)] => Some(*only),
                several => {
                    let mut flagged = several.iter().filter(|c| c.1);
                    match (flagged.next(), flagged.next()) {
                        (Some((one, _)), None) => Some(*one),
                        _ => None,
                    }
                }
            };
            let Some(note) = note else {
                out.unmatched_flags.push(UnmatchedFlag {
                    sheet: index,
                    flag: flag.clone(),
                    candidates: candidates.len(),
                });
                continue;
            };
            out.proposals[note].kind = CharacteristicKind::FlagNote;
            if let Some(run) = flag.attached_run {
                out.flag_attachments.push(DimensionLink {
                    dimension: SheetRun { sheet: index, run },
                    proposal: note,
                });
                continue;
            }
            // The flag stands alone: the requirement of the note applies at this place.
            let region = upright(&flag.region);
            let source = &out.proposals[note];
            let mut proposal = Proposal::new(
                SourceRegion {
                    sheet: sheet.sheet,
                    region,
                    text_source: TextSource::PdfText,
                    raw_text: Some(flag.number.to_string()),
                },
                Origin::AutoDetect,
                placement(&region),
            );
            proposal.kind = CharacteristicKind::Note;
            proposal
                .requirement_text
                .clone_from(&source.requirement_text);
            proposal.job_id = source.job_id;
            proposal.engines.clone_from(&source.engines);
            proposal.confidence = Some(confidence(
                700,
                &[(ConfidenceField::Kind, 700), (ConfidenceField::Region, 800)],
            ));
            let (Ok(from), Ok(to)) = (u32::try_from(out.proposals.len()), u32::try_from(note))
            else {
                continue;
            };
            out.proposals.push(proposal);
            out.flag_links.push(ProposalLink {
                from,
                to,
                kind: LinkKind::FlagNote,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests;
