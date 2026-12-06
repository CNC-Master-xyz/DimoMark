//! Revision comparison (FR-RVC-01 to FR-RVC-03): what a new drawing revision does to the
//! characteristics of the current one.
//!
//! The comparison reads the text runs of both revisions (spec 08 stage 2) and builds a
//! [`RevisionPlan`] in four steps. Nothing here changes the project: [`import_command`] turns an
//! accepted plan into one batch command, one undo step (ADR 0006).
//!
//! 1. **Pairing** ([`pair_sheets`]): new sheet `i` pairs with old sheet `i`. Each pair says
//!    whether the sizes match and how similar the texts are; the user can correct the pairing.
//! 2. **Alignment** per pair: texts that occur once on both sheets are matched, and a scale and
//!    a shift are fitted to their centers (no rotation). Pairs that disagree with the majority,
//!    such as the texts of a moved view, are left out of the fit. Fewer than
//!    [`MIN_MATCHES`] matches fall back to the sheet sizes, else to the identity. A fit within
//!    rounding of the identity is the identity, so balloons of an unchanged sheet do not move.
//! 3. **Carry over** per characteristic of the current revision, through its first source
//!    region on a current sheet (or its balloon without one):
//!    - the same text in the aligned region: [`CarryOutcome::Unchanged`], balloons and region
//!      move with the alignment;
//!    - the same text elsewhere on the new sheet (found from its longest run):
//!      [`CarryOutcome::Moved`], flagged for a look;
//!    - other text in the aligned region: [`CarryOutcome::Changed`], read again with box
//!      select; number, ID and values stay until the user accepts the change or keeps the
//!      old values;
//!    - nothing: removed. The characteristic keeps its number, results and balloons on the old
//!      sheet;
//!    - no source text (a balloon placed by hand, a scan): [`CarryOutcome::PositionOnly`],
//!      moved with the alignment and flagged for a look.
//!
//!    Text matches ignore white space and the order of runs. Matches at the aligned place are
//!    found first, for every characteristic, so a moved characteristic never takes the text of
//!    one that stayed.
//! 4. **New**: text of the new revision that the old one does not have at the aligned place and
//!    no carried characteristic covers is grouped by proximity and read with box select. A
//!    parseable dimension becomes a pending proposal for the review queue (its `engines` name
//!    [`REVISION_ENGINE`], so accepting it marks the characteristic `new`); the rest is
//!    uncovered text.
//!
//! Changed regions (FR-RVC-02) are the boxes of text runs without a counterpart, joined with
//! the raster difference of `dimo_pdf::compare` that the caller passes in.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dimo_core::characteristic::{
    CharacteristicKind, CharacteristicStatus, FieldValue, Origin, RevisionState, SourceRegion,
    TextSource,
};
use dimo_core::command::{BalloonTransfer, Command};
use dimo_core::geometry::{OrientedBox, Point, Rect, Size};
use dimo_core::id::{CharId, ProposalId, RevisionId, SheetId};
use dimo_core::project::Project;
use dimo_core::proposal::{BalloonPlacement, EngineVersion, Proposal, REVISION_ENGINE};
use dimo_core::sheet::{DrawingRevision, Sheet, SheetView, ZoneGrid};
use dimo_core::{Characteristic, Unit};
use dimo_pdf::compare::{DiffOptions, SheetMap, raster_difference};
use dimo_pdf::{PdfError, RasterSource, RegionRun, RegionText};
use serde::{Deserialize, Serialize};

use crate::box_select::{BoxSelectContext, box_select};
use crate::interpret::Interpreter;

/// Fewest unique text matches that make an alignment from text.
pub const MIN_MATCHES: usize = 3;
/// A matched text farther than this from the fitted alignment, in sheet units, is not used
/// for the fit (a moved view, a changed dimension).
const INLIER_DISTANCE: f64 = 3.0;
/// Scales within this of 1 count as 1.
const SCALE_SNAP: f64 = 2e-3;
/// Shifts below this, in sheet units, count as none.
const SHIFT_SNAP: f64 = 0.3;
/// Margin around a source region when collecting the runs inside it, in sheet units.
const REGION_MARGIN: f64 = 2.0;
/// Two rotations closer than this, in degrees, are one reading direction.
const SAME_DIRECTION_DEG: f64 = 5.0;
/// Runs of new text this many em apart still form one callout.
const CLUSTER_GAP_EM: f64 = 0.6;
/// Changed regions closer than this, in sheet units, are joined.
const REGION_JOIN: f64 = 3.0;
/// Most changed regions per sheet pair.
const MAX_REGIONS: usize = 1000;
/// Sheet sizes within this share count as the same size.
const SIZE_TOLERANCE: f64 = 0.01;

/// The text of one sheet: its size and the runs of the whole sheet, as
/// `RasterSource::region_text` gives them for a box around the sheet. A sheet without text
/// (a scan) has no runs.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetText {
    /// Size of the sheet.
    pub size: Size,
    /// The runs of the sheet.
    pub runs: Vec<RegionRun>,
}

/// How the alignment of a sheet pair was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum AlignmentMethod {
    /// No shift and no scale: the default, and the fit came out as the identity.
    Identity,
    /// Fitted to texts found once on both sheets.
    TextRuns,
    /// Scaled from the sheet sizes (no usable text).
    SheetSize,
}

/// How points of the old sheet map onto the new one: `new = scale * old + (dx, dy)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Alignment {
    /// Uniform scale.
    pub scale: f64,
    /// Shift along x in sheet units.
    pub dx: f64,
    /// Shift along y in sheet units.
    pub dy: f64,
    /// How it was found.
    pub method: AlignmentMethod,
    /// Matched texts the fit used.
    pub matched: u32,
    /// Root mean square distance of the used texts from the fit, in sheet units.
    pub residual: f64,
}

impl Alignment {
    /// No shift, no scale.
    pub const IDENTITY: Self = Self {
        scale: 1.0,
        dx: 0.0,
        dy: 0.0,
        method: AlignmentMethod::Identity,
        matched: 0,
        residual: 0.0,
    };

    /// The map of the raster difference.
    pub fn map(&self) -> SheetMap {
        SheetMap {
            scale: self.scale,
            dx: self.dx,
            dy: self.dy,
        }
    }
}

/// One sheet of the new revision and the old sheet it is compared with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct SheetPairing {
    /// The new sheet.
    pub new_sheet: SheetId,
    /// Its index in the new revision.
    pub new_index: u32,
    /// The old sheet, `null` if the new sheet has no counterpart.
    pub old_sheet: Option<SheetId>,
    /// Its index in the old revision.
    pub old_index: Option<u32>,
    /// Both sheets have the same size, within 1 %.
    pub size_match: bool,
    /// Share of equal texts in permille (0 to 1000).
    pub text_similarity: u32,
    /// How the old sheet maps onto the new one.
    pub alignment: Alignment,
    /// Regions of the new sheet that differ from the old one, sorted top to bottom (FR-RVC-02).
    pub changed_regions: Vec<Rect>,
}

/// What the comparison found for a characteristic that stays on the drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CarryOutcome {
    /// Same text at the aligned place.
    Unchanged,
    /// Same text elsewhere on the sheet; the balloon moved with it. To be checked.
    Moved,
    /// No source text to compare; moved with the alignment. To be checked.
    PositionOnly,
    /// Other text at the aligned place; to be reviewed.
    Changed,
}

impl CarryOutcome {
    /// True for the outcomes that are flagged for a look.
    pub fn needs_look(self) -> bool {
        matches!(self, Self::Moved | Self::PositionOnly)
    }
}

