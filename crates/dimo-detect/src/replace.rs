//! Place balloons again (FR-BAL-08, spec 08 stage 9: "users can re-run placement for a
//! selection").
//!
//! [`replace_balloons`] computes new positions for the balloons of some characteristics from
//! what is on their sheet. It changes nothing: the caller applies the result with one
//! `Command::MoveBalloons`, which is one undo step. The leader anchors stay where they are, so
//! a balloon keeps pointing at its feature; only the balloon itself moves.

use dimo_core::command::BalloonMove;
use dimo_core::geometry::{OrientedBox, Point, Size};
use dimo_core::id::{CharId, SheetId};
use dimo_core::project::Project;
use dimo_pdf::{LineSegment, RegionText, VectorPaths};

use crate::pipeline::placement::{BalloonRequest, PlacedBalloon, Scene, place_balloons};

/// Curves are read as polygons of this many sides inscribed in their bounds.
const CURVE_SIDES: usize = 12;
/// Curves smaller than this (width and height, sheet units) are not line work worth avoiding.
const MIN_CURVE: f64 = 4.0;
/// No more curves than this are turned into polygons.
const MAX_CURVES: usize = 20_000;
/// A balloon moves only if the new position is farther than this from the old one.
const MOVE_EPSILON: f64 = 1e-6;

/// What a sheet holds that balloons keep clear of.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetContent {
    /// Size of the sheet.
    pub size: Size,
    /// Boxes of text runs, in sheet space.
    pub text: Vec<OrientedBox>,
    /// Straight line work, curves as polygons.
    pub segments: Vec<LineSegment>,
}

impl SheetContent {
    /// The content of a sheet of `size` from its text and line work. The text of a sheet
    /// without PDF text (a photo, a scan) is empty; the source regions of the project's
    /// characteristics stand in for it ([`replace_balloons`]).
    pub fn new(size: Size, text: &RegionText, paths: &VectorPaths) -> Self {
        let mut segments = paths.segments.clone();
        for curve in paths.curves.iter().take(MAX_CURVES) {
            let (w, h) = (curve.size.width, curve.size.height);
            if w < MIN_CURVE && h < MIN_CURVE {
                continue;
            }
            let center = curve.center();
            let point = |i: usize| {
                #[allow(clippy::cast_precision_loss, reason = "a dozen sides")]
                let a = std::f64::consts::TAU * i as f64 / CURVE_SIDES as f64;
                Point {
                    x: center.x + w / 2.0 * a.cos(),
                    y: center.y + h / 2.0 * a.sin(),
                }
            };
            for i in 0..CURVE_SIDES {
                segments.push(LineSegment {
                    from: point(i),
                    to: point(i + 1),
                });
            }
        }
        Self {
            size,
            text: text.runs.iter().map(|r| r.frame).collect(),
            segments,
        }
    }
}

/// New positions for the balloons of `ids` on `sheet`, in the placement order of the project.
///
/// Only balloons of the given characteristics on the given sheet are looked at. The other
/// balloons of the sheet stay where they are and are obstacles; so are the source regions of
/// all characteristics of the sheet. Balloons whose best position is the one they have are
/// left out of the result. Each [`BalloonMove`] has no anchor: the leader keeps its end.
pub fn replace_balloons(
    project: &Project,
    sheet: SheetId,
    ids: &[CharId],
    content: &SheetContent,
) -> Vec<BalloonMove> {
    let style = &project.settings.balloon_style;
    let size_of = |b: &dimo_core::Balloon| {
        let text = project
            .characteristic(b.characteristic)
            .map(|c| c.number.to_string())
            .unwrap_or_default();
        let layout = style.with_override(&b.style).layout(&text);
        Size {
            width: layout.width,
            height: layout.height,
        }
    };
    let on_sheet = || project.balloons.iter().filter(|b| b.sheet == sheet);
    let chosen = |b: &&dimo_core::Balloon| ids.contains(&b.characteristic);

    let existing: Vec<PlacedBalloon> = on_sheet()
        .filter(|b| !chosen(b))
        .map(|b| PlacedBalloon {
            position: b.position,
            anchor: b.anchor,
            size: size_of(b),
        })
        .collect();

    let mut text = content.text.clone();
    text.extend(
        project
            .characteristics
            .iter()
            .flat_map(|c| &c.sources)
            .filter(|s| s.sheet == sheet)
            .map(|s| s.region),
    );
    let scene = Scene::new(content.size, &text, &content.segments);

    let balloons: Vec<&dimo_core::Balloon> = on_sheet().filter(chosen).collect();
    let requests: Vec<BalloonRequest> = balloons
        .iter()
        .map(|b| {
            // The callout the balloon points at: the source region that holds the anchor, or
            // a point at the anchor.
            let home = project
                .characteristic(b.characteristic)
                .and_then(|c| {
                    c.sources
                        .iter()
                        .find(|s| s.sheet == sheet && region_holds(&s.region, b.anchor))
                })
                .map_or(
                    OrientedBox {
                        center: b.anchor,
                        size: Size {
                            width: 1.0,
                            height: 1.0,
                        },
                        angle: 0.0,
                    },
                    |s| s.region,
                );
            BalloonRequest {
                home,
                anchor: Some(b.anchor),
                size: size_of(b),
            }
        })
        .collect();

    let placed = place_balloons(&scene, &existing, &requests);
    balloons
        .iter()
        .zip(placed)
        .filter(|(b, p)| {
            (b.position.x - p.position.x).hypot(b.position.y - p.position.y) > MOVE_EPSILON
        })
        .map(|(b, p)| BalloonMove {
            id: b.id,
            position: p.position,
            anchor: None,
        })
        .collect()
}

