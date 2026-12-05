//! Token grouping (spec 08 stage 5, FR-REC-09): text runs become callout texts.
//!
//! A text run is one piece of text on one baseline ([`dimo_pdf::TextRun`]). A callout is often
//! several runs: the main text, two stacked deviations beside it, a quantity before it, a
//! suffix after it. This module joins them by geometry and by what the grammar accepts.
//!
//! Two users share the rules:
//!
//! - **Box select** ([`crate::box_select`]) groups the runs of one box drawn by the user. The
//!   box says which runs belong together, so only lines and stacks are built.
//! - **Auto detect** ([`crate::pipeline`]) groups the runs of a whole sheet with
//!   [`group_tokens`]. Nothing says which runs belong together, so distance decides first and
//!   the grammar second.
//!
//! # Rules of a sheet
//!
//! 1. **Reading direction.** Runs are grouped by rotation; two rotations within
//!    [`SAME_DIRECTION_DEG`] are one direction. Dimension text is written along its dimension
//!    line (ISO 129-1), so text of different directions never belongs to one callout.
//! 2. **Clusters.** Two runs of one direction are neighbours when their extents across the
//!    reading direction overlap by at least [`LINE_OVERLAP`] of the smaller height (same line,
//!    or a stacked deviation beside the main text), the gap between them along the reading
//!    direction is at most [`JOIN_GAP_EM`] of the larger font size (the parts of one dimension
//!    text are a word space apart at most), and the smaller font is at least
//!    [`JOIN_SIZE_RATIO`] of the larger (deviations may be written one size smaller, not
//!    more). A cluster is a set of runs connected by neighbours.
//! 3. **Stacks.** Within a cluster, runs that overlap along the reading direction are a stack
//!    (upper deviation above lower deviation). The text of a cluster is its stacks in reading
//!    order, each stack top to bottom, joined with one space: `Ø30 H7 +0.0203 -0`.
//! 4. **Grammar.** A cluster is cut into consecutive segments so that as many runs as possible
//!    lie in a segment that parses as a callout ([`dimo_notation::parse_callout`]), with as few
//!    segments as possible. A segment never holds two complete sizes side by side: `20` and
//!    `30` next to each other on one line are two dimensions of a chain, not a limit
//!    dimension, which is written stacked or with a slash. Runs in no segment are not part of
//!    a callout (words of a note, a view label).
//! 5. **Limit pairs.** A limit dimension written as two lines without a main text (`12.02`
//!    above `11.98`) is joined with the rules of box select ([`is_limit_pair`]).
//!
//! All geometry is in sheet space (rule 4). The result names runs by their index in the input.

use dimo_core::geometry::{OrientedBox, Point, Size};
use dimo_notation::{Callout, Kind, Tolerance, parse_callout};
use dimo_pdf::RegionRun;
use rust_decimal::Decimal;

/// Two rotations closer than this, in degrees, are one reading direction.
pub const SAME_DIRECTION_DEG: f64 = 5.0;
/// Runs are on one line if their extents across the reading direction overlap by at least this
/// share of the smaller height.
pub const LINE_OVERLAP: f64 = 0.25;
/// Runs are stacked if their extents along the reading direction overlap by at least this share
/// of the narrower one.
pub const STACK_OVERLAP: f64 = 0.2;
/// Two lines are a stacked limit pair only if the gap between them across the reading
/// direction is at most this share of the smaller height.
pub const LIMIT_GAP: f64 = 0.5;
/// ... and the smaller height (font size) is at least this share of the larger one, so a
/// 7 pt deviation under a 10 pt main text never pairs.
pub const LIMIT_HEIGHT_RATIO: f64 = 0.8;
/// ... and the lower limit is at least this share of the upper one (`12.02` above `11.98`, not
/// `52.61` above `31.05`).
pub const LIMIT_MIN_RATIO: Decimal = Decimal::from_parts(8, 0, 0, false, 1);
/// Sheet grouping: largest gap along the reading direction between two runs of one callout, in
/// em of the larger font size.
pub const JOIN_GAP_EM: f64 = 1.0;
/// Sheet grouping: the smaller font size of two runs of one callout is at least this share of
/// the larger one.
pub const JOIN_SIZE_RATIO: f64 = 0.5;
/// Sheet grouping: a callout has at most this many stacks. Longer chains of text are notes or
/// table rows.
pub const MAX_SEGMENT_STACKS: usize = 6;

