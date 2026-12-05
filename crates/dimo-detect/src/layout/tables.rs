//! Ruled tables outside the title block (spec 08 stage 3): revision tables and others.
//!
//! Only the region is found, so that dimension detection can skip it; the content is not read
//! here. A group of connected ruled lines is a table when
//!
//! - lines span it on all four sides (a side on the drawing frame counts as spanned),
//! - spanning lines divide it into at least two cells,
//! - at least half of the cells hold text,
//! - and no curve or slanted line lies in it (that would be part geometry).
//!
//! A rectangular part with dimensions around it does not pass: its texts are outside or its
//! cells are empty.

use dimo_core::Rect;

use super::lines::{AxisLines, Component, Line, TOUCH};
use super::words::LayoutWords;
use super::{LayoutInput, TableKind, TableRegion, bottom, contains, holds_center, right};

/// A table side on the frame is closed by the frame within this distance.
const FRAME_REACH: f64 = 4.0;
/// A line spans the table if it covers this share of its width or height.
const SPAN_SHARE: f64 = 0.9;
/// A table covers at most this share of the drawing area.
const MAX_AREA_SHARE: f64 = 0.5;
/// Smallest table side.
const MIN_SIDE: f64 = 8.0;
/// Most tables reported for one sheet.
const MAX_TABLES: usize = 32;

/// Finds the ruled tables among the line components.
pub(crate) fn detect(
    input: &LayoutInput<'_>,
    ruled: &AxisLines,
    components: &[Component],
    title_block: Option<usize>,
    reference: Rect,
    words: &LayoutWords,
) -> Vec<TableRegion> {
    let area = reference.size.width * reference.size.height;
    let mut marks: Option<Vec<(f64, f64)>> = None;
    let mut tables = Vec::new();
    for (index, component) in components.iter().enumerate() {
        if Some(index) == title_block || tables.len() >= MAX_TABLES {
            continue;
        }
        let b = component.bounds;
        if b.size.width < MIN_SIDE
            || b.size.height < MIN_SIDE
            || b.size.width * b.size.height > MAX_AREA_SHARE * area
        {
            continue;
        }
        let rows = spanning(
            component.h.iter().map(|&i| ruled.h[i]),
            (b.origin.y, bottom(&b)),
            b.size.width,
            (reference.origin.y, bottom(&reference)),
        );
        let columns = spanning(
            component.v.iter().map(|&i| ruled.v[i]),
            (b.origin.x, right(&b)),
            b.size.height,
            (reference.origin.x, right(&reference)),
        );
        let (Some(rows), Some(columns)) = (rows, columns) else {
            continue;
        };
        let cells = (rows.len() - 1) * (columns.len() - 1);
        if cells < 2 {
            continue;
        }
        // Cells with text.
        let mut filled = std::collections::BTreeSet::new();
        let mut revision = false;
        for run in input.runs.iter().filter(|run| holds_center(&b, &run.bbox)) {
            let c = run.bbox.center();
            let row = rows.partition_point(|&y| y <= c.y);
            let column = columns.partition_point(|&x| x <= c.x);
            filled.insert((row, column));
            revision |= words.is_revision_header(&run.text);
        }
        if filled.len() < 2 || filled.len() * 2 < cells {
            continue;
        }
        // Part geometry inside: curves and slanted lines. Collected once, when first needed.
        let marks = marks.get_or_insert_with(|| geometry_marks(input));
        if marks.iter().any(|&(x, y)| contains(&b, x, y, -TOUCH)) {
            continue;
        }
        tables.push(TableRegion {
            region: b,
            kind: if revision {
                TableKind::Revision
            } else {
                TableKind::Other
            },
            rows: u32::try_from(rows.len() - 1).unwrap_or(u32::MAX),
            columns: u32::try_from(columns.len() - 1).unwrap_or(u32::MAX),
            confidence: if revision { 0.8 } else { 0.7 },
        });
    }
    tables
}

/// The positions of the lines that span the table across (`across` is the table's extent in
/// the direction of the lines), sorted, if the first and last close the table's `range`. A
/// side on the `frame` range counts as closed.
fn spanning(
    lines: impl Iterator<Item = Line>,
    range: (f64, f64),
    across: f64,
    frame: (f64, f64),
) -> Option<Vec<f64>> {
    let mut positions: Vec<f64> = lines
        .filter(|line| line.length() >= SPAN_SHARE * across)
        .map(|line| line.pos)
        .collect();
    if (range.0 - frame.0).abs() <= FRAME_REACH {
        positions.push(range.0);
    }
    if (range.1 - frame.1).abs() <= FRAME_REACH {
        positions.push(range.1);
    }
    positions.sort_by(f64::total_cmp);
    positions.dedup_by(|a, b| (*a - *b).abs() <= TOUCH);
    let closed = positions.len() >= 2
        && (positions[0] - range.0).abs() <= TOUCH
        && (positions[positions.len() - 1] - range.1).abs() <= TOUCH;
    closed.then_some(positions)
}

