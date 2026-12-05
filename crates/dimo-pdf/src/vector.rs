//! Vector paths of a sheet: line segments, rectangles and curve bounds in sheet space
//! (recognition stages 3 and 4).
//!
//! Layout analysis needs the ruled lines of a sheet (drawing frame, title block, tables), and
//! symbol detection needs the rectangles (feature control frames, basic dimension boxes). This
//! module reads them from PDFium's page objects, the parsed content stream.
//!
//! # What is returned
//!
//! - [`VectorPaths::segments`]: every straight edge of a stroked path, also the edges of
//!   rectangles. A filled rectangle at most [`THIN_FILL`] wide, which some exporters use to
//!   draw a line, counts as one segment along its centre line.
//! - [`VectorPaths::rectangles`]: closed four sided sub paths with right angles, stroked or
//!   filled, possibly rotated.
//! - [`VectorPaths::curves`]: the bounds of every stroked sub path that holds a Bezier curve
//!   (circles, arcs, splines). The curve itself is not returned.
//!
//! Paths that are only filled and are not rectangles (arrow heads, hatching, outlined glyphs)
//! are left out: they are not line work. Paths inside form `XObject`s are read with the form
//! matrix applied.
//!
//! # Cost
//!
//! One pass over the page objects, one PDFium call per path point. The result is bounded by
//! [`MAX_SEGMENTS`] and [`MAX_CURVES`]; a sheet with more sets [`VectorPaths::truncated`] and
//! keeps what was read first. Measured timings are in the tests (`tests/vector.rs`).

use dimo_core::{Point, Rect};
use pdfium_render::prelude::{
    PdfPage, PdfPageObject, PdfPageObjectsCommon, PdfPagePathObject, PdfPathFillMode,
    PdfPathSegmentType, PdfPathSegments,
};

use crate::PdfError;
use crate::page_space::PageToSheet;
use crate::region::rectangle;
use crate::text::page_to_sheet;

/// Most line segments returned for one sheet.
pub const MAX_SEGMENTS: usize = 400_000;
/// Most curve bounds returned for one sheet.
pub const MAX_CURVES: usize = 100_000;
/// A filled rectangle at most this wide (sheet units) is a drawn line.
pub const THIN_FILL: f64 = 2.0;
/// Form `XObjects` nested deeper than this are not read (guards against cycles).
const MAX_FORM_DEPTH: usize = 32;

/// A straight line segment in sheet space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineSegment {
    /// Start point.
    pub from: Point,
    /// End point.
    pub to: Point,
}

impl LineSegment {
    /// Length in sheet units.
    pub fn length(&self) -> f64 {
        (self.to.x - self.from.x).hypot(self.to.y - self.from.y)
    }
}

/// A rectangle drawn on the sheet, given by its corners in drawing order. It may be rotated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathRectangle {
    /// The four corners in sheet space.
    pub corners: [Point; 4],
    /// Whether the outline is stroked. A rectangle that is only filled has no visible border
    /// of its own.
    pub stroked: bool,
}

impl PathRectangle {
    /// The axis aligned rectangle covering the corners.
    pub fn bounds(&self) -> Rect {
        bounds_of(self.corners.iter().map(|p| (p.x, p.y))).unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
    }

    /// True if the sides are parallel to the sheet axes within `tolerance` sheet units.
    pub fn is_axis_aligned(&self, tolerance: f64) -> bool {
        (0..4).all(|i| {
            let (a, b) = (self.corners[i], self.corners[(i + 1) % 4]);
            (a.x - b.x).abs() <= tolerance || (a.y - b.y).abs() <= tolerance
        })
    }
}

/// The line work of one sheet (see the module docs).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VectorPaths {
    /// Straight edges of stroked paths and thin filled rectangles.
    pub segments: Vec<LineSegment>,
    /// Closed four sided paths with right angles.
    pub rectangles: Vec<PathRectangle>,
    /// Bounds of stroked sub paths with curves.
    pub curves: Vec<Rect>,
    /// True if the sheet has more segments or curves than the limits and the rest was dropped.
    pub truncated: bool,
}

/// One sub path of a path object in sheet space.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct SubPath {
    /// The points in drawing order. For a Bezier curve its two control points and its end.
    pub points: Vec<(f64, f64)>,
    /// Whether the sub path was closed explicitly.
    pub closed: bool,
    /// Whether it holds a Bezier curve.
    pub curved: bool,
}

/// A PDF matrix `[a b c d e f]` in `f64`: `(x, y)` maps to `(a x + c y + e, b x + d y + f)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Matrix(pub [f64; 6]);

impl Matrix {
    pub(crate) const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub(crate) fn of(m: &pdfium_render::prelude::PdfMatrix) -> Self {
        Self([
            f64::from(m.a()),
            f64::from(m.b()),
            f64::from(m.c()),
            f64::from(m.d()),
            f64::from(m.e()),
            f64::from(m.f()),
        ])
    }

