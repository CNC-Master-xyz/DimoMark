//! Small spatial indexes over the line work of a sheet, for the frame and flag detection
//! (spec 08 stage 4). Sheets can hold tens of thousands of segments; every lookup here is a
//! binary search or a visit of a few grid cells, never a scan of all segments per text run.
//!
//! - [`Turn`] is a reading direction in quarter turns with the transform into its reading
//!   frame (`u` along the text, `v` across it toward the descenders).
//! - [`AxisLines`] holds the segments that are parallel to the axes of one reading frame,
//!   sorted by position.
//! - [`SegmentGrid`] holds the short segments in a uniform grid by their middle.

use std::collections::BTreeMap;

use dimo_core::geometry::{OrientedBox, Point, Rect, Size};
use dimo_pdf::LineSegment;

/// A segment counts as parallel to an axis if it leaves it by at most this many sheet units.
const AXIS_TOLERANCE: f64 = 0.3;
/// Pieces of one line that are at most this far apart are joined.
const JOIN_GAP: f64 = 0.5;
/// Shorter axis parallel segments are not ruled lines.
const MIN_LINE: f64 = 1.0;
/// Segments up to this length go into the grid.
pub(crate) const GRID_MAX_LENGTH: f64 = 96.0;
/// Side of a grid cell in sheet units.
const GRID_CELL: f64 = 32.0;

/// A reading direction in quarter turns counterclockwise: 0 reads left to right, 1 bottom to
/// top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Turn(pub u8);

impl Turn {
    /// The quarter turn of a run rotation in degrees, if it is within 2 degrees of one.
    pub(crate) fn of_rotation(rotation: f64) -> Option<Self> {
        let turns = rotation.rem_euclid(360.0) / 90.0;
        let nearest = turns.round();
        if (turns - nearest).abs() * 90.0 > 2.0 {
            return None;
        }
        // `nearest` is 0.0 to 4.0.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(Self((nearest as u8) % 4))
    }

    fn cos_sin(self) -> (f64, f64) {
        match self.0 % 4 {
            0 => (1.0, 0.0),
            1 => (0.0, 1.0),
            2 => (-1.0, 0.0),
            _ => (0.0, -1.0),
        }
    }

    /// Sheet point to reading frame.
    pub(crate) fn to_frame(self, p: Point) -> (f64, f64) {
        let (c, s) = self.cos_sin();
        (p.x * c - p.y * s, p.x * s + p.y * c)
    }

    /// Reading frame to sheet point.
    pub(crate) fn to_sheet(self, u: f64, v: f64) -> Point {
        let (c, s) = self.cos_sin();
        Point {
            x: u * c + v * s,
            y: -u * s + v * c,
        }
    }

    /// The angle of an [`OrientedBox`] in this direction, in `(-180, 180]`.
    pub(crate) fn angle(self) -> f64 {
        match self.0 % 4 {
            0 => 0.0,
            1 => 90.0,
            2 => 180.0,
            _ => -90.0,
        }
    }

    /// A sheet rectangle in the reading frame.
    pub(crate) fn frame_box(self, r: &Rect) -> Span {
        let a = self.to_frame(r.origin);
        let b = self.to_frame(Point {
            x: r.origin.x + r.size.width,
            y: r.origin.y + r.size.height,
        });
        Span {
            u0: a.0.min(b.0),
            u1: a.0.max(b.0),
            v0: a.1.min(b.1),
            v1: a.1.max(b.1),
        }
    }
}

/// A rectangle in a reading frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Span {
    pub u0: f64,
    pub u1: f64,
    pub v0: f64,
    pub v1: f64,
}

impl Span {
    pub(crate) fn width(&self) -> f64 {
        self.u1 - self.u0
    }

    pub(crate) fn height(&self) -> f64 {
        self.v1 - self.v0
    }

    pub(crate) fn union(&self, other: &Self) -> Self {
        Self {
            u0: self.u0.min(other.u0),
            u1: self.u1.max(other.u1),
            v0: self.v0.min(other.v0),
            v1: self.v1.max(other.v1),
        }
    }

    /// Whether all four sides are within `tolerance` of the sides of `other`.
    pub(crate) fn same(&self, other: &Self, tolerance: f64) -> bool {
        (self.u0 - other.u0).abs() <= tolerance
            && (self.u1 - other.u1).abs() <= tolerance
            && (self.v0 - other.v0).abs() <= tolerance
            && (self.v1 - other.v1).abs() <= tolerance
    }

    /// The box on the sheet, as an oriented box in the reading direction `turn`.
    pub(crate) fn oriented(&self, turn: Turn) -> OrientedBox {
        OrientedBox {
            center: turn.to_sheet(
                f64::midpoint(self.u0, self.u1),
                f64::midpoint(self.v0, self.v1),
            ),
            size: Size {
                width: self.width(),
                height: self.height(),
            },
            angle: turn.angle(),
        }
    }

