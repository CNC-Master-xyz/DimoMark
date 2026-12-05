//! View clusters (spec 08 stage 3): geometry grouped into views, to support numbering per
//! view (FR-BAL-04).
//!
//! The line work inside the frame, without the title block and tables, is marked on a coarse
//! occupancy grid ([`GRID`] cells along the longer sheet side). Marked cells that touch, or
//! have one empty cell between them, form a cluster. A cluster with enough line work and size
//! is a view; its rectangle is the bounds of its lines and curves. Dimension and extension
//! lines that reach a view belong to its cluster.
//!
//! This is a simple, honest grouping. Views that are close together or joined by dimension
//! lines come out as one cluster, and if one cluster covers nearly the whole drawing area the
//! result is empty: the geometry does not separate.

use std::collections::VecDeque;

use dimo_core::Rect;

use super::lines::TOUCH;
use super::words::LayoutWords;
use super::{DetectedFrame, LayoutInput, ViewCluster, bottom, contains, right, union};

/// Cells along the longer sheet side.
const GRID: usize = 96;
/// Fewest lines and curves in a view.
const MIN_ITEMS: usize = 6;
/// Smallest view side as a share of the shorter sheet side.
const MIN_SIDE_SHARE: f64 = 0.03;
/// One cluster covering more than this share of the drawing area means: not separable.
const WHOLE_SHARE: f64 = 0.85;
/// Most views reported for one sheet.
const MAX_VIEWS: usize = 64;

/// The occupancy grid: which cells hold line work.
struct Grid {
    /// Side of a cell in sheet units.
    cell: f64,
    rows: usize,
    occupied: Vec<bool>,
}

impl Grid {
    /// `None` for a sheet without a size.
    fn new(input: &LayoutInput<'_>) -> Option<Self> {
        let longer = input.size.width.max(input.size.height);
        if longer <= 0.0 || !longer.is_finite() {
            return None;
        }
        // The grid has at most GRID cells per side, so the casts are exact.
        #[allow(clippy::cast_precision_loss)]
        let cell = longer / GRID as f64;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rows = ((input.size.height / cell).ceil() as usize).clamp(1, GRID);
        Some(Self {
            cell,
            rows,
            occupied: vec![false; GRID * rows],
        })
    }

    fn column(&self, x: f64) -> usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let column = (x / self.cell).max(0.0) as usize;
        column.min(GRID - 1)
    }

    fn row(&self, y: f64) -> usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let row = (y / self.cell).max(0.0) as usize;
        row.min(self.rows - 1)
    }

    fn index(&self, x: f64, y: f64) -> usize {
        self.row(y) * GRID + self.column(x)
    }

    /// The cluster number of every cell (`usize::MAX` for empty cells) and the number of
    /// clusters. Occupied cells that touch, or have one empty cell between them, are one
    /// cluster.
    fn clusters(&self) -> (Vec<usize>, usize) {
        let mut cluster_of = vec![usize::MAX; self.occupied.len()];
        let mut clusters = 0;
        let mut queue = VecDeque::new();
        for start in 0..self.occupied.len() {
            if !self.occupied[start] || cluster_of[start] != usize::MAX {
                continue;
            }
            cluster_of[start] = clusters;
            queue.push_back(start);
            while let Some(at) = queue.pop_front() {
                let (row, column) = (at / GRID, at % GRID);
                for r in row.saturating_sub(2)..=(row + 2).min(self.rows - 1) {
                    for c in column.saturating_sub(2)..=(column + 2).min(GRID - 1) {
                        let next = r * GRID + c;
                        if self.occupied[next] && cluster_of[next] == usize::MAX {
                            cluster_of[next] = clusters;
                            queue.push_back(next);
                        }
                    }
                }
            }
            clusters += 1;
        }
        (cluster_of, clusters)
    }
}

