//! Feature control frames, basic dimension boxes and datum feature labels from the vector
//! paths and text runs of a sheet (spec 08 stage 4, FR-REC-06, FR-CHR-03, FR-CHR-08).
//!
//! # How a frame is found
//!
//! 1. Every short text run is looked at in its own reading direction (quarter turns, so
//!    frames beside a vertical dimension line work). The nearest ruled lines above, below,
//!    left and right of it that close a rectangle are its **cell**. Runs in the same cell are
//!    joined in reading order.
//! 2. Cells that share a side and have the same height form a **row**. Rows directly below
//!    each other with the same left edge are the segments of one frame. A cell that is as
//!    high as several rows to its right is their shared symbol cell (composite frame,
//!    FR-CHR-03).
//! 3. The cell texts are translated with the symbol sets (symbol fonts, tokens: FR-REC-12)
//!    and parsed by `dimo_notation::parse_frame_cells`. What parses is a frame.
//! 4. A frame whose symbol is drawn as lines, not as text, has an empty cell with line work
//!    left of its first text cell. Such a frame is reported with [`DetectedFrame::frame`]
//!    as an error at the symbol: there is no symbol classifier yet, the user picks the symbol.
//! 5. A single cell that lies tightly around a text that parses as a dimension is a **basic
//!    dimension** (FR-CHR-08, D-25); around one or two capital letters it is a **datum feature
//!    label**.
//! 6. A frame directly below or right of a dimension text is attached to it
//!    ([`DetectedFrame::attached_run`], FR-CHR-03).
//!
//! Text in the title block, in revision tables and in larger ruled tables is left alone. The
//! layout analysis lists small ruled grids as tables too, a frame included; those are read
//! here. Rows of cells that do not parse as a frame give nothing: when unsure, nothing is
//! reported.
//!
//! # Limits
//!
//! Frames turned by other angles than quarter turns are not found. The sides of a cell must be
//! straight segments (pieces of one line are joined); a frame drawn with curves or as text
//! characters is not seen. Symbols drawn as paths are not classified.
//!
//! # Cost
//!
//! Per reading direction the axis parallel segments are sorted once; every run then costs two
//! binary searches and a visit of the lines in a strip a few text heights wide. Measured on
//! the A0 stress sheet in `dimo-cli eval frames`.

use dimo_core::geometry::{OrientedBox, Rect};
use dimo_notation::{ParseError, frame_to_canonical, parse_callout, parse_datum_label};
use dimo_pdf::{TextRun, VectorPaths};

use crate::layout::{SheetLayout, TableKind};
use crate::spatial::{AxisLines, Line, SegmentGrid, Span, Turn};
use crate::symbols::SymbolSets;

pub use dimo_core::geometric::GeometricFrame;

/// Runs with more characters are never a cell text.
const MAX_CELL_CHARS: usize = 28;
/// A ruled side may cut into the loose text box by this share of the font size.
const OVERLAP_EM: f64 = 0.25;
/// The sides above and below a text are looked for within this many font sizes.
const REACH_ACROSS_EM: f64 = 2.5;
/// The sides left and right of a text are looked for within this many font sizes.
const REACH_ALONG_EM: f64 = 14.0;
/// Two positions closer than this are the same line.
const SAME_LINE: f64 = 0.75;
/// A basic dimension box leaves at most this many font sizes around its text (as
/// `dimo_pdf::region::FRAME_MARGIN_EM` for box select).
const TIGHT_EM: f64 = 1.2;
/// A cell is at most this many font sizes high and wide.
const MAX_CELL_HEIGHT_EM: f64 = 6.0;
const MAX_CELL_WIDTH_EM: f64 = 30.0;
/// A dimension text this many font sizes above or left of a frame carries it.
const ATTACH_ABOVE_EM: f64 = 1.5;
const ATTACH_LEFT_EM: f64 = 2.0;
/// A ruled grid with more rows and more columns than this is a table, never a frame.
const MAX_FRAME_ROWS: u32 = 4;
/// Most cells looked at per reading direction (the grouping is quadratic in it).
const MAX_CELLS: usize = 4000;

/// A feature control frame found on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct DetectedFrame {
    /// The frame on the sheet, in its reading direction.
    pub region: OrientedBox,
    /// The cell texts, one row per segment, after the symbol sets were applied. A symbol cell
    /// without text is `?`.
    pub cells: Vec<Vec<String>>,
    /// The frame in canonical text form if it was read, else the cells joined with `|` and
    /// the rows with ` ; `.
    pub text: String,
    /// The frame, or why it could not be read. A frame with a drawn symbol is an error at
    /// position 0 that expects a symbol.
    pub frame: Result<GeometricFrame, ParseError>,
    /// True if the symbol cell holds line work but no text, or a character without a meaning.
    pub symbol_unread: bool,
    /// Indices of the text runs inside the frame, ascending.
    pub runs: Vec<usize>,
    /// Index of the dimension text run the frame is attached to, if it sits directly below or
    /// right of one (FR-CHR-03).
    pub attached_run: Option<usize>,
}

