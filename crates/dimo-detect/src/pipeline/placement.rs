//! Balloon placement (FR-BAL-08, spec 08 stage 9): greedy placement on a free space map.
//!
//! Each callout gets a balloon next to it and a leader to its edge. The balloon must not
//! cover text, other balloons or line work, stays inside the sheet and sits as near the callout
//! as the free space allows. The function is pure and deterministic (AGENTS.md rule 11): the
//! same scene and requests give the same placements, ties are broken by a fixed order.
//!
//! # Rules (listed for the decision log)
//!
//! - **Candidates.** 16 directions around the callout in a fixed order of preference (up right
//!   first, then up, right, up left, down right, left, down, down left, then the directions in
//!   between), on rings of growing distance. The first ring leaves [`GAP`] sheet units between
//!   balloon and callout, each further ring half the balloon's smaller side more. Ten rings are tried first, up to forty if every one of those collides.
//! - **Score**, lower is better, in sheet units:
//!   distance from the balloon centre to the anchor, plus [`RANK_BIAS`] per step of the
//!   direction order, plus [`TEXT_HIT`] and the overlap area per text box the balloon covers,
//!   plus [`BALLOON_HIT`] per balloon it touches, plus [`LINE_PER_UNIT`] per unit of line work
//!   inside it, plus [`LEADER_CROSS`] per leader the new leader crosses, [`LEADER_TEXT`] per
//!   other text it runs through and [`LEADER_BALLOON`] per other balloon it runs through. The
//!   balloon box is inflated by [`CLEAR`] for text, balloons and lines.
//! - **Sheet.** A candidate must lie fully inside the sheet minus [`EDGE_MARGIN`]. If none
//!   does, the first candidate is moved onto the sheet.
//! - **Anchor.** Without a given anchor the leader ends where the line from the callout centre
//!   to the balloon leaves the callout box. A given anchor (balloons placed again) stays.
//! - **Greedy.** Requests are placed in the order given, each placed balloon is an obstacle
//!   for the next. Balloons that exist already are obstacles from the start.
//! - **Shapes.** Obstacles and balloons are axis aligned boxes: text boxes at other angles
//!   than quarter turns are replaced by their bounding box, a circle by its bounding square.

use dimo_core::balloon::{BalloonStyle, UNITS_PER_MM};
use dimo_core::geometry::{OrientedBox, Point, Size};
use dimo_core::proposal::BalloonPlacement;
use dimo_pdf::LineSegment;

use super::{DetectContext, SheetInput};
use crate::box_select::Proposed;

/// Offset of the balloon centre from the upper right corner of the callout's bounds on the
/// sheet, in sheet units: to the right and up. Used while a proposal is made, before
/// [`place_proposals`] chooses its balloon.
pub const FIXED_OFFSET: (f64, f64) = (18.0, -18.0);

/// Free space between a balloon and its callout on the first ring, in sheet units.
pub const GAP: f64 = 4.0;
/// Space the balloon keeps clear of text, balloons and lines, in sheet units.
pub const CLEAR: f64 = 2.0;
/// Space between a balloon and the sheet edge, in sheet units.
pub const EDGE_MARGIN: f64 = 2.0;
/// Rings tried first.
const RINGS: usize = 10;
/// Rings tried at most.
const MAX_RINGS: usize = 40;
/// Cost per step of the direction order.
pub const RANK_BIAS: f64 = 0.4;
/// Cost of covering a text box, plus the covered area.
pub const TEXT_HIT: f64 = 500.0;
/// Cost of touching another balloon.
pub const BALLOON_HIT: f64 = 800.0;
/// Cost per unit of line work inside the balloon.
pub const LINE_PER_UNIT: f64 = 2.0;
/// Most the line work under a balloon adds to its cost: a candidate in the middle of hatching
/// costs no more than this, so dense areas do not push balloons across the whole sheet.
pub const LINE_CAP: f64 = 200.0;
/// Side of a cell of the line density raster, in sheet units (more on large sheets).
const DENSITY_CELL: f64 = 2.0;
/// Cost of crossing the leader of another balloon.
pub const LEADER_CROSS: f64 = 40.0;
/// Cost of running through text that does not belong to the callout.
pub const LEADER_TEXT: f64 = 120.0;
/// Cost of running through another balloon.
pub const LEADER_BALLOON: f64 = 200.0;