/// One run in the frame of its reading direction.
#[derive(Debug, Clone)]
pub(crate) struct Piece<'a> {
    /// Index of the run in the input.
    pub index: usize,
    pub text: &'a str,
    /// Extent along the reading direction.
    pub along: (f64, f64),
    /// Extent across it, toward the descenders positive.
    pub across: (f64, f64),
    pub framed: bool,
    /// Font size of the run in sheet units.
    pub font_size: f64,
}

impl<'a> Piece<'a> {
    /// The run `index` in the frame of the reading direction `angle`.
    pub fn of(angle: f64, index: usize, run: &'a RegionRun) -> Self {
        let dir = direction(angle);
        let f = &run.frame;
        let u = f.center.x * dir.0 + f.center.y * dir.1;
        let v = -f.center.x * dir.1 + f.center.y * dir.0;
        let (hw, hh) = (f.size.width / 2.0, f.size.height / 2.0);
        Piece {
            index,
            text: run.run.text.as_str(),
            along: (u - hw, u + hw),
            across: (v - hh, v + hh),
            framed: run.framed,
            font_size: run.run.font_size,
        }
    }
}

/// One text line: its joined text and bounds.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    pub text: String,
    pub bounds: OrientedBox,
    /// Extent along the reading direction (frame of [`direction`] of `bounds.angle`).
    pub along: (f64, f64),
    /// Extent across the reading direction, toward the descenders positive.
    pub across: (f64, f64),
    /// The line has stacked runs (tolerances above each other).
    pub stacked: bool,
    /// Every run of the line has a basic dimension frame.
    pub framed: bool,
    /// Indices of the runs, in the order of the text.
    pub members: Vec<usize>,
}

impl Line {
    /// All lines as one text, for a note over several lines.
    pub fn join(lines: &[Line]) -> Line {
        let text = lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let first = &lines[0];
        Line {
            text,
            bounds: first.bounds,
            along: first.along,
            across: first.across,
            stacked: lines.iter().any(|l| l.stacked),
            framed: false,
            members: lines.iter().flat_map(|l| l.members.clone()).collect(),
        }
    }
}

/// Whether two lines are a stacked limit dimension written without a main text (`12.02` above
/// `11.98`, T2.9).
///
/// All of these hold: the upper line is a plain size (no tolerance, fit, quantity or reference;
/// linear, diameter or radius), the lower line a bare number; they overlap along the reading
/// direction like a stack; the gap between them is at most [`LIMIT_GAP`] of the smaller height
/// and the smaller height is at least [`LIMIT_HEIGHT_RATIO`] of the larger; both values have
/// the same number of decimals, at least one (limits are written to the same precision,
/// `12.02` and `11.98`); the upper value is larger and the lower one at least
/// [`LIMIT_MIN_RATIO`] of it. A column of separate dimensions fails one of the value rules (or
/// the gap).
pub(crate) fn is_limit_pair(upper: &Line, lower: &Line) -> bool {
    if angle_diff(upper.bounds.angle, lower.bounds.angle) > SAME_DIRECTION_DEG {
        return false;
    }
    let (hu, hl) = (
        upper.across.1 - upper.across.0,
        lower.across.1 - lower.across.0,
    );
    let (wu, wl) = (upper.along.1 - upper.along.0, lower.along.1 - lower.along.0);
    let gap = lower.across.0 - upper.across.1;
    let stacked = overlap(upper.along, lower.along) >= STACK_OVERLAP * wu.min(wl).max(f64::EPSILON);
    if !stacked || gap > LIMIT_GAP * hu.min(hl) || hu.min(hl) < LIMIT_HEIGHT_RATIO * hu.max(hl) {
        return false;
    }
    let (Ok(a), Ok(b)) = (parse_callout(&upper.text), parse_callout(&lower.text)) else {
        return false;
    };
    let plain = |c: &Callout| {
        c.tolerance.is_none()
            && c.fit.is_none()
            && c.quantity.is_none()
            && c.suffixes.is_empty()
            && !c.reference
            && !c.basic
    };
    let (hi, lo) = (a.nominal.value, b.nominal.value);
    plain(&a)
        && plain(&b)
        && matches!(a.kind, Kind::Linear | Kind::Diameter | Kind::Radius)
        && b.kind == Kind::Linear
        && hi.scale() == lo.scale()
        && hi.scale() >= 1
        && hi > lo
        && lo > Decimal::ZERO
        && lo >= hi * LIMIT_MIN_RATIO
        && parse_callout(&format!("{} {}", upper.text, lower.text))
            .is_ok_and(|c| matches!(c.tolerance, Some(Tolerance::Limits { .. })))
}

