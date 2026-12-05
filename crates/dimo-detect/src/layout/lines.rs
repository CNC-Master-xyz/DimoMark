//! Axis aligned lines of a sheet: merged from the path segments, and grouped into connected
//! components (ruled regions such as a title block or a table).
//!
//! Cost is bounded: at most [`MAX_LINES`] lines per direction are kept (the longest), so the
//! pairwise connection test stays below `MAX_LINES` squared comparisons on any sheet.

use dimo_core::Rect;
use dimo_pdf::LineSegment;

use super::DetectedFrame;

/// A segment counts as horizontal or vertical if it leaves its axis by at most this much.
const AXIS_TOLERANCE: f64 = 0.3;
/// Shorter lines are ignored (tick marks, hatching, dashes).
const MIN_LENGTH: f64 = 2.0;
/// Collinear lines closer than this along their axis are one line.
const JOIN_GAP: f64 = 1.0;
/// Two lines touch if their ends are within this distance.
pub(crate) const TOUCH: f64 = 1.5;
/// Most lines kept per direction.
pub(crate) const MAX_LINES: usize = 6000;

/// A horizontal or vertical line: its position across the axis and its extent along it. For a
/// horizontal line `pos` is y and `lo..hi` is the x range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Line {
    pub pos: f64,
    pub lo: f64,
    pub hi: f64,
}

impl Line {
    pub(crate) fn length(&self) -> f64 {
        self.hi - self.lo
    }

    /// Whether the line covers the coordinate `at` along its axis, with `margin`.
    pub(crate) fn spans(&self, at: f64, margin: f64) -> bool {
        at >= self.lo - margin && at <= self.hi + margin
    }
}

/// The merged horizontal and vertical lines of a sheet, each sorted by position.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct AxisLines {
    pub h: Vec<Line>,
    pub v: Vec<Line>,
}

impl AxisLines {
    pub(crate) fn of(segments: &[LineSegment]) -> Self {
        let (mut h, mut v) = (Vec::new(), Vec::new());
        for s in segments {
            let (dx, dy) = ((s.to.x - s.from.x).abs(), (s.to.y - s.from.y).abs());
            if dy <= AXIS_TOLERANCE && dx >= MIN_LENGTH {
                h.push(Line {
                    pos: f64::midpoint(s.from.y, s.to.y),
                    lo: s.from.x.min(s.to.x),
                    hi: s.from.x.max(s.to.x),
                });
            } else if dx <= AXIS_TOLERANCE && dy >= MIN_LENGTH {
                v.push(Line {
                    pos: f64::midpoint(s.from.x, s.to.x),
                    lo: s.from.y.min(s.to.y),
                    hi: s.from.y.max(s.to.y),
                });
            }
        }
        Self {
            h: merge(h),
            v: merge(v),
        }
    }

    /// The lines without those that lie on the frame rectangles: what remains is ruled
    /// content inside the frame.
    pub(crate) fn without_frame(&self, frame: Option<&DetectedFrame>) -> Self {
        let Some(frame) = frame else {
            return self.clone();
        };
        let on = |pos: f64, edges: [f64; 4]| edges.iter().any(|e| (pos - e).abs() <= TOUCH);
        let (o, i) = (frame.outer, frame.inner);
        let ys = [o.origin.y, super::bottom(&o), i.origin.y, super::bottom(&i)];
        let xs = [o.origin.x, super::right(&o), i.origin.x, super::right(&i)];
        Self {
            h: self.h.iter().copied().filter(|l| !on(l.pos, ys)).collect(),
            v: self.v.iter().copied().filter(|l| !on(l.pos, xs)).collect(),
        }
    }
}

/// Joins collinear lines that overlap or nearly touch, drops duplicates, keeps at most
/// [`MAX_LINES`] (the longest) and sorts by position.
fn merge(mut lines: Vec<Line>) -> Vec<Line> {
    // Positions are bucketed to half a unit so that collinear pieces sort next to each other.
    let key = |l: &Line| (l.pos * 2.0).round();
    lines.sort_by(|a, b| key(a).total_cmp(&key(b)).then(a.lo.total_cmp(&b.lo)));
    let mut out: Vec<Line> = Vec::with_capacity(lines.len());
    for line in lines {
        match out.last_mut() {
            Some(last)
                if key(last).total_cmp(&key(&line)).is_eq() && line.lo <= last.hi + JOIN_GAP =>
            {
                last.hi = last.hi.max(line.hi);
            }
            _ => out.push(line),
        }
    }
    if out.len() > MAX_LINES {
        out.sort_by(|a, b| b.length().total_cmp(&a.length()));
        out.truncate(MAX_LINES);
    }
    out.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.lo.total_cmp(&b.lo)));
    out
}

/// A group of lines connected by touching or crossing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Component {
    /// Indexes into [`AxisLines::h`].
    pub h: Vec<usize>,
    /// Indexes into [`AxisLines::v`].
    pub v: Vec<usize>,
    /// The rectangle around all lines.
    pub bounds: Rect,
}