/// Directions in degrees, counterclockwise as seen on the sheet, in the order of preference.
const DIRECTIONS: [f64; 16] = [
    45.0, 90.0, 0.0, 135.0, -45.0, 180.0, -90.0, -135.0, 67.5, 22.5, 112.5, 157.5, -22.5, -67.5,
    -112.5, -157.5,
];

/// The offset of [`FIXED_OFFSET`] for a callout with the region `callout`: its centre 18 units
/// right and up from the upper right corner of the region's bounds on the sheet, its leader
/// anchored at the centre of the region. Overlaps are not looked at; the pipeline replaces it
/// with [`place_proposals`].
pub fn fixed_offset_placement(callout: &OrientedBox) -> BalloonPlacement {
    let corners = callout.corners();
    let right = corners
        .iter()
        .map(|p| p.x)
        .fold(f64::NEG_INFINITY, f64::max);
    let top = corners.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    BalloonPlacement {
        position: Point {
            x: right + FIXED_OFFSET.0,
            y: top + FIXED_OFFSET.1,
        },
        anchor: callout.center,
    }
}

/// Size of a balloon of the default style (D-24) in sheet units: a circle of 7 mm.
pub fn default_balloon_size() -> Size {
    let side = BalloonStyle::default().size_mm * UNITS_PER_MM;
    Size {
        width: side,
        height: side,
    }
}

/// An axis aligned box.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Aabb {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Aabb {
    fn around(c: Point, hw: f64, hh: f64) -> Self {
        Self {
            x0: c.x - hw,
            y0: c.y - hh,
            x1: c.x + hw,
            y1: c.y + hh,
        }
    }

    fn of_box(b: &OrientedBox) -> Self {
        let corners = b.corners();
        let min = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::INFINITY, f64::min);
        let max = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
        Self {
            x0: min(|p| p.x),
            y0: min(|p| p.y),
            x1: max(|p| p.x),
            y1: max(|p| p.y),
        }
    }

    fn of_segment(a: Point, b: Point) -> Self {
        Self {
            x0: a.x.min(b.x),
            y0: a.y.min(b.y),
            x1: a.x.max(b.x),
            y1: a.y.max(b.y),
        }
    }

    fn union(self, o: Self) -> Self {
        Self {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    fn grown(self, by: f64) -> Self {
        Self {
            x0: self.x0 - by,
            y0: self.y0 - by,
            x1: self.x1 + by,
            y1: self.y1 + by,
        }
    }

    fn overlap_area(&self, o: &Self) -> f64 {
        let w = self.x1.min(o.x1) - self.x0.max(o.x0);
        let h = self.y1.min(o.y1) - self.y0.max(o.y0);
        if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
    }

    fn intersects(&self, o: &Self) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }

    fn is_finite(&self) -> bool {
        [self.x0, self.y0, self.x1, self.y1]
            .iter()
            .all(|v| v.is_finite())
    }
}

/// Part of the segment from `a` to `b` inside `r` as `(t0, t1)` on the segment, `None` if the
/// segment misses the box (Liang-Barsky).
fn clip(a: Point, b: Point, r: &Aabb) -> Option<(f64, f64)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.x - r.x0),
        (dx, r.x1 - a.x),
        (-dy, a.y - r.y0),
        (dy, r.y1 - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((t0, t1))
}

/// Whether the segments `a`-`b` and `c`-`d` cross in one point inside both.
fn crossing(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |p: Point, q: Point, r: Point| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

/// A uniform grid of box ids over the sheet.
#[derive(Debug, Clone)]
struct Grid {
    cell: f64,
    columns: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn new(size: Size) -> Self {
        let extent = |v: f64| if v.is_finite() && v > 0.0 { v } else { 1.0 };
        let (w, h) = (extent(size.width), extent(size.height));
        let cell = 24.0_f64.max(w.max(h) / 256.0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "at most 256 cells per axis"
        )]
        let count = |v: f64| ((v / cell).ceil() as usize).clamp(1, 256);
        let (columns, rows) = (count(w), count(h));
        Self {
            cell,
            columns,
            rows,
            cells: vec![Vec::new(); columns * rows],
        }
    }

    fn range(&self, lo: f64, hi: f64, count: usize) -> (usize, usize) {
        let index = |v: f64| {
            if v.is_nan() || v <= 0.0 {
                0
            } else {
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    clippy::cast_precision_loss,
                    reason = "clamped to the grid"
                )]
                let i = (v / self.cell).floor().min((count - 1) as f64) as usize;
                i
            }
        };
        (index(lo), index(hi))
    }

    fn insert(&mut self, id: u32, b: &Aabb) {
        let (c0, c1) = self.range(b.x0, b.x1, self.columns);
        let (r0, r1) = self.range(b.y0, b.y1, self.rows);
        for row in r0..=r1 {
            for column in c0..=c1 {
                self.cells[row * self.columns + column].push(id);
            }
        }
    }

    /// The ids of the boxes in the cells under `b`, sorted, once each.
    fn query(&self, b: &Aabb, out: &mut Vec<u32>) {
        out.clear();
        let (c0, c1) = self.range(b.x0, b.x1, self.columns);
        let (r0, r1) = self.range(b.y0, b.y1, self.rows);
        for row in r0..=r1 {
            for column in c0..=c1 {
                out.extend_from_slice(&self.cells[row * self.columns + column]);
            }
        }
        out.sort_unstable();
        out.dedup();
    }
}