/// Marks the line work of the sheet on the grid. Returns every line and curve with its bounds
/// and the cell of its middle. Frame lines, the margin outside `reference` and the `excluded`
/// regions are left out.
fn mark(
    grid: &mut Grid,
    input: &LayoutInput<'_>,
    frame: Option<&DetectedFrame>,
    reference: Rect,
    excluded: &[Rect],
) -> Vec<(Rect, usize)> {
    let skipped = |x: f64, y: f64| {
        !contains(&reference, x, y, -TOUCH) || excluded.iter().any(|r| contains(r, x, y, TOUCH))
    };
    let frame_edges: Vec<f64> = frame.map_or(Vec::new(), |f| {
        [f.outer, f.inner]
            .iter()
            .flat_map(|r| [r.origin.x, right(r), r.origin.y, bottom(r)])
            .collect()
    });
    let on_frame = |a: f64, b: f64| {
        frame_edges
            .iter()
            .any(|e| (a - e).abs() <= TOUCH && (b - e).abs() <= TOUCH)
    };
    let mut items: Vec<(Rect, usize)> = Vec::new();
    for s in &input.paths.segments {
        let (mx, my) = (
            f64::midpoint(s.from.x, s.to.x),
            f64::midpoint(s.from.y, s.to.y),
        );
        if skipped(mx, my) || on_frame(s.from.x, s.to.x) || on_frame(s.from.y, s.to.y) {
            continue;
        }
        // Two samples per cell along the line, bounded for lines longer than the sheet.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = ((s.length() / (grid.cell / 2.0)).ceil() as usize).clamp(1, 4 * GRID);
        for step in 0..=steps {
            #[allow(clippy::cast_precision_loss)]
            let t = step as f64 / steps as f64;
            let at = grid.index(
                s.from.x + t * (s.to.x - s.from.x),
                s.from.y + t * (s.to.y - s.from.y),
            );
            grid.occupied[at] = true;
        }
        let bounds = Rect::new(
            s.from.x.min(s.to.x),
            s.from.y.min(s.to.y),
            (s.to.x - s.from.x).abs(),
            (s.to.y - s.from.y).abs(),
        );
        items.push((bounds, grid.index(mx, my)));
    }
    for curve in &input.paths.curves {
        let c = curve.center();
        if skipped(c.x, c.y) {
            continue;
        }
        for row in grid.row(curve.origin.y)..=grid.row(bottom(curve)) {
            for column in grid.column(curve.origin.x)..=grid.column(right(curve)) {
                grid.occupied[row * GRID + column] = true;
            }
        }
        items.push((*curve, grid.index(c.x, c.y)));
    }
    items
}

/// Clusters the geometry of the sheet into views.
pub(crate) fn detect(
    input: &LayoutInput<'_>,
    frame: Option<&DetectedFrame>,
    reference: Rect,
    excluded: &[Rect],
    words: &LayoutWords,
) -> Vec<ViewCluster> {
    let Some(mut grid) = Grid::new(input) else {
        return Vec::new();
    };
    let items = mark(&mut grid, input, frame, reference, excluded);
    let (cluster_of, clusters) = grid.clusters();

    let mut bounds: Vec<Option<(Rect, usize)>> = vec![None; clusters];
    for (rect, at) in &items {
        let Some(slot) = bounds.get_mut(cluster_of[*at]) else {
            continue;
        };
        *slot = Some(match slot {
            Some((sum, count)) => (union(sum, rect), *count + 1),
            None => (*rect, 1),
        });
    }
    let min_side = MIN_SIDE_SHARE * input.size.width.min(input.size.height);
    let mut rects: Vec<Rect> = bounds
        .into_iter()
        .flatten()
        .filter(|(rect, count)| {
            *count >= MIN_ITEMS && rect.size.width >= min_side && rect.size.height >= min_side
        })
        .map(|(rect, _)| rect)
        .collect();
    let whole = WHOLE_SHARE * reference.size.width * reference.size.height;
    if rects.iter().any(|r| r.size.width * r.size.height > whole) || rects.len() > MAX_VIEWS {
        return Vec::new();
    }
    rects.sort_by(|a, b| {
        a.origin
            .y
            .total_cmp(&b.origin.y)
            .then(a.origin.x.total_cmp(&b.origin.x))
    });
    let labels = names(input, &rects, 2.0 * grid.cell, words);
    rects
        .into_iter()
        .zip(labels)
        .map(|(rect, label)| ViewCluster {
            rect,
            label,
            confidence: 0.5,
        })
        .collect()
}

