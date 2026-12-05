//! Flag marks: a number inside a small closed shape (spec 08 stage 4, FR-CHR-06).
//!
//! A flag note is a numbered note that applies only where its flag is drawn. The flag is the
//! note number inside a triangle, a pentagon (the flag outline), a hexagon or a circle. This
//! module finds such marks from the vector paths; linking a mark to its note needs the notes
//! of all sheets and is done in [`crate::annotations`].
//!
//! # Rules
//!
//! - The text is a whole number of one to three digits, alone in its text run.
//! - A triangle, pentagon or hexagon is a closed chain of short straight segments around the
//!   middle of the text in which every corner joins exactly two segments. Segments that touch
//!   other line work at a corner do not count: when unsure, nothing is reported.
//! - A circle is a curved path with a square bound around the middle of the text.
//! - The shape is at most six font sizes wide.
//!
//! A number in a rectangle is not a flag here: a tight rectangle around a number is a basic
//! dimension (see [`crate::frames`]).
//!
//! # Limits
//!
//! Revision marks are drawn the same way (a number in a triangle). They are reported as flag
//! marks; a mark only becomes a link when a note with its number exists. Shapes drawn with
//! curves other than a full circle, and shapes whose outline is shared with other geometry,
//! are not found.

use dimo_core::geometry::{Point, Rect};
use dimo_pdf::{LineSegment, TextRun, VectorPaths};
use serde::{Deserialize, Serialize};

use crate::spatial::SegmentGrid;

/// The shape is looked for within this many font sizes around the middle of the number.
const REACH_EM: f64 = 3.0;
/// Segment ends closer than this are one corner.
const SNAP: f64 = 0.6;
/// More segments than this around a number are part geometry, not a flag.
const MAX_NEAR: usize = 48;
/// A circle is between these many font sizes wide.
const CIRCLE_MIN_EM: f64 = 1.1;
const CIRCLE_MAX_EM: f64 = 4.5;

/// The outline of a flag mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlagShape {
    /// Three corners.
    Triangle,
    /// Five corners: the flag outline.
    Pentagon,
    /// Six corners.
    Hexagon,
    /// A circle.
    Circle,
}

/// A number inside a flag shape.
#[derive(Debug, Clone, PartialEq)]
pub struct FlagMark {
    /// The number in the shape.
    pub number: u32,
    /// The outline.
    pub shape: FlagShape,
    /// Index of the text run that holds the number.
    pub run: usize,
    /// The rectangle around the shape, in sheet space.
    pub region: Rect,
}

/// Finds the flag marks of a sheet from its text runs and line work. Pure; see the module
/// docs for the rules and limits.
pub fn detect_flags(runs: &[TextRun], paths: &VectorPaths) -> Vec<FlagMark> {
    detect_flags_with(runs, paths, &SegmentGrid::new(&paths.segments))
}

/// [`detect_flags`] with a segment grid the caller already built.
pub(crate) fn detect_flags_with(
    runs: &[TextRun],
    paths: &VectorPaths,
    grid: &SegmentGrid,
) -> Vec<FlagMark> {
    let mut circles: Vec<Rect> = paths
        .curves
        .iter()
        .filter(|r| {
            let (w, h) = (r.size.width, r.size.height);
            w > 0.0 && h > 0.0 && w / h > 0.85 && w / h < 1.18
        })
        .copied()
        .collect();
    circles.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));

    let mut marks = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        let Some(number) = flag_number(&run.text) else {
            continue;
        };
        if run.font_size <= 0.0 {
            continue;
        }
        let found = polygon_around(grid, run).or_else(|| circle_around(&circles, run));
        if let Some((shape, region)) = found {
            marks.push(FlagMark {
                number,
                shape,
                run: index,
                region,
            });
        }
    }
    marks
}