/// A characteristic carried over to the new revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct CarriedItem {
    /// The characteristic.
    pub id: CharId,
    /// Its number, unchanged.
    pub number: String,
    /// What the comparison found.
    pub outcome: CarryOutcome,
    /// Text of the old source region, `null` without one.
    pub old_text: Option<String>,
    /// Text found on the new revision: the same as the old one, or the changed text.
    pub new_text: Option<String>,
    /// The new sheet it is on.
    pub sheet: SheetId,
    /// Balloons moved to the new sheets.
    pub balloons: Vec<BalloonTransfer>,
    /// Source regions on the new sheets.
    pub sources: Vec<SourceRegion>,
}

/// A characteristic that was not found on the new revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct RemovedItem {
    /// The characteristic.
    pub id: CharId,
    /// Its number, kept.
    pub number: String,
    /// Text of the old source region, `null` without one.
    pub old_text: Option<String>,
}

/// New text that is not a parseable dimension, left for the user (coverage, FR-REV-05).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct RevisionUncoveredText {
    /// The new sheet.
    pub sheet: SheetId,
    /// Region around the text.
    pub region: OrientedBox,
    /// The text.
    pub text: String,
}

/// How many items of each kind a plan has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct PlanCounts {
    /// Same text at the aligned place.
    pub unchanged: u32,
    /// Same text elsewhere.
    pub moved: u32,
    /// Carried by position only.
    pub position_only: u32,
    /// Other text at the same place.
    pub changed: u32,
    /// Not found.
    pub removed: u32,
    /// New dimensions proposed.
    pub new: u32,
    /// New text that is no dimension.
    pub uncovered: u32,
    /// Pending proposals on the old sheets that the import discards.
    pub discarded_proposals: u32,
}

/// What importing a new revision would do (FR-RVC-03). See the module docs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct RevisionPlan {
    /// The current revision before the import.
    pub old_revision: RevisionId,
    /// The new revision.
    pub new_revision: RevisionId,
    /// One entry per new sheet, in order.
    pub pairs: Vec<SheetPairing>,
    /// Characteristics that stay, in placement order.
    pub carried: Vec<CarriedItem>,
    /// Characteristics not found, in placement order.
    pub removed: Vec<RemovedItem>,
    /// Proposals for new dimensions, added as pending proposals.
    pub new: Vec<Proposal>,
    /// New text that is no dimension.
    pub uncovered: Vec<RevisionUncoveredText>,
    /// Pending proposals on the sheets of the old revision, discarded by the import.
    pub discarded_proposals: Vec<ProposalId>,
    /// Counts for the summary.
    pub counts: PlanCounts,
}

/// What [`plan_revision`] works on.
pub struct PlanInput<'a> {
    /// The project with its current revision.
    pub project: &'a Project,
    /// The new revision with new sheet IDs, not yet in the project.
    pub revision: &'a DrawingRevision,
    /// Text of each sheet of the current revision, in order.
    pub old_text: &'a [SheetText],
    /// Text of each sheet of the new revision, in order.
    pub new_text: &'a [SheetText],
    /// Reads changed and new callouts (the tolerance engine in the app).
    pub interpreter: &'a dyn Interpreter,
    /// Job ID stored on new proposals.
    pub job_id: Option<u32>,
}

impl Default for SheetText {
    fn default() -> Self {
        Self {
            size: Size {
                width: 0.0,
                height: 0.0,
            },
            runs: Vec::new(),
        }
    }
}

// -------------------------------------------------------------------------------------------
// Text runs

/// A run reduced to what matching needs.
#[derive(Debug, Clone)]
struct Run {
    /// Text without white space.
    key: String,
    center: Point,
    bbox: Rect,
    rotation: f64,
    font_size: f64,
}

fn runs_of(text: &SheetText) -> Vec<Run> {
    text.runs
        .iter()
        .filter_map(|r| {
            let key: String = r.run.text.chars().filter(|c| !c.is_whitespace()).collect();
            (!key.is_empty()).then(|| Run {
                key,
                center: r.run.bbox.center(),
                bbox: r.run.bbox,
                rotation: r.run.rotation,
                font_size: r.run.font_size,
            })
        })
        .collect()
}

/// Distance within which two runs with the same text are at the same place.
fn place_tolerance(font_size: f64) -> f64 {
    (0.5 * font_size).max(2.0)
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn same_direction(a: f64, b: f64) -> bool {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d) <= SAME_DIRECTION_DEG
}

/// True if `p` lies inside `region` grown by `margin` on every side.
fn contains(region: &OrientedBox, p: Point, margin: f64) -> bool {
    let (sin, cos) = region.angle.to_radians().sin_cos();
    let (dx, dy) = (p.x - region.center.x, p.y - region.center.y);
    // Counterclockwise on the sheet is clockwise in the y down frame (see `OrientedBox`).
    let u = dx * cos - dy * sin;
    let v = dx * sin + dy * cos;
    u.abs() <= region.size.width / 2.0 + margin && v.abs() <= region.size.height / 2.0 + margin
}

/// Indices of the runs with their center in `region`.
fn runs_in(runs: &[Run], region: &OrientedBox) -> Vec<usize> {
    (0..runs.len())
        .filter(|&i| contains(region, runs[i].center, REGION_MARGIN))
        .collect()
}

/// The texts of `idx`, sorted: what two regions must share to hold the same text.
fn key_of(runs: &[Run], idx: &[usize]) -> Vec<String> {
    let mut key: Vec<String> = idx.iter().map(|&i| runs[i].key.clone()).collect();
    key.sort();
    key
}

/// `region` moved by the map, then shifted by `offset`.
fn map_box(map: &SheetMap, region: &OrientedBox, offset: (f64, f64)) -> OrientedBox {
    let c = map.apply(region.center);
    OrientedBox {
        center: Point {
            x: c.x + offset.0,
            y: c.y + offset.1,
        },
        size: Size {
            width: region.size.width * map.scale,
            height: region.size.height * map.scale,
        },
        angle: region.angle,
    }
}

fn map_point(map: &SheetMap, p: Point, offset: (f64, f64)) -> Point {
    let q = map.apply(p);
    Point {
        x: q.x + offset.0,
        y: q.y + offset.1,
    }
}

// -------------------------------------------------------------------------------------------
// Reading the sources

/// The text of sheet `sheet` of `source`: the runs of a box around the whole sheet. A source
/// without text (a scan) gives none.
pub fn sheet_text(source: &dyn RasterSource, sheet: usize) -> Result<SheetText, PdfError> {
    let size = source.sheet_size(sheet)?;
    let whole = OrientedBox {
        center: Point {
            x: size.width / 2.0,
            y: size.height / 2.0,
        },
        size: Size {
            width: size.width + 2.0,
            height: size.height + 2.0,
        },
        angle: 0.0,
    };
    Ok(SheetText {
        size,
        runs: source.region_text(sheet, whole)?.runs,
    })
}

/// The raster difference of every pair with an old sheet (`dimo_pdf::compare`), in the order
/// of `pairs`; pairs without an old sheet get none. `old` and `new` are the drawings of the
/// two revisions.
pub fn raster_regions(
    old: &dyn RasterSource,
    new: &dyn RasterSource,
    pairs: &[SheetPairing],
    options: &DiffOptions,
) -> Result<Vec<Vec<Rect>>, PdfError> {
    pairs
        .iter()
        .map(|p| match p.old_index {
            Some(o) => raster_difference(
                old,
                o as usize,
                new,
                p.new_index as usize,
                p.alignment.map(),
                options,
            ),
            None => Ok(Vec::new()),
        })
        .collect()
}

// -------------------------------------------------------------------------------------------
// Pairing and alignment

/// The first old sheet index that `pairing` uses for more than one new sheet, `null` if every
/// old sheet is paired at most once. [`plan_revision`] keeps its data per old sheet, so a
/// pairing like this is refused (the app) and only the first new sheet gets the old sheet
/// ([`pair_sheets`]).
pub fn duplicate_pairing(pairing: &[Option<u32>]) -> Option<u32> {
    let mut seen = BTreeSet::new();
    pairing.iter().flatten().copied().find(|&o| !seen.insert(o))
}