/// A text inside a single tight rectangle.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxedText {
    /// The rectangle on the sheet, in the reading direction of the text.
    pub region: OrientedBox,
    /// The text, runs joined with a space in reading order.
    pub text: String,
    /// Indices of the text runs in the box, ascending.
    pub runs: Vec<usize>,
}

/// What [`detect_frames`] found on a sheet.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameDetection {
    /// Feature control frames, top to bottom and left to right.
    pub frames: Vec<DetectedFrame>,
    /// Basic dimensions: a dimension text in a tight box (FR-CHR-08).
    pub basic_dimensions: Vec<BoxedText>,
    /// Datum feature labels: one or two capital letters in a tight box. Not characteristics;
    /// reported so that the letters are not taken for dimension text.
    pub datum_features: Vec<BoxedText>,
}

impl FrameDetection {
    /// Indices of all text runs that belong to something found here, ascending.
    pub fn claimed_runs(&self) -> Vec<usize> {
        let mut runs: Vec<usize> = self
            .frames
            .iter()
            .flat_map(|f| f.runs.iter().copied())
            .chain(
                self.basic_dimensions
                    .iter()
                    .chain(&self.datum_features)
                    .flat_map(|b| b.runs.iter().copied()),
            )
            .collect();
        runs.sort_unstable();
        runs.dedup();
        runs
    }
}

/// Finds the feature control frames, basic dimension boxes and datum feature labels of a
/// sheet. `runs` are the text runs of the sheet (`dimo_pdf::Document::text_runs`), `paths` its
/// line work, `layout` its layout (title block and tables are skipped). Pure; see the module
/// docs for the rules and limits.
pub fn detect_frames(
    runs: &[TextRun],
    paths: &VectorPaths,
    layout: &SheetLayout,
    symbols: &SymbolSets,
) -> FrameDetection {
    let grid = SegmentGrid::new(&paths.segments);
    detect_frames_with(runs, paths, layout, symbols, &grid)
}

/// [`detect_frames`] with a segment grid the caller already built.
pub(crate) fn detect_frames_with(
    runs: &[TextRun],
    paths: &VectorPaths,
    layout: &SheetLayout,
    symbols: &SymbolSets,
    grid: &SegmentGrid,
) -> FrameDetection {
    // The layout analysis reports every ruled grid as a table, a feature control frame
    // included (one to a few rows). Only what cannot be a frame is skipped here: revision
    // tables and grids with more rows and columns than a frame has segments.
    let excluded: Vec<Rect> = layout
        .title_block
        .iter()
        .map(|block| block.region)
        .chain(
            layout
                .tables
                .iter()
                .filter(|table| {
                    table.kind == TableKind::Revision
                        || table.rows.min(table.columns) > MAX_FRAME_ROWS
                })
                .map(|table| table.region),
        )
        .collect();
    let mut curves: Vec<(f64, f64)> = paths
        .curves
        .iter()
        .map(|r| {
            let c = r.center();
            (c.x, c.y)
        })
        .collect();
    curves.sort_by(|a, b| a.0.total_cmp(&b.0));
    let marks = Marks {
        grid,
        curves: &curves,
    };

    let mut found = FrameDetection::default();
    for turn in (0..4).map(Turn) {
        let candidates: Vec<usize> = runs
            .iter()
            .enumerate()
            .filter(|(_, run)| {
                Turn::of_rotation(run.rotation) == Some(turn)
                    && !run.text.trim().is_empty()
                    && run.text.chars().count() <= MAX_CELL_CHARS
                    && run.font_size > 0.0
                    && !excluded.iter().any(|r| holds(r, &run.bbox))
            })
            .map(|(index, _)| index)
            .collect();
        if candidates.is_empty() {
            continue;
        }
        let lines = AxisLines::new(&paths.segments, turn);
        let cells = cells(runs, &candidates, &lines, turn, symbols);
        let groups = groups(&cells);
        for group in &groups {
            read_group(group, &cells, &lines, &marks, turn, &mut found);
        }
    }
    attach(&mut found.frames, runs);
    found.frames.sort_by(|a, b| {
        (a.region.center.y, a.region.center.x)
            .partial_cmp(&(b.region.center.y, b.region.center.x))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    found
}

fn holds(outer: &Rect, inner: &Rect) -> bool {
    let c = inner.center();
    c.x >= outer.origin.x
        && c.x <= outer.origin.x + outer.size.width
        && c.y >= outer.origin.y
        && c.y <= outer.origin.y + outer.size.height
}

/// Where line work that is not a ruled line can be looked up: short segments and curves.
struct Marks<'a> {
    grid: &'a SegmentGrid,
    /// Centres of the curve bounds, sorted by x.
    curves: &'a [(f64, f64)],
}

impl Marks<'_> {
    fn any_in(&self, rect: &Rect) -> bool {
        if !self.grid.in_rect(rect).is_empty() {
            return true;
        }
        let (x0, x1) = (rect.origin.x, rect.origin.x + rect.size.width);
        let (y0, y1) = (rect.origin.y, rect.origin.y + rect.size.height);
        let start = self.curves.partition_point(|c| c.0 < x0);
        self.curves[start..]
            .iter()
            .take_while(|c| c.0 <= x1)
            .any(|c| c.1 >= y0 && c.1 <= y1)
    }
}