    /// The axis aligned rectangle on the sheet.
    pub(crate) fn sheet_rect(&self, turn: Turn) -> Rect {
        let a = turn.to_sheet(self.u0, self.v0);
        let b = turn.to_sheet(self.u1, self.v1);
        Rect::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs(),
            (a.y - b.y).abs(),
        )
    }
}

/// A line parallel to an axis of a reading frame: its position on the other axis and its
/// extent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Line {
    pub pos: f64,
    pub lo: f64,
    pub hi: f64,
}

impl Line {
    /// Whether the line covers `lo..hi`, give or take `slack`.
    pub(crate) fn covers(&self, lo: f64, hi: f64, slack: f64) -> bool {
        self.lo <= lo + slack && self.hi >= hi - slack
    }
}

/// The axis parallel segments of a sheet in one reading frame, sorted by position.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct AxisLines {
    /// Lines along the reading direction, sorted by `v`.
    pub h: Vec<Line>,
    /// Lines across it, sorted by `u`.
    pub v: Vec<Line>,
}

impl AxisLines {
    pub(crate) fn new(segments: &[LineSegment], turn: Turn) -> Self {
        let mut lines = Self::default();
        for segment in segments {
            let (a, b) = (turn.to_frame(segment.from), turn.to_frame(segment.to));
            let (du, dv) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
            if dv <= AXIS_TOLERANCE && du >= MIN_LINE {
                lines.h.push(Line {
                    pos: f64::midpoint(a.1, b.1),
                    lo: a.0.min(b.0),
                    hi: a.0.max(b.0),
                });
            } else if du <= AXIS_TOLERANCE && dv >= MIN_LINE {
                lines.v.push(Line {
                    pos: f64::midpoint(a.0, b.0),
                    lo: a.1.min(b.1),
                    hi: a.1.max(b.1),
                });
            }
        }
        lines.h = joined(lines.h);
        lines.v = joined(lines.v);
        lines
    }

    /// The lines of `list` with a position in `lo..=hi`.
    pub(crate) fn between(list: &[Line], lo: f64, hi: f64) -> &[Line] {
        let start = list.partition_point(|line| line.pos < lo);
        let end = list.partition_point(|line| line.pos <= hi);
        &list[start..end.max(start)]
    }
}

/// Sorts lines by position and joins pieces of one line: lines at the same position (within
/// [`AXIS_TOLERANCE`]) that overlap or touch (within [`JOIN_GAP`]) become one. A side of a
/// frame drawn as one piece per cell is then one line.
fn joined(mut lines: Vec<Line>) -> Vec<Line> {
    lines.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let mut out: Vec<Line> = Vec::with_capacity(lines.len());
    let mut start = 0;
    while start < lines.len() {
        let pos = lines[start].pos;
        let end = start + lines[start..].partition_point(|l| l.pos <= pos + AXIS_TOLERANCE);
        let group = &mut lines[start..end];
        group.sort_by(|a, b| a.lo.total_cmp(&b.lo));
        let mut current = Line { pos, ..group[0] };
        for line in &group[1..] {
            if line.lo <= current.hi + JOIN_GAP {
                current.hi = current.hi.max(line.hi);
            } else {
                out.push(current);
                current = Line { pos, ..*line };
            }
        }
        out.push(current);
        start = end;
    }
    out
}

/// The short segments of a sheet in a uniform grid, each in the cell of its middle.
#[derive(Debug, Clone, Default)]
pub(crate) struct SegmentGrid {
    cells: BTreeMap<(i32, i32), Vec<LineSegment>>,
}

impl SegmentGrid {
    pub(crate) fn new(segments: &[LineSegment]) -> Self {
        let mut grid = Self::default();
        for segment in segments {
            if segment.length() <= GRID_MAX_LENGTH {
                let (x, y) = middle(segment);
                grid.cells.entry(cell_of(x, y)).or_default().push(*segment);
            }
        }
        grid
    }

    /// The short segments whose middle lies in `rect`.
    pub(crate) fn in_rect(&self, rect: &Rect) -> Vec<LineSegment> {
        let (x0, y0) = (rect.origin.x, rect.origin.y);
        let (x1, y1) = (x0 + rect.size.width, y0 + rect.size.height);
        let (c0, c1) = (cell_of(x0, y0), cell_of(x1, y1));
        let mut out = Vec::new();
        // A lookup far larger than a symbol is a caller error; keep the cost bounded anyway.
        if i64::from(c1.0 - c0.0) * i64::from(c1.1 - c0.1) > 4096 {
            return out;
        }
        for cx in c0.0..=c1.0 {
            for cy in c0.1..=c1.1 {
                for segment in self.cells.get(&(cx, cy)).map_or(&[][..], Vec::as_slice) {
                    let (x, y) = middle(segment);
                    if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
                        out.push(*segment);
                    }
                }
            }
        }
        out
    }
}