/// One line from a limit pair: text upper then lower, bounds around both.
pub(crate) fn join_pair(upper: &Line, lower: &Line) -> Line {
    let along = (
        upper.along.0.min(lower.along.0),
        upper.along.1.max(lower.along.1),
    );
    let across = (upper.across.0, lower.across.1.max(upper.across.1));
    let angle = upper.bounds.angle;
    Line {
        text: format!("{} {}", upper.text, lower.text),
        bounds: frame_box(angle, along, across),
        along,
        across,
        stacked: true,
        framed: upper.framed && lower.framed,
        members: upper
            .members
            .iter()
            .chain(lower.members.iter())
            .copied()
            .collect(),
    }
}

/// The oriented box with these extents in the reading frame of `angle`.
pub(crate) fn frame_box(angle: f64, along: (f64, f64), across: (f64, f64)) -> OrientedBox {
    let dir = direction(angle);
    let (u, v) = (
        f64::midpoint(along.0, along.1),
        f64::midpoint(across.0, across.1),
    );
    OrientedBox {
        center: Point {
            x: u * dir.0 - v * dir.1,
            y: u * dir.1 + v * dir.0,
        },
        size: Size {
            width: along.1 - along.0,
            height: across.1 - across.0,
        },
        angle,
    }
}

/// Unit vector of the reading direction (sheet space, y down).
pub(crate) fn direction(angle: f64) -> (f64, f64) {
    let rad = angle.to_radians();
    (rad.cos(), -rad.sin())
}

pub(crate) fn angle_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

pub(crate) fn overlap(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0.0)
}

/// The stacks of `pieces` (sorted along the reading direction): runs that overlap along it by
/// at least [`STACK_OVERLAP`] of the narrower one, each stack top to bottom.
fn stacks<'p, 'a>(pieces: &'p [Piece<'a>]) -> Vec<Vec<&'p Piece<'a>>> {
    let mut stacks: Vec<((f64, f64), Vec<&Piece<'a>>)> = Vec::new();
    for piece in pieces {
        let width = piece.along.1 - piece.along.0;
        if let Some((range, members)) = stacks.last_mut() {
            let min_width = width.min(range.1 - range.0).max(f64::EPSILON);
            if overlap(*range, piece.along) >= STACK_OVERLAP * min_width {
                *range = (range.0.min(piece.along.0), range.1.max(piece.along.1));
                members.push(piece);
                continue;
            }
        }
        stacks.push((piece.along, vec![piece]));
    }
    stacks
        .into_iter()
        .map(|(_, mut members)| {
            members.sort_by(|a, b| {
                let ca = a.across.0 + a.across.1;
                let cb = b.across.0 + b.across.1;
                ca.total_cmp(&cb)
            });
            members
        })
        .collect()
}

/// One line from its pieces: stacks in reading order, each top to bottom.
pub(crate) fn line(angle: f64, mut pieces: Vec<Piece<'_>>) -> Line {
    pieces.sort_by(|a, b| a.along.0.total_cmp(&b.along.0));
    let stacks = stacks(&pieces);
    let stacked = stacks.iter().any(|members| members.len() > 1);
    let ordered: Vec<&Piece<'_>> = stacks.into_iter().flatten().collect();
    let text = ordered.iter().map(|p| p.text).collect::<Vec<_>>().join(" ");
    let members = ordered.iter().map(|p| p.index).collect();
    let along = pieces
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |acc, p| {
            (acc.0.min(p.along.0), acc.1.max(p.along.1))
        });
    let across = pieces
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |acc, p| {
            (acc.0.min(p.across.0), acc.1.max(p.across.1))
        });
    Line {
        text,
        bounds: frame_box(angle, along, across),
        along,
        across,
        stacked,
        framed: pieces.iter().all(|p| p.framed),
        members,
    }
}

