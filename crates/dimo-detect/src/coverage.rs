//! Coverage view (FR-REV-05, spec 08 stage 10): drawing text that no characteristic, pending
//! proposal or ignored region covers, so a note on the last sheet is not missed.
//!
//! # What counts
//!
//! - The text is the PDF text layer of the sheet, one entry per [`TextRun`] (stage 2). A sheet
//!   without a text layer (photo, scan, outlined text) has no coverage until OCR reads it.
//! - A run is **covered** when at least half of it lies inside a region that is handled: the
//!   source region of a characteristic, the source region of an open pending proposal (it waits
//!   in the review queue, so the text is not forgotten), or an ignored region of the sheet. A
//!   rejected proposal does not cover its text: rejected means "not this characteristic", not
//!   "needs none", so the text shows until it is ignored (spec 08 stage 10). "Half" is
//!   measured on a grid of [`SAMPLES_X`] by [`SAMPLES_Y`] points over the run's box, so rotated
//!   regions and rotated text need no polygon clipping.
//! - Layout analysis (stage 3) takes out the zone labels on the drawing frame: they are never
//!   requirements. Title block text **counts**: notes and general tolerances often sit inside
//!   the title block (corpus truth c24 is such a note), so it shows as uncovered until it is
//!   ballooned or ignored. Tables count for the same reason.
//!
//! The text runs and the layout of a sheet do not depend on the project, so the caller reads
//! them once per drawing ([`read_sheet_text`]) and asks [`sheet_coverage`] after every change.

use dimo_core::{OrientedBox, Point, Project, Rect, SheetId, Size};
use dimo_pdf::{Document, PdfError, TextRun};
use serde::{Deserialize, Serialize};

use crate::layout::{LayoutInput, LayoutOptions, analyze_layout};

/// Sample points across a run, along the sheet's x axis.
pub const SAMPLES_X: usize = 5;
/// Sample points across a run, along the sheet's y axis.
pub const SAMPLES_Y: usize = 3;
/// Margin in sheet units around handled regions: a box drawn tightly around the text still
/// covers glyphs whose loose box reaches a little beyond it.
pub const REGION_MARGIN: f64 = 1.0;
/// Margin in sheet units added around a run when it becomes a region ("make characteristic",
/// "ignore"), so box select gets whole glyphs.
pub const RUN_PADDING: f64 = 1.0;

/// The text of a sheet that coverage looks at: its runs minus what layout analysis excludes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SheetText {
    /// Whether the sheet has a text layer at all.
    pub has_text: bool,
    /// The runs that count, in content order.
    pub runs: Vec<TextRun>,
}

impl SheetText {
    /// The runs of a sheet without those whose center lies in one of `excluded` (zone labels).
    pub fn new(runs: Vec<TextRun>, excluded: &[Rect]) -> Self {
        let has_text = !runs.is_empty();
        let runs = runs
            .into_iter()
            .filter(|run| {
                let c = run.bbox.center();
                !excluded.iter().any(|r| contains(r, c, 0.5))
            })
            .collect();
        Self { has_text, runs }
    }
}

/// Reads the text of sheet `page` of a PDF and takes out the zone labels found by layout
/// analysis (see the module docs).
pub fn read_sheet_text(doc: &Document, page: usize) -> Result<SheetText, PdfError> {
    let runs = doc.text_runs(page)?;
    if runs.is_empty() {
        return Ok(SheetText::default());
    }
    let paths = doc.vector_paths(page)?;
    let layout = analyze_layout(
        &LayoutInput {
            size: doc.sheet_size(page)?,
            kind: doc.analyze_sheet(page)?.kind,
            runs: &runs,
            paths: &paths,
        },
        &LayoutOptions::default(),
    );
    let zone_labels: Vec<Rect> = layout
        .zone_grid
        .map(|zones| zones.label_regions)
        .unwrap_or_default();
    Ok(SheetText::new(runs, &zone_labels))
}

/// A piece of drawing text that nothing covers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct UncoveredText {
    /// The text of the run.
    pub text: String,
    /// The run as a region in sheet space, turned with the text and padded by
    /// [`RUN_PADDING`]: what "make characteristic" reads and "ignore" stores.
    pub region: OrientedBox,
}