    pub(crate) fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let m = &self.0;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }

    /// The matrix that applies `self` first and `outer` second.
    pub(crate) fn then(&self, outer: &Self) -> Self {
        let (m, o) = (&self.0, &outer.0);
        Self([
            m[0] * o[0] + m[1] * o[2],
            m[0] * o[1] + m[1] * o[3],
            m[2] * o[0] + m[3] * o[2],
            m[2] * o[1] + m[3] * o[3],
            m[4] * o[0] + m[5] * o[2] + o[4],
            m[4] * o[1] + m[5] * o[3] + o[5],
        ])
    }
}

/// The sub paths of a path object. `outer` maps the object's parent space to page space (the
/// identity for objects directly on the page).
pub(crate) fn sub_paths(
    path: &PdfPagePathObject<'_>,
    outer: &Matrix,
    to_sheet: &PageToSheet,
) -> Vec<SubPath> {
    let own = path.matrix().map_or(Matrix::IDENTITY, |m| Matrix::of(&m));
    let matrix = own.then(outer);
    let mut out = Vec::new();
    let mut current = SubPath::default();
    for segment in path.segments().iter() {
        let (x, y) = segment.point();
        let (px, py) = matrix.apply(f64::from(x.value), f64::from(y.value));
        let p = to_sheet.point(px, py);
        match segment.segment_type() {
            PdfPathSegmentType::MoveTo => {
                if current.points.len() > 1 {
                    out.push(std::mem::take(&mut current));
                }
                current = SubPath::default();
                current.points.push(p);
            }
            PdfPathSegmentType::LineTo => current.points.push(p),
            PdfPathSegmentType::BezierTo | PdfPathSegmentType::Unknown => {
                current.curved = true;
                current.points.push(p);
            }
        }
        if segment.is_close() {
            current.closed = true;
            // A following segment without a move starts at the first point again.
            let start = current.points.first().copied();
            out.push(std::mem::take(&mut current));
            if let Some(start) = start {
                current.points.push(start);
            }
        }
    }
    if current.points.len() > 1 {
        out.push(current);
    }
    out
}

/// Reads the line work of a loaded page. Runs on the render thread.
pub(crate) fn vector_paths(page: &PdfPage<'_>) -> Result<VectorPaths, PdfError> {
    let to_sheet = page_to_sheet(page)?;
    let mut out = VectorPaths::default();
    for object in page.objects().iter() {
        visit(&object, &Matrix::IDENTITY, &to_sheet, 0, &mut out);
        if out.truncated {
            break;
        }
    }
    if out.truncated {
        tracing::warn!(
            segments = out.segments.len(),
            curves = out.curves.len(),
            "sheet has more vector paths than the limit, the rest is ignored"
        );
    }
    Ok(out)
}

fn visit(
    object: &PdfPageObject<'_>,
    outer: &Matrix,
    to_sheet: &PageToSheet,
    depth: usize,
    out: &mut VectorPaths,
) {
    match object {
        PdfPageObject::Path(path) => {
            let stroked = path.is_stroked().unwrap_or(false);
            let filled = path
                .fill_mode()
                .is_ok_and(|mode| mode != PdfPathFillMode::None);
            if !stroked && !filled {
                return;
            }
            for sub in sub_paths(path, outer, to_sheet) {
                add_sub_path(&sub, stroked, out);
            }
        }
        PdfPageObject::XObjectForm(form) if depth < MAX_FORM_DEPTH => {
            let own = form.matrix().map_or(Matrix::IDENTITY, |m| Matrix::of(&m));
            let matrix = own.then(outer);
            for child in form.iter() {
                visit(&child, &matrix, to_sheet, depth + 1, out);
                if out.truncated {
                    return;
                }
            }
        }
        _ => {}
    }
}

/// Adds one sub path to the result (see the module docs for the rules).
pub(crate) fn add_sub_path(sub: &SubPath, stroked: bool, out: &mut VectorPaths) {
    if sub.curved {
        if stroked {
            if out.curves.len() >= MAX_CURVES {
                out.truncated = true;
            } else if let Some(bounds) = bounds_of(sub.points.iter().copied()) {
                out.curves.push(bounds);
            }
        }
        return;
    }
    let corners =
        rectangle(&sub.points).filter(|_| sub.closed || sub.points.len() == 5 || !stroked);
    if let Some(corners) = corners {
        out.rectangles.push(PathRectangle {
            corners: corners.map(|(x, y)| Point { x, y }),
            stroked,
        });
        if !stroked {
            // A thin filled rectangle is a drawn line: one segment along its centre line.
            let side = |i: usize| {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                (b.0 - a.0).hypot(b.1 - a.1)
            };
            let mid = |i: usize| {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                Point {
                    x: f64::midpoint(a.0, b.0),
                    y: f64::midpoint(a.1, b.1),
                }
            };
            let (first, second) = (side(0), side(1));
            if first.min(second) <= THIN_FILL && first.max(second) > THIN_FILL {
                let (from, to) = if first < second {
                    (mid(0), mid(2))
                } else {
                    (mid(1), mid(3))
                };
                push_segment(out, from, to);
            }
        }
    }
    if !stroked {
        return;
    }
    for pair in sub.points.windows(2) {
        push_segment(out, point(pair[0]), point(pair[1]));
    }
    // A closed sub path gets its closing edge unless the last point repeats the first.
    if sub.closed
        && let (Some(&first), Some(&last)) = (sub.points.first(), sub.points.last())
        && ((first.0 - last.0).abs() > 1e-6 || (first.1 - last.1).abs() > 1e-6)
    {
        push_segment(out, point(last), point(first));
    }
}