/// Line length per cell of a coarse raster over the sheet, as a summed area table: the length
/// of line work under any box takes four lookups, however dense the sheet is. Every segment
/// is sampled along its length, so the sum is exact up to the cell size.
#[derive(Debug, Clone)]
struct Density {
    cell: f64,
    columns: usize,
    rows: usize,
    /// `(columns + 1) * (rows + 1)` sums of the cells above and left of each corner.
    sums: Vec<f64>,
}

impl Density {
    fn new(size: Size, segments: &[LineSegment]) -> Self {
        let extent = |v: f64| if v.is_finite() && v > 0.0 { v } else { 1.0 };
        let (width, height) = (extent(size.width), extent(size.height));
        let cell = DENSITY_CELL.max(width.max(height) / 512.0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "at most 512 cells per axis"
        )]
        let count = |v: f64| ((v / cell).ceil() as usize).clamp(1, 512);
        let (columns, rows) = (count(width), count(height));
        let mut cells = vec![0.0_f64; columns * rows];
        let index = |v: f64, count: usize| {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "clamped to the grid"
            )]
            let i = (v / cell).floor().clamp(0.0, (count - 1) as f64) as usize;
            i
        };
        for s in segments {
            let length = (s.to.x - s.from.x).hypot(s.to.y - s.from.y);
            if !length.is_finite() || length <= 0.0 {
                continue;
            }
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "bounded by the sheet size over half a cell"
            )]
            let steps = ((length / (cell * 0.5)).ceil() as usize).clamp(1, 20_000);
            #[allow(clippy::cast_precision_loss, reason = "at most 20 000 steps")]
            let share = length / steps as f64;
            for i in 0..steps {
                #[allow(clippy::cast_precision_loss, reason = "at most 20 000 steps")]
                let along = (i as f64 + 0.5) / steps as f64;
                let px = s.from.x + (s.to.x - s.from.x) * along;
                let py = s.from.y + (s.to.y - s.from.y) * along;
                cells[index(py, rows) * columns + index(px, columns)] += share;
            }
        }
        let stride = columns + 1;
        let mut sums = vec![0.0_f64; stride * (rows + 1)];
        for row in 0..rows {
            let mut line = 0.0;
            for column in 0..columns {
                line += cells[row * columns + column];
                sums[(row + 1) * stride + column + 1] = sums[row * stride + column + 1] + line;
            }
        }
        Self {
            cell,
            columns,
            rows,
            sums,
        }
    }

    /// Length of line work in the cells that `b` touches.
    fn length_in(&self, b: &Aabb) -> f64 {
        let at = |v: f64, count: usize, up: bool| {
            let c = v / self.cell;
            let c = if up { c.ceil() } else { c.floor() };
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "clamped to the grid"
            )]
            let i = c.clamp(0.0, count as f64) as usize;
            i
        };
        let (c0, c1) = (at(b.x0, self.columns, false), at(b.x1, self.columns, true));
        let (r0, r1) = (at(b.y0, self.rows, false), at(b.y1, self.rows, true));
        let stride = self.columns + 1;
        let sum = |r: usize, c: usize| self.sums[r * stride + c];
        (sum(r1, c1) - sum(r0, c1) - sum(r1, c0) + sum(r0, c0)).max(0.0)
    }
}

/// What a sheet holds that a balloon has to keep clear of: text boxes and line work.
#[derive(Debug, Clone)]
pub struct Scene {
    size: Size,
    text: Vec<Aabb>,
    text_grid: Grid,
    density: Density,
}