/// Pairs the sheets of the new revision with those of the old one: by index, or as `pairing`
/// says (entry `i` is the old sheet index of new sheet `i`, `null` for none; missing entries
/// and indices out of range pair with nothing; an old sheet is paired once, by the first new
/// sheet that names it). Each pair gets its alignment; changed regions
/// are left empty for [`plan_revision`].
pub fn pair_sheets(
    old: &DrawingRevision,
    old_text: &[SheetText],
    new: &DrawingRevision,
    new_text: &[SheetText],
    pairing: Option<&[Option<u32>]>,
) -> Vec<SheetPairing> {
    let mut taken = BTreeSet::new();
    new.sheets
        .iter()
        .enumerate()
        .map(|(i, sheet)| {
            let old_index = match pairing {
                Some(p) => p.get(i).copied().flatten(),
                None => u32::try_from(i).ok(),
            }
            // An old sheet is paired once, by the first new sheet that names it.
            .filter(|&o| taken.insert(o));
            let old_sheet = old_index.and_then(|o| old.sheets.get(o as usize));
            let empty = SheetText::default();
            let new_t = new_text.get(i).unwrap_or(&empty);
            match old_sheet {
                Some(o) => {
                    let old_t = old_text.get(o.index as usize).unwrap_or(&empty);
                    let (old_runs, new_runs) = (runs_of(old_t), runs_of(new_t));
                    SheetPairing {
                        new_sheet: sheet.id,
                        new_index: sheet.index,
                        old_sheet: Some(o.id),
                        old_index: Some(o.index),
                        size_match: same_size(o.size, sheet.size),
                        text_similarity: similarity(&old_runs, &new_runs),
                        alignment: estimate_alignment(o.size, &old_runs, sheet.size, &new_runs),
                        changed_regions: Vec::new(),
                    }
                }
                None => SheetPairing {
                    new_sheet: sheet.id,
                    new_index: sheet.index,
                    old_sheet: None,
                    old_index: None,
                    size_match: false,
                    text_similarity: 0,
                    alignment: Alignment::IDENTITY,
                    changed_regions: Vec::new(),
                },
            }
        })
        .collect()
}

fn same_size(a: Size, b: Size) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() <= SIZE_TOLERANCE * x.max(y);
    close(a.width, b.width) && close(a.height, b.height)
}

/// Share of equal texts in permille: equal runs over all runs of the larger side.
fn similarity(old: &[Run], new: &[Run]) -> u32 {
    fn count(runs: &[Run]) -> BTreeMap<&str, u32> {
        let mut m: BTreeMap<&str, u32> = BTreeMap::new();
        for r in runs {
            *m.entry(r.key.as_str()).or_default() += 1;
        }
        m
    }
    let (a, b) = (count(old), count(new));
    let common: u32 = a
        .iter()
        .map(|(k, n)| (*n).min(b.get(k).copied().unwrap_or(0)))
        .sum();
    let total = u32::try_from(old.len().max(new.len())).unwrap_or(u32::MAX);
    if total == 0 {
        return 0;
    }
    common.saturating_mul(1000) / total
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        values[n / 2]
    } else {
        f64::midpoint(values[n / 2 - 1], values[n / 2])
    }
}

/// `n` as a float for averages; counts here stay far below 2^32.
fn count_f64(n: usize) -> f64 {
    u32::try_from(n).map_or(f64::from(u32::MAX), f64::from)
}

/// Pairs of centres of texts found exactly once on both sheets, at least two characters long.
fn unique_matches(old: &[Run], new: &[Run]) -> Vec<(Point, Point)> {
    fn unique(runs: &[Run]) -> BTreeMap<&str, Point> {
        let mut found: BTreeMap<&str, (u32, Point)> = BTreeMap::new();
        for run in runs.iter().filter(|r| r.key.chars().count() >= 2) {
            let entry = found.entry(run.key.as_str()).or_insert((0, run.center));
            entry.0 += 1;
        }
        found
            .into_iter()
            .filter(|(_, (count, _))| *count == 1)
            .map(|(key, (_, point))| (key, point))
            .collect()
    }
    let new_unique = unique(new);
    unique(old)
        .iter()
        .filter_map(|(key, p)| new_unique.get(key).map(|q| (*p, *q)))
        .collect()
}

/// A robust first fit: the median ratio of distances to a partner half the list away, then
/// the median shift.
fn rough_fit(pairs: &[(Point, Point)]) -> (f64, f64, f64) {
    let count = pairs.len();
    let mut ratios: Vec<f64> = (0..count)
        .filter_map(|i| {
            let (old_1, new_1) = pairs[i];
            let (old_2, new_2) = pairs[(i + count / 2) % count];
            let d = distance(old_1, old_2);
            (d > 20.0).then(|| distance(new_1, new_2) / d)
        })
        .collect();
    let mut scale = if ratios.is_empty() {
        1.0
    } else {
        median(&mut ratios)
    };
    if !(scale.is_finite() && scale > 0.0) {
        scale = 1.0;
    }
    let mut xs: Vec<f64> = pairs.iter().map(|(o, q)| q.x - scale * o.x).collect();
    let mut ys: Vec<f64> = pairs.iter().map(|(o, q)| q.y - scale * o.y).collect();
    (scale, median(&mut xs), median(&mut ys))
}

/// The pairs that `scale`, `dx`, `dy` maps within [`INLIER_DISTANCE`].
fn inliers(pairs: &[(Point, Point)], scale: f64, dx: f64, dy: f64) -> Vec<(Point, Point)> {
    pairs
        .iter()
        .copied()
        .filter(|(o, q)| {
            distance(
                Point {
                    x: scale * o.x + dx,
                    y: scale * o.y + dy,
                },
                *q,
            ) <= INLIER_DISTANCE
        })
        .collect()
}

/// Least squares fit of scale and shift on the inliers. A scale near 1 snaps to 1, and then
/// the shift is the median, so a few moved texts do not pull it. Small shifts snap to 0.
fn refine(used: &[(Point, Point)], start_scale: f64) -> (f64, f64, f64) {
    let k = count_f64(used.len());
    let (mox, moy) = (
        used.iter().map(|(o, _)| o.x).sum::<f64>() / k,
        used.iter().map(|(o, _)| o.y).sum::<f64>() / k,
    );
    let (mnx, mny) = (
        used.iter().map(|(_, q)| q.x).sum::<f64>() / k,
        used.iter().map(|(_, q)| q.y).sum::<f64>() / k,
    );
    let num: f64 = used
        .iter()
        .map(|(o, q)| (o.x - mox) * (q.x - mnx) + (o.y - moy) * (q.y - mny))
        .sum();
    let den: f64 = used
        .iter()
        .map(|(o, _)| (o.x - mox).powi(2) + (o.y - moy).powi(2))
        .sum();
    let mut scale = start_scale;
    if den > 0.0 && (num / den).is_finite() && num / den > 0.0 {
        scale = num / den;
    }
    let snapped = (scale - 1.0).abs() < SCALE_SNAP;
    let (mut dx, mut dy) = if snapped {
        scale = 1.0;
        let mut xs: Vec<f64> = used.iter().map(|(o, q)| q.x - o.x).collect();
        let mut ys: Vec<f64> = used.iter().map(|(o, q)| q.y - o.y).collect();
        (median(&mut xs), median(&mut ys))
    } else {
        (mnx - scale * mox, mny - scale * moy)
    };
    if dx.abs() < SHIFT_SNAP {
        dx = 0.0;
    }
    if dy.abs() < SHIFT_SNAP {
        dy = 0.0;
    }
    (scale, dx, dy)
}