fn middle(segment: &LineSegment) -> (f64, f64) {
    (
        f64::midpoint(segment.from.x, segment.to.x),
        f64::midpoint(segment.from.y, segment.to.y),
    )
}

fn cell_of(x: f64, y: f64) -> (i32, i32) {
    // Sheet coordinates are far inside the i32 range; a broken value saturates.
    #[allow(clippy::cast_possible_truncation)]
    let index = |v: f64| (v / GRID_CELL).floor().clamp(-1.0e9, 1.0e9) as i32;
    (index(x), index(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(x0: f64, y0: f64, x1: f64, y1: f64) -> LineSegment {
        LineSegment {
            from: Point { x: x0, y: y0 },
            to: Point { x: x1, y: y1 },
        }
    }

    #[test]
    fn quarter_turns_and_their_frames() {
        assert_eq!(Turn::of_rotation(0.5), Some(Turn(0)));
        assert_eq!(Turn::of_rotation(359.2), Some(Turn(0)));
        assert_eq!(Turn::of_rotation(90.0), Some(Turn(1)));
        assert_eq!(Turn::of_rotation(271.0), Some(Turn(3)));
        assert_eq!(Turn::of_rotation(45.0), None);
        // Text read bottom to top: along the text is up the sheet, below the text is right.
        let up = Turn(1);
        let (u0, v0) = up.to_frame(Point { x: 10.0, y: 50.0 });
        let (u1, _) = up.to_frame(Point { x: 10.0, y: 40.0 });
        let (_, v1) = up.to_frame(Point { x: 12.0, y: 50.0 });
        assert!(u1 > u0 && v1 > v0);
        for turn in 0..4 {
            let p = Turn(turn).to_sheet(3.0, 7.0);
            let (u, v) = Turn(turn).to_frame(p);
            assert!((u - 3.0).abs() < 1e-9 && (v - 7.0).abs() < 1e-9);
        }
        let span = up.frame_box(&Rect::new(10.0, 40.0, 4.0, 20.0));
        assert!((span.width() - 20.0).abs() < 1e-9 && (span.height() - 4.0).abs() < 1e-9);
        let back = span.sheet_rect(up);
        assert!((back.origin.x - 10.0).abs() < 1e-9 && (back.size.height - 20.0).abs() < 1e-9);
        assert!((span.oriented(up).angle - 90.0).abs() < 1e-9);
    }

    #[test]
    fn axis_lines_are_sorted_and_found_by_position() {
        let segments = [
            segment(0.0, 30.0, 100.0, 30.0),
            segment(0.0, 10.0, 100.0, 10.1),
            segment(50.0, 0.0, 50.0, 40.0),
            segment(0.0, 0.0, 30.0, 30.0),
            segment(0.0, 20.0, 0.5, 20.0),
        ];
        let lines = AxisLines::new(&segments, Turn(0));
        assert_eq!(lines.h.len(), 2);
        assert_eq!(lines.v.len(), 1);
        assert_eq!(AxisLines::between(&lines.h, 5.0, 15.0).len(), 1);
        assert_eq!(AxisLines::between(&lines.h, 0.0, 40.0).len(), 2);
        assert_eq!(AxisLines::between(&lines.h, 40.0, 5.0).len(), 0);
        assert!(lines.h[0].covers(0.0, 100.0, 0.1));
        assert!(!lines.h[0].covers(-5.0, 100.0, 0.1));
        // Pieces of one line are joined, a gap keeps them apart.
        let pieces = [
            segment(0.0, 10.0, 20.0, 10.0),
            segment(20.0, 10.1, 40.0, 10.1),
            segment(10.0, 10.0, 30.0, 10.0),
            segment(50.0, 10.0, 60.0, 10.0),
        ];
        let lines = AxisLines::new(&pieces, Turn(0));
        assert_eq!(lines.h.len(), 2);
        assert!(lines.h[0].covers(0.0, 40.0, 0.01) && !lines.h[0].covers(0.0, 60.0, 0.01));
        // In the frame of text read bottom to top the vertical line runs along the text.
        let turned = AxisLines::new(&segments, Turn(1));
        assert_eq!((turned.h.len(), turned.v.len()), (1, 2));
    }

    #[test]
    fn the_grid_finds_short_segments_by_their_middle() {
        let segments = [
            segment(10.0, 10.0, 14.0, 14.0),
            segment(200.0, 200.0, 204.0, 204.0),
            segment(0.0, 12.0, 500.0, 12.0),
        ];
        let grid = SegmentGrid::new(&segments);
        assert_eq!(grid.in_rect(&Rect::new(0.0, 0.0, 40.0, 40.0)).len(), 1);
        assert_eq!(grid.in_rect(&Rect::new(0.0, 0.0, 300.0, 300.0)).len(), 2);
        assert_eq!(grid.in_rect(&Rect::new(100.0, 0.0, 40.0, 40.0)).len(), 0);
    }
}