// ---------------------------------------------------------------------------------------------
// Sheet grouping

/// Runs of one reading direction that lie close enough to be one callout, before the grammar
/// looks at them (rule 2 of the module docs).
#[derive(Debug, Clone, PartialEq)]
pub struct TokenCluster {
    /// The text of the runs: stacks in reading order, each top to bottom, joined with a space.
    pub text: String,
    /// The box around the runs, in the reading direction.
    pub bounds: OrientedBox,
    /// Indices of the runs, in the order of the text.
    pub members: Vec<usize>,
}

/// How a callout was put together, for the confidence of its region (spec 08 stage 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts, each read by one confidence rule"
)]
pub struct GroupQuality {
    /// Number of runs.
    pub runs: usize,
    /// Tolerance lines stacked above each other were joined.
    pub stacked: bool,
    /// Two lines without a main text were joined as a limit dimension.
    pub limit_pair: bool,
    /// The grammar cut the cluster of this callout into several callouts.
    pub split: bool,
    /// The cluster of this callout holds runs that are part of no callout.
    pub leftover: bool,
}

/// One callout candidate: runs that belong together and whose joined text parses.
#[derive(Debug, Clone, PartialEq)]
pub struct TokenGroup {
    /// The joined text, in the form `dimo-notation` reads (`Ø30 H7 +0.0203 -0`).
    pub text: String,
    /// The box around the runs, in the reading direction.
    pub bounds: OrientedBox,
    /// Indices of the runs, in the order of the text.
    pub members: Vec<usize>,
    /// Every run has a basic dimension frame.
    pub framed: bool,
    /// How the group was put together.
    pub quality: GroupQuality,
}

/// The result of [`group_tokens`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Grouping {
    /// Callout candidates, top to bottom and left to right on the sheet.
    pub groups: Vec<TokenGroup>,
    /// Indices of the active runs that are part of no group, ascending.
    pub ungrouped: Vec<usize>,
}

/// The pieces of the active runs by reading direction, directions in first seen order.
fn directions<'a>(runs: &'a [RegionRun], active: &[bool]) -> Vec<(f64, Vec<Piece<'a>>)> {
    let mut directions: Vec<(f64, Vec<Piece<'a>>)> = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        if !active.get(index).copied().unwrap_or(true) {
            continue;
        }
        let angle = run.frame.angle;
        match directions
            .iter_mut()
            .find(|(a, _)| angle_diff(*a, angle) <= SAME_DIRECTION_DEG)
        {
            Some((a, members)) => members.push(Piece::of(*a, index, run)),
            None => directions.push((angle, vec![Piece::of(angle, index, run)])),
        }
    }
    directions
}

/// Whether two pieces of one direction are neighbours (rule 2).
fn neighbours(a: &Piece<'_>, b: &Piece<'_>) -> bool {
    let height = (a.across.1 - a.across.0)
        .min(b.across.1 - b.across.0)
        .max(f64::EPSILON);
    let (small, large) = if a.font_size <= b.font_size {
        (a.font_size, b.font_size)
    } else {
        (b.font_size, a.font_size)
    };
    let gap = a.along.0.max(b.along.0) - a.along.1.min(b.along.1);
    overlap(a.across, b.across) >= LINE_OVERLAP * height
        && gap <= JOIN_GAP_EM * large
        && small >= JOIN_SIZE_RATIO * large
}

