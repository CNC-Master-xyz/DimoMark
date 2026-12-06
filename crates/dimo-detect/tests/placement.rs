//! A.11 (FR-BAL-08, spec 08 stage 9): balloon placement on generated scenes. Free space means
//! no overlap, every balloon lies on the sheet, the result does not depend on the run, and a
//! busy sheet is placed in well under a second.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::time::Instant;

use dimo_core::geometry::{OrientedBox, Point, Size};
use dimo_detect::{
    BalloonRequest, PlacedBalloon, Scene, default_balloon_size, pipeline::placement::EDGE_MARGIN,
    place_balloons,
};
use dimo_pdf::LineSegment;

const SHEET: Size = Size {
    width: 842.0,
    height: 595.0,
};

/// A small deterministic generator, so the scenes are the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        #[allow(clippy::cast_precision_loss)]
        let v = (self.0 >> 11) as f64 / (1_u64 << 53) as f64;
        v
    }

    fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

fn text_box(rng: &mut Rng) -> OrientedBox {
    let turned = rng.next() < 0.25;
    OrientedBox {
        center: Point {
            x: rng.between(40.0, SHEET.width - 40.0),
            y: rng.between(40.0, SHEET.height - 40.0),
        },
        size: Size {
            width: rng.between(14.0, 60.0),
            height: 9.0,
        },
        angle: if turned { 90.0 } else { 0.0 },
    }
}

fn request(home: OrientedBox) -> BalloonRequest {
    BalloonRequest {
        home,
        anchor: None,
        size: default_balloon_size(),
    }
}

fn bounds(b: &OrientedBox) -> (f64, f64, f64, f64) {
    let c = b.corners();
    let min = |f: fn(&Point) -> f64| c.iter().map(f).fold(f64::INFINITY, f64::min);
    let max = |f: fn(&Point) -> f64| c.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
    (min(|p| p.x), min(|p| p.y), max(|p| p.x), max(|p| p.y))
}

fn balloon_bounds(p: Point) -> (f64, f64, f64, f64) {
    let h = default_balloon_size().width / 2.0;
    (p.x - h, p.y - h, p.x + h, p.y + h)
}

fn overlap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

// Sparse sheets have free space everywhere: no balloon covers text or another balloon, none
// leaves the sheet.
#[test]
fn balloons_on_sparse_sheets_overlap_nothing() {
    for seed in 1..=25 {
        let mut rng = Rng(seed);
        let texts: Vec<OrientedBox> = (0..40).map(|_| text_box(&mut rng)).collect();
        let scene = Scene::new(SHEET, &texts, &[]);
        let placed = place_balloons(
            &scene,
            &[],
            &texts.iter().copied().map(request).collect::<Vec<_>>(),
        );
        assert_eq!(placed.len(), texts.len());
        for (i, p) in placed.iter().enumerate() {
            let b = balloon_bounds(p.position);
            assert!(
                b.0 >= EDGE_MARGIN && b.1 >= EDGE_MARGIN,
                "seed {seed} balloon {i}"
            );
            assert!(b.2 <= SHEET.width - EDGE_MARGIN && b.3 <= SHEET.height - EDGE_MARGIN);
            for (j, t) in texts.iter().enumerate() {
                assert!(
                    !overlap(b, bounds(t)),
                    "seed {seed}: balloon {i} covers text {j}"
                );
            }
            for (j, q) in placed.iter().enumerate().skip(i + 1) {
                assert!(
                    !overlap(b, balloon_bounds(q.position)),
                    "seed {seed}: balloons {i} and {j} touch"
                );
            }
        }
    }
}

// Existing balloons count as obstacles as well.
#[test]
fn existing_balloons_are_kept_clear() {
    let mut rng = Rng(99);
    let texts: Vec<OrientedBox> = (0..30).map(|_| text_box(&mut rng)).collect();
    let scene = Scene::new(SHEET, &texts, &[]);
    let requests: Vec<BalloonRequest> = texts.iter().copied().map(request).collect();
    let first = place_balloons(&scene, &[], &requests[..15]);
    let existing: Vec<PlacedBalloon> = first
        .iter()
        .map(|p| PlacedBalloon {
            position: p.position,
            anchor: p.anchor,
            size: default_balloon_size(),
        })
        .collect();
    let second = place_balloons(&scene, &existing, &requests[15..]);
    for p in &second {
        for e in &existing {
            assert!(!overlap(
                balloon_bounds(p.position),
                balloon_bounds(e.position)
            ));
        }
    }
}

// Same scene, same answer; the order of the answer is the order of the requests.
#[test]
fn the_same_scene_gives_the_same_placements() {
    let mut rng = Rng(5);
    let texts: Vec<OrientedBox> = (0..60).map(|_| text_box(&mut rng)).collect();
    let lines: Vec<LineSegment> = (0..400)
        .map(|_| {
            let from = Point {
                x: rng.between(0.0, SHEET.width),
                y: rng.between(0.0, SHEET.height),
            };
            LineSegment {
                from,
                to: Point {
                    x: from.x + rng.between(-80.0, 80.0),
                    y: from.y + rng.between(-80.0, 80.0),
                },
            }
        })
        .collect();
    let requests: Vec<BalloonRequest> = texts.iter().copied().map(request).collect();
    let a = place_balloons(&Scene::new(SHEET, &texts, &lines), &[], &requests);
    let b = place_balloons(&Scene::new(SHEET, &texts, &lines), &[], &requests);
    assert_eq!(a, b);
}

// 300 callouts and 30 000 line segments. Measured in a debug build on the development machine
// (see the report of task A.11); the bound is generous so that a slow runner does not fail it.
#[test]
fn a_busy_sheet_is_placed_quickly() {
    let mut rng = Rng(2026);
    let texts: Vec<OrientedBox> = (0..300).map(|_| text_box(&mut rng)).collect();
    // Dense line work: a hatching of short strokes, a grid of dimension lines and long lines.
    let mut lines = Vec::new();
    for _ in 0..24_000 {
        let from = Point {
            x: rng.between(0.0, SHEET.width),
            y: rng.between(0.0, SHEET.height),
        };
        lines.push(LineSegment {
            from,
            to: Point {
                x: from.x + rng.between(-6.0, 6.0),
                y: from.y + rng.between(-6.0, 6.0),
            },
        });
    }
    for _ in 0..6_000 {
        let y = rng.between(0.0, SHEET.height);
        let x = rng.between(0.0, SHEET.width - 200.0);
        lines.push(LineSegment {
            from: Point { x, y },
            to: Point {
                x: x + rng.between(20.0, 200.0),
                y,
            },
        });
    }
    let requests: Vec<BalloonRequest> = texts.iter().copied().map(request).collect();
    let started = Instant::now();
    let scene = Scene::new(SHEET, &texts, &lines);
    let placed = place_balloons(&scene, &[], &requests);
    let elapsed = started.elapsed();
    eprintln!(
        "placed {} balloons among {} segments in {elapsed:?}",
        placed.len(),
        lines.len()
    );
    assert_eq!(placed.len(), 300);
    assert!(elapsed.as_secs_f64() < 5.0, "{elapsed:?}");
    for p in &placed {
        let b = balloon_bounds(p.position);
        assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.2 <= SHEET.width && b.3 <= SHEET.height);
    }
}