impl Scene {
    /// A scene of a sheet of `size` with the text boxes `text` and the straight line work
    /// `segments`. Boxes and segments that are not finite are ignored.
    pub fn new(size: Size, text: &[OrientedBox], segments: &[LineSegment]) -> Self {
        let mut scene = Self {
            size,
            text: Vec::new(),
            text_grid: Grid::new(size),
            density: Density::new(size, segments),
        };
        for b in text {
            let a = Aabb::of_box(b);
            if let (true, Ok(id)) = (a.is_finite(), u32::try_from(scene.text.len())) {
                scene.text_grid.insert(id, &a);
                scene.text.push(a);
            }
        }
        scene
    }

    /// Size of the sheet.
    pub fn size(&self) -> Size {
        self.size
    }
}

/// A balloon that stands on the sheet already.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedBalloon {
    /// Centre of the balloon.
    pub position: Point,
    /// End of its leader.
    pub anchor: Point,
    /// Size of the balloon box.
    pub size: Size,
}

/// What auto detect knows about balloons besides the sheet ([`DetectContext::placement`]).
#[derive(Debug, Clone, Copy)]
pub struct PlacementContext<'a> {
    /// Balloons that stand on the sheet already (the project's balloons of this sheet, and the
    /// balloons of its pending proposals if they are drawn). They are obstacles.
    pub balloons: &'a [PlacedBalloon],
    /// Size of the balloons of the new proposals: the box of the project's default style.
    pub size: Size,
}

impl PlacementContext<'_> {
    /// No balloons on the sheet, the default style (D-24).
    pub fn new() -> Self {
        PlacementContext {
            balloons: &[],
            size: default_balloon_size(),
        }
    }
}

impl Default for PlacementContext<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// What to place: the balloon of one callout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalloonRequest {
    /// The callout the balloon belongs to.
    pub home: OrientedBox,
    /// End of the leader if the user or an earlier placement fixed it, `None` to let the leader
    /// end on the edge of `home`.
    pub anchor: Option<Point>,
    /// Size of the balloon box.
    pub size: Size,
}

/// The balloon boxes and leaders already on the sheet, with a grid over them.
struct Placed {
    rect: Aabb,
    from: Point,
    to: Point,
}

/// Places balloons one after the other on a [`Scene`].
pub struct Placer<'a> {
    scene: &'a Scene,
    placed: Vec<Placed>,
    grid: Grid,
    scratch: Vec<u32>,
}

impl<'a> Placer<'a> {
    /// A placer for `scene` with `existing` balloons already standing on it.
    pub fn new(scene: &'a Scene, existing: &[PlacedBalloon]) -> Self {
        let mut placer = Self {
            scene,
            placed: Vec::new(),
            grid: Grid::new(scene.size),
            scratch: Vec::new(),
        };
        for b in existing {
            placer.add(b.position, b.anchor, b.size);
        }
        placer
    }

    fn add(&mut self, position: Point, anchor: Point, size: Size) {
        let rect = Aabb::around(position, size.width / 2.0, size.height / 2.0);
        let whole = rect.union(Aabb::of_segment(position, anchor));
        if !whole.is_finite() {
            return;
        }
        if let Ok(id) = u32::try_from(self.placed.len()) {
            self.grid.insert(id, &whole);
            self.placed.push(Placed {
                rect,
                from: position,
                to: anchor,
            });
        }
    }

    /// The balloon of `request`, which then counts as an obstacle for the next one.
    pub fn place(&mut self, request: &BalloonRequest) -> BalloonPlacement {
        let placement = self.choose(request);
        self.add(placement.position, placement.anchor, request.size);
        placement
    }