/// Root mean square distance of the mapped old points to the new ones.
fn rms_residual(used: &[(Point, Point)], scale: f64, dx: f64, dy: f64) -> f64 {
    if used.is_empty() {
        return 0.0;
    }
    let sum: f64 = used
        .iter()
        .map(|(o, q)| (scale * o.x + dx - q.x).powi(2) + (scale * o.y + dy - q.y).powi(2))
        .sum();
    (sum / count_f64(used.len())).sqrt()
}

/// Fits scale and shift to texts found once on both sheets (see the module docs).
fn estimate_alignment(old_size: Size, old: &[Run], new_size: Size, new: &[Run]) -> Alignment {
    let pairs = unique_matches(old, new);
    if pairs.len() < MIN_MATCHES {
        return fallback_alignment(old_size, new_size);
    }
    let (scale, dx, dy) = rough_fit(&pairs);
    let used = inliers(&pairs, scale, dx, dy);
    if used.len() < MIN_MATCHES {
        return fallback_alignment(old_size, new_size);
    }
    let (scale, dx, dy) = refine(&used, scale);
    let used = inliers(&pairs, scale, dx, dy);
    // `refine` snaps to exact values, so these comparisons are exact on purpose.
    let identity =
        (scale - 1.0).abs() < f64::EPSILON && dx.abs() < f64::EPSILON && dy.abs() < f64::EPSILON;
    Alignment {
        scale,
        dx,
        dy,
        method: if identity {
            AlignmentMethod::Identity
        } else {
            AlignmentMethod::TextRuns
        },
        matched: u32::try_from(used.len()).unwrap_or(u32::MAX),
        residual: rms_residual(&used, scale, dx, dy),
    }
}

/// Without usable text: the identity for sheets of one size, else the scale that fits the
/// old sheet onto the new one if both have the same shape.
fn fallback_alignment(old: Size, new: Size) -> Alignment {
    if same_size(old, new) || old.width <= 0.0 || old.height <= 0.0 {
        return Alignment::IDENTITY;
    }
    let (sx, sy) = (new.width / old.width, new.height / old.height);
    if (sx - sy).abs() <= SIZE_TOLERANCE * sx.max(sy) {
        Alignment {
            scale: sx,
            method: AlignmentMethod::SheetSize,
            ..Alignment::IDENTITY
        }
    } else {
        Alignment::IDENTITY
    }
}

// -------------------------------------------------------------------------------------------
// The plan

/// Where a characteristic is compared: the first source region on a current sheet, else its
/// first balloon there.
struct Subject {
    sheet: SheetId,
    region: Option<OrientedBox>,
}

fn subject(project: &Project, c: &Characteristic, current: &BTreeSet<SheetId>) -> Option<Subject> {
    if let Some(s) = c.sources.iter().find(|s| current.contains(&s.sheet)) {
        return Some(Subject {
            sheet: s.sheet,
            region: Some(s.region),
        });
    }
    project
        .balloons_of(c.id)
        .find(|b| current.contains(&b.sheet))
        .map(|b| Subject {
            sheet: b.sheet,
            region: None,
        })
}

/// What one subject came to.
#[derive(Debug, Clone)]
enum Found {
    /// Kept at `offset` after the alignment, with the new text.
    Kept {
        outcome: CarryOutcome,
        offset: (f64, f64),
        old_text: Option<String>,
        new_text: Option<String>,
        /// The region of the changed text, if it differs from the moved old one.
        region: Option<OrientedBox>,
    },
    Removed {
        old_text: Option<String>,
    },
}

/// Per pair: the new sheet, the map, the old and new runs.
struct PairData<'a> {
    new_sheet: SheetId,
    map: SheetMap,
    old_runs: Vec<Run>,
    new_runs: Vec<Run>,
    new_text: &'a SheetText,
    /// Runs of the new sheet taken by a characteristic.
    claimed: Vec<bool>,
}

/// A characteristic to carry with its old text key and what the passes found.
struct Entry<'c> {
    c: &'c Characteristic,
    subject: Subject,
    key: Vec<String>,
    old_idx: Vec<usize>,
    found: Option<Found>,
}