/// One ruled cell with the text inside it, in the reading frame of its text.
#[derive(Debug, Clone)]
struct Cell {
    span: Span,
    /// Around the text boxes of the runs.
    text_box: Span,
    /// Largest font size of the runs.
    em: f64,
    /// Run indices with the start of each run along the reading direction.
    runs: Vec<(usize, f64)>,
    text: String,
}

/// The cell around a text box, if four ruled lines close one. See step 1 of the module docs.
fn cell_around(lines: &AxisLines, text: &Span, em: f64) -> Option<Span> {
    let over = OVERLAP_EM * em;
    let covering = |list: &[Line], lo: f64, hi: f64, a: f64, b: f64, slack: f64| -> Vec<Line> {
        AxisLines::between(list, lo, hi)
            .iter()
            .filter(|line| line.covers(a, b, slack))
            .copied()
            .collect()
    };
    let tops = covering(
        &lines.h,
        text.v0 - REACH_ACROSS_EM * em,
        text.v0 + over,
        text.u0,
        text.u1,
        over,
    );
    let bottoms = covering(
        &lines.h,
        text.v1 - over,
        text.v1 + REACH_ACROSS_EM * em,
        text.u0,
        text.u1,
        over,
    );
    let (near_top, near_bottom) = (tops.last()?, bottoms.first()?);
    let left = AxisLines::between(&lines.v, text.u0 - REACH_ALONG_EM * em, text.u0 + over)
        .iter()
        .rev()
        .find(|line| line.covers(near_top.pos, near_bottom.pos, SAME_LINE))?;
    let right = AxisLines::between(&lines.v, text.u1 - over, text.u1 + REACH_ALONG_EM * em)
        .iter()
        .find(|line| line.covers(near_top.pos, near_bottom.pos, SAME_LINE))?;
    // The sides above and below must reach from the left side to the right side.
    let top = tops
        .iter()
        .rev()
        .find(|line| line.covers(left.pos, right.pos, SAME_LINE))?;
    let bottom = bottoms
        .iter()
        .find(|line| line.covers(left.pos, right.pos, SAME_LINE))?;
    if !left.covers(top.pos, bottom.pos, SAME_LINE) || !right.covers(top.pos, bottom.pos, SAME_LINE)
    {
        return None;
    }
    let span = Span {
        u0: left.pos,
        u1: right.pos,
        v0: top.pos,
        v1: bottom.pos,
    };
    (span.height() <= MAX_CELL_HEIGHT_EM * em && span.width() <= MAX_CELL_WIDTH_EM * em)
        .then_some(span)
}

/// The cells of the candidate runs of one reading direction, runs of one cell joined.
fn cells(
    runs: &[TextRun],
    candidates: &[usize],
    lines: &AxisLines,
    turn: Turn,
    symbols: &SymbolSets,
) -> Vec<Cell> {
    let mut cells: Vec<Cell> = Vec::new();
    for &index in candidates {
        let run = &runs[index];
        let text_box = turn.frame_box(&run.bbox);
        let Some(span) = cell_around(lines, &text_box, run.font_size) else {
            continue;
        };
        if let Some(at) = cells.iter().position(|c| c.span.same(&span, SAME_LINE)) {
            let cell = &mut cells[at];
            cell.text_box = cell.text_box.union(&text_box);
            cell.em = cell.em.max(run.font_size);
            cell.runs.push((index, text_box.u0));
        } else if cells.len() < MAX_CELLS {
            cells.push(Cell {
                span,
                text_box,
                em: run.font_size,
                runs: vec![(index, text_box.u0)],
                text: String::new(),
            });
        }
    }
    for cell in &mut cells {
        cell.runs.sort_by(|a, b| a.1.total_cmp(&b.1));
        let joined = cell
            .runs
            .iter()
            .map(|(index, _)| {
                let run = &runs[*index];
                symbols.translate_font(&run.font_name, run.text.trim())
            })
            .collect::<Vec<_>>()
            .join(" ");
        cell.text = symbols.replace_tokens(&joined);
    }
    cells
}

/// Cells that belong together: rows of cells, top to bottom, and the shared symbol cell left
/// of them if there is one.
#[derive(Debug, Clone)]
struct Group {
    /// The cell as high as all rows, left of them (composite frame).
    shared: Option<usize>,
    /// Cell indices per row, left to right.
    rows: Vec<Vec<usize>>,
}

