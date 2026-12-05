//! Drawing frame and zone grid (FR-DOC-06, spec 08 stage 3).
//!
//! # Frame
//!
//! The frame is a rectangle of four long lines that meet at their corners and span at least
//! [`FRAME_MIN_SHARE`] of the sheet in both directions. Formats with a border and an inner
//! frame give two nested rectangles: the outer one and the innermost one near it.
//!
//! # Zone grid
//!
//! Zone labels are single letters or small numbers printed in the margin outside the inner
//! frame (or near the sheet edge when no frame was found). The labels of one side must form a
//! sequence (letters or numbers, counting up or down by one; letters may skip `I` and `O` as
//! ISO 5457 does) at an even pitch. The pitch gives the rectangle the zones divide: the labels
//! sit in the middle of their zone, so the grid reaches half a pitch beyond the first and last
//! label. That rectangle is snapped to the sheet or the frame when it is close to one of them,
//! because drawing formats divide one or the other.
//!
//! A grid is returned only when columns and rows are both found, and the two sides of an axis
//! do not contradict each other. Grids with unequal zones (shortened end zones) do not fit the
//! even pitch and give no grid: the project's zone grid has equal zones only.

use dimo_core::Rect;
use dimo_core::sheet::ZoneGrid;
use dimo_pdf::TextRun;

use super::lines::{AxisLines, Line};
use super::{DetectedFrame, DetectedZoneGrid, bottom, right};

/// A frame spans at least this share of the sheet width and height.
pub(crate) const FRAME_MIN_SHARE: f64 = 0.7;
/// Frame lines meet at a corner within this distance.
const CORNER_TOLERANCE: f64 = 2.5;
/// An inner frame lies within this share of the shorter sheet side from the outer one.
const NESTED_MAX_GAP: f64 = 0.12;
/// Without a frame, zone labels are looked for within this share of the shorter sheet side
/// from the sheet edge. With a frame, labels may be this far outside it.
const MARGIN_SHARE: f64 = 0.08;
/// A label may be off its place on the even grid by this share of the pitch.
const PITCH_TOLERANCE: f64 = 0.12;
/// The grid rectangle is snapped to the sheet or frame if both ends are within this share of
/// the pitch.
const SNAP_TOLERANCE: f64 = 0.2;
/// Most long lines per direction looked at for the frame.
const MAX_FRAME_LINES: usize = 24;

/// Finds the drawing frame among the long lines.
pub(crate) fn detect_frame(lines: &AxisLines, sheet: Rect) -> Option<DetectedFrame> {
    let long = |all: &[Line], side: f64| -> Vec<Line> {
        let mut out: Vec<Line> = all
            .iter()
            .copied()
            .filter(|l| l.length() >= FRAME_MIN_SHARE * side)
            .collect();
        out.sort_by(|a, b| b.length().total_cmp(&a.length()));
        out.truncate(MAX_FRAME_LINES);
        out.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        out
    };
    let h = long(&lines.h, sheet.size.width);
    let v = long(&lines.v, sheet.size.height);
    let meet = |a: f64, b: f64| (a - b).abs() <= CORNER_TOLERANCE;
    let mut rects: Vec<Rect> = Vec::new();
    for (ti, top) in h.iter().enumerate() {
        for bot in &h[ti + 1..] {
            for (li, left) in v.iter().enumerate() {
                for rgt in &v[li + 1..] {
                    let closed = meet(top.lo, left.pos)
                        && meet(top.hi, rgt.pos)
                        && meet(bot.lo, left.pos)
                        && meet(bot.hi, rgt.pos)
                        && meet(left.lo, top.pos)
                        && meet(left.hi, bot.pos)
                        && meet(rgt.lo, top.pos)
                        && meet(rgt.hi, bot.pos);
                    if closed {
                        rects.push(Rect::new(
                            left.pos,
                            top.pos,
                            rgt.pos - left.pos,
                            bot.pos - top.pos,
                        ));
                    }
                }
            }
        }
    }
    let area = |r: &Rect| r.size.width * r.size.height;
    let outer = *rects.iter().max_by(|a, b| area(a).total_cmp(&area(b)))?;
    let gap = NESTED_MAX_GAP * sheet.size.width.min(sheet.size.height);
    let near = |r: &Rect| {
        r.origin.x - outer.origin.x <= gap
            && r.origin.y - outer.origin.y <= gap
            && right(&outer) - right(r) <= gap
            && bottom(&outer) - bottom(r) <= gap
    };
    let inner = rects
        .iter()
        .filter(|r| near(r))
        .min_by(|a, b| area(a).total_cmp(&area(b)))
        .copied()
        .unwrap_or(outer);
    Some(DetectedFrame {
        outer,
        inner,
        confidence: 0.9,
    })
}