/// Whether `p` lies in `region`, up to one sheet unit outside.
fn region_holds(region: &OrientedBox, p: Point) -> bool {
    let (sin, cos) = region.angle.to_radians().sin_cos();
    let (dx, dy) = (p.x - region.center.x, p.y - region.center.y);
    let (x, y) = (dx * cos - dy * sin, dx * sin + dy * cos);
    x.abs() <= region.size.width / 2.0 + 1.0 && y.abs() <= region.size.height / 2.0 + 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimo_core::command::execute;
    use dimo_core::{
        Command, DrawingRevision, Environment, FixedEnvironment, RevisionId, Sha256Hex, Sheet,
        SheetKind, Timestamp,
    };

    const SIZE: Size = Size {
        width: 842.0,
        height: 595.0,
    };

    fn region(x: f64, y: f64) -> OrientedBox {
        OrientedBox {
            center: Point { x, y },
            size: Size {
                width: 30.0,
                height: 10.0,
            },
            angle: 0.0,
        }
    }

    /// A project with one characteristic per region; every balloon sits up right of its
    /// region, where the first test puts a blocker.
    fn project(regions: &[OrientedBox]) -> (Project, SheetId, Vec<CharId>, FixedEnvironment) {
        let mut env = FixedEnvironment::new();
        let sheet = SheetId::from_uuid(env.new_uuid());
        let revision = DrawingRevision {
            id: RevisionId::from_uuid(env.new_uuid()),
            label: "A".into(),
            file_name: "part.pdf".into(),
            sha256: Sha256Hex::parse(&"0".repeat(64)).unwrap(),
            source: dimo_core::DrawingSource::Pdf,
            imported_at: Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
            sheets: vec![Sheet::new(sheet, 0, SIZE, SheetKind::VectorText)],
        };
        let mut project = Project::new(dimo_core::ProjectInfo::default(), revision);
        for r in regions {
            let command = Command::AddCharacteristic {
                sheet,
                position: Point {
                    x: r.center.x + 33.0,
                    y: r.center.y - 13.0,
                },
                anchor: r.center,
                region: Some(*r),
                values: Vec::new(),
                insert_after: None,
            };
            execute(&mut project, &command, &mut env).unwrap();
        }
        let ids = project.characteristics.iter().map(|c| c.id).collect();
        (project, sheet, ids, env)
    }

    fn content(text: Vec<OrientedBox>) -> SheetContent {
        SheetContent {
            size: SIZE,
            text,
            segments: Vec::new(),
        }
    }

    fn covers(position: Point, size: f64, text: &OrientedBox) -> bool {
        let half = size / 2.0;
        (position.x - text.center.x).abs() < half + text.size.width / 2.0
            && (position.y - text.center.y).abs() < half + text.size.height / 2.0
    }

    // FR-BAL-08: a balloon that covers text moves off it, anchors stay, the moves apply as
    // one command.
    #[test]
    fn a_covering_balloon_moves_and_the_anchor_stays() {
        let regions = [region(200.0, 200.0), region(400.0, 200.0)];
        let (mut project, sheet, ids, mut env) = project(&regions);
        // Text where the balloons of both callouts sit now.
        let blockers: Vec<OrientedBox> = project
            .balloons
            .iter()
            .map(|b| region(b.position.x, b.position.y))
            .collect();
        let mut text = regions.to_vec();
        text.extend(blockers.clone());
        let moves = replace_balloons(&project, sheet, &ids, &content(text));
        assert_eq!(moves.len(), 2);
        assert!(moves.iter().all(|m| m.anchor.is_none()));
        let size = 7.0 * dimo_core::UNITS_PER_MM;
        for (m, blocker) in moves.iter().zip(&blockers) {
            assert!(!covers(m.position, size, blocker), "{m:?}");
        }
        let anchors: Vec<Point> = project.balloons.iter().map(|b| b.anchor).collect();
        let command = Command::MoveBalloons { moves };
        execute(&mut project, &command, &mut env).unwrap();
        let after: Vec<Point> = project.balloons.iter().map(|b| b.anchor).collect();
        assert_eq!(anchors, after);
    }

    // Only the chosen balloons move; the others are obstacles.
    #[test]
    fn unchosen_balloons_stay_and_are_avoided() {
        let regions = [region(200.0, 200.0), region(214.0, 200.0)];
        let (project, sheet, ids, _) = project(&regions);
        let moves = replace_balloons(&project, sheet, &ids[..1], &content(regions.to_vec()));
        assert!(moves.len() <= 1);
        let other = project.balloons[1].position;
        let size = 7.0 * dimo_core::UNITS_PER_MM;
        for m in &moves {
            assert_eq!(m.id, project.balloons[0].id);
            assert!(
                (m.position.x - other.x).abs() >= size || (m.position.y - other.y).abs() >= size
            );
        }
        // Balloons of other sheets are not touched.
        let mut other = FixedEnvironment::new();
        let _ = other.new_uuid();
        let none = replace_balloons(
            &project,
            SheetId::from_uuid(other.new_uuid()),
            &ids,
            &content(regions.to_vec()),
        );
        assert_eq!(none, Vec::new());
    }

    // The same call gives the same moves.
    #[test]
    fn the_result_is_deterministic() {
        let regions: Vec<OrientedBox> = (0..12)
            .map(|i| {
                region(
                    100.0 + f64::from(i % 4) * 60.0,
                    100.0 + f64::from(i / 4) * 50.0,
                )
            })
            .collect();
        let (project, sheet, ids, _) = project(&regions);
        let c = content(regions.clone());
        assert_eq!(
            replace_balloons(&project, sheet, &ids, &c),
            replace_balloons(&project, sheet, &ids, &c)
        );
    }
}
