//! Oriented text boxes in pixel space (FR-REC-04).
//!
//! Pixel space: units of one pixel, origin at the top left corner of the image, y down. Pixel
//! `(x, y)` covers `[x, x + 1) x [y, y + 1)`. Boxes use [`OrientedBox`] with the angle convention
//! of sheet space: degrees, counterclockwise as seen, `0` reads left to right, `90` bottom to top.
//! Pixel space and sheet space differ only by a scale and an offset, so a box maps to sheet
//! space without changing its angle.
//!
//! A detector finds regions of pixels; [`min_area_box`] puts the tightest rotated rectangle
//! around one, and [`text_box`] decides which side is the reading direction.

use dimo_core::geometry::{OrientedBox, Point, Size};

/// A box whose long side stands upright is read as vertical text only if the long side is at
/// least this many times the short side. Shorter upright boxes are taken as upright text: a
/// single digit is taller than wide. The same rule as the reference PP-OCR pipeline.
pub const VERTICAL_ASPECT: f64 = 1.5;

/// The direction of reading for an angle in degrees, in pixel coordinates (y down).
fn direction(angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.to_radians().sin_cos();
    (cos, -sin)
}

/// An angle in degrees mapped to `(-180, 180]`.
pub fn signed_angle(degrees: f64) -> f64 {
    let a = degrees.rem_euclid(360.0);
    if a > 180.0 { a - 360.0 } else { a }
}

/// An angle in degrees mapped to `(-90, 90]`: the same line, read in the direction that is not
/// upside down.
pub fn line_angle(degrees: f64) -> f64 {
    let a = signed_angle(degrees);
    if a > 90.0 {
        a - 180.0
    } else if a <= -90.0 {
        a + 180.0
    } else {
        a
    }
}

/// The four corners of `b` (pixel or sheet space, y down).
pub fn corners(b: &OrientedBox) -> [Point; 4] {
    let (ux, uy) = direction(b.angle);
    let (vx, vy) = (-uy, ux); // perpendicular, pointing down for angle 0
    let (hw, hh) = (b.size.width / 2.0, b.size.height / 2.0);
    let c = b.center;
    let at = |s: f64, t: f64| Point {
        x: c.x + s * hw * ux + t * hh * vx,
        y: c.y + s * hw * uy + t * hh * vy,
    };
    [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)]
}