fn row_span(cells: &[Cell], row: &[usize]) -> Span {
    row.iter()
        .map(|&i| cells[i].span)
        .reduce(|a, b| a.union(&b))
        // Rows are never empty.
        .unwrap_or(Span {
            u0: 0.0,
            u1: 0.0,
            v0: 0.0,
            v1: 0.0,
        })
}

/// Steps 2 of the module docs: rows, shared symbol cells, stacks of rows.
fn groups(cells: &[Cell]) -> Vec<Group> {
    let near = |a: f64, b: f64| (a - b).abs() <= SAME_LINE;
    // Rows: chains of cells of one height that share a side.
    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by(|&a, &b| {
        (cells[a].span.v0, cells[a].span.u0)
            .partial_cmp(&(cells[b].span.v0, cells[b].span.u0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut used = vec![false; cells.len()];
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for &start in &order {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut row = vec![start];
        loop {
            let (first, last) = (cells[row[0]].span, cells[row[row.len() - 1]].span);
            let same_height = |c: &Cell| near(c.span.v0, first.v0) && near(c.span.v1, first.v1);
            let next = order
                .iter()
                .copied()
                .find(|&i| !used[i] && same_height(&cells[i]) && near(cells[i].span.u0, last.u1));
            let previous = order
                .iter()
                .copied()
                .find(|&i| !used[i] && same_height(&cells[i]) && near(cells[i].span.u1, first.u0));
            match (next, previous) {
                (Some(i), _) => {
                    used[i] = true;
                    row.push(i);
                }
                (None, Some(i)) => {
                    used[i] = true;
                    row.insert(0, i);
                }
                (None, None) => break,
            }
        }
        rows.push(row);
    }

    // A single cell as high as several rows right of it is their shared symbol cell.
    let spans: Vec<Span> = rows.iter().map(|row| row_span(cells, row)).collect();
    let mut taken = vec![false; rows.len()];
    let mut groups = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if row.len() != 1 || taken[index] {
            continue;
        }
        let tall = spans[index];
        let mut beside: Vec<usize> = (0..rows.len())
            .filter(|&other| {
                let s = spans[other];
                other != index
                    && !taken[other]
                    && near(s.u0, tall.u1)
                    && s.v0 >= tall.v0 - SAME_LINE
                    && s.v1 <= tall.v1 + SAME_LINE
                    && s.height() < tall.height() - SAME_LINE
            })
            .collect();
        if beside.len() < 2 {
            continue;
        }
        beside.sort_by(|&a, &b| spans[a].v0.total_cmp(&spans[b].v0));
        taken[index] = true;
        for &other in &beside {
            taken[other] = true;
        }
        groups.push(Group {
            shared: Some(row[0]),
            rows: beside.iter().map(|&other| rows[other].clone()).collect(),
        });
    }

    // Rows directly below each other with the same left edge.
    let mut by_top: Vec<usize> = (0..rows.len()).filter(|&i| !taken[i]).collect();
    by_top.sort_by(|&a, &b| spans[a].v0.total_cmp(&spans[b].v0));
    for &top in &by_top {
        if taken[top] {
            continue;
        }
        taken[top] = true;
        let mut stack = vec![top];
        while let Some(&below) = by_top.iter().find(|&&other| {
            let last = spans[stack[stack.len() - 1]];
            !taken[other] && near(spans[other].v0, last.v1) && near(spans[other].u0, last.u0)
        }) {
            taken[below] = true;
            stack.push(below);
        }
        groups.push(Group {
            shared: None,
            rows: stack.iter().map(|&row| rows[row].clone()).collect(),
        });
    }
    groups
}

/// The empty cell with line work left of a frame that starts at `first` (its first row) and
/// spans `all`: returns the position of its left side. Step 4 of the module docs.
fn drawn_symbol_cell(
    lines: &AxisLines,
    marks: &Marks<'_>,
    turn: Turn,
    first: &Span,
    all: &Span,
) -> Option<f64> {
    let height = first.height();
    let closed = |pos: f64, at: f64| {
        AxisLines::between(&lines.h, at - SAME_LINE, at + SAME_LINE)
            .iter()
            .any(|line| line.covers(pos, all.u0, SAME_LINE))
    };
    let left = AxisLines::between(&lines.v, all.u0 - 3.5 * height, all.u0 - 0.4 * height)
        .iter()
        .rev()
        .find(|line| {
            line.covers(all.v0, all.v1, SAME_LINE)
                && closed(line.pos, all.v0)
                && closed(line.pos, all.v1)
        })?;
    let inside = Span {
        u0: left.pos + SAME_LINE,
        u1: all.u0 - SAME_LINE,
        v0: all.v0 + SAME_LINE,
        v1: all.v1 - SAME_LINE,
    };
    (inside.width() > 0.0 && inside.height() > 0.0 && marks.any_in(&inside.sheet_rect(turn)))
        .then_some(left.pos)
}

/// Whether a cell text is a symbol the grammar knows.
fn is_symbol(text: &str) -> bool {
    dimo_notation::parse_frame_cells(&[vec![text, "1"]]).is_ok()
}

/// A character that stands for nothing readable: private use, the replacement character, or
/// another sign that is neither a letter nor a digit.
fn is_unread_symbol(text: &str) -> bool {
    let mut chars = text.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_alphanumeric())
}

/// Steps 3 to 5 of the module docs for one group of cells.
fn read_group(
    group: &Group,
    cells: &[Cell],
    lines: &AxisLines,
    marks: &Marks<'_>,
    turn: Turn,
    found: &mut FrameDetection,
) {
    let mut rows: Vec<Vec<String>> = group
        .rows
        .iter()
        .map(|row| row.iter().map(|&i| cells[i].text.clone()).collect())
        .collect();
    if let (Some(shared), Some(first)) = (group.shared, rows.first_mut()) {
        first.insert(0, cells[shared].text.clone());
    }
    let members: Vec<usize> = group
        .shared
        .into_iter()
        .chain(group.rows.iter().flatten().copied())
        .collect();
    let mut span = members
        .iter()
        .map(|&i| cells[i].span)
        .reduce(|a, b| a.union(&b))
        .unwrap_or(cells[0].span);
    let mut runs: Vec<usize> = members
        .iter()
        .flat_map(|&i| cells[i].runs.iter().map(|(run, _)| *run))
        .collect();
    runs.sort_unstable();

    let join = |rows: &[Vec<String>]| {
        rows.iter()
            .map(|row| row.join("|"))
            .collect::<Vec<_>>()
            .join(" ; ")
    };
    let mut push = |cells: Vec<Vec<String>>,
                    frame: Result<GeometricFrame, ParseError>,
                    symbol_unread: bool,
                    span: Span| {
        found.frames.push(DetectedFrame {
            region: span.oriented(turn),
            text: frame
                .as_ref()
                .map_or_else(|_| join(&cells), frame_to_canonical),
            cells,
            frame,
            symbol_unread,
            runs: runs.clone(),
            attached_run: None,
        });
    };

    let parsed = dimo_notation::parse_frame_cells(&rows);
    if parsed.is_ok() {
        push(rows, parsed, false, span);
        return;
    }
    let no_symbol = || ParseError {
        position: 0,
        expected: "a geometric characteristic symbol".to_owned(),
    };
    // A symbol drawn as lines in an empty cell left of the text cells.
    let first_row = row_span(cells, &group.rows[0]);
    if group.shared.is_none()
        && let Some(left) = drawn_symbol_cell(lines, marks, turn, &first_row, &span)
    {
        let mut with_symbol = rows.clone();
        with_symbol[0].insert(0, "\u{2316}".to_owned());
        if dimo_notation::parse_frame_cells(&with_symbol).is_ok() {
            rows[0].insert(0, "?".to_owned());
            span.u0 = left;
            push(rows, Err(no_symbol()), true, span);
            return;
        }
    }
    let cell_count: usize = rows.iter().map(Vec::len).sum();
    if cell_count >= 2 {
        let first = rows[0][0].clone();
        if is_symbol(&first) {
            // The symbol is known, the rest does not read.
            push(rows, parsed, false, span);
            return;
        }
        if is_unread_symbol(&first) {
            let mut with_symbol = rows.clone();
            "\u{2316}".clone_into(&mut with_symbol[0][0]);
            if dimo_notation::parse_frame_cells(&with_symbol).is_ok() {
                "?".clone_into(&mut rows[0][0]);
                push(rows, Err(no_symbol()), true, span);
            }
        }
        return;
    }

    // A single cell: a basic dimension or a datum feature label, if the box is tight.
    let cell = &cells[members[0]];
    let tight = TIGHT_EM * cell.em;
    let (s, t) = (cell.span, cell.text_box);
    if t.u0 - s.u0 > tight || s.u1 - t.u1 > tight || t.v0 - s.v0 > tight || s.v1 - t.v1 > tight {
        return;
    }
    let boxed = BoxedText {
        region: s.oriented(turn),
        text: cell.text.clone(),
        runs,
    };
    if parse_datum_label(&cell.text).is_some() {
        found.datum_features.push(boxed);
    } else if parse_callout(&cell.text).is_ok_and(|callout| !callout.reference) {
        found.basic_dimensions.push(boxed);
    }
}

/// Step 6 of the module docs: the dimension text directly above or left of each frame.
fn attach(frames: &mut [DetectedFrame], runs: &[TextRun]) {
    let inside: std::collections::BTreeSet<usize> =
        frames.iter().flat_map(|f| f.runs.iter().copied()).collect();
    for frame in frames.iter_mut() {
        let Some(turn) = Turn::of_rotation(frame.region.angle) else {
            continue;
        };
        let center = turn.to_frame(frame.region.center);
        let (w, h) = (frame.region.size.width, frame.region.size.height);
        let f = Span {
            u0: center.0 - w / 2.0,
            u1: center.0 + w / 2.0,
            v0: center.1 - h / 2.0,
            v1: center.1 + h / 2.0,
        };
        let mut best: Option<(f64, usize)> = None;
        for (index, run) in runs.iter().enumerate() {
            if inside.contains(&index)
                || Turn::of_rotation(run.rotation) != Some(turn)
                || !run.text.chars().any(|ch| ch.is_ascii_digit())
            {
                continue;
            }
            let em = run.font_size;
            let r = turn.frame_box(&run.bbox);
            let above = r.v1 >= f.v0 - ATTACH_ABOVE_EM * em
                && r.v1 <= f.v0 + OVERLAP_EM * em
                && r.u1 > f.u0
                && r.u0 < f.u1;
            let middle = f64::midpoint(r.v0, r.v1);
            let left = r.u1 >= f.u0 - ATTACH_LEFT_EM * em
                && r.u1 <= f.u0 + OVERLAP_EM * em
                && middle >= f.v0
                && middle <= f.v1;
            let distance = if above {
                (f.v0 - r.v1).abs()
            } else if left {
                (f.u0 - r.u1).abs()
            } else {
                continue;
            };
            if best.is_none_or(|(d, _)| distance < d) && parse_callout(run.text.trim()).is_ok() {
                best = Some((distance, index));
            }
        }
        frame.attached_run = best.map(|(_, index)| index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimo_core::geometry::{Point, Size};
    use dimo_core::sheet::SheetKind;
    use dimo_pdf::LineSegment;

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

    fn run(text: &str, x: f64, y: f64) -> TextRun {
        run_in(text, x, y, "Helvetica")
    }

    /// A 10 unit text with its box from `x`, `y` (top left), 5 units per character.
    fn run_in(text: &str, x: f64, y: f64, font: &str) -> TextRun {
        #[allow(clippy::cast_precision_loss)]
        let width = text.chars().count() as f64 * 5.0;
        TextRun {
            text: text.to_owned(),
            bbox: Rect::new(x, y, width, 10.0),
            rotation: 0.0,
            font_name: font.to_owned(),
            font_size: 10.0,
        }
    }

    fn segment(x0: f64, y0: f64, x1: f64, y1: f64) -> LineSegment {
        LineSegment {
            from: Point { x: x0, y: y0 },
            to: Point { x: x1, y: y1 },
        }
    }

    /// A row of cells from `y` to `y + 14` with sides at `xs`.
    fn row(segments: &mut Vec<LineSegment>, xs: &[f64], y: f64) {
        let (x0, x1) = (xs[0], xs[xs.len() - 1]);
        segments.push(segment(x0, y, x1, y));
        segments.push(segment(x0, y + 14.0, x1, y + 14.0));
        for &x in xs {
            segments.push(segment(x, y, x, y + 14.0));
        }
    }

    fn detect(runs: &[TextRun], segments: Vec<LineSegment>) -> FrameDetection {
        let paths = VectorPaths {
            segments,
            ..VectorPaths::default()
        };
        detect_frames(runs, &paths, &layout(), &SymbolSets::shipped())
    }

    // FR-REC-06: cells in reading order, runs of one cell joined.
    #[test]
    fn a_frame_of_four_cells() {
        let mut segments = Vec::new();
        row(&mut segments, &[100.0, 116.0, 160.0, 176.0, 200.0], 50.0);
        let runs = [
            run("B", 180.0, 52.0),
            run("\u{24C2}", 190.0, 52.0),
            run("\u{2316}", 105.0, 52.0),
            run("Ø0.05", 120.0, 52.0),
            run("\u{24C2}", 148.0, 52.0),
            run("A", 165.0, 52.0),
            run("12.5", 300.0, 300.0),
        ];
        let found = detect(&runs, segments);
        assert_eq!(found.frames.len(), 1, "{found:?}");
        let frame = &found.frames[0];
        assert_eq!(frame.text, "⌖|Ø0.05 Ⓜ|A|B Ⓜ");
        assert_eq!(frame.cells, [["⌖", "Ø0.05 Ⓜ", "A", "B Ⓜ"]]);
        assert!(frame.frame.is_ok() && !frame.symbol_unread);
        assert_eq!(frame.runs, [0, 1, 2, 3, 4, 5]);
        assert_eq!(frame.region.center, Point { x: 150.0, y: 57.0 });
        assert_eq!(
            frame.region.size,
            Size {
                width: 100.0,
                height: 14.0
            }
        );
        assert_eq!(found.claimed_runs(), [0, 1, 2, 3, 4, 5]);
        assert!(found.basic_dimensions.is_empty() && found.datum_features.is_empty());
    }

    // FR-CHR-03: a shared symbol cell makes a composite frame, rows with their own symbol a
    // multi-segment frame.
    #[test]
    fn composite_and_multi_segment_frames() {
        let mut segments = Vec::new();
        // Composite: the symbol cell spans both rows.
        row(&mut segments, &[116.0, 160.0, 176.0], 50.0);
        row(&mut segments, &[116.0, 160.0, 176.0], 64.0);
        segments.push(segment(100.0, 50.0, 100.0, 78.0));
        segments.push(segment(100.0, 50.0, 116.0, 50.0));
        segments.push(segment(100.0, 78.0, 116.0, 78.0));
        // Multi-segment: two full rows below each other.
        row(&mut segments, &[300.0, 316.0, 360.0, 376.0], 50.0);
        row(&mut segments, &[300.0, 316.0, 360.0], 64.0);
        let runs = [
            run("\u{2316}", 105.0, 59.0),
            run("Ø0.5", 120.0, 52.0),
            run("A", 165.0, 52.0),
            run("Ø0.1", 120.0, 66.0),
            run("A", 165.0, 66.0),
            run("\u{2316}", 305.0, 52.0),
            run("0.2", 320.0, 52.0),
            run("A", 365.0, 52.0),
            run("\u{27C2}", 305.0, 66.0),
            run("0.05", 320.0, 66.0),
        ];
        let found = detect(&runs, segments);
        let texts: Vec<&str> = found.frames.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(
            texts,
            ["⌖|Ø0.5|A ; Ø0.1|A", "⌖|0.2|A ; ⟂|0.05"],
            "{found:?}"
        );
        assert_eq!(found.frames[0].region.size.height, 28.0);
        assert_eq!(found.frames[0].region.size.width, 76.0);
    }

    // FR-CHR-08, D-25: a tight box around a dimension text; a letter in a box is a datum
    // feature label; a wide cell and a boxed note are nothing.
    #[test]
    fn basic_dimensions_and_datum_labels() {
        let mut segments = Vec::new();
        row(&mut segments, &[98.0, 122.0], 50.0);
        row(&mut segments, &[198.0, 207.0], 50.0);
        row(&mut segments, &[300.0, 420.0], 50.0);
        row(&mut segments, &[500.0, 560.0], 50.0);
        row(&mut segments, &[600.0, 634.0], 50.0);
        let runs = [
            run("25.4", 100.0, 52.0),
            run("A", 200.0, 52.0),
            run("12", 302.0, 52.0),
            run("SEE DETAIL", 505.0, 52.0),
            run("(42)", 607.0, 52.0),
        ];
        let found = detect(&runs, segments);
        assert!(found.frames.is_empty(), "{found:?}");
        assert_eq!(found.basic_dimensions.len(), 1);
        assert_eq!(found.basic_dimensions[0].text, "25.4");
        assert_eq!(found.basic_dimensions[0].runs, [0]);
        assert_eq!(found.datum_features.len(), 1);
        assert_eq!(found.datum_features[0].text, "A");
        assert_eq!(found.claimed_runs(), [0, 1]);
    }

    // Spec 08 stage 4: a symbol drawn as lines cannot be classified yet; the frame is
    // reported with an error at the symbol instead of a guess.
    #[test]
    fn a_drawn_symbol_is_reported_as_unread() {
        let mut segments = Vec::new();
        row(&mut segments, &[100.0, 116.0, 160.0, 176.0], 50.0);
        // The strokes of a symbol in the first cell.
        segments.push(segment(104.0, 60.0, 112.0, 54.0));
        segments.push(segment(104.0, 54.0, 112.0, 60.0));
        let runs = [run("0.05", 120.0, 52.0), run("A", 165.0, 52.0)];
        let found = detect(&runs, segments.clone());
        assert_eq!(found.frames.len(), 1, "{found:?}");
        let frame = &found.frames[0];
        assert!(frame.symbol_unread);
        assert_eq!(frame.text, "?|0.05|A");
        assert_eq!(frame.frame.as_ref().unwrap_err().position, 0);
        assert_eq!(frame.region.size.width, 76.0);
        // Without the strokes the cells are no frame: nothing is reported.
        segments.truncate(segments.len() - 2);
        let found = detect(&runs, segments);
        assert!(found.frames.is_empty() && found.basic_dimensions.is_empty());
    }

    // FR-REC-12: the cells of a symbol font are translated before parsing.
    #[test]
    fn a_frame_in_a_symbol_font() {
        let mut segments = Vec::new();
        row(&mut segments, &[100.0, 116.0, 160.0, 176.0], 50.0);
        let runs = [
            run_in("j", 105.0, 52.0, "ABCDEF+GDT"),
            run_in("n0.05m", 120.0, 52.0, "ABCDEF+GDT"),
            run("A", 165.0, 52.0),
        ];
        let found = detect(&runs, segments);
        assert_eq!(found.frames[0].text, "⌖|Ø0.05 Ⓜ|A", "{found:?}");
    }

    // FR-CHR-03: the dimension text directly above the frame carries it.
    #[test]
    fn a_frame_below_a_dimension_is_attached_to_it() {
        let mut segments = Vec::new();
        row(&mut segments, &[100.0, 116.0, 160.0, 176.0], 50.0);
        let runs = [
            run("\u{2316}", 105.0, 52.0),
            run("Ø0.1", 120.0, 52.0),
            run("A", 165.0, 52.0),
            run("4X Ø6.6", 104.0, 38.0),
            run("80", 400.0, 38.0),
            run("NOTE 5", 110.0, 20.0),
        ];
        let found = detect(&runs, segments);
        assert_eq!(found.frames[0].attached_run, Some(3), "{found:?}");
    }

    // Frames beside a vertical dimension line are read in their own direction.
    #[test]
    fn a_frame_turned_by_a_quarter() {
        // The frame of `a_frame_of_four_cells`, turned so that it reads bottom to top:
        // frame (u, v) lies at sheet (v, -u).
        let turn = Turn(1);
        let mut upright = Vec::new();
        row(&mut upright, &[100.0, 116.0, 160.0, 176.0], 50.0);
        let segments: Vec<LineSegment> = upright
            .iter()
            .map(|s| LineSegment {
                from: turn.to_sheet(s.from.x, s.from.y),
                to: turn.to_sheet(s.to.x, s.to.y),
            })
            .map(|s| segment(s.from.x, s.from.y + 400.0, s.to.x, s.to.y + 400.0))
            .collect();
        let turned = |text: &str, u: f64, v: f64| {
            #[allow(clippy::cast_precision_loss)]
            let width = text.chars().count() as f64 * 5.0;
            TextRun {
                text: text.to_owned(),
                // Box from (u, v) to (u + width, v + 10) in the frame.
                bbox: Rect::new(v, 400.0 - u - width, 10.0, width),
                rotation: 90.0,
                font_name: "Helvetica".to_owned(),
                font_size: 10.0,
            }
        };
        let runs = [
            turned("A", 165.0, 52.0),
            turned("\u{27C2}", 105.0, 52.0),
            turned("0.05", 120.0, 52.0),
        ];
        let found = detect(&runs, segments);
        assert_eq!(found.frames.len(), 1, "{found:?}");
        assert_eq!(found.frames[0].text, "⟂|0.05|A");
        let region = found.frames[0].region;
        assert!((region.angle - 90.0).abs() < 1e-9);
        assert!((region.size.width - 76.0).abs() < 1e-9);
        assert!((region.center.x - 57.0).abs() < 1e-9 && (region.center.y - 262.0).abs() < 1e-9);
    }

    // Text in the title block or in a table is never a frame.
    #[test]
    fn excluded_regions_are_skipped() {
        let mut segments = Vec::new();
        row(&mut segments, &[100.0, 116.0, 160.0, 176.0], 50.0);
        let runs = [
            run("\u{2316}", 105.0, 52.0),
            run("0.1", 120.0, 52.0),
            run("A", 165.0, 52.0),
        ];
        let paths = VectorPaths {
            segments,
            ..VectorPaths::default()
        };
        let mut with_block = layout();
        with_block.title_block = Some(crate::layout::TitleBlock {
            region: Rect::new(90.0, 40.0, 200.0, 40.0),
            confidence: 1.0,
            fields: Vec::new(),
        });
        let found = detect_frames(&runs, &paths, &with_block, &SymbolSets::shipped());
        assert_eq!(found, FrameDetection::default());
    }

    // The layout analysis lists a frame as a small ruled table. It is read all the same;
    // text in a revision table or a larger table is not.
    #[test]
    fn a_frame_listed_as_a_small_table_is_read() {
        use crate::layout::{TableKind, TableRegion};
        let mut segments = Vec::new();
        row(&mut segments, &[100.0, 116.0, 160.0, 176.0], 50.0);
        let runs = [
            run("\u{2316}", 105.0, 52.0),
            run("Ø0.1", 120.0, 52.0),
            run("A", 165.0, 52.0),
        ];
        let paths = VectorPaths {
            segments,
            ..VectorPaths::default()
        };
        let with_table = |kind, rows, columns| {
            let mut layout = layout();
            layout.tables.push(TableRegion {
                region: Rect::new(100.0, 50.0, 76.0, 14.0),
                kind,
                rows,
                columns,
                confidence: 0.7,
            });
            detect_frames(&runs, &paths, &layout, &SymbolSets::shipped())
                .frames
                .len()
        };
        assert_eq!(with_table(TableKind::Other, 1, 3), 1);
        assert_eq!(with_table(TableKind::Other, 3, 1), 1);
        assert_eq!(with_table(TableKind::Other, 6, 5), 0);
        assert_eq!(with_table(TableKind::Revision, 1, 3), 0);
    }
}