/// Root of `i` in the union find forest, with path halving.
fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The connected components of `lines` that have at least one horizontal and one vertical
/// line, in a stable order (by the first horizontal line).
pub(crate) fn components(lines: &AxisLines) -> Vec<Component> {
    let (nh, nv) = (lines.h.len(), lines.v.len());
    let mut parent: Vec<usize> = (0..nh + nv).collect();
    for (hi, h) in lines.h.iter().enumerate() {
        // Vertical lines are sorted by x: only those inside the x range of `h` can touch it.
        let start = lines.v.partition_point(|v| v.pos < h.lo - TOUCH);
        for (offset, v) in lines.v[start..].iter().enumerate() {
            if v.pos > h.hi + TOUCH {
                break;
            }
            if v.spans(h.pos, TOUCH) {
                let (a, b) = (
                    find(&mut parent, hi),
                    find(&mut parent, nh + start + offset),
                );
                if a != b {
                    parent[b] = a;
                }
            }
        }
    }
    let mut by_root: std::collections::BTreeMap<usize, Component> =
        std::collections::BTreeMap::new();
    let mut order: Vec<usize> = Vec::new();
    for index in 0..nh + nv {
        let root = find(&mut parent, index);
        let (line, horizontal) = if index < nh {
            (lines.h[index], true)
        } else {
            (lines.v[index - nh], false)
        };
        let rect = if horizontal {
            Rect::new(line.lo, line.pos, line.length(), 0.0)
        } else {
            Rect::new(line.pos, line.lo, 0.0, line.length())
        };
        let component = by_root.entry(root).or_insert_with(|| {
            order.push(root);
            Component {
                h: Vec::new(),
                v: Vec::new(),
                bounds: rect,
            }
        });
        component.bounds = super::union(&component.bounds, &rect);
        if horizontal {
            component.h.push(index);
        } else {
            component.v.push(index - nh);
        }
    }
    order
        .into_iter()
        .filter_map(|root| by_root.remove(&root))
        .filter(|c| !c.h.is_empty() && !c.v.is_empty())
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use dimo_core::Point;

    pub(crate) fn seg(x0: f64, y0: f64, x1: f64, y1: f64) -> LineSegment {
        LineSegment {
            from: Point { x: x0, y: y0 },
            to: Point { x: x1, y: y1 },
        }
    }

    #[test]
    fn pieces_of_one_line_merge_and_duplicates_vanish() {
        let lines = AxisLines::of(&[
            seg(0.0, 10.0, 50.0, 10.0),
            seg(100.0, 10.0, 50.0, 10.0),
            seg(0.0, 10.0, 50.0, 10.0),
            // A gap: a separate line.
            seg(120.0, 10.0, 150.0, 10.0),
            // Diagonal and too short: ignored.
            seg(0.0, 0.0, 30.0, 30.0),
            seg(0.0, 20.0, 1.0, 20.0),
            seg(5.0, 0.0, 5.0, 40.0),
        ]);
        assert_eq!(
            lines.h,
            vec![
                Line {
                    pos: 10.0,
                    lo: 0.0,
                    hi: 100.0
                },
                Line {
                    pos: 10.0,
                    lo: 120.0,
                    hi: 150.0
                }
            ]
        );
        assert_eq!(lines.v.len(), 1);
    }

    #[test]
    fn touching_lines_form_one_component() {
        // A 2 by 1 table and a separate cross.
        let lines = AxisLines::of(&[
            seg(0.0, 0.0, 100.0, 0.0),
            seg(0.0, 20.0, 100.0, 20.0),
            seg(0.0, 0.0, 0.0, 20.0),
            seg(50.0, 0.0, 50.0, 20.0),
            seg(100.0, 0.0, 100.0, 20.0),
            seg(200.0, 50.0, 260.0, 50.0),
            seg(230.0, 30.0, 230.0, 70.0),
            // A lone line is no component.
            seg(300.0, 300.0, 400.0, 300.0),
        ]);
        let found = components(&lines);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].h.len(), 2);
        assert_eq!(found[0].v.len(), 3);
        assert_eq!(found[0].bounds, Rect::new(0.0, 0.0, 100.0, 20.0));
        assert_eq!(found[1].bounds, Rect::new(200.0, 30.0, 60.0, 40.0));
    }

    #[test]
    fn frame_lines_are_removed() {
        let lines = AxisLines::of(&[
            seg(10.0, 10.0, 500.0, 10.0),
            seg(10.0, 300.0, 500.0, 300.0),
            seg(10.0, 10.0, 10.0, 300.0),
            seg(500.0, 10.0, 500.0, 300.0),
            seg(400.0, 250.0, 500.0, 250.0),
        ]);
        let frame = DetectedFrame {
            outer: Rect::new(10.0, 10.0, 490.0, 290.0),
            inner: Rect::new(10.0, 10.0, 490.0, 290.0),
            confidence: 0.9,
        };
        let rest = lines.without_frame(Some(&frame));
        assert_eq!(rest.h.len(), 1);
        assert_eq!(rest.v, vec![]);
    }
}