/// Axis aligned bounds of `b` as `(x0, y0, x1, y1)`.
pub fn bounds(b: &OrientedBox) -> (f64, f64, f64, f64) {
    corners(b).iter().fold(
        (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ),
        |(x0, y0, x1, y1), p| (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
    )
}

/// Intersection over union of the axis aligned bounds of two boxes, in `[0, 1]`.
pub fn bounds_iou(a: &OrientedBox, b: &OrientedBox) -> f64 {
    let (ax0, ay0, ax1, ay1) = bounds(a);
    let (bx0, by0, bx1, by1) = bounds(b);
    let w = (ax1.min(bx1) - ax0.max(bx0)).max(0.0);
    let h = (ay1.min(by1) - ay0.max(by0)).max(0.0);
    let inter = w * h;
    let union = (ax1 - ax0) * (ay1 - ay0) + (bx1 - bx0) * (by1 - by0) - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

/// Convex hull of `points` (monotone chain), counterclockwise in y up terms, without
/// collinear points.
fn convex_hull(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = points.to_vec();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut lower: Vec<(f64, f64)> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(f64, f64)> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The rotated rectangle of least area that holds every pixel of `pixels` (whole pixels, not
/// only their centers). Width runs along `angle`, which is in `(-90, 90]`. `None` for no
/// pixels.
pub fn min_area_box(pixels: &[(u32, u32)]) -> Option<OrientedBox> {
    if pixels.is_empty() {
        return None;
    }
    // The corners of the pixels on the hull are enough; corners of all pixels would be four
    // times as many points for the same hull.
    let centers: Vec<(f64, f64)> = pixels
        .iter()
        .map(|&(x, y)| (f64::from(x) + 0.5, f64::from(y) + 0.5))
        .collect();
    let hull_centers = convex_hull(&centers);
    let mut hull_points: Vec<(f64, f64)> = Vec::with_capacity(hull_centers.len() * 4);
    for (x, y) in hull_centers {
        for (dx, dy) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
            hull_points.push((x + dx, y + dy));
        }
    }
    let hull = convex_hull(&hull_points);
    let n = hull.len();
    let mut best: Option<(f64, OrientedBox)> = None;
    for i in 0..n {
        let (x0, y0) = hull[i];
        let (x1, y1) = hull[(i + 1) % n];
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = dx.hypot(dy);
        if len <= f64::EPSILON {
            continue;
        }
        let (ux, uy) = (dx / len, dy / len);
        let (vx, vy) = (-uy, ux);
        let (mut s0, mut s1, mut t0, mut t1) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for &(px, py) in &hull {
            let s = px * ux + py * uy;
            let t = px * vx + py * vy;
            s0 = s0.min(s);
            s1 = s1.max(s);
            t0 = t0.min(t);
            t1 = t1.max(t);
        }
        let area = (s1 - s0) * (t1 - t0);
        if best.as_ref().is_some_and(|(a, _)| *a <= area + 1e-9) {
            continue;
        }
        let (sm, tm) = (f64::midpoint(s0, s1), f64::midpoint(t0, t1));
        let center = Point {
            x: sm * ux + tm * vx,
            y: sm * uy + tm * vy,
        };
        // Pixel direction (ux, uy) with y down is the angle atan2(-uy, ux) as seen.
        let angle = (-uy).atan2(ux).to_degrees();
        let rect = OrientedBox {
            center,
            size: Size {
                width: s1 - s0,
                height: t1 - t0,
            },
            angle,
        };
        best = Some((area, normalize(rect)));
    }
    best.map(|(_, b)| b)
}

/// The same rectangle with the angle in `(-90, 90]`; near zero angles snap to exactly zero so
/// axis aligned regions give axis aligned boxes.
fn normalize(mut b: OrientedBox) -> OrientedBox {
    b.angle = line_angle(b.angle);
    // A rectangle turned by 90 degrees is the same rectangle with its sides swapped; keep the
    // angle in (-45, 45] here, text_box decides the reading direction.
    if b.angle > 45.0 {
        b.angle -= 90.0;
        std::mem::swap(&mut b.size.width, &mut b.size.height);
    } else if b.angle <= -45.0 {
        b.angle += 90.0;
        std::mem::swap(&mut b.size.width, &mut b.size.height);
    }
    if b.angle.abs() < 1e-9 {
        b.angle = 0.0;
    }
    b
}

/// The reading direction of a text rectangle: along its long side, in `(-90, 90]`, so vertical
/// text reads bottom to top (90 degrees, the usual direction of vertical dimension text). A
/// box whose long side stands upright but is less than [`VERTICAL_ASPECT`] times the short side
/// is taken as upright text. Text upside down (180 degrees) cannot be told from the box.
pub fn text_box(rect: OrientedBox) -> OrientedBox {
    let mut b = normalize(rect);
    // Now |angle| <= 45: width runs near horizontal.
    let (w, h) = (b.size.width, b.size.height);
    if h > w && h >= VERTICAL_ASPECT * w {
        // Long side near vertical: turn the reading direction by 90 degrees.
        b.angle = line_angle(b.angle + 90.0);
        b.size = Size {
            width: h,
            height: w,
        };
    }
    b
}

/// `b` grown by `distance` on every side.
pub fn grow(b: &OrientedBox, distance: f64) -> OrientedBox {
    OrientedBox {
        size: Size {
            width: (b.size.width + 2.0 * distance).max(0.0),
            height: (b.size.height + 2.0 * distance).max(0.0),
        },
        ..*b
    }
}

/// Turns `p` about `center` by `degrees` counterclockwise as seen (y down).
pub fn rotate_point(p: Point, center: Point, degrees: f64) -> Point {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (dx, dy) = (p.x - center.x, p.y - center.y);
    Point {
        x: center.x + dx * cos + dy * sin,
        y: center.y - dx * sin + dy * cos,
    }
}

/// Connected regions (8 neighbours) of the pixels where `mask` is true, in the order of their
/// first pixel in rows top to bottom. `mask` holds `width * height` values, rows top to bottom.
#[allow(clippy::many_single_char_names, reason = "pixel coordinates")]
pub fn components(mask: &[bool], width: u32, height: u32) -> Vec<Vec<(u32, u32)>> {
    let (w, h) = (width as usize, height as usize);
    if mask.len() != w * h {
        return Vec::new();
    }
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut region = Vec::new();
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            #[allow(clippy::cast_possible_truncation, reason = "x < width, y < height")]
            region.push((x as u32, y as u32));
            for dy in [-1isize, 0, 1] {
                for dx in [-1isize, 0, 1] {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let (Some(nx), Some(ny)) = (x.checked_add_signed(dx), y.checked_add_signed(dy))
                    else {
                        continue;
                    };
                    if nx >= w || ny >= h {
                        continue;
                    }
                    let j = ny * w + nx;
                    if mask[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        region.sort_by_key(|&(x, y)| (y, x));
        out.push(region);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    fn rect_pixels(x0: u32, y0: u32, w: u32, h: u32) -> Vec<(u32, u32)> {
        (y0..y0 + h)
            .flat_map(|y| (x0..x0 + w).map(move |x| (x, y)))
            .collect()
    }

    #[test]
    fn angles_map_into_their_ranges() {
        for (input, signed, line) in [
            (0.0, 0.0, 0.0),
            (90.0, 90.0, 90.0),
            (180.0, 180.0, 0.0),
            (270.0, -90.0, 90.0),
            (-90.0, -90.0, 90.0),
            (135.0, 135.0, -45.0),
            (-135.0, -135.0, 45.0),
            (360.0, 0.0, 0.0),
        ] {
            assert!(near(signed_angle(input), signed, 1e-9), "{input}");
            assert!(near(line_angle(input), line, 1e-9), "{input}");
        }
    }

    #[test]
    fn axis_aligned_pixels_give_an_axis_aligned_box() {
        let b = min_area_box(&rect_pixels(10, 20, 30, 8)).unwrap();
        assert_eq!(b.angle, 0.0);
        assert!(near(b.center.x, 25.0, 1e-9) && near(b.center.y, 24.0, 1e-9));
        assert!(near(b.size.width, 30.0, 1e-9) && near(b.size.height, 8.0, 1e-9));
        assert!(min_area_box(&[]).is_none());
        let one = min_area_box(&[(3, 4)]).unwrap();
        assert!(near(one.size.width, 1.0, 1e-9) && near(one.center.x, 3.5, 1e-9));
    }

    // FR-REC-04: the reading direction of a box, table driven.
    #[test]
    fn the_long_side_is_the_reading_direction() {
        let b = |w: f64, h: f64, angle: f64| OrientedBox {
            center: Point { x: 0.0, y: 0.0 },
            size: Size {
                width: w,
                height: h,
            },
            angle,
        };
        // (box, expected angle, expected width, expected height)
        for (input, angle, width, height) in [
            (b(30.0, 8.0, 0.0), 0.0, 30.0, 8.0),
            (b(8.0, 30.0, 0.0), 90.0, 30.0, 8.0),
            (b(30.0, 8.0, 90.0), 90.0, 30.0, 8.0),
            (b(30.0, 8.0, -90.0), 90.0, 30.0, 8.0),
            (b(30.0, 8.0, 180.0), 0.0, 30.0, 8.0),
            (b(30.0, 8.0, 30.0), 30.0, 30.0, 8.0),
            (b(30.0, 8.0, 120.0), -60.0, 30.0, 8.0),
            // A single digit: taller than wide, but upright.
            (b(6.0, 8.0, 0.0), 0.0, 6.0, 8.0),
            (b(8.0, 6.0, 90.0), 0.0, 6.0, 8.0),
        ] {
            let t = text_box(input);
            assert!(
                near(t.angle, angle, 1e-9)
                    && near(t.size.width, width, 1e-9)
                    && near(t.size.height, height, 1e-9),
                "{input:?} gave {t:?}"
            );
        }
    }

    // A rectangle drawn turned by 30 degrees is found with its angle and size.
    #[test]
    fn rotated_pixels_give_a_rotated_box() {
        let center = Point { x: 50.0, y: 50.0 };
        let target = OrientedBox {
            center,
            size: Size {
                width: 60.0,
                height: 12.0,
            },
            angle: 30.0,
        };
        let pixels: Vec<(u32, u32)> = (0..100u32)
            .flat_map(|y| (0..100u32).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = Point {
                    x: f64::from(x) + 0.5,
                    y: f64::from(y) + 0.5,
                };
                let q = rotate_point(p, center, -30.0);
                (q.x - center.x).abs() <= 30.0 && (q.y - center.y).abs() <= 6.0
            })
            .collect();
        let found = text_box(min_area_box(&pixels).unwrap());
        assert!(near(found.angle, target.angle, 2.0), "{found:?}");
        assert!(near(found.size.width, 60.0, 2.5), "{found:?}");
        assert!(near(found.size.height, 12.0, 2.5), "{found:?}");
        assert!(near(found.center.x, 50.0, 1.0) && near(found.center.y, 50.0, 1.0));
    }

    #[test]
    fn corners_follow_the_angle() {
        let b = OrientedBox {
            center: Point { x: 10.0, y: 10.0 },
            size: Size {
                width: 4.0,
                height: 2.0,
            },
            angle: 90.0,
        };
        // Read bottom to top: 4 tall, 2 wide.
        let (x0, y0, x1, y1) = bounds(&b);
        assert!(near(x1 - x0, 2.0, 1e-9) && near(y1 - y0, 4.0, 1e-9));
        assert!(near(x0, 9.0, 1e-9) && near(y0, 8.0, 1e-9));
        // A point right of the center turned by 90 degrees counterclockwise as seen is above it.
        let p = rotate_point(Point { x: 11.0, y: 10.0 }, b.center, 90.0);
        assert!(near(p.x, 10.0, 1e-9) && near(p.y, 9.0, 1e-9));
    }

    #[test]
    fn overlap_of_bounds() {
        let b = |x: f64| OrientedBox {
            center: Point { x, y: 0.0 },
            size: Size {
                width: 10.0,
                height: 10.0,
            },
            angle: 0.0,
        };
        assert!(near(bounds_iou(&b(0.0), &b(0.0)), 1.0, 1e-9));
        assert!(near(bounds_iou(&b(0.0), &b(5.0)), 1.0 / 3.0, 1e-9));
        assert_eq!(bounds_iou(&b(0.0), &b(20.0)), 0.0);
    }

    #[test]
    fn components_are_eight_connected_and_ordered() {
        #[rustfmt::skip]
        let mask = [
            true,  false, false, true,
            false, true,  false, true,
            false, false, false, false,
            true,  true,  false, false,
        ];
        let found = components(&mask, 4, 4);
        assert_eq!(
            found,
            vec![
                vec![(0, 0), (1, 1)],
                vec![(3, 0), (3, 1)],
                vec![(0, 3), (1, 3)],
            ]
        );
        assert_eq!(components(&mask, 3, 3), Vec::<Vec<(u32, u32)>>::new());
    }
}