/// The coverage of one sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct SheetCoverage {
    /// The sheet.
    pub sheet: SheetId,
    /// Whether the sheet has a text layer. Without one nothing can be checked.
    pub has_text: bool,
    /// Text runs that count (zone labels taken out).
    pub runs: u32,
    /// Runs that nothing covers, in content order.
    pub uncovered: Vec<UncoveredText>,
}

/// Whether `p` lies in `r` grown by `margin`.
fn contains(r: &Rect, p: Point, margin: f64) -> bool {
    p.x >= r.origin.x - margin
        && p.y >= r.origin.y - margin
        && p.x <= r.origin.x + r.size.width + margin
        && p.y <= r.origin.y + r.size.height + margin
}

/// Whether `p` lies in the oriented box `b` grown by `margin`.
pub fn in_box(b: &OrientedBox, p: Point, margin: f64) -> bool {
    // The inverse of `OrientedBox::corners`: into the box's own frame.
    let (sin, cos) = (-b.angle).to_radians().sin_cos();
    let (x, y) = (p.x - b.center.x, p.y - b.center.y);
    let local_x = x * cos + y * sin;
    let local_y = -x * sin + y * cos;
    local_x.abs() <= b.size.width / 2.0 + margin && local_y.abs() <= b.size.height / 2.0 + margin
}

/// Whether at least half of the sample points of `bbox` lie in one of `regions`.
pub fn is_covered(bbox: &Rect, regions: &[OrientedBox]) -> bool {
    if regions.is_empty() {
        return false;
    }
    let mut inside = 0;
    for i in 0..SAMPLES_X {
        for j in 0..SAMPLES_Y {
            #[allow(clippy::cast_precision_loss, reason = "a handful of sample points")]
            let p = Point {
                x: bbox.origin.x + bbox.size.width * (i as f64 + 0.5) / SAMPLES_X as f64,
                y: bbox.origin.y + bbox.size.height * (j as f64 + 0.5) / SAMPLES_Y as f64,
            };
            if regions.iter().any(|r| in_box(r, p, REGION_MARGIN)) {
                inside += 1;
            }
        }
    }
    2 * inside >= SAMPLES_X * SAMPLES_Y
}

/// The regions of `sheet` that count as handled: source regions of characteristics and of
/// open pending proposals (not rejected ones), and the ignored regions of the sheet.
pub fn handled_regions(project: &Project, sheet: SheetId) -> Vec<OrientedBox> {
    let sources = project
        .characteristics
        .iter()
        .flat_map(|c| c.sources.iter())
        .filter(|s| s.sheet == sheet)
        .map(|s| s.region);
    let proposals = project
        .proposals
        .iter()
        .filter(|p| !p.rejected)
        .map(|p| &p.proposal.source)
        .filter(|s| s.sheet == sheet)
        .map(|s| s.region);
    let ignored = project
        .sheet(sheet)
        .into_iter()
        .flat_map(|s| s.ignored_regions.iter())
        .map(|r| r.region);
    sources.chain(proposals).chain(ignored).collect()
}

/// The region of a run: its box turned with the text when the text runs along a sheet axis,
/// else the axis aligned box; padded by [`RUN_PADDING`].
pub fn run_region(run: &TextRun) -> OrientedBox {
    let quarter = (run.rotation / 90.0).round();
    let along_axis = (run.rotation - quarter * 90.0).abs() < 1.0;
    let bbox = run.bbox;
    let center = bbox.center();
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a quarter turn count of an angle in [0, 360]"
    )]
    let turns = if along_axis {
        (quarter as i64).rem_euclid(4)
    } else {
        0
    };
    let (width, height) = if turns % 2 == 1 {
        (bbox.size.height, bbox.size.width)
    } else {
        (bbox.size.width, bbox.size.height)
    };
    let angle = match turns {
        1 => 90.0,
        2 => 180.0,
        3 => -90.0,
        _ => 0.0,
    };
    OrientedBox {
        center,
        size: Size {
            width: width + 2.0 * RUN_PADDING,
            height: height + 2.0 * RUN_PADDING,
        },
        angle,
    }
}