/// Root of `i` in the union find forest `parent`, with path halving.
fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The clusters of the pieces of one direction (rule 2), each sorted along the reading
/// direction, in the order of their first piece across it.
fn clusters<'a>(mut pieces: Vec<Piece<'a>>) -> Vec<Vec<Piece<'a>>> {
    pieces.sort_by(|a, b| {
        a.across
            .0
            .total_cmp(&b.across.0)
            .then(a.along.0.total_cmp(&b.along.0))
    });
    // Union find over the sorted pieces. A piece can only overlap, across the reading
    // direction, pieces that start before it ends, so the inner loop stops early.
    let mut parent: Vec<usize> = (0..pieces.len()).collect();
    for i in 0..pieces.len() {
        for j in i + 1..pieces.len() {
            if pieces[j].across.0 >= pieces[i].across.1 {
                break;
            }
            if neighbours(&pieces[i], &pieces[j]) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                if a != b {
                    parent[b.max(a)] = a.min(b);
                }
            }
        }
    }
    let mut slots: Vec<Option<usize>> = vec![None; pieces.len()];
    let mut out: Vec<Vec<Piece<'a>>> = Vec::new();
    for (i, piece) in pieces.into_iter().enumerate() {
        let root = find(&mut parent, i);
        let slot = *slots[root].get_or_insert_with(|| {
            out.push(Vec::new());
            out.len() - 1
        });
        out[slot].push(piece);
    }
    for cluster in &mut out {
        cluster.sort_by(|a, b| a.along.0.total_cmp(&b.along.0));
    }
    out
}

/// Clusters of the active runs of a sheet, before the grammar (rule 2). `active[i]` says
/// whether run `i` takes part; a shorter slice counts as true for the rest.
pub fn cluster_tokens(runs: &[RegionRun], active: &[bool]) -> Vec<TokenCluster> {
    let mut out = Vec::new();
    for (angle, pieces) in directions(runs, active) {
        for cluster in clusters(pieces) {
            let line = line(angle, cluster);
            out.push(TokenCluster {
                text: line.text,
                bounds: line.bounds,
                members: line.members,
            });
        }
    }
    sort_on_sheet(&mut out, |c| c.bounds);
    out
}

/// True for a text that is a complete size on its own: it parses and does not start with a
/// sign (a deviation). Two of them side by side are two dimensions (rule 4).
fn is_complete_size(text: &str) -> bool {
    !text.starts_with(['+', '-', '\u{2212}', '\u{b1}']) && parse_callout(text).is_ok()
}

/// A stack of a cluster, for the grammar.
struct Stack<'p, 'a> {
    pieces: Vec<&'p Piece<'a>>,
    /// One run that is a complete size on its own.
    complete: bool,
}