/// A zone label: a number or a letter (0 is `A`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    Number(u32),
    Letter(u8),
}

/// Reads a zone label: one upper case letter, or a number from 1 to 99 without leading zero.
fn label(text: &str) -> Option<Label> {
    let text = text.trim();
    let mut chars = text.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some(c), None, None) if c.is_ascii_uppercase() => Some(Label::Letter(c as u8 - b'A')),
        (Some(a), b, None)
            if a.is_ascii_digit() && a != '0' && b.is_none_or(|b| b.is_ascii_digit()) =>
        {
            text.parse().ok().map(Label::Number)
        }
        _ => None,
    }
}

/// Whether `b` follows `a` in a sequence going in direction `step` (+1 or -1).
fn follows(a: Label, b: Label, step: i32) -> bool {
    match (a, b) {
        (Label::Number(a), Label::Number(b)) => i64::from(b) - i64::from(a) == i64::from(step),
        (Label::Letter(a), Label::Letter(b)) => {
            let (lo, hi) = if step > 0 { (a, b) } else { (b, a) };
            // Only `I` and `O` may be left out between two neighbours.
            lo < hi && (lo + 1..hi).all(|skipped| skipped == b'I' - b'A' || skipped == b'O' - b'A')
        }
        _ => false,
    }
}

/// A label candidate on one side of the frame.
#[derive(Debug, Clone)]
struct Candidate {
    /// Position along the side.
    along: f64,
    /// Position across the side.
    across: f64,
    /// Text height.
    height: f64,
    label: Label,
    text: String,
    bbox: Rect,
}

/// The label sequence of one side.
#[derive(Debug, Clone, PartialEq)]
struct Side {
    labels: Vec<String>,
    /// Centre of the first label along the side.
    first: f64,
    /// Distance between neighbouring label centres.
    pitch: f64,
    boxes: Vec<Rect>,
}

/// The sequence the candidates of one side form, if they form one.
fn side(mut candidates: Vec<Candidate>) -> Option<Side> {
    if candidates.len() < 2 {
        return None;
    }
    // Labels of one side sit on one line: drop texts off the median position across the side.
    let mut across: Vec<f64> = candidates.iter().map(|c| c.across).collect();
    across.sort_by(f64::total_cmp);
    let median = across[across.len() / 2];
    candidates.retain(|c| (c.across - median).abs() <= c.height.max(4.0));
    candidates.sort_by(|a, b| a.along.total_cmp(&b.along));
    let n = candidates.len();
    if !(2..=ZoneGrid::MAX_DIVISIONS).contains(&n) {
        return None;
    }
    let sequence = |step: i32| {
        candidates
            .windows(2)
            .all(|pair| follows(pair[0].label, pair[1].label, step))
    };
    if !sequence(1) && !sequence(-1) {
        return None;
    }
    let first = candidates[0].along;
    // The count is at most 100, exact as a float.
    #[allow(clippy::cast_precision_loss)]
    let pitch = (candidates[n - 1].along - first) / (n - 1) as f64;
    if pitch <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let even = candidates
        .iter()
        .enumerate()
        .all(|(i, c)| (c.along - (first + i as f64 * pitch)).abs() <= PITCH_TOLERANCE * pitch);
    even.then(|| Side {
        labels: candidates.iter().map(|c| c.text.clone()).collect(),
        first,
        pitch,
        boxes: candidates.iter().map(|c| c.bbox).collect(),
    })
}

/// One axis of the grid: labels, the range the zones divide, and how sure that is.
#[derive(Debug, Clone, PartialEq)]
struct Axis {
    labels: Vec<String>,
    lo: f64,
    hi: f64,
    confidence: f64,
    boxes: Vec<Rect>,
}

