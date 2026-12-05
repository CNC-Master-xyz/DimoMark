//! Line work near a callout, as evidence that a bare number is a dimension.
//!
//! Dimension text stands at its dimension line or at the end of a leader (ISO 129-1). A number
//! with no line within reach is more likely an item number, a label or part of a note. The
//! check is deliberately coarse: any straight segment that comes within
//! [`LINE_REACH_EM`] of the text counts, whether it is a dimension line, a leader, an
//! extension line or an edge of the part. It lowers confidence, it never drops a proposal.

use dimo_core::geometry::{OrientedBox, Size};
use dimo_pdf::LineSegment;

/// How far from the text box a line still counts, in em of the text's font size.
pub const LINE_REACH_EM: f64 = 1.0;
/// Side of a grid cell of the segment index, in sheet units.
const CELL: f64 = 32.0;
/// Largest number of cells per axis (keeps the index small on huge or broken sheet sizes).
const MAX_CELLS: usize = 512;

/// The straight segments of a sheet in a uniform grid, to find those near a text box without
/// looking at all of them.
#[derive(Debug, Clone)]
pub struct LineIndex<'a> {
    segments: &'a [LineSegment],
    cell: (f64, f64),
    columns: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
}

impl<'a> LineIndex<'a> {
    /// Indexes `segments` of a sheet of `size`.
    pub fn new(segments: &'a [LineSegment], size: Size) -> Self {
        let count = |extent: f64| -> usize {
            if extent.is_finite() && extent > 0.0 {
                // Bounded by MAX_CELLS, so the casts are exact.
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    clippy::cast_precision_loss
                )]
                let n = (extent / CELL).ceil().min(MAX_CELLS as f64) as usize;
                n.max(1)
            } else {
                1
            }
        };
        let (columns, rows) = (count(size.width), count(size.height));
        #[allow(clippy::cast_precision_loss)] // at most MAX_CELLS
        let cell = (
            (size.width / columns as f64).max(f64::EPSILON),
            (size.height / rows as f64).max(f64::EPSILON),
        );
        let mut index = Self {
            segments,
            cell,
            columns,
            rows,
            cells: vec![Vec::new(); columns * rows],
        };
        for (i, s) in segments.iter().enumerate() {
            let Ok(i) = u32::try_from(i) else { break };
            let (c0, c1) = index.column_range(s.from.x.min(s.to.x), s.from.x.max(s.to.x));
            let (r0, r1) = index.row_range(s.from.y.min(s.to.y), s.from.y.max(s.to.y));
            for row in r0..=r1 {
                for column in c0..=c1 {
                    index.cells[row * columns + column].push(i);
                }
            }
        }
        index
    }

    fn clamp(value: f64, cell: f64, count: usize) -> usize {
        if value.is_nan() || value <= 0.0 {
            return 0;
        }
        // Clamped to the grid, so the cast is exact.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let i = (value / cell).floor().min((count - 1) as f64) as usize;
        i
    }

    fn column_range(&self, lo: f64, hi: f64) -> (usize, usize) {
        (
            Self::clamp(lo, self.cell.0, self.columns),
            Self::clamp(hi, self.cell.0, self.columns),
        )
    }

    fn row_range(&self, lo: f64, hi: f64) -> (usize, usize) {
        (
            Self::clamp(lo, self.cell.1, self.rows),
            Self::clamp(hi, self.cell.1, self.rows),
        )
    }

    /// Whether a segment comes within `reach` sheet units of the box `text`.
    pub fn line_within(&self, text: &OrientedBox, reach: f64) -> bool {
        let half = (
            text.size.width / 2.0 + reach,
            text.size.height / 2.0 + reach,
        );
        // Cells under the bounds of the grown box on the sheet.
        let radius = half.0.hypot(half.1);
        let (c0, c1) = self.column_range(text.center.x - radius, text.center.x + radius);
        let (r0, r1) = self.row_range(text.center.y - radius, text.center.y + radius);
        let (sin, cos) = text.angle.to_radians().sin_cos();
        let local = |x: f64, y: f64| {
            let (dx, dy) = (x - text.center.x, y - text.center.y);
            (dx * cos - dy * sin, dx * sin + dy * cos)
        };
        for row in r0..=r1 {
            for column in c0..=c1 {
                for &i in &self.cells[row * self.columns + column] {
                    let s = &self.segments[i as usize];
                    if crosses(local(s.from.x, s.from.y), local(s.to.x, s.to.y), half) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Whether the segment from `a` to `b` touches the rectangle `[-half.0, half.0] x
/// [-half.1, half.1]` (Liang-Barsky clipping).
fn crosses(a: (f64, f64), b: (f64, f64), half: (f64, f64)) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.0 + half.0),
        (dx, half.0 - a.0),
        (-dy, a.1 + half.1),
        (dy, half.1 - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimo_core::geometry::Point;

    fn segment(x0: f64, y0: f64, x1: f64, y1: f64) -> LineSegment {
        LineSegment {
            from: Point { x: x0, y: y0 },
            to: Point { x: x1, y: y1 },
        }
    }

    fn text(x: f64, y: f64, angle: f64) -> OrientedBox {
        OrientedBox {
            center: Point { x, y },
            size: Size {
                width: 30.0,
                height: 10.0,
            },
            angle,
        }
    }

    #[test]
    fn lines_within_reach_are_found() {
        let size = Size {
            width: 842.0,
            height: 595.0,
        };
        let segments = [
            // A dimension line 4 units below a text at (200, 100).
            segment(150.0, 109.0, 300.0, 109.0),
            // A long diagonal far from everything else.
            segment(0.0, 595.0, 400.0, 300.0),
        ];
        let index = LineIndex::new(&segments, size);
        assert!(index.line_within(&text(200.0, 100.0, 0.0), 10.0));
        // 20 units above the line: out of reach.
        assert!(!index.line_within(&text(200.0, 74.0, 0.0), 10.0));
        // Beside the end of the line, within reach along the text.
        assert!(index.line_within(&text(320.0, 109.0, 0.0), 10.0));
        assert!(!index.line_within(&text(340.0, 109.0, 0.0), 10.0));
        // A rotated text: its long side reaches the line, its short side would not.
        assert!(index.line_within(&text(200.0, 130.0, 90.0), 10.0));
        assert!(!index.line_within(&text(200.0, 130.0, 0.0), 10.0));
        // The diagonal passes through the box without an end point inside.
        assert!(index.line_within(&text(200.0, 447.5, 0.0), 2.0));
        assert!(!index.line_within(&text(600.0, 400.0, 0.0), 10.0));
    }

    #[test]
    fn an_empty_or_degenerate_sheet_has_no_lines() {
        let index = LineIndex::new(
            &[],
            Size {
                width: 0.0,
                height: f64::NAN,
            },
        );
        assert!(!index.line_within(&text(10.0, 10.0, 0.0), 5.0));
    }
}