/// The coverage of `sheet` of `project` with the text of that sheet (FR-REV-05).
pub fn sheet_coverage(project: &Project, sheet: SheetId, text: &SheetText) -> SheetCoverage {
    let regions = handled_regions(project, sheet);
    let uncovered = text
        .runs
        .iter()
        .filter(|run| !is_covered(&run.bbox, &regions))
        .map(|run| UncoveredText {
            text: run.text.clone(),
            region: run_region(run),
        })
        .collect();
    SheetCoverage {
        sheet,
        has_text: text.has_text,
        runs: u32::try_from(text.runs.len()).unwrap_or(u32::MAX),
        uncovered,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, x: f64, y: f64, w: f64, h: f64, rotation: f64) -> TextRun {
        TextRun {
            text: text.into(),
            bbox: Rect::new(x, y, w, h),
            rotation,
            font_name: String::new(),
            font_size: 3.5,
        }
    }

    fn boxed(cx: f64, cy: f64, w: f64, h: f64, angle: f64) -> OrientedBox {
        OrientedBox {
            center: Point { x: cx, y: cy },
            size: Size {
                width: w,
                height: h,
            },
            angle,
        }
    }

    #[test]
    fn half_of_a_run_inside_a_region_covers_it() {
        let text = run("Ø8 H7", 100.0, 100.0, 40.0, 10.0, 0.0);
        // Whole run.
        assert!(is_covered(
            &text.bbox,
            &[boxed(120.0, 105.0, 44.0, 12.0, 0.0)]
        ));
        // The left 60 %: three of five columns.
        assert!(is_covered(
            &text.bbox,
            &[boxed(112.0, 105.0, 24.0, 12.0, 0.0)]
        ));
        // The left 20 %: one column.
        assert!(!is_covered(
            &text.bbox,
            &[boxed(102.0, 105.0, 6.0, 12.0, 0.0)]
        ));
        // Elsewhere, or nothing.
        assert!(!is_covered(
            &text.bbox,
            &[boxed(300.0, 105.0, 40.0, 10.0, 0.0)]
        ));
        assert!(!is_covered(&text.bbox, &[]));
    }

    #[test]
    fn rotated_text_and_rotated_regions() {
        // Text read bottom to top: a tall box on the sheet.
        let tall = run("25", 200.0, 100.0, 6.0, 30.0, 90.0);
        let region = run_region(&tall);
        assert!((region.angle - 90.0).abs() < 1e-9);
        assert!((region.size.width - (30.0 + 2.0 * RUN_PADDING)).abs() < 1e-9);
        assert!((region.size.height - (6.0 + 2.0 * RUN_PADDING)).abs() < 1e-9);
        // Its own region covers it; the same box without the turn would be too flat.
        assert!(is_covered(&tall.bbox, &[region]));
        let unturned = OrientedBox {
            angle: 0.0,
            ..region
        };
        assert!(!is_covered(&tall.bbox, &[unturned]));
        // A box turned by 45 degrees around the run's center covers its middle.
        assert!(is_covered(
            &tall.bbox,
            &[boxed(203.0, 115.0, 40.0, 40.0, 45.0)]
        ));
        // Text at 270 degrees gets -90, upside down text 180.
        assert!((run_region(&run("x", 0.0, 0.0, 6.0, 30.0, 270.0)).angle + 90.0).abs() < 1e-9);
        assert!((run_region(&run("x", 0.0, 0.0, 30.0, 6.0, 180.0)).angle - 180.0).abs() < 1e-9);
        // Text at 30 degrees keeps its axis aligned box.
        let slanted = run_region(&run("x", 0.0, 0.0, 30.0, 20.0, 30.0));
        assert!(slanted.angle.abs() < 1e-9);
    }

    #[test]
    fn zone_labels_are_taken_out() {
        let text = SheetText::new(
            vec![
                run("A", 10.0, 10.0, 3.0, 4.0, 0.0),
                run("NOTE 1", 100.0, 100.0, 30.0, 4.0, 0.0),
            ],
            &[Rect::new(9.0, 9.0, 5.0, 6.0)],
        );
        assert!(text.has_text);
        assert_eq!(text.runs.len(), 1);
        assert_eq!(text.runs[0].text, "NOTE 1");
        let empty = SheetText::new(Vec::new(), &[]);
        assert!(!empty.has_text);
    }
}