/// Points that mark part geometry: the centres of curves and the midpoints of slanted lines.
fn geometry_marks(input: &LayoutInput<'_>) -> Vec<(f64, f64)> {
    let mut marks: Vec<(f64, f64)> = input
        .paths
        .curves
        .iter()
        .map(|curve| {
            let c = curve.center();
            (c.x, c.y)
        })
        .collect();
    marks.extend(input.paths.segments.iter().filter_map(|s| {
        let (dx, dy) = ((s.to.x - s.from.x).abs(), (s.to.y - s.from.y).abs());
        (dx > 1.0 && dy > 1.0).then(|| {
            (
                f64::midpoint(s.from.x, s.to.x),
                f64::midpoint(s.from.y, s.to.y),
            )
        })
    }));
    marks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::lines::components;
    use crate::layout::lines::tests::seg;
    use crate::layout::zones::tests::run;
    use dimo_core::Size;
    use dimo_core::sheet::SheetKind;
    use dimo_pdf::{LineSegment, TextRun, VectorPaths};

    const REFERENCE: Rect = Rect::new(20.0, 20.0, 760.0, 560.0);

    fn detect_in(runs: &[TextRun], paths: &VectorPaths) -> Vec<TableRegion> {
        let ruled = AxisLines::of(&paths.segments);
        let found = components(&ruled);
        let input = LayoutInput {
            size: Size {
                width: 800.0,
                height: 600.0,
            },
            kind: SheetKind::VectorText,
            runs,
            paths,
        };
        detect(
            &input,
            &ruled,
            &found,
            None,
            REFERENCE,
            &LayoutWords::shipped(),
        )
    }

    /// A grid of `columns` by `rows` cells of 60 by 12 at `(x, y)`.
    fn grid(x: f64, y: f64, columns: u32, rows: u32) -> Vec<LineSegment> {
        let (w, h) = (60.0 * f64::from(columns), 12.0 * f64::from(rows));
        let mut out = Vec::new();
        for i in 0..=rows {
            let line_y = y + 12.0 * f64::from(i);
            out.push(seg(x, line_y, x + w, line_y));
        }
        for i in 0..=columns {
            let line_x = x + 60.0 * f64::from(i);
            out.push(seg(line_x, y, line_x, y + h));
        }
        out
    }

    fn paths(segments: Vec<LineSegment>) -> VectorPaths {
        VectorPaths {
            segments,
            ..VectorPaths::default()
        }
    }

    #[test]
    fn revision_table_is_found_by_its_header() {
        let runs = vec![
            run("REV", 130.0, 106.0, 4.0),
            run("DESCRIPTION", 190.0, 106.0, 4.0),
            run("DATE", 250.0, 106.0, 4.0),
            run("A", 130.0, 118.0, 4.0),
            run("FIRST ISSUE", 190.0, 118.0, 4.0),
        ];
        let tables = detect_in(&runs, &paths(grid(100.0, 100.0, 3, 2)));
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].region, Rect::new(100.0, 100.0, 180.0, 24.0));
        assert_eq!(tables[0].kind, TableKind::Revision);
        assert_eq!((tables[0].rows, tables[0].columns), (2, 3));
    }

    #[test]
    fn table_on_the_frame_is_closed_by_the_frame() {
        // In the upper right corner of the frame; its top and right edges are the frame
        // lines, which are not part of the ruled lines.
        let segments = vec![
            seg(600.0, 32.0, 780.0, 32.0),
            seg(600.0, 44.0, 780.0, 44.0),
            seg(600.0, 20.0, 600.0, 44.0),
            seg(690.0, 20.0, 690.0, 44.0),
        ];
        let runs = vec![
            run("X", 640.0, 26.0, 4.0),
            run("12.5", 730.0, 26.0, 4.0),
            run("Y", 640.0, 38.0, 4.0),
            run("8", 730.0, 38.0, 4.0),
        ];
        let tables = detect_in(&runs, &paths(segments));
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].kind, TableKind::Other);
        assert_eq!((tables[0].rows, tables[0].columns), (2, 2));
    }

    #[test]
    fn part_geometry_is_not_a_table() {
        // A plate with a step line and dimension texts around it: cells without text.
        let plate = grid(100.0, 100.0, 2, 1);
        let around = vec![run("120", 160.0, 90.0, 5.0), run("12", 90.0, 106.0, 5.0)];
        assert_eq!(detect_in(&around, &paths(plate.clone())), vec![]);

        // The same with texts inside, but a hole in it.
        let inside = vec![run("A", 130.0, 106.0, 4.0), run("B", 190.0, 106.0, 4.0)];
        assert_eq!(detect_in(&inside, &paths(plate.clone())).len(), 1);
        let with_hole = VectorPaths {
            segments: plate.clone(),
            curves: vec![Rect::new(125.0, 102.0, 8.0, 8.0)],
            ..VectorPaths::default()
        };
        assert_eq!(detect_in(&inside, &with_hole), vec![]);

        // Or a slanted edge.
        let mut chamfered = plate;
        chamfered.push(seg(110.0, 101.0, 118.0, 111.0));
        assert_eq!(detect_in(&inside, &paths(chamfered)), vec![]);

        // A single box with two texts has one cell only.
        assert_eq!(detect_in(&inside, &paths(grid(100.0, 100.0, 1, 1))), vec![]);
    }
}