    fn choose(&mut self, request: &BalloonRequest) -> BalloonPlacement {
        let size = request.size;
        let (hw, hh) = (size.width / 2.0, size.height / 2.0);
        let ring_step = hw.min(hh).max(1.0);
        let frame = Frame::of(&request.home);
        // Where the rays start and the box they leave: the callout from its centre, or the
        // callout from the given anchor if that lies in it, or the anchor alone.
        let (start, leave) = match request.anchor {
            None => (request.home.center, true),
            Some(a) if frame.contains(a, 1.0) => (a, true),
            Some(a) => (a, false),
        };
        let home_box = Aabb::of_box(&request.home).grown(1.0);
        let own = self.own_text(&home_box);
        let mut best: Option<(f64, BalloonPlacement)> = None;
        let mut first: Option<BalloonPlacement> = None;
        let mut tried = 0;
        for rings in [RINGS, MAX_RINGS] {
            for k in tried..rings {
                for (rank, degrees) in DIRECTIONS.iter().enumerate() {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    // Sheet space has y down.
                    let d = (cos, -sin);
                    let exit = if leave { frame.exit(start, d) } else { 0.0 };
                    let edge = Point {
                        x: start.x + d.0 * exit,
                        y: start.y + d.1 * exit,
                    };
                    let anchor = request.anchor.unwrap_or(edge);
                    let reach = box_reach(hw, hh, d);
                    #[allow(clippy::cast_precision_loss, reason = "at most 40 rings")]
                    let away = reach + GAP + k as f64 * ring_step;
                    let position = Point {
                        x: edge.x + d.0 * away,
                        y: edge.y + d.1 * away,
                    };
                    let candidate = BalloonPlacement { position, anchor };
                    first.get_or_insert(candidate);
                    #[allow(clippy::cast_precision_loss, reason = "at most 16 directions")]
                    let bias = RANK_BIAS * rank as f64;
                    let base = (position.x - anchor.x).hypot(position.y - anchor.y) + bias;
                    let limit = best.map_or(f64::INFINITY, |(c, _)| c);
                    if let Some(cost) = self.cost(position, anchor, (hw, hh), base, limit, &own) {
                        best = Some((cost, candidate));
                    }
                }
            }
            tried = rings;
            // Free space found on the near rings: no need to look further.
            if best.is_some_and(|(c, _)| c < TEXT_HIT) {
                break;
            }
        }
        match (best, first) {
            (Some((_, p)), _) => p,
            (None, Some(p)) => self.on_sheet(p, (hw, hh)),
            (None, None) => BalloonPlacement {
                position: request.home.center,
                anchor: request.anchor.unwrap_or(request.home.center),
            },
        }
    }

    /// Ids of the text boxes that touch the home box: the callout's own text.
    fn own_text(&mut self, home: &Aabb) -> Vec<u32> {
        let mut ids = Vec::new();
        self.scene.text_grid.query(home, &mut ids);
        ids.retain(|&i| self.scene.text[i as usize].intersects(home));
        ids
    }

    /// The candidate moved fully onto the sheet.
    fn on_sheet(&self, mut p: BalloonPlacement, half: (f64, f64)) -> BalloonPlacement {
        let fit = |v: f64, half: f64, extent: f64| {
            let (lo, hi) = (half + EDGE_MARGIN, extent - half - EDGE_MARGIN);
            if lo <= hi {
                v.clamp(lo, hi)
            } else {
                extent / 2.0
            }
        };
        p.position = Point {
            x: fit(p.position.x, half.0, self.scene.size.width),
            y: fit(p.position.y, half.1, self.scene.size.height),
        };
        p
    }

    /// The score of a balloon at `position` with the leader to `anchor`, or `None` if it lies
    /// off the sheet or its score reaches `limit` (the best so far). `base` is the score of
    /// distance and direction.
    fn cost(
        &mut self,
        position: Point,
        anchor: Point,
        half: (f64, f64),
        base: f64,
        limit: f64,
        own: &[u32],
    ) -> Option<f64> {
        let scene = self.scene;
        let rect = Aabb::around(position, half.0, half.1);
        let size = scene.size;
        if rect.x0 < EDGE_MARGIN
            || rect.y0 < EDGE_MARGIN
            || rect.x1 > size.width - EDGE_MARGIN
            || rect.y1 > size.height - EDGE_MARGIN
            || base >= limit
        {
            return None;
        }
        let mut cost = base;
        let keep_clear = rect.grown(CLEAR);

        // Text under the balloon.
        scene.text_grid.query(&keep_clear, &mut self.scratch);
        for &i in &self.scratch {
            let area = scene.text[i as usize].overlap_area(&keep_clear);
            if area > 0.0 {
                cost += TEXT_HIT + area;
            }
        }
        if cost >= limit {
            return None;
        }

        // Other balloons.
        self.grid.query(&keep_clear, &mut self.scratch);
        for &i in &self.scratch {
            if self.placed[i as usize].rect.intersects(&keep_clear) {
                cost += BALLOON_HIT;
            }
        }
        if cost >= limit {
            return None;
        }

        // Line work under the balloon.
        cost += (LINE_PER_UNIT * scene.density.length_in(&keep_clear)).min(LINE_CAP);
        if cost >= limit {
            return None;
        }

        // The leader: other leaders, other text, other balloons.
        let leader = Aabb::of_segment(position, anchor);
        self.grid.query(&leader, &mut self.scratch);
        for &i in &self.scratch {
            let other = &self.placed[i as usize];
            if crossing(position, anchor, other.from, other.to) {
                cost += LEADER_CROSS;
            }
            let shrunk = Aabb {
                x0: other.rect.x0 + 0.5,
                y0: other.rect.y0 + 0.5,
                x1: other.rect.x1 - 0.5,
                y1: other.rect.y1 - 0.5,
            };
            if clip(position, anchor, &shrunk).is_some() {
                cost += LEADER_BALLOON;
            }
        }
        scene.text_grid.query(&leader, &mut self.scratch);
        for &i in &self.scratch {
            if own.binary_search(&i).is_ok() {
                continue;
            }
            let b = scene.text[i as usize];
            let shrunk = Aabb {
                x0: b.x0 + 0.5,
                y0: b.y0 + 0.5,
                x1: b.x1 - 0.5,
                y1: b.y1 - 0.5,
            };
            if shrunk.x0 < shrunk.x1
                && shrunk.y0 < shrunk.y1
                && clip(position, anchor, &shrunk).is_some()
            {
                cost += LEADER_TEXT;
            }
        }
        (cost < limit).then_some(cost)
    }
}