/// Combines the two sides of an axis. `ranges` are the ranges the grid may snap to (sheet,
/// frames), `limit` the sheet range.
fn axis(
    a: Option<Side>,
    b: Option<Side>,
    ranges: &[(f64, f64)],
    limit: (f64, f64),
) -> Option<Axis> {
    let (side, mut confidence, mut boxes) = match (a, b) {
        (Some(a), Some(b)) => {
            let agree = a.labels == b.labels
                && (a.first - b.first).abs() <= PITCH_TOLERANCE * a.pitch
                && (a.pitch - b.pitch).abs() <= 0.05 * a.pitch;
            if !agree {
                return None;
            }
            let boxes = b.boxes.clone();
            (a, 0.95, boxes)
        }
        (Some(one), None) | (None, Some(one)) => (one, 0.8, Vec::new()),
        (None, None) => return None,
    };
    boxes.extend(side.boxes.iter().copied());
    // The count is at most 100, exact as a float.
    #[allow(clippy::cast_precision_loss)]
    let count = side.labels.len() as f64;
    let lo = side.first - side.pitch / 2.0;
    let hi = lo + count * side.pitch;
    let off = |range: &(f64, f64)| (range.0 - lo).abs().max((range.1 - hi).abs());
    let snapped = ranges
        .iter()
        .filter(|range| off(range) <= SNAP_TOLERANCE * side.pitch)
        .min_by(|x, y| off(x).total_cmp(&off(y)));
    let (lo, hi) = if let Some(range) = snapped {
        *range
    } else {
        // Not on the sheet or a frame: keep the fitted range if it lies on the sheet.
        let slack = SNAP_TOLERANCE * side.pitch;
        if lo < limit.0 - slack || hi > limit.1 + slack {
            return None;
        }
        confidence *= 0.75;
        (lo.max(limit.0), hi.min(limit.1))
    };
    Some(Axis {
        labels: side.labels,
        lo,
        hi,
        confidence,
        boxes,
    })
}