/// Builds the plan for importing `input.revision` with sheet pairs `pairs` (from
/// [`pair_sheets`], possibly corrected) and the raster difference of each pair (`raster[i]`
/// for `pairs[i]`, regions of the new sheet; empty or shorter for none). See the module docs.
#[allow(
    clippy::too_many_lines,
    reason = "the steps of the module docs in order"
)]
pub fn plan_revision(
    input: &PlanInput<'_>,
    pairs: Vec<SheetPairing>,
    raster: &[Vec<Rect>],
) -> RevisionPlan {
    let project = input.project;
    let empty_revision = Vec::new();
    let old_sheets: &[Sheet] = project
        .current_revision()
        .map_or(&empty_revision, |r| &r.sheets);
    let current: BTreeSet<SheetId> = old_sheets.iter().map(|s| s.id).collect();
    let empty = SheetText::default();
    let mut data: BTreeMap<SheetId, PairData<'_>> = BTreeMap::new();
    for pairing in &pairs {
        let Some(old_sheet) = pairing.old_sheet else {
            continue;
        };
        let old_t = pairing
            .old_index
            .and_then(|i| input.old_text.get(i as usize))
            .unwrap_or(&empty);
        let new_t = input
            .new_text
            .get(pairing.new_index as usize)
            .unwrap_or(&empty);
        let new_runs = runs_of(new_t);
        data.insert(
            old_sheet,
            PairData {
                new_sheet: pairing.new_sheet,
                map: pairing.alignment.map(),
                old_runs: runs_of(old_t),
                claimed: vec![false; new_runs.len()],
                new_runs,
                new_text: new_t,
            },
        );
    }

    // Subjects in placement order, with their old text key.
    let mut entries: Vec<Entry<'_>> = project
        .characteristics
        .iter()
        .filter_map(|c| {
            let subject = subject(project, c, &current)?;
            let (key, old_idx) = match (&subject.region, data.get(&subject.sheet)) {
                (Some(region), Some(d)) => {
                    let idx = runs_in(&d.old_runs, region);
                    (key_of(&d.old_runs, &idx), idx)
                }
                _ => (Vec::new(), Vec::new()),
            };
            Some(Entry {
                c,
                subject,
                key,
                old_idx,
                found: None,
            })
        })
        .collect();
    let old_text_of = |e: &Entry<'_>| -> Option<String> {
        e.c.sources
            .iter()
            .find(|s| s.sheet == e.subject.sheet)
            .and_then(|s| s.raw_text.clone())
            .or_else(|| (!e.key.is_empty()).then(|| e.key.join(" ")))
    };

    // Unpaired sheets and subjects without text.
    for e in &mut entries {
        if !data.contains_key(&e.subject.sheet) {
            e.found = Some(Found::Removed {
                old_text: e.c.sources.first().and_then(|s| s.raw_text.clone()),
            });
        } else if e.key.is_empty() {
            e.found = Some(Found::Kept {
                outcome: CarryOutcome::PositionOnly,
                offset: (0.0, 0.0),
                old_text: e.c.sources.first().and_then(|s| s.raw_text.clone()),
                new_text: None,
                region: None,
            });
        }
    }
    // Pass 1: the same text at the aligned place. Copies of one callout (D-22) share a region,
    // so claimed runs still count here.
    for e in &mut entries {
        if e.found.is_some() {
            continue;
        }
        let Some(region) = e.subject.region else {
            continue;
        };
        let Some(d) = data.get_mut(&e.subject.sheet) else {
            continue;
        };
        let at = runs_in(&d.new_runs, &map_box(&d.map, &region, (0.0, 0.0)));
        if key_of(&d.new_runs, &at) == e.key && same_place(d, &e.old_idx, &at) {
            for &j in &at {
                d.claimed[j] = true;
            }
            let text = old_text_of(e);
            e.found = Some(Found::Kept {
                outcome: CarryOutcome::Unchanged,
                offset: (0.0, 0.0),
                old_text: text.clone(),
                new_text: text,
                region: None,
            });
        }
    }
    // Pass 2: the same text elsewhere, nearest first, among runs nobody took.
    let mut by_region: HashMap<(SheetId, [u64; 5]), (f64, f64)> = HashMap::new();
    for e in &mut entries {
        if e.found.is_some() {
            continue;
        }
        let Some(region) = e.subject.region else {
            continue;
        };
        let Some(d) = data.get_mut(&e.subject.sheet) else {
            continue;
        };
        let region_key = (
            e.subject.sheet,
            [
                region.center.x.to_bits(),
                region.center.y.to_bits(),
                region.size.width.to_bits(),
                region.size.height.to_bits(),
                region.angle.to_bits(),
            ],
        );
        let offset = by_region
            .get(&region_key)
            .copied()
            .or_else(|| find_elsewhere(d, &region, &e.key, &e.old_idx));
        if let Some(offset) = offset {
            by_region.insert(region_key, offset);
            for j in runs_in(&d.new_runs, &map_box(&d.map, &region, offset)) {
                d.claimed[j] = true;
            }
            let text = old_text_of(e);
            e.found = Some(Found::Kept {
                outcome: CarryOutcome::Moved,
                offset,
                old_text: text.clone(),
                new_text: text,
                region: None,
            });
        }
    }
    // Pass 3: other text at the place is a change, nothing is a removal.
    let unit_of = |sheet: SheetId| -> Unit { project.sheet(sheet).map_or(Unit::Mm, |s| s.unit) };
    for e in &mut entries {
        if e.found.is_some() {
            continue;
        }
        let old_text = old_text_of(e);
        let (Some(region), Some(d)) = (e.subject.region, data.get_mut(&e.subject.sheet)) else {
            continue;
        };
        let mapped = map_box(&d.map, &region, (0.0, 0.0));
        let at = gather(d, &mapped);
        let found = if at.is_empty() {
            Found::Removed { old_text }
        } else {
            for &j in &at {
                d.claimed[j] = true;
            }
            let new_region = cluster_region(&d.new_runs, &at);
            let text = read_text(
                d,
                &at,
                &new_region,
                input.interpreter,
                unit_of(e.subject.sheet),
            );
            Found::Kept {
                outcome: CarryOutcome::Changed,
                offset: (0.0, 0.0),
                old_text,
                new_text: Some(text),
                region: Some(new_region),
            }
        };
        e.found = Some(found);
    }

    // Carried and removed items.
    let mut carried = Vec::new();
    let mut removed = Vec::new();
    for e in &entries {
        match e.found.clone() {
            Some(Found::Kept {
                outcome,
                offset,
                old_text,
                new_text,
                region: changed_region,
            }) => {
                let Some(d) = data.get(&e.subject.sheet) else {
                    continue;
                };
                let primary = e.subject.sheet;
                let offset_on = |sheet: SheetId| {
                    if sheet == primary { offset } else { (0.0, 0.0) }
                };
                let balloons = project
                    .balloons_of(e.c.id)
                    .filter_map(|b| {
                        let pd = data.get(&b.sheet)?;
                        let off = offset_on(b.sheet);
                        Some(BalloonTransfer {
                            id: b.id,
                            sheet: pd.new_sheet,
                            position: map_point(&pd.map, b.position, off),
                            anchor: map_point(&pd.map, b.anchor, off),
                        })
                    })
                    .collect();
                let sources =
                    e.c.sources
                        .iter()
                        .filter_map(|s| {
                            let Some(pd) = data.get(&s.sheet) else {
                                // Sources on sheets of older revisions stay; those on unpaired
                                // current sheets are dropped.
                                return (!current.contains(&s.sheet)).then(|| s.clone());
                            };
                            let mut moved = s.clone();
                            moved.sheet = pd.new_sheet;
                            moved.region = map_box(&pd.map, &s.region, offset_on(s.sheet));
                            if s.sheet == primary && outcome == CarryOutcome::Changed {
                                moved.raw_text.clone_from(&new_text);
                                moved.text_source = TextSource::PdfText;
                                if let Some(region) = changed_region {
                                    moved.region = region;
                                }
                            }
                            Some(moved)
                        })
                        .collect();
                carried.push(CarriedItem {
                    id: e.c.id,
                    number: e.c.number.to_string(),
                    outcome,
                    old_text,
                    new_text,
                    sheet: d.new_sheet,
                    balloons,
                    sources,
                });
            }
            Some(Found::Removed { old_text }) => removed.push(RemovedItem {
                id: e.c.id,
                number: e.c.number.to_string(),
                old_text,
            }),
            None => {}
        }
    }

    // New text, and changed regions per pair.
    let mut new = Vec::new();
    let mut uncovered = Vec::new();
    let mut pairs = pairs;
    for (index, pairing) in pairs.iter_mut().enumerate() {
        let empty_runs = SheetText::default();
        let (new_runs, old_runs, map, claimed, new_t) =
            if let Some(d) = pairing.old_sheet.and_then(|o| data.get(&o)) {
                (
                    d.new_runs.clone(),
                    d.old_runs.clone(),
                    d.map,
                    d.claimed.clone(),
                    d.new_text,
                )
            } else {
                let t = input
                    .new_text
                    .get(pairing.new_index as usize)
                    .unwrap_or(&empty_runs);
                let runs = runs_of(t);
                let n = runs.len();
                (runs, Vec::new(), SheetMap::IDENTITY, vec![false; n], t)
            };
        let old_here = presence(&old_runs, &map);
        let in_old = |r: &Run| {
            old_here.get(r.key.as_str()).is_some_and(|ps| {
                ps.iter()
                    .any(|p| distance(*p, r.center) <= place_tolerance(r.font_size))
            })
        };
        let new_here = presence(&new_runs, &SheetMap::IDENTITY);
        let in_new = |r: &Run, p: Point| {
            new_here.get(r.key.as_str()).is_some_and(|ps| {
                ps.iter()
                    .any(|q| distance(*q, p) <= place_tolerance(r.font_size))
            })
        };
        // Changed regions: runs without a counterpart on the other sheet, and the raster.
        let mut rects: Vec<Rect> = new_runs
            .iter()
            .filter(|r| !in_old(r))
            .map(|r| grow(r.bbox, 1.0))
            .collect();
        rects.extend(
            old_runs
                .iter()
                .filter(|r| !in_new(r, map.apply(r.center)))
                .map(|r| grow(map.apply_rect(r.bbox), 1.0)),
        );
        rects.extend(raster.get(index).into_iter().flatten().copied());
        pairing.changed_regions = join_regions(rects);

        // New text: not on the old sheet at this place, not taken by a characteristic, and
        // outside every carried region.
        let covered: Vec<OrientedBox> = carried
            .iter()
            .flat_map(|c| &c.sources)
            .filter(|s| s.sheet == pairing.new_sheet)
            .map(|s| s.region)
            .collect();
        let fresh: Vec<usize> = (0..new_runs.len())
            .filter(|&j| {
                let r = &new_runs[j];
                !claimed[j]
                    && !in_old(r)
                    && !covered.iter().any(|b| contains(b, r.center, REGION_MARGIN))
            })
            .collect();
        let sheet_size = input
            .revision
            .sheets
            .get(pairing.new_index as usize)
            .map_or(new_t.size, |s| s.size);
        let unit = pairing
            .old_sheet
            .and_then(|o| project.sheet(o))
            .map_or(Unit::Mm, |s| s.unit);
        for cluster in clusters(&new_runs, &fresh) {
            let region = cluster_region(&new_runs, &cluster);
            let selected = region_text(new_t, &new_runs, &cluster);
            let placement = placement_for(&region, sheet_size);
            let proposals = box_select(
                pairing.new_sheet,
                &region,
                &selected,
                &BoxSelectContext {
                    interpreter: input.interpreter,
                    drawing_unit: unit,
                    placement,
                    job_id: input.job_id,
                    thickness: project.settings.tolerance.thickness,
                    critical_markers: project
                        .profile
                        .as_ref()
                        .map_or(&[], |p| p.classification.critical_markers.as_slice()),
                },
            );
            let dimension = |p: &Proposal| {
                p.parse_error.is_none()
                    && !matches!(p.kind, CharacteristicKind::Note | CharacteristicKind::Other)
            };
            if !proposals.is_empty() && proposals.iter().all(dimension) {
                new.extend(proposals.into_iter().map(|mut p| {
                    p.origin = Origin::AutoDetect;
                    p.engines.push(EngineVersion::new(
                        REVISION_ENGINE,
                        env!("CARGO_PKG_VERSION"),
                    ));
                    p
                }));
            } else {
                let text = cluster
                    .iter()
                    .map(|&j| new_text_of(new_t, &new_runs, j))
                    .collect::<Vec<_>>()
                    .join(" ");
                uncovered.push(RevisionUncoveredText {
                    sheet: pairing.new_sheet,
                    region,
                    text,
                });
            }
        }
    }

    let discarded_proposals: Vec<ProposalId> = project
        .proposals
        .iter()
        .filter(|p| current.contains(&p.proposal.source.sheet))
        .map(|p| p.id)
        .collect();
    let count = |o: CarryOutcome| {
        u32::try_from(carried.iter().filter(|c| c.outcome == o).count()).unwrap_or(u32::MAX)
    };
    let len = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let counts = PlanCounts {
        unchanged: count(CarryOutcome::Unchanged),
        moved: count(CarryOutcome::Moved),
        position_only: count(CarryOutcome::PositionOnly),
        changed: count(CarryOutcome::Changed),
        removed: len(removed.len()),
        new: len(new.len()),
        uncovered: len(uncovered.len()),
        discarded_proposals: len(discarded_proposals.len()),
    };
    RevisionPlan {
        old_revision: project.current_revision,
        new_revision: input.revision.id,
        pairs,
        carried,
        removed,
        new,
        uncovered,
        discarded_proposals,
        counts,
    }
}