/// The number of a text that is one to three digits and nothing else.
fn flag_number(text: &str) -> Option<u32> {
    let text = text.trim();
    ((1..=3).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
        .filter(|n| *n > 0)
}

fn circle_around(circles: &[Rect], run: &TextRun) -> Option<(FlagShape, Rect)> {
    let c = run.bbox.center();
    let em = run.font_size;
    let start = circles.partition_point(|r| r.origin.x < c.x - CIRCLE_MAX_EM * em);
    circles[start..]
        .iter()
        .take_while(|r| r.origin.x <= c.x)
        .filter(|r| {
            let (w, centre) = (r.size.width, r.center());
            w >= CIRCLE_MIN_EM * em
                && w <= CIRCLE_MAX_EM * em
                && w >= run.bbox.size.width.min(run.bbox.size.height)
                && (centre.x - c.x).abs() <= 0.25 * w
                && (centre.y - c.y).abs() <= 0.25 * w
        })
        // The smallest circle around the number.
        .min_by(|a, b| a.size.width.total_cmp(&b.size.width))
        .map(|r| (FlagShape::Circle, *r))
}

fn polygon_around(grid: &SegmentGrid, run: &TextRun) -> Option<(FlagShape, Rect)> {
    let c = run.bbox.center();
    let reach = REACH_EM * run.font_size;
    let area = Rect::new(c.x - reach, c.y - reach, 2.0 * reach, 2.0 * reach);
    let inside = |p: Point| (p.x - c.x).abs() <= reach && (p.y - c.y).abs() <= reach;
    let near: Vec<LineSegment> = grid
        .in_rect(&area)
        .into_iter()
        .filter(|s| inside(s.from) && inside(s.to) && s.length() > SNAP)
        .collect();
    if near.len() < 3 || near.len() > MAX_NEAR {
        return None;
    }

    // Corners: segment ends that fall together.
    let mut corners: Vec<Point> = Vec::new();
    let mut corner_of = |p: Point| {
        if let Some(i) = corners
            .iter()
            .position(|q| (q.x - p.x).abs() <= SNAP && (q.y - p.y).abs() <= SNAP)
        {
            i
        } else {
            corners.push(p);
            corners.len() - 1
        }
    };
    let mut edges: Vec<(usize, usize)> = near
        .iter()
        .map(|s| {
            let (a, b) = (corner_of(s.from), corner_of(s.to));
            (a.min(b), a.max(b))
        })
        .filter(|(a, b)| a != b)
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut neighbours: Vec<Vec<usize>> = vec![Vec::new(); corners.len()];
    for &(a, b) in &edges {
        neighbours[a].push(b);
        neighbours[b].push(a);
    }

    // Closed chains: walk from every corner that joins exactly two segments.
    let mut seen = vec![false; corners.len()];
    let mut best: Option<(FlagShape, Rect)> = None;
    for start in 0..corners.len() {
        if seen[start] || neighbours[start].len() != 2 {
            continue;
        }
        let mut chain = vec![start];
        seen[start] = true;
        let (mut previous, mut current) = (start, neighbours[start][0]);
        let closed = loop {
            if current == start {
                break true;
            }
            if seen[current] || neighbours[current].len() != 2 {
                break false;
            }
            seen[current] = true;
            chain.push(current);
            let next = if neighbours[current][0] == previous {
                neighbours[current][1]
            } else {
                neighbours[current][0]
            };
            previous = current;
            current = next;
        };
        if !closed {
            continue;
        }
        let outline =
            without_straight_corners(&chain.iter().map(|&i| corners[i]).collect::<Vec<_>>());
        let shape = match outline.len() {
            3 => FlagShape::Triangle,
            5 => FlagShape::Pentagon,
            6 => FlagShape::Hexagon,
            _ => continue,
        };
        if !contains(&outline, c) {
            continue;
        }
        let bounds = bounds(&outline);
        let smaller = best.as_ref().is_none_or(|(_, b)| {
            bounds.size.width * bounds.size.height < b.size.width * b.size.height
        });
        if bounds.size.width.max(bounds.size.height) <= 2.0 * reach && smaller {
            best = Some((shape, bounds));
        }
    }
    best
}

/// The outline without corners where it goes straight on (a side drawn as two pieces).
fn without_straight_corners(points: &[Point]) -> Vec<Point> {
    let n = points.len();
    (0..n)
        .filter(|&i| {
            let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
            let (ux, uy, vx, vy) = (b.x - a.x, b.y - a.y, c.x - b.x, c.y - b.y);
            let cross = (ux * vy - uy * vx).abs();
            cross > 0.08 * ux.hypot(uy) * vx.hypot(vy)
        })
        .map(|i| points[i])
        .collect()
}

/// Even-odd test of a point against a closed outline.
fn contains(outline: &[Point], p: Point) -> bool {
    let n = outline.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

fn bounds(points: &[Point]) -> Rect {
    let fold = |pick: fn(&Point) -> f64, start: f64, f: fn(f64, f64) -> f64| {
        points.iter().map(pick).fold(start, f)
    };
    let (x0, x1) = (
        fold(|p| p.x, f64::INFINITY, f64::min),
        fold(|p| p.x, f64::NEG_INFINITY, f64::max),
    );
    let (y0, y1) = (
        fold(|p| p.y, f64::INFINITY, f64::min),
        fold(|p| p.y, f64::NEG_INFINITY, f64::max),
    );
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, x: f64, y: f64) -> TextRun {
        #[allow(clippy::cast_precision_loss)]
        let width = text.chars().count() as f64 * 5.0;
        TextRun {
            text: text.to_owned(),
            bbox: Rect::new(x, y, width, 10.0),
            rotation: 0.0,
            font_name: "Helvetica".to_owned(),
            font_size: 10.0,
        }
    }

    /// The sides of a closed outline through `points`.
    fn outline(points: &[(f64, f64)]) -> Vec<LineSegment> {
        (0..points.len())
            .map(|i| {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                LineSegment {
                    from: Point { x: a.0, y: a.1 },
                    to: Point { x: b.0, y: b.1 },
                }
            })
            .collect()
    }

    fn detect(runs: &[TextRun], segments: Vec<LineSegment>, curves: Vec<Rect>) -> Vec<FlagMark> {
        detect_flags(
            runs,
            &VectorPaths {
                segments,
                curves,
                ..VectorPaths::default()
            },
        )
    }

    // FR-CHR-06, spec 08 stage 4: triangle, flag outline, hexagon and circle.
    #[test]
    fn numbers_in_shapes_are_flag_marks() {
        let mut segments = outline(&[(100.0, 112.0), (120.0, 112.0), (110.0, 92.0)]);
        segments.extend(outline(&[
            (196.0, 98.0),
            (214.0, 98.0),
            (220.0, 105.0),
            (214.0, 112.0),
            (196.0, 112.0),
        ]));
        segments.extend(outline(&[
            (296.0, 105.0),
            (301.0, 96.0),
            (311.0, 96.0),
            (316.0, 105.0),
            (311.0, 114.0),
            (301.0, 114.0),
        ]));
        let runs = [
            run("3", 107.5, 100.0),
            run("12", 200.0, 100.0),
            run("7", 303.5, 100.0),
            run("5", 403.5, 100.0),
            run("9", 500.0, 100.0),
            run("A", 107.5, 300.0),
        ];
        let marks = detect(&runs, segments, vec![Rect::new(396.0, 95.0, 20.0, 20.0)]);
        let found: Vec<(u32, FlagShape, usize)> =
            marks.iter().map(|m| (m.number, m.shape, m.run)).collect();
        assert_eq!(
            found,
            [
                (3, FlagShape::Triangle, 0),
                (12, FlagShape::Pentagon, 1),
                (7, FlagShape::Hexagon, 2),
                (5, FlagShape::Circle, 3),
            ]
        );
        assert_eq!(marks[0].region, Rect::new(100.0, 92.0, 20.0, 20.0));
    }

    // When unsure, nothing: open shapes, shapes joined to other lines, text that is no number.
    #[test]
    fn doubtful_shapes_are_no_flags() {
        let triangle = [(100.0, 112.0), (120.0, 112.0), (110.0, 92.0)];
        let runs = [run("3", 107.5, 100.0)];
        // Open.
        let mut open = outline(&triangle);
        open.pop();
        assert_eq!(detect(&runs, open, Vec::new()).len(), 0);
        // A leader line ends on a corner.
        let mut joined = outline(&triangle);
        joined.push(LineSegment {
            from: Point { x: 120.0, y: 112.0 },
            to: Point { x: 135.0, y: 120.0 },
        });
        assert_eq!(detect(&runs, joined, Vec::new()).len(), 0);
        // The number is outside.
        assert_eq!(
            detect(&[run("3", 130.0, 100.0)], outline(&triangle), Vec::new()).len(),
            0
        );
        // Not a number, zero, too long.
        for text in ["A", "0", "1234", "3."] {
            assert!(
                detect(&[run(text, 107.5, 100.0)], outline(&triangle), Vec::new()).is_empty(),
                "{text}"
            );
        }
        // An oval is no circle; a huge circle is a hole.
        let runs = [run("5", 403.5, 100.0)];
        assert_eq!(
            detect(&runs, Vec::new(), vec![Rect::new(390.0, 95.0, 32.0, 20.0)]).len(),
            0
        );
        assert_eq!(
            detect(
                &runs,
                Vec::new(),
                vec![Rect::new(356.0, 55.0, 100.0, 100.0)]
            )
            .len(),
            0
        );
    }

    // A side drawn as two pieces still gives a triangle.
    #[test]
    fn split_sides_are_one_side() {
        let segments = outline(&[
            (100.0, 112.0),
            (110.0, 112.0),
            (120.0, 112.0),
            (110.0, 92.0),
        ]);
        let marks = detect(&[run("3", 107.5, 102.0)], segments, Vec::new());
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].shape, FlagShape::Triangle);
    }
}