/// Reads the zone grid from the labels in the margin of the sheet.
pub(crate) fn detect_zone_grid(
    runs: &[TextRun],
    sheet: Rect,
    frame: Option<&DetectedFrame>,
) -> Option<DetectedZoneGrid> {
    let margin = MARGIN_SHARE * sheet.size.width.min(sheet.size.height);
    // The area labels are outside of: the inner frame, or the sheet without its margin.
    let inside = frame.map_or(
        Rect::new(
            margin,
            margin,
            sheet.size.width - 2.0 * margin,
            sheet.size.height - 2.0 * margin,
        ),
        |f| f.inner,
    );
    let (mut top, mut bot, mut left, mut rgt) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for run in runs {
        let Some(label) = label(&run.text) else {
            continue;
        };
        let c = run.bbox.center();
        let in_x = c.x >= inside.origin.x && c.x <= right(&inside);
        let in_y = c.y >= inside.origin.y && c.y <= bottom(&inside);
        let candidate = |along: f64, across: f64| Candidate {
            along,
            across,
            height: run.font_size,
            label,
            text: run.text.trim().to_owned(),
            bbox: run.bbox,
        };
        if in_x && c.y < inside.origin.y && c.y >= inside.origin.y - margin {
            top.push(candidate(c.x, c.y));
        } else if in_x && c.y > bottom(&inside) && c.y <= bottom(&inside) + margin {
            bot.push(candidate(c.x, c.y));
        } else if in_y && c.x < inside.origin.x && c.x >= inside.origin.x - margin {
            left.push(candidate(c.y, c.x));
        } else if in_y && c.x > right(&inside) && c.x <= right(&inside) + margin {
            rgt.push(candidate(c.y, c.x));
        }
    }
    let x_range = |r: &Rect| (r.origin.x, right(r));
    let y_range = |r: &Rect| (r.origin.y, bottom(r));
    let mut rects = vec![sheet];
    if let Some(f) = frame {
        rects.push(f.inner);
        rects.push(f.outer);
    }
    let x_ranges: Vec<(f64, f64)> = rects.iter().map(x_range).collect();
    let y_ranges: Vec<(f64, f64)> = rects.iter().map(y_range).collect();
    let columns = axis(side(top), side(bot), &x_ranges, x_range(&sheet))?;
    let rows = axis(side(left), side(rgt), &y_ranges, y_range(&sheet))?;
    let grid = ZoneGrid {
        frame: Rect::new(
            columns.lo,
            rows.lo,
            columns.hi - columns.lo,
            rows.hi - rows.lo,
        ),
        column_labels: columns.labels,
        row_labels: rows.labels,
    };
    if grid.validate().is_err() {
        return None;
    }
    let mut confidence = columns.confidence.min(rows.confidence);
    if frame.is_none() {
        confidence *= 0.85;
    }
    let mut label_regions = columns.boxes;
    label_regions.extend(rows.boxes);
    Some(DetectedZoneGrid {
        grid,
        confidence,
        label_regions,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::layout::lines::tests::seg;

    pub(crate) fn run(text: &str, cx: f64, cy: f64, size: f64) -> TextRun {
        // Width from a rough advance of 0.6 em per character.
        #[allow(clippy::cast_precision_loss)]
        let width = 0.6 * size * text.chars().count() as f64;
        TextRun {
            text: text.to_owned(),
            bbox: Rect::new(cx - width / 2.0, cy - size / 2.0, width, size),
            rotation: 0.0,
            font_name: "Test".to_owned(),
            font_size: size,
        }
    }

    const SHEET: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);

    fn frame_segments(r: Rect) -> Vec<dimo_pdf::LineSegment> {
        let (x0, y0, x1, y1) = (r.origin.x, r.origin.y, right(&r), bottom(&r));
        vec![
            seg(x0, y0, x1, y0),
            seg(x1, y0, x1, y1),
            seg(x1, y1, x0, y1),
            seg(x0, y1, x0, y0),
        ]
    }

    /// Labels along the top and bottom (columns) and left and right (rows) of `divided`,
    /// printed at `offset` outside `frame`.
    fn labels(
        divided: Rect,
        frame: Rect,
        columns: &[&str],
        rows: &[&str],
        offset: f64,
    ) -> Vec<TextRun> {
        let mut out = Vec::new();
        #[allow(clippy::cast_precision_loss)]
        for (i, text) in columns.iter().enumerate() {
            let x = divided.origin.x + (i as f64 + 0.5) * divided.size.width / columns.len() as f64;
            out.push(run(text, x, frame.origin.y - offset, 8.0));
            out.push(run(text, x, bottom(&frame) + offset, 8.0));
        }
        #[allow(clippy::cast_precision_loss)]
        for (i, text) in rows.iter().enumerate() {
            let y = divided.origin.y + (i as f64 + 0.5) * divided.size.height / rows.len() as f64;
            out.push(run(text, frame.origin.x - offset, y, 8.0));
            out.push(run(text, right(&frame) + offset, y, 8.0));
        }
        out
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn single_frame_is_found() {
        let rect = Rect::new(20.0, 20.0, 760.0, 560.0);
        let mut segments = frame_segments(rect);
        // A long line of a view does not make a frame.
        segments.push(seg(100.0, 300.0, 700.0, 300.0));
        let frame = detect_frame(&AxisLines::of(&segments), SHEET).unwrap();
        assert_eq!(frame.outer, rect);
        assert_eq!(frame.inner, rect);
    }

    #[test]
    fn nested_frames_give_outer_and_inner() {
        let outer = Rect::new(10.0, 10.0, 780.0, 580.0);
        let inner = Rect::new(25.0, 25.0, 750.0, 550.0);
        // A large rectangular part far inside is not the inner frame.
        let part = Rect::new(110.0, 90.0, 600.0, 440.0);
        let mut segments = frame_segments(outer);
        segments.extend(frame_segments(inner));
        segments.extend(frame_segments(part));
        let frame = detect_frame(&AxisLines::of(&segments), SHEET).unwrap();
        assert_eq!(frame.outer, outer);
        assert_eq!(frame.inner, inner);
    }

    #[test]
    fn no_frame_without_four_meeting_lines() {
        let rect = Rect::new(20.0, 20.0, 760.0, 560.0);
        let mut segments = frame_segments(rect);
        segments.pop();
        assert_eq!(detect_frame(&AxisLines::of(&segments), SHEET), None);
        // A small rectangle is a part, not a frame.
        let small = frame_segments(Rect::new(100.0, 100.0, 300.0, 200.0));
        assert_eq!(detect_frame(&AxisLines::of(&small), SHEET), None);
    }

    #[test]
    fn grid_between_two_frames_divides_the_inner_frame() {
        let outer = Rect::new(10.0, 10.0, 780.0, 580.0);
        let inner = Rect::new(25.0, 25.0, 750.0, 550.0);
        let frame = DetectedFrame {
            outer,
            inner,
            confidence: 0.9,
        };
        let runs = labels(
            inner,
            inner,
            &["1", "2", "3", "4", "5", "6"],
            &["A", "B", "C", "D"],
            7.5,
        );
        let found = detect_zone_grid(&runs, SHEET, Some(&frame)).unwrap();
        assert_eq!(found.grid.frame, inner);
        assert_eq!(
            found.grid.column_labels,
            strings(&["1", "2", "3", "4", "5", "6"])
        );
        assert_eq!(found.grid.row_labels, strings(&["A", "B", "C", "D"]));
        assert!(found.confidence > 0.9);
        assert_eq!(found.label_regions.len(), 20);
    }

    #[test]
    fn grid_counted_from_the_far_end_divides_the_sheet() {
        // Like the corpus drawing: one frame, labels in the margin, zones divide the sheet,
        // numbers from the right and letters from the bottom.
        let rect = Rect::new(22.0, 22.0, 756.0, 556.0);
        let frame = DetectedFrame {
            outer: rect,
            inner: rect,
            confidence: 0.9,
        };
        let runs = labels(
            SHEET,
            rect,
            &["4", "3", "2", "1"],
            &["D", "C", "B", "A"],
            11.0,
        );
        let found = detect_zone_grid(&runs, SHEET, Some(&frame)).unwrap();
        assert_eq!(found.grid.frame, SHEET);
        assert_eq!(found.grid.column_labels, strings(&["4", "3", "2", "1"]));
        assert_eq!(found.grid.row_labels, strings(&["D", "C", "B", "A"]));
    }

    #[test]
    fn letters_may_skip_i_and_o() {
        let rect = Rect::new(20.0, 20.0, 760.0, 560.0);
        let frame = DetectedFrame {
            outer: rect,
            inner: rect,
            confidence: 0.9,
        };
        let rows = ["G", "H", "J", "K"];
        let runs = labels(rect, rect, &["1", "2"], &rows, 8.0);
        let found = detect_zone_grid(&runs, SHEET, Some(&frame)).unwrap();
        assert_eq!(found.grid.row_labels, strings(&rows));
        // `H` then `K` skips `J`: not a sequence.
        let runs = labels(rect, rect, &["1", "2"], &["G", "H", "K", "L"], 8.0);
        assert_eq!(detect_zone_grid(&runs, SHEET, Some(&frame)), None);
    }

    #[test]
    fn no_grid_when_labels_do_not_fit() {
        let rect = Rect::new(20.0, 20.0, 760.0, 560.0);
        let frame = DetectedFrame {
            outer: rect,
            inner: rect,
            confidence: 0.9,
        };
        let good = labels(rect, rect, &["1", "2", "3", "4"], &["A", "B", "C"], 8.0);
        assert!(detect_zone_grid(&good, SHEET, Some(&frame)).is_some());

        // Columns only: no grid.
        let columns_only: Vec<TextRun> = good
            .iter()
            .filter(|r| r.text.chars().all(|c| c.is_ascii_digit()))
            .cloned()
            .collect();
        assert_eq!(detect_zone_grid(&columns_only, SHEET, Some(&frame)), None);

        // Uneven pitch: the third column label is far off its place.
        let mut uneven = good.clone();
        for r in uneven.iter_mut().filter(|r| r.text == "3") {
            r.bbox.origin.x += 60.0;
        }
        assert_eq!(detect_zone_grid(&uneven, SHEET, Some(&frame)), None);

        // The two sides disagree: top says 1 to 4, bottom says 4 to 1.
        let mut disagree = good.clone();
        for r in disagree
            .iter_mut()
            .filter(|r| r.bbox.origin.y > 300.0 && r.text.chars().all(|c| c.is_ascii_digit()))
        {
            let n: u32 = r.text.parse().unwrap();
            r.text = (5 - n).to_string();
        }
        assert_eq!(detect_zone_grid(&disagree, SHEET, Some(&frame)), None);

        // Dimension values inside the frame are not labels.
        let inside = vec![run("5", 400.0, 300.0, 8.0), run("6", 450.0, 300.0, 8.0)];
        assert_eq!(detect_zone_grid(&inside, SHEET, Some(&frame)), None);
    }

    #[test]
    fn one_side_per_axis_is_enough_but_less_sure() {
        let rect = Rect::new(20.0, 20.0, 760.0, 560.0);
        let frame = DetectedFrame {
            outer: rect,
            inner: rect,
            confidence: 0.9,
        };
        let all = labels(rect, rect, &["1", "2", "3", "4"], &["A", "B", "C"], 8.0);
        let two_sided = detect_zone_grid(&all, SHEET, Some(&frame)).unwrap();
        // Keep the top and the left side only.
        let one: Vec<TextRun> = all
            .iter()
            .filter(|r| r.bbox.origin.y < 20.0 || r.bbox.origin.x < 20.0)
            .cloned()
            .collect();
        let one_sided = detect_zone_grid(&one, SHEET, Some(&frame)).unwrap();
        assert_eq!(one_sided.grid, two_sided.grid);
        assert!(one_sided.confidence < two_sided.confidence);
    }

    #[test]
    fn grid_without_a_frame_uses_the_sheet_margin() {
        let runs = labels(
            SHEET,
            Rect::new(30.0, 30.0, 740.0, 540.0),
            &["1", "2", "3", "4"],
            &["A", "B"],
            15.0,
        );
        let found = detect_zone_grid(&runs, SHEET, None).unwrap();
        assert_eq!(found.grid.frame, SHEET);
        assert!(found.confidence < 0.9);
    }
}