/// The view name printed at each view: a name text goes to the nearest view within `reach`.
fn names(input: &LayoutInput<'_>, rects: &[Rect], reach: f64, words: &LayoutWords) -> Vec<String> {
    let mut labels = vec![String::new(); rects.len()];
    for run in input.runs {
        let Some(name) = words.view_name(&run.text) else {
            continue;
        };
        let c = run.bbox.center();
        let distance = |r: &Rect| {
            let dx = (r.origin.x - c.x).max(c.x - right(r)).max(0.0);
            let dy = (r.origin.y - c.y).max(c.y - bottom(r)).max(0.0);
            dx.hypot(dy)
        };
        let nearest = rects
            .iter()
            .enumerate()
            .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)));
        if let Some((at, rect)) = nearest
            && distance(rect) <= reach
            && labels[at].is_empty()
        {
            labels[at] = name;
        }
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::lines::tests::seg;
    use crate::layout::zones::tests::run;
    use dimo_core::Size;
    use dimo_core::sheet::SheetKind;
    use dimo_pdf::{LineSegment, TextRun, VectorPaths};

    const REFERENCE: Rect = Rect::new(20.0, 20.0, 760.0, 560.0);

    /// A part outline with two inner lines and a hole: 8 lines and a curve.
    fn part(x: f64, y: f64, w: f64, h: f64) -> (Vec<LineSegment>, Rect) {
        let lines = vec![
            seg(x, y, x + w, y),
            seg(x + w, y, x + w, y + h),
            seg(x + w, y + h, x, y + h),
            seg(x, y + h, x, y),
            seg(x + 10.0, y + 10.0, x + w - 10.0, y + 10.0),
            seg(x + 10.0, y + 10.0, x + 10.0, y + h - 10.0),
            seg(x, y, x + 10.0, y + 10.0),
            seg(x + w, y, x + w - 10.0, y + 10.0),
        ];
        (
            lines,
            Rect::new(x + w / 2.0 - 5.0, y + h / 2.0 - 5.0, 10.0, 10.0),
        )
    }

    fn detect_in(paths: &VectorPaths, runs: &[TextRun], excluded: &[Rect]) -> Vec<ViewCluster> {
        let input = LayoutInput {
            size: Size {
                width: 800.0,
                height: 600.0,
            },
            kind: SheetKind::VectorText,
            runs,
            paths,
        };
        detect(&input, None, REFERENCE, excluded, &LayoutWords::shipped())
    }

    #[test]
    fn separate_parts_are_separate_views_with_their_names() {
        let (mut segments, hole_a) = part(100.0, 100.0, 200.0, 120.0);
        let (more, hole_b) = part(450.0, 100.0, 150.0, 120.0);
        segments.extend(more);
        // A dimension line under the first part belongs to it.
        segments.push(seg(100.0, 235.0, 300.0, 235.0));
        // A lone line elsewhere is no view.
        segments.push(seg(100.0, 500.0, 160.0, 500.0));
        let paths = VectorPaths {
            segments,
            curves: vec![hole_a, hole_b],
            ..VectorPaths::default()
        };
        let runs = vec![run("SECTION A-A", 525.0, 232.0, 6.0)];
        let views = detect_in(&paths, &runs, &[]);
        assert_eq!(views.len(), 2, "{views:#?}");
        assert_eq!(views[0].rect, Rect::new(100.0, 100.0, 200.0, 135.0));
        assert_eq!(views[0].label, "");
        assert_eq!(views[1].rect, Rect::new(450.0, 100.0, 150.0, 120.0));
        assert_eq!(views[1].label, "SECTION A-A");
    }

    #[test]
    fn excluded_regions_and_whole_sheet_clusters_give_no_views() {
        let (segments, hole) = part(100.0, 100.0, 200.0, 120.0);
        let paths = VectorPaths {
            segments,
            curves: vec![hole],
            ..VectorPaths::default()
        };
        assert_eq!(detect_in(&paths, &[], &[]).len(), 1);
        let block = Rect::new(90.0, 90.0, 220.0, 140.0);
        assert_eq!(detect_in(&paths, &[], &[block]), vec![]);

        // Geometry all over the drawing area does not separate.
        let (segments, hole) = part(30.0, 30.0, 740.0, 540.0);
        let paths = VectorPaths {
            segments,
            curves: vec![hole],
            ..VectorPaths::default()
        };
        assert_eq!(detect_in(&paths, &[], &[]), vec![]);
        assert_eq!(detect_in(&VectorPaths::default(), &[], &[]), vec![]);
    }
}