fn point((x, y): (f64, f64)) -> Point {
    Point { x, y }
}

fn push_segment(out: &mut VectorPaths, from: Point, to: Point) {
    if (from.x - to.x).abs() < 1e-6 && (from.y - to.y).abs() < 1e-6 {
        return;
    }
    if out.segments.len() >= MAX_SEGMENTS {
        out.truncated = true;
        return;
    }
    out.segments.push(LineSegment { from, to });
}

/// The axis aligned rectangle covering `points`, `None` without points.
pub(crate) fn bounds_of(points: impl Iterator<Item = (f64, f64)>) -> Option<Rect> {
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    for (x, y) in points {
        bounds = Some(match bounds {
            None => (x, y, x, y),
            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
        });
    }
    bounds.map(|(x0, y0, x1, y1)| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(points: &[(f64, f64)], closed: bool, curved: bool) -> SubPath {
        SubPath {
            points: points.to_vec(),
            closed,
            curved,
        }
    }

    #[test]
    fn stroked_polyline_gives_its_edges() {
        let mut out = VectorPaths::default();
        add_sub_path(
            &sub(&[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)], false, false),
            true,
            &mut out,
        );
        assert_eq!(out.segments.len(), 2);
        assert_eq!(out.rectangles, []);
        assert!((out.segments[1].length() - 5.0).abs() < 1e-9);
    }

    #[test]
    fn closed_rectangle_is_a_rectangle_and_four_edges() {
        let mut out = VectorPaths::default();
        let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)];
        add_sub_path(&sub(&corners, true, false), true, &mut out);
        assert_eq!(out.segments.len(), 4);
        assert_eq!(out.rectangles.len(), 1);
        assert!(out.rectangles[0].stroked);
        assert!(out.rectangles[0].is_axis_aligned(0.01));
        assert_eq!(out.rectangles[0].bounds(), Rect::new(0.0, 0.0, 10.0, 5.0));
    }

    #[test]
    fn open_stroked_path_with_four_points_is_not_a_rectangle() {
        let mut out = VectorPaths::default();
        let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)];
        add_sub_path(&sub(&corners, false, false), true, &mut out);
        assert_eq!(out.segments.len(), 3);
        assert_eq!(out.rectangles, []);
    }

    #[test]
    fn thin_filled_rectangle_is_a_line() {
        let mut out = VectorPaths::default();
        let corners = [(0.0, 0.0), (100.0, 0.0), (100.0, 1.0), (0.0, 1.0)];
        add_sub_path(&sub(&corners, true, false), false, &mut out);
        assert_eq!(out.rectangles.len(), 1);
        assert!(!out.rectangles[0].stroked);
        assert_eq!(
            out.segments,
            vec![LineSegment {
                from: Point { x: 100.0, y: 0.5 },
                to: Point { x: 0.0, y: 0.5 },
            }]
        );
    }

    #[test]
    fn filled_shapes_are_not_line_work() {
        let mut out = VectorPaths::default();
        // An arrow head and a filled block.
        add_sub_path(
            &sub(&[(0.0, 0.0), (6.0, 1.0), (6.0, -1.0)], true, false),
            false,
            &mut out,
        );
        let block = [(0.0, 0.0), (50.0, 0.0), (50.0, 30.0), (0.0, 30.0)];
        add_sub_path(&sub(&block, true, false), false, &mut out);
        assert_eq!(out.segments, []);
        assert_eq!(out.rectangles.len(), 1);
    }

    #[test]
    fn curves_give_bounds_only_when_stroked() {
        let mut out = VectorPaths::default();
        let circle = [(10.0, 0.0), (10.0, 5.0), (5.0, 10.0), (0.0, 10.0)];
        add_sub_path(&sub(&circle, false, true), true, &mut out);
        add_sub_path(&sub(&circle, true, true), false, &mut out);
        assert_eq!(out.curves, vec![Rect::new(0.0, 0.0, 10.0, 10.0)]);
        assert_eq!(out.segments, []);
    }

    #[test]
    fn matrices_compose_inner_first() {
        let scale = Matrix([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
        let shift = Matrix([1.0, 0.0, 0.0, 1.0, 10.0, 20.0]);
        assert_eq!(scale.then(&shift).apply(1.0, 1.0), (12.0, 22.0));
        assert_eq!(shift.then(&scale).apply(1.0, 1.0), (22.0, 42.0));
    }
}