/// The runs nobody took that a changed callout at `region` is made of: those whose box meets
/// the region (grown by [`REGION_MARGIN`]), and the runs of one reading direction next to
/// them ([`CLUSTER_GAP_EM`]), so a longer new text is read whole.
fn gather(d: &PairData<'_>, region: &OrientedBox) -> Vec<usize> {
    let bounds = grow(aabb(region), REGION_MARGIN);
    let mut taken: Vec<bool> = d
        .new_runs
        .iter()
        .enumerate()
        .map(|(j, r)| !d.claimed[j] && near_strict(&r.bbox, &bounds))
        .collect();
    // Only runs near the region can join; a callout is never this long.
    let window = grow(
        bounds,
        40.0 * d.new_runs.iter().map(|r| r.font_size).fold(1.0, f64::max),
    );
    let near: Vec<usize> = (0..d.new_runs.len())
        .filter(|&j| !d.claimed[j] && near_strict(&d.new_runs[j].bbox, &window))
        .collect();
    loop {
        let mut grew = false;
        for &j in &near {
            if taken[j] {
                continue;
            }
            let r = &d.new_runs[j];
            let next = near.iter().any(|&k| {
                let o = &d.new_runs[k];
                taken[k] && same_direction(o.rotation, r.rotation) && {
                    let gap = CLUSTER_GAP_EM * o.font_size.max(r.font_size) / 2.0;
                    near_strict(&grow(o.bbox, gap), &grow(r.bbox, gap))
                }
            });
            if next {
                taken[j] = true;
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    (0..taken.len()).filter(|&j| taken[j]).collect()
}

/// The axis aligned box around an oriented box.
fn aabb(b: &OrientedBox) -> Rect {
    let c = b.corners();
    let x0 = c.iter().map(|p| p.x).fold(f64::MAX, f64::min);
    let x1 = c.iter().map(|p| p.x).fold(f64::MIN, f64::max);
    let y0 = c.iter().map(|p| p.y).fold(f64::MAX, f64::min);
    let y1 = c.iter().map(|p| p.y).fold(f64::MIN, f64::max);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Searches the old text of a region elsewhere on the new sheet, from its longest run: the
/// shift (after the alignment) of the nearest place where the region holds the same text in
/// runs nobody took.
fn find_elsewhere(
    d: &PairData<'_>,
    region: &OrientedBox,
    key: &[String],
    old_idx: &[usize],
) -> Option<(f64, f64)> {
    let anchor =
        old_idx
            .iter()
            .map(|&i| &d.old_runs[i])
            .fold(None::<&Run>, |best, r| match best {
                Some(b) if b.key.chars().count() >= r.key.chars().count() => Some(b),
                _ => Some(r),
            })?;
    let at = d.map.apply(anchor.center);
    let mut best: Option<(f64, (f64, f64))> = None;
    for (j, r) in d.new_runs.iter().enumerate() {
        if d.claimed[j] || r.key != anchor.key || !same_direction(r.rotation, anchor.rotation) {
            continue;
        }
        let offset = (r.center.x - at.x, r.center.y - at.y);
        let length = offset.0.hypot(offset.1);
        if length <= place_tolerance(r.font_size) {
            continue;
        }
        let idx: Vec<usize> = runs_in(&d.new_runs, &map_box(&d.map, region, offset))
            .into_iter()
            .filter(|&k| !d.claimed[k])
            .collect();
        if key_of(&d.new_runs, &idx) == key && best.is_none_or(|(l, _)| length < l) {
            best = Some((length, offset));
        }
    }
    best.map(|(_, offset)| offset)
}

/// True if every new run `at` lies where an old run `old_idx` of the same text lies after the
/// map. A region drawn loosely around a callout also holds the callout moved a little; that is
/// a move, so the balloon follows it (FR-RVC-03).
fn same_place(d: &PairData<'_>, old_idx: &[usize], at: &[usize]) -> bool {
    at.iter().all(|&j| {
        let r = &d.new_runs[j];
        old_idx.iter().any(|&i| {
            let o = &d.old_runs[i];
            o.key == r.key
                && distance(d.map.apply(o.center), r.center) <= place_tolerance(r.font_size)
        })
    })
}

/// Centers of the runs after `map`, by text.
fn presence<'r>(runs: &'r [Run], map: &SheetMap) -> HashMap<&'r str, Vec<Point>> {
    let mut m: HashMap<&str, Vec<Point>> = HashMap::new();
    for r in runs {
        m.entry(r.key.as_str())
            .or_default()
            .push(map.apply(r.center));
    }
    m
}

fn grow(r: Rect, by: f64) -> Rect {
    Rect::new(
        r.origin.x - by,
        r.origin.y - by,
        r.size.width + 2.0 * by,
        r.size.height + 2.0 * by,
    )
}

/// Joins rectangles that overlap or lie within [`REGION_JOIN`] of each other, until none do.
/// Sorted top to bottom, then left to right; at most [`MAX_REGIONS`].
fn join_regions(rects: Vec<Rect>) -> Vec<Rect> {
    let mut out: Vec<Rect> = rects.into_iter().filter(Rect::is_valid).collect();
    loop {
        let mut joined = false;
        let mut i = 0;
        while i < out.len() {
            let mut j = i + 1;
            while j < out.len() {
                if near(&out[i], &out[j]) {
                    out[i] = union(&out[i], &out[j]);
                    out.swap_remove(j);
                    joined = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !joined {
            break;
        }
    }
    out.sort_by(|a, b| {
        a.origin
            .y
            .total_cmp(&b.origin.y)
            .then(a.origin.x.total_cmp(&b.origin.x))
    });
    out.truncate(MAX_REGIONS);
    out
}

fn near(a: &Rect, b: &Rect) -> bool {
    a.origin.x <= b.origin.x + b.size.width + REGION_JOIN
        && b.origin.x <= a.origin.x + a.size.width + REGION_JOIN
        && a.origin.y <= b.origin.y + b.size.height + REGION_JOIN
        && b.origin.y <= a.origin.y + a.size.height + REGION_JOIN
}

fn union(a: &Rect, b: &Rect) -> Rect {
    let x0 = a.origin.x.min(b.origin.x);
    let y0 = a.origin.y.min(b.origin.y);
    let x1 = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
    let y1 = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Groups runs of one reading direction whose boxes, grown by [`CLUSTER_GAP_EM`], touch. In
/// the order of their first run.
fn clusters(runs: &[Run], idx: &[usize]) -> Vec<Vec<usize>> {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut parent: Vec<usize> = (0..idx.len()).collect();
    for (a, &ia) in idx.iter().enumerate() {
        for (b, &ib) in idx.iter().enumerate().skip(a + 1) {
            let (ra, rb) = (&runs[ia], &runs[ib]);
            if !same_direction(ra.rotation, rb.rotation) {
                continue;
            }
            let gap = CLUSTER_GAP_EM * ra.font_size.max(rb.font_size);
            let (ga, gb) = (grow(ra.bbox, gap / 2.0), grow(rb.bbox, gap / 2.0));
            if near_strict(&ga, &gb) {
                let (x, y) = (root(&mut parent, a), root(&mut parent, b));
                if x != y {
                    parent[y.max(x)] = y.min(x);
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (a, &i) in idx.iter().enumerate() {
        let r = root(&mut parent, a);
        groups.entry(r).or_default().push(i);
    }
    groups.into_values().collect()
}

fn near_strict(a: &Rect, b: &Rect) -> bool {
    a.origin.x <= b.origin.x + b.size.width
        && b.origin.x <= a.origin.x + a.size.width
        && a.origin.y <= b.origin.y + b.size.height
        && b.origin.y <= a.origin.y + a.size.height
}

/// The region around a cluster: the union of its run boxes, grown by one unit, turned with
/// the reading direction for quarter turned text.
fn cluster_region(runs: &[Run], cluster: &[usize]) -> OrientedBox {
    let rect = cluster
        .iter()
        .map(|&j| runs[j].bbox)
        .reduce(|a, b| union(&a, &b))
        .map_or(Rect::new(0.0, 0.0, 1.0, 1.0), |r| grow(r, 1.0));
    let rotation = runs[cluster[0]].rotation.rem_euclid(360.0);
    let quarter = (rotation / 90.0).round().rem_euclid(4.0);
    let near = |q: f64| (quarter - q).abs() < 0.5;
    let turned =
        (rotation - quarter * 90.0).abs() <= SAME_DIRECTION_DEG && (near(1.0) || near(3.0));
    let (width, height, angle) = if turned {
        (
            rect.size.height,
            rect.size.width,
            if near(1.0) { 90.0 } else { -90.0 },
        )
    } else {
        (rect.size.width, rect.size.height, 0.0)
    };
    OrientedBox {
        center: rect.center(),
        size: Size { width, height },
        angle,
    }
}

/// The region text box select needs for the runs `idx` of a sheet.
fn region_text(text: &SheetText, runs: &[Run], idx: &[usize]) -> RegionText {
    // `runs_of` keeps the runs with text in order, so the k-th kept run is found by text.
    let kept: Vec<&RegionRun> = text
        .runs
        .iter()
        .filter(|r| r.run.text.chars().any(|c| !c.is_whitespace()))
        .collect();
    debug_assert_eq!(kept.len(), runs.len());
    RegionText {
        chars: Vec::new(),
        runs: idx
            .iter()
            .filter_map(|&j| kept.get(j).copied().cloned())
            .collect(),
    }
}

fn new_text_of(text: &SheetText, runs: &[Run], j: usize) -> String {
    text.runs
        .iter()
        .filter(|r| r.run.text.chars().any(|c| !c.is_whitespace()))
        .nth(j)
        .map_or_else(|| runs[j].key.clone(), |r| r.run.text.clone())
}

/// The text box select reads from the runs `idx` in `region` of a new sheet: one callout,
/// or the lines of several joined with a space.
fn read_text(
    d: &PairData<'_>,
    idx: &[usize],
    region: &OrientedBox,
    interpreter: &dyn Interpreter,
    unit: Unit,
) -> String {
    let selected = region_text(d.new_text, &d.new_runs, idx);
    let proposals = box_select(
        d.new_sheet,
        region,
        &selected,
        &BoxSelectContext {
            interpreter,
            drawing_unit: unit,
            placement: BalloonPlacement {
                position: region.center,
                anchor: region.center,
            },
            job_id: None,
            thickness: None,
            critical_markers: &[],
        },
    );
    let texts: Vec<String> = proposals
        .into_iter()
        .filter_map(|p| p.source.raw_text)
        .collect();
    if texts.is_empty() {
        key_of(&d.new_runs, idx).join(" ")
    } else {
        texts.join(" ")
    }
}

/// Balloon of a new proposal: up and to the right of its region, on the sheet; the leader
/// ends at the region's center.
fn placement_for(region: &OrientedBox, sheet: Size) -> BalloonPlacement {
    let corners = region.corners();
    let max_x = corners.iter().map(|p| p.x).fold(f64::MIN, f64::max);
    let min_y = corners.iter().map(|p| p.y).fold(f64::MAX, f64::min);
    let clamp = |v: f64, hi: f64| v.clamp(10.0, (hi - 10.0).max(10.0));
    BalloonPlacement {
        position: Point {
            x: clamp((max_x + 14.0).round(), sheet.width),
            y: clamp((min_y - 10.0).round(), sheet.height),
        },
        anchor: region.center,
    }
}

// -------------------------------------------------------------------------------------------
// Applying a plan

/// The one batch command that imports `revision` as the current revision with `plan`, one undo
/// step (FR-RVC-03): the revision with the view settings of its paired old sheets (unit,
/// scale, rotation, zone grid and views moved with the alignment), balloons moved to the new
/// sheets, carried characteristics with their new sources, origin `carried_over` and revision
/// state, those flagged for a look set to `proposed`, removed ones marked, pending proposals of
/// the old sheets discarded and new ones added. Numbers never change. `revision` must be the
/// revision the plan was built for.
pub fn import_command(
    project: &Project,
    plan: &RevisionPlan,
    revision: DrawingRevision,
) -> Command {
    let mut revision = revision;
    for pairing in &plan.pairs {
        let (Some(old), Some(new)) = (
            pairing.old_sheet.and_then(|id| project.sheet(id)),
            revision.sheets.get_mut(pairing.new_index as usize),
        ) else {
            continue;
        };
        carry_sheet_settings(old, new, &pairing.alignment.map());
    }
    let mut commands = vec![Command::AddRevision {
        revision: Box::new(revision),
        make_current: true,
    }];
    let moves: Vec<BalloonTransfer> = plan
        .carried
        .iter()
        .flat_map(|c| c.balloons.iter().cloned())
        .collect();
    if !moves.is_empty() {
        commands.push(Command::TransferBalloons { moves });
    }
    for item in &plan.carried {
        let Some(c) = project.characteristic(item.id) else {
            continue;
        };
        let state = match item.outcome {
            CarryOutcome::Changed => RevisionState::Changed,
            // A change from an earlier import that was not reviewed yet stays to be reviewed.
            _ if c.revision_state == RevisionState::Changed => RevisionState::Changed,
            _ => RevisionState::Unchanged,
        };
        let mut values = vec![
            FieldValue::Sources(item.sources.clone()),
            FieldValue::Origin(Origin::CarriedOver),
            FieldValue::RevisionState(state),
        ];
        if item.outcome.needs_look()
            && matches!(
                c.status,
                CharacteristicStatus::Accepted | CharacteristicStatus::Verified
            )
        {
            values.push(FieldValue::Status(CharacteristicStatus::Proposed));
        }
        commands.push(Command::UpdateFields {
            ids: vec![item.id],
            values,
        });
    }
    if !plan.removed.is_empty() {
        commands.push(Command::UpdateFields {
            ids: plan.removed.iter().map(|r| r.id).collect(),
            values: vec![FieldValue::RevisionState(RevisionState::Removed)],
        });
    }
    if !plan.discarded_proposals.is_empty() {
        commands.push(Command::DiscardProposals {
            ids: plan.discarded_proposals.clone(),
        });
    }
    if !plan.new.is_empty() {
        commands.push(Command::AddProposals {
            proposals: plan.new.clone(),
            links: Vec::new(),
        });
    }
    Command::Batch { commands }
}

/// Unit, scale and rotation of the old sheet, and its zone grid and views moved with `map`, as
/// long as they stay valid.
fn carry_sheet_settings(old: &Sheet, new: &mut Sheet, map: &SheetMap) {
    new.unit = old.unit;
    new.scale = old.scale;
    new.rotation = old.rotation;
    if let Some(grid) = &old.zone_grid {
        let moved = ZoneGrid {
            frame: map.apply_rect(grid.frame),
            ..grid.clone()
        };
        if moved.validate().is_ok() {
            new.zone_grid = Some(moved);
        }
    }
    new.views = old
        .views
        .iter()
        .map(|v| SheetView {
            label: v.label.clone(),
            rect: map.apply_rect(v.rect),
        })
        .filter(|v| v.validate().is_ok())
        .collect();
}

/// The field values that accept a changed reading (FR-RVC-03): the values of `reading`, the
/// first proposal box select gives for the new source region, and the revision state back to
/// `unchanged`. The user asks for it; hand entered limits are never replaced otherwise.
pub fn accept_change_values(reading: &Proposal) -> Vec<FieldValue> {
    use dimo_core::decimal::OptionalDecimal;
    let d = |v: Option<rust_decimal::Decimal>| OptionalDecimal::from(v);
    vec![
        FieldValue::Kind(reading.kind),
        FieldValue::RequirementText(reading.requirement_text.clone()),
        FieldValue::Nominal(d(reading.nominal)),
        FieldValue::Unit(reading.unit),
        FieldValue::UpperDev(d(reading.upper_dev)),
        FieldValue::LowerDev(d(reading.lower_dev)),
        FieldValue::UpperLimit(d(reading.upper_limit)),
        FieldValue::LowerLimit(d(reading.lower_limit)),
        FieldValue::Fit(reading.fit.clone()),
        FieldValue::Derivation(reading.derivation.clone()),
        FieldValue::Quantity(reading.quantity.max(1)),
        FieldValue::Inspect(reading.inspect),
        FieldValue::Role(reading.role),
        FieldValue::ShorterLeg(reading.shorter_leg),
        FieldValue::RevisionState(RevisionState::Unchanged),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimo_pdf::TextRun;

    fn run(text: &str, x: f64, y: f64) -> RegionRun {
        let bbox = Rect::new(x, y, 6.0 * count_f64(text.chars().count()), 10.0);
        RegionRun {
            run: TextRun {
                text: text.to_owned(),
                bbox,
                rotation: 0.0,
                font_name: "Helvetica".into(),
                font_size: 10.0,
            },
            frame: OrientedBox {
                center: bbox.center(),
                size: bbox.size,
                angle: 0.0,
            },
            framed: false,
        }
    }

    fn sheet(runs: Vec<RegionRun>) -> SheetText {
        SheetText {
            size: Size {
                width: 842.0,
                height: 595.0,
            },
            runs,
        }
    }

    fn texts(shift: (f64, f64), scale: f64) -> Vec<RegionRun> {
        [
            ("12.5", 50.0, 50.0),
            ("Ø30", 300.0, 80.0),
            ("R5", 500.0, 400.0),
            ("45°", 120.0, 300.0),
            ("M8", 700.0, 500.0),
        ]
        .into_iter()
        .map(|(t, x, y)| run(t, scale * x + shift.0, scale * y + shift.1))
        .collect()
    }

    #[test]
    fn identical_sheets_align_as_identity() {
        let old = sheet(texts((0.0, 0.0), 1.0));
        let a = estimate_alignment(old.size, &runs_of(&old), old.size, &runs_of(&old));
        assert_eq!(a.method, AlignmentMethod::Identity);
        assert_eq!((a.scale, a.dx, a.dy), (1.0, 0.0, 0.0));
        assert_eq!(a.matched, 5);
        assert_eq!(similarity(&runs_of(&old), &runs_of(&old)), 1000);
    }

    #[test]
    fn shift_and_scale_are_fitted() {
        let old = sheet(texts((0.0, 0.0), 1.0));
        let new = sheet(texts((12.0, -7.0), 1.0));
        let a = estimate_alignment(old.size, &runs_of(&old), new.size, &runs_of(&new));
        assert_eq!(a.method, AlignmentMethod::TextRuns);
        assert!(
            (a.dx - 12.0).abs() < 1e-9 && (a.dy + 7.0).abs() < 1e-9,
            "{a:?}"
        );
        assert!(a.residual < 1e-9);

        // Text boxes do not scale here, so centers scale only roughly: a loose check.
        let scaled = sheet(texts((0.0, 0.0), 1.5));
        let a = estimate_alignment(old.size, &runs_of(&old), scaled.size, &runs_of(&scaled));
        assert!((a.scale - 1.5).abs() < 0.02, "{a:?}");
    }

    #[test]
    fn a_moved_minority_does_not_move_the_fit() {
        let old = sheet(texts((0.0, 0.0), 1.0));
        let mut moved = texts((0.0, 0.0), 1.0);
        moved[4] = run("M8", 640.0, 450.0);
        let new = sheet(moved);
        let a = estimate_alignment(old.size, &runs_of(&old), new.size, &runs_of(&new));
        assert_eq!(a.method, AlignmentMethod::Identity);
        assert_eq!(a.matched, 4);
    }

    #[test]
    fn without_text_the_sheet_size_decides() {
        let a4 = Size {
            width: 842.0,
            height: 595.0,
        };
        let a3 = Size {
            width: 1191.0,
            height: 842.0,
        };
        assert_eq!(fallback_alignment(a4, a4), Alignment::IDENTITY);
        let a = fallback_alignment(a4, a3);
        assert_eq!(a.method, AlignmentMethod::SheetSize);
        assert!((a.scale - 1191.0 / 842.0).abs() < 1e-12);
        let tall = Size {
            width: 595.0,
            height: 842.0,
        };
        assert_eq!(fallback_alignment(a4, tall), Alignment::IDENTITY);
    }

    #[test]
    fn regions_contain_points_with_their_rotation() {
        let upright = OrientedBox {
            center: Point { x: 100.0, y: 100.0 },
            size: Size {
                width: 40.0,
                height: 10.0,
            },
            angle: 90.0,
        };
        assert!(contains(&upright, Point { x: 100.0, y: 118.0 }, 0.0));
        assert!(!contains(&upright, Point { x: 118.0, y: 100.0 }, 0.0));
    }

    #[test]
    fn regions_join_when_they_touch() {
        let joined = join_regions(vec![
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Rect::new(12.0, 0.0, 10.0, 10.0),
            Rect::new(100.0, 100.0, 5.0, 5.0),
        ]);
        assert_eq!(
            joined,
            vec![
                Rect::new(0.0, 0.0, 22.0, 10.0),
                Rect::new(100.0, 100.0, 5.0, 5.0)
            ]
        );
    }

    #[test]
    fn clusters_follow_proximity_and_direction() {
        let s = sheet(vec![
            run("Ø30", 100.0, 100.0),
            run("H7", 121.0, 100.0),
            run("12", 400.0, 100.0),
        ]);
        let runs = runs_of(&s);
        assert_eq!(clusters(&runs, &[0, 1, 2]), vec![vec![0, 1], vec![2]]);
    }
}