/// Distance from the centre of a box of half sides `hw`, `hh` to its edge along the unit
/// direction `d`.
fn box_reach(hw: f64, hh: f64, d: (f64, f64)) -> f64 {
    let along = |half: f64, v: f64| {
        if v.abs() < 1e-9 {
            f64::INFINITY
        } else {
            half / v.abs()
        }
    };
    along(hw, d.0).min(along(hh, d.1))
}

/// The frame of an oriented box: the sheet vector to its own axes and back.
struct Frame {
    center: Point,
    sin: f64,
    cos: f64,
    half: (f64, f64),
}

impl Frame {
    fn of(b: &OrientedBox) -> Self {
        let (sin, cos) = b.angle.to_radians().sin_cos();
        Self {
            center: b.center,
            sin,
            cos,
            half: (b.size.width / 2.0, b.size.height / 2.0),
        }
    }

    fn local(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.cos - y * self.sin, x * self.sin + y * self.cos)
    }

    fn contains(&self, p: Point, margin: f64) -> bool {
        let (x, y) = self.local(p.x - self.center.x, p.y - self.center.y);
        x.abs() <= self.half.0 + margin && y.abs() <= self.half.1 + margin
    }

    /// Distance from `start` inside the box to its edge along the sheet direction `d`.
    fn exit(&self, start: Point, d: (f64, f64)) -> f64 {
        let (qx, qy) = self.local(start.x - self.center.x, start.y - self.center.y);
        let (dx, dy) = self.local(d.0, d.1);
        let toward = |q: f64, v: f64, half: f64| {
            if v > 1e-9 {
                (half - q) / v
            } else if v < -1e-9 {
                (-half - q) / v
            } else {
                f64::INFINITY
            }
        };
        let t = toward(qx, dx, self.half.0).min(toward(qy, dy, self.half.1));
        if t.is_finite() { t.max(0.0) } else { 0.0 }
    }
}

/// The placements of `requests` on `scene`, one per request in the same order, with `existing`
/// balloons as obstacles. See the module docs for the rules.
pub fn place_balloons(
    scene: &Scene,
    existing: &[PlacedBalloon],
    requests: &[BalloonRequest],
) -> Vec<BalloonPlacement> {
    let mut placer = Placer::new(scene, existing);
    requests.iter().map(|r| placer.place(r)).collect()
}