/// Cuts a cluster (sorted along the reading direction) into callouts by the grammar (rule 4).
/// Returns the callout lines and the indices of the runs in none.
fn segment(angle: f64, cluster: &[Piece<'_>]) -> (Vec<Line>, Vec<usize>) {
    let stacks: Vec<Stack<'_, '_>> = stacks(cluster)
        .into_iter()
        .map(|pieces| Stack {
            complete: pieces.len() == 1 && is_complete_size(pieces[0].text),
            pieces,
        })
        .collect();
    let n = stacks.len();
    let text_of = |from: usize, to: usize| -> String {
        stacks[from..to]
            .iter()
            .flat_map(|s| s.pieces.iter().map(|p| p.text))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let valid = |from: usize, to: usize| -> bool {
        stacks[from..to].iter().filter(|s| s.complete).count() <= 1
            && parse_callout(&text_of(from, to)).is_ok()
    };
    // best[i]: (runs in callouts, callouts) of the first i stacks, and how stack i - 1 got
    // there: `Some(from)` as the end of a callout that starts at `from`, `None` as left over.
    let mut best: Vec<(usize, usize, Option<usize>)> = vec![(0, 0, None); n + 1];
    for to in 1..=n {
        let mut choice = (best[to - 1].0, best[to - 1].1, None);
        for from in to.saturating_sub(MAX_SEGMENT_STACKS)..to {
            if !valid(from, to) {
                continue;
            }
            let runs: usize = stacks[from..to].iter().map(|s| s.pieces.len()).sum();
            let candidate = (best[from].0 + runs, best[from].1 + 1, Some(from));
            // More runs in callouts first, then fewer callouts, then the longer last callout.
            if candidate.0 > choice.0 || (candidate.0 == choice.0 && candidate.1 < choice.1) {
                choice = candidate;
            }
        }
        best[to] = choice;
    }
    let mut lines = Vec::new();
    let mut left = Vec::new();
    let mut to = n;
    while to > 0 {
        if let Some(from) = best[to].2 {
            let pieces: Vec<Piece<'_>> = stacks[from..to]
                .iter()
                .flat_map(|s| s.pieces.iter().map(|p| (*p).clone()))
                .collect();
            lines.push(line(angle, pieces));
            to = from;
        } else {
            left.extend(stacks[to - 1].pieces.iter().map(|p| p.index));
            to -= 1;
        }
    }
    lines.reverse();
    (lines, left)
}

/// Sorts by the centre of the bounds: top to bottom, then left to right, in whole sheet units
/// so that tiny differences do not reorder a row.
fn sort_on_sheet<T>(items: &mut [T], bounds: impl Fn(&T) -> OrientedBox) {
    items.sort_by(|a, b| {
        let (a, b) = (bounds(a).center, bounds(b).center);
        a.y.round()
            .total_cmp(&b.y.round())
            .then(a.x.total_cmp(&b.x))
            .then(a.y.total_cmp(&b.y))
    });
}

/// Groups the active text runs of a sheet into callout candidates (spec 08 stage 5,
/// FR-REC-09). See the module docs for the rules. `active[i]` says whether run `i` takes part;
/// a shorter slice counts as true for the rest.
pub fn group_tokens(runs: &[RegionRun], active: &[bool]) -> Grouping {
    let mut groups: Vec<TokenGroup> = Vec::new();
    let mut ungrouped: Vec<usize> = Vec::new();
    for (angle, pieces) in directions(runs, active) {
        // Callout lines of this direction with their quality.
        let mut lines: Vec<(Line, GroupQuality)> = Vec::new();
        for cluster in clusters(pieces) {
            let (callouts, left) = segment(angle, &cluster);
            let split = callouts.len() > 1;
            let leftover = !left.is_empty();
            ungrouped.extend(left);
            for callout in callouts {
                let quality = GroupQuality {
                    runs: callout.members.len(),
                    stacked: callout.stacked,
                    limit_pair: false,
                    split,
                    leftover,
                };
                lines.push((callout, quality));
            }
        }
        // Limit pairs (rule 5): the lower line starts at most the allowed gap below the upper.
        lines.sort_by(|a, b| a.0.across.0.total_cmp(&b.0.across.0));
        let mut used = vec![false; lines.len()];
        for i in 0..lines.len() {
            if used[i] {
                continue;
            }
            let reach = lines[i].0.across.1
                + LIMIT_GAP * (lines[i].0.across.1 - lines[i].0.across.0).max(0.0);
            let mut partner = None;
            for j in i + 1..lines.len() {
                if lines[j].0.across.0 > reach {
                    break;
                }
                if !used[j]
                    && lines[j].0.across.0 > lines[i].0.across.0
                    && is_limit_pair(&lines[i].0, &lines[j].0)
                {
                    partner = Some(j);
                    break;
                }
            }
            used[i] = true;
            let (line, quality) = match partner {
                Some(j) => {
                    used[j] = true;
                    let joined = join_pair(&lines[i].0, &lines[j].0);
                    let quality = GroupQuality {
                        runs: joined.members.len(),
                        stacked: true,
                        limit_pair: true,
                        split: lines[i].1.split || lines[j].1.split,
                        leftover: lines[i].1.leftover || lines[j].1.leftover,
                    };
                    (joined, quality)
                }
                None => lines[i].clone(),
            };
            groups.push(TokenGroup {
                text: line.text,
                bounds: line.bounds,
                members: line.members,
                framed: line.framed,
                quality,
            });
        }
    }
    sort_on_sheet(&mut groups, |g| g.bounds);
    ungrouped.sort_unstable();
    Grouping { groups, ungrouped }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimo_core::Rect;
    use dimo_pdf::TextRun;

    /// A run of `text` with a frame centered at `(x, y)`, `size` high, 0.6 em per character.
    fn run(text: &str, x: f64, y: f64, size: f64, angle: f64) -> RegionRun {
        #[allow(clippy::cast_precision_loss)]
        let width = 0.6 * size * text.chars().count() as f64;
        RegionRun {
            run: TextRun {
                text: text.to_owned(),
                bbox: Rect::new(x - width / 2.0, y - size / 2.0, width, size),
                rotation: angle.rem_euclid(360.0),
                font_name: "Sans".to_owned(),
                font_size: size,
            },
            frame: OrientedBox {
                center: Point { x, y },
                size: Size {
                    width,
                    height: size,
                },
                angle,
            },
            framed: false,
        }
    }

    /// A run of `text` that starts at `x` (left edge) on the line centred at `y`.
    fn at(text: &str, x: f64, y: f64, size: f64) -> RegionRun {
        #[allow(clippy::cast_precision_loss)]
        let width = 0.6 * size * text.chars().count() as f64;
        run(text, x + width / 2.0, y, size, 0.0)
    }

    fn texts(grouping: &Grouping) -> Vec<&str> {
        grouping.groups.iter().map(|g| g.text.as_str()).collect()
    }

    fn group(runs: &[RegionRun]) -> Grouping {
        group_tokens(runs, &[])
    }

    // FR-REC-09: main text with stacked deviations beside it, whatever the content order.
    #[test]
    fn stacked_deviations_join_the_main_text() {
        let runs = [
            at("-0", 138.0, 104.0, 7.0),
            at("Ø30 H7", 100.0, 100.0, 10.0),
            at("+0.0203", 138.0, 96.0, 7.0),
        ];
        let g = group(&runs);
        assert_eq!(texts(&g), ["Ø30 H7 +0.0203 -0"]);
        assert_eq!(g.groups[0].members, [1, 2, 0]);
        let q = g.groups[0].quality;
        assert!(q.stacked && !q.split && !q.leftover && !q.limit_pair);
        assert_eq!(q.runs, 3);
        assert_eq!(g.ungrouped.len(), 0);
    }

    // FR-REC-09: quantity prefix and suffix as separate runs.
    #[test]
    fn prefix_and_suffix_join() {
        let runs = [
            at("4X", 100.0, 100.0, 10.0),
            at("Ø6.6", 116.0, 100.0, 10.0),
            at("THRU", 144.0, 100.0, 10.0),
        ];
        assert_eq!(texts(&group(&runs)), ["4X Ø6.6 THRU"]);
    }

    // Rule 4: two complete sizes side by side are two dimensions, not a limit dimension.
    #[test]
    fn neighbouring_sizes_stay_separate() {
        let runs = [at("20", 100.0, 100.0, 10.0), at("30", 116.0, 100.0, 10.0)];
        let g = group(&runs);
        assert_eq!(texts(&g), ["20", "30"]);
        assert!(g.groups.iter().all(|g| g.quality.split));
        // With a tolerance of its own each.
        let runs = [
            at("20±0.1", 100.0, 100.0, 10.0),
            at("Ø30", 140.0, 100.0, 10.0),
        ];
        assert_eq!(texts(&group(&runs)), ["20±0.1", "Ø30"]);
    }

    // Rule 2: far apart on one line, or on different lines, is never one callout.
    #[test]
    fn distance_separates() {
        let runs = [
            at("Ø30", 100.0, 100.0, 10.0),
            at("H7", 140.0, 100.0, 10.0),
            at("H7", 100.0, 130.0, 10.0),
        ];
        let g = group(&runs);
        assert_eq!(texts(&g), ["Ø30"]);
        assert_eq!(g.ungrouped, [1, 2]);
    }

    // Rule 2: a much smaller text beside a dimension is not part of it.
    #[test]
    fn font_size_separates() {
        let runs = [at("Ø30", 100.0, 100.0, 10.0), at("H7", 120.0, 100.0, 4.0)];
        let g = group(&runs);
        assert_eq!(texts(&g), ["Ø30"]);
        assert_eq!(g.ungrouped, [1]);
    }

    // Rule 4: words beside a dimension are left over and marked on the callout.
    #[test]
    fn words_are_left_over() {
        let runs = [
            at("ITEM", 100.0, 100.0, 10.0),
            at("15", 128.0, 100.0, 10.0),
            at("BREAK ALL SHARP EDGES", 100.0, 200.0, 10.0),
        ];
        let g = group(&runs);
        assert_eq!(texts(&g), ["15"]);
        assert!(g.groups[0].quality.leftover);
        assert_eq!(g.ungrouped, [0, 2]);
    }

    // Rule 5: a limit dimension on two lines is one callout, a column of dimensions is not.
    #[test]
    fn limit_pairs_join_and_columns_do_not() {
        let runs = [
            run("11.98", 100.0, 106.0, 10.0, 0.0),
            run("12.02", 100.0, 94.0, 10.0, 0.0),
            run("31.05", 300.0, 94.0, 10.0, 0.0),
            run("52.61", 300.0, 106.0, 10.0, 0.0),
        ];
        let g = group(&runs);
        assert_eq!(texts(&g), ["31.05", "12.02 11.98", "52.61"]);
        assert!(g.groups[1].quality.limit_pair);
        assert_eq!(g.groups[1].members, [1, 0]);
        assert_eq!(g.groups[1].bounds.size.height, 22.0);
    }

    // Rule 1: rotated text reads in its own direction and never joins text of another.
    #[test]
    fn directions_are_grouped_apart() {
        let runs = [
            run("+0.1", 95.0, 80.0, 7.0, 90.0),
            run("25", 100.0, 100.0, 10.0, 90.0),
            run("-0.2", 104.0, 80.0, 7.0, 90.0),
            run("R5", 108.0, 100.0, 10.0, 0.0),
        ];
        let g = group(&runs);
        let mut found = texts(&g);
        found.sort_unstable();
        assert_eq!(found, ["25 +0.1 -0.2", "R5"]);
        let rotated = g.groups.iter().find(|g| g.text.starts_with("25")).unwrap();
        assert_eq!(rotated.bounds.angle, 90.0);
    }

    #[test]
    fn inactive_runs_take_no_part() {
        let runs = [at("Ø30", 100.0, 100.0, 10.0), at("H7", 120.0, 100.0, 10.0)];
        let g = group_tokens(&runs, &[true, false]);
        assert_eq!(texts(&g), ["Ø30"]);
        assert_eq!(g.ungrouped.len(), 0);
        let clusters = cluster_tokens(&runs, &[]);
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].text, "Ø30 H7");
        assert_eq!(clusters[0].members, [0, 1]);
    }

    // Many runs on one line with word gaps (a table row, a note) do not explode: the cluster
    // is long, the grammar looks at windows of MAX_SEGMENT_STACKS.
    #[test]
    fn long_rows_are_cut_by_the_grammar() {
        let runs: Vec<RegionRun> = (0..40)
            .map(|i| at("12", 100.0 + 16.0 * f64::from(i), 100.0, 10.0))
            .collect();
        let g = group(&runs);
        assert_eq!(g.groups.len(), 40);
    }
}
