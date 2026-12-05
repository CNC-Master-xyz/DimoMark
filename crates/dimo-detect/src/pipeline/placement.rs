//! Balloon placement of auto detect proposals: a fixed offset from the callout.
//!
//! This is a stand in. Task A.11 (FR-BAL-08, spec 08 stage 9) replaces
//! [`fixed_offset_placement`] with placement on a free space map; nothing else in the pipeline
//! knows how a balloon is placed.

use dimo_core::geometry::{OrientedBox, Point};
use dimo_core::proposal::BalloonPlacement;

/// Offset of the balloon centre from the upper right corner of the callout's bounds on the
/// sheet, in sheet units: to the right and up.
pub const FIXED_OFFSET: (f64, f64) = (18.0, -18.0);

/// The balloon of a callout with the region `callout`: its centre [`FIXED_OFFSET`] from the
/// upper right corner of the region's bounds on the sheet, its leader anchored at the centre
/// of the region. Overlaps with geometry, text and other balloons are not looked at.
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

#[cfg(test)]
mod tests {
    use super::*;
    use dimo_core::geometry::Size;

    #[test]
    fn the_balloon_sits_up_right_of_the_callout() {
        let region = OrientedBox {
            center: Point { x: 100.0, y: 50.0 },
            size: Size {
                width: 40.0,
                height: 10.0,
            },
            angle: 0.0,
        };
        let p = fixed_offset_placement(&region);
        assert_eq!(p.anchor, region.center);
        assert_eq!(p.position, Point { x: 138.0, y: 27.0 });
        // Rotated by 90 degrees the bounds on the sheet are 10 wide and 40 high.
        let p = fixed_offset_placement(&OrientedBox {
            angle: 90.0,
            ..region
        });
        assert!((p.position.x - 123.0).abs() < 1e-9);
        assert!((p.position.y - 12.0).abs() < 1e-9);
    }
}