/// Sets the balloon of every proposal (stage 9): next to its source region, clear of the text
/// and line work of the sheet, of the balloons in `context.placement` and of each other.
/// Proposals are placed in their order.
pub fn place_proposals(
    proposals: &mut [Proposed],
    input: &SheetInput<'_>,
    context: &DetectContext<'_>,
) {
    if proposals.is_empty() {
        return;
    }
    let mut text: Vec<OrientedBox> = input.runs.iter().map(|r| r.frame).collect();
    // Regions the layout skips (title block, tables): a balloon does not belong there either.
    text.extend(input.layout.excluded_regions().iter().map(|r| OrientedBox {
        center: r.center(),
        size: r.size,
        angle: 0.0,
    }));
    text.extend(proposals.iter().map(|p| p.proposal.source.region));
    let scene = Scene::new(input.size, &text, &input.paths.segments);
    let mut placer = Placer::new(&scene, context.placement.balloons);
    for proposed in proposals {
        let request = BalloonRequest {
            home: proposed.proposal.source.region,
            anchor: None,
            size: context.placement.size,
        };
        proposed.proposal.placement = placer.place(&request);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(x: f64, y: f64, w: f64, h: f64) -> OrientedBox {
        OrientedBox {
            center: Point { x, y },
            size: Size {
                width: w,
                height: h,
            },
            angle: 0.0,
        }
    }

    fn sheet() -> Size {
        Size {
            width: 842.0,
            height: 595.0,
        }
    }

    fn request(home: OrientedBox) -> BalloonRequest {
        BalloonRequest {
            home,
            anchor: None,
            size: default_balloon_size(),
        }
    }

    #[test]
    fn the_fixed_offset_sits_up_right_of_the_callout() {
        let r = region(100.0, 50.0, 40.0, 10.0);
        let p = fixed_offset_placement(&r);
        assert_eq!(p.anchor, r.center);
        assert_eq!(p.position, Point { x: 138.0, y: 27.0 });
        // Rotated by 90 degrees the bounds on the sheet are 10 wide and 40 high.
        let p = fixed_offset_placement(&OrientedBox { angle: 90.0, ..r });
        assert!((p.position.x - 123.0).abs() < 1e-9);
        assert!((p.position.y - 12.0).abs() < 1e-9);
    }

    // On an empty sheet the balloon sits next to the callout with a short leader that ends on
    // the callout's edge.
    #[test]
    fn free_space_gives_a_balloon_next_to_the_callout() {
        let scene = Scene::new(sheet(), &[], &[]);
        let home = region(300.0, 300.0, 40.0, 10.0);
        let p = place_balloons(&scene, &[], &[request(home)])[0];
        let half = default_balloon_size().width / 2.0;
        assert!(!Aabb::around(p.position, half, half).intersects(&Aabb::of_box(&home)));
        let a = p.anchor;
        let on_edge = ((a.x - 280.0).abs() < 1e-6 || (a.x - 320.0).abs() < 1e-6)
            || ((a.y - 295.0).abs() < 1e-6 || (a.y - 305.0).abs() < 1e-6);
        assert!(on_edge, "{a:?}");
        let leader = (p.position.x - a.x).hypot(p.position.y - a.y);
        assert!(leader < 20.0, "{leader}");
    }

    // The balloon moves round text that sits in the preferred places.
    #[test]
    fn text_in_the_way_moves_the_balloon() {
        let home = region(300.0, 300.0, 40.0, 10.0);
        let free = place_balloons(&Scene::new(sheet(), &[], &[]), &[], &[request(home)])[0];
        let blocker = region(free.position.x, free.position.y, 30.0, 12.0);
        let scene = Scene::new(sheet(), &[blocker], &[]);
        let p = place_balloons(&scene, &[], &[request(home)])[0];
        assert_ne!(p.position, free.position);
        let half = default_balloon_size().width / 2.0;
        let b = Aabb::around(p.position, half, half);
        assert!(!b.intersects(&Aabb::of_box(&blocker)));
    }

    // Dense line work above and below the callout, a free band between: the balloon stays in
    // the band and covers no line.
    #[test]
    fn line_work_is_avoided() {
        let home = region(300.0, 300.0, 40.0, 10.0);
        let mut lines = Vec::new();
        for i in 0..20 {
            for y in [270.0 - f64::from(i) * 6.0, 330.0 + f64::from(i) * 6.0] {
                lines.push(LineSegment {
                    from: Point { x: 100.0, y },
                    to: Point { x: 700.0, y },
                });
            }
        }
        let scene = Scene::new(sheet(), &[home], &lines);
        let p = place_balloons(&scene, &[], &[request(home)])[0];
        let half = default_balloon_size().width / 2.0;
        assert!(
            p.position.y - half >= 270.0 && p.position.y + half <= 330.0,
            "{p:?}"
        );
    }

    // Balloons placed in one call do not touch each other, also for callouts side by side.
    #[test]
    fn balloons_keep_apart() {
        let homes: Vec<OrientedBox> = (0..8)
            .map(|i| region(300.0 + f64::from(i) * 12.0, 300.0, 10.0, 8.0))
            .collect();
        let scene = Scene::new(sheet(), &homes, &[]);
        let requests: Vec<BalloonRequest> = homes.iter().copied().map(request).collect();
        let placed = place_balloons(&scene, &[], &requests);
        let half = default_balloon_size().width / 2.0;
        for (i, a) in placed.iter().enumerate() {
            let ra = Aabb::around(a.position, half, half);
            for h in &homes {
                assert!(!ra.intersects(&Aabb::of_box(h)), "{i} covers text");
            }
            for b in &placed[i + 1..] {
                assert!(!ra.intersects(&Aabb::around(b.position, half, half)));
            }
        }
    }

    // Existing balloons are obstacles.
    #[test]
    fn existing_balloons_are_avoided() {
        let home = region(300.0, 300.0, 40.0, 10.0);
        let scene = Scene::new(sheet(), &[home], &[]);
        let free = place_balloons(&scene, &[], &[request(home)])[0];
        let existing = [PlacedBalloon {
            position: free.position,
            anchor: free.anchor,
            size: default_balloon_size(),
        }];
        let p = place_balloons(&scene, &existing, &[request(home)])[0];
        let half = default_balloon_size().width / 2.0;
        assert!(
            !Aabb::around(p.position, half, half).intersects(&Aabb::around(
                free.position,
                half,
                half
            ))
        );
    }

    // A callout in the corner of the sheet still gets a balloon on the sheet.
    #[test]
    fn the_balloon_stays_on_the_sheet() {
        let scene = Scene::new(sheet(), &[], &[]);
        let half = default_balloon_size().width / 2.0;
        for home in [
            region(10.0, 8.0, 14.0, 8.0),
            region(835.0, 5.0, 14.0, 8.0),
            region(5.0, 590.0, 8.0, 8.0),
            region(838.0, 592.0, 8.0, 8.0),
        ] {
            let p = place_balloons(&scene, &[], &[request(home)])[0];
            assert!(p.position.x - half >= EDGE_MARGIN - 1e-9, "{p:?}");
            assert!(p.position.y - half >= EDGE_MARGIN - 1e-9, "{p:?}");
            assert!(p.position.x + half <= 842.0 - EDGE_MARGIN + 1e-9, "{p:?}");
            assert!(p.position.y + half <= 595.0 - EDGE_MARGIN + 1e-9, "{p:?}");
        }
    }

    // A given anchor stays; a rotated callout gets its leader on the rotated edge.
    #[test]
    fn a_given_anchor_stays_and_rotated_callouts_work() {
        let scene = Scene::new(sheet(), &[], &[]);
        let home = region(300.0, 300.0, 40.0, 10.0);
        let anchor = Point { x: 310.0, y: 302.0 };
        let p = place_balloons(
            &scene,
            &[],
            &[BalloonRequest {
                anchor: Some(anchor),
                ..request(home)
            }],
        )[0];
        assert_eq!(p.anchor, anchor);
        assert!((p.position.x - anchor.x).hypot(p.position.y - anchor.y) > 10.0);

        let turned = OrientedBox {
            angle: 90.0,
            ..home
        };
        let p = place_balloons(&scene, &[], &[request(turned)])[0];
        // The box is 10 wide and 40 high on the sheet: the leader ends on its edge.
        let a = p.anchor;
        assert!(
            ((a.x - 300.0).abs() - 5.0).abs() < 1e-6 || ((a.y - 300.0).abs() - 20.0).abs() < 1e-6
        );
    }

    // The same input gives the same output.
    #[test]
    fn placement_is_deterministic() {
        let homes: Vec<OrientedBox> = (0..30)
            .map(|i| {
                region(
                    60.0 + f64::from(i % 10) * 70.0,
                    100.0 + f64::from(i / 10) * 60.0,
                    30.0,
                    9.0,
                )
            })
            .collect();
        let scene = Scene::new(sheet(), &homes, &[]);
        let requests: Vec<BalloonRequest> = homes.iter().copied().map(request).collect();
        let a = place_balloons(&scene, &[], &requests);
        let b = place_balloons(&scene, &[], &requests);
        assert_eq!(a, b);
    }

    // Nothing but text on the whole sheet: still an answer, on the sheet.
    #[test]
    fn a_sheet_full_of_text_still_gives_a_placement() {
        let mut text = Vec::new();
        for i in 0..40 {
            for j in 0..28 {
                text.push(region(
                    10.0 + f64::from(i) * 21.0,
                    10.0 + f64::from(j) * 21.0,
                    20.0,
                    20.0,
                ));
            }
        }
        let scene = Scene::new(sheet(), &text, &[]);
        let p = place_balloons(&scene, &[], &[request(text[400])])[0];
        assert!(p.position.x.is_finite() && p.position.y.is_finite());
    }
}
