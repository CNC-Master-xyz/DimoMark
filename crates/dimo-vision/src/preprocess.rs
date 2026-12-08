//! Image preprocessing for scans (FR-REC-05, spec 08 stage 2): deskew, denoise, binarize.
//!
//! Pure functions on 8 bit gray images, dark text on a light background. Raster sheets get
//! them before OCR; a rendered PDF sheet is clean already and gets none.

use image::{GrayImage, Luma};

/// Background value of new pixels (paper).
pub const WHITE: u8 = 255;

/// Pixels below this value count as ink for the skew estimate and the speckle removal.
pub const INK: u8 = 128;

/// What [`clean`] does to an image of a scan. Deskew is not here: it needs the whole sheet
/// and is applied tile by tile by [`crate::tiling::read_tiled`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cleaning {
    /// 3 by 3 median filter against salt and pepper noise.
    pub median: bool,
    /// Adaptive threshold to black and white ([`binarize`]).
    pub binarize: bool,
    /// Ink regions of at most this many pixels are removed after binarizing (0: none).
    pub max_speckle: u32,
}

impl Cleaning {
    /// Nothing changed: for rendered PDF sheets.
    pub const NONE: Self = Self {
        median: false,
        binarize: false,
        max_speckle: 0,
    };

    /// The default for scans and photos.
    pub const SCAN: Self = Self {
        median: true,
        binarize: true,
        max_speckle: 4,
    };
}

/// Applies `cleaning` to `img`: median, then binarize, then speckle removal.
pub fn clean(img: &GrayImage, cleaning: &Cleaning) -> GrayImage {
    let mut out = if cleaning.median {
        median3(img)
    } else {
        img.clone()
    };
    if cleaning.binarize {
        out = binarize(&out, BINARIZE_WINDOW, BINARIZE_OFFSET);
    }
    if cleaning.max_speckle > 0 {
        out = remove_speckles(&out, cleaning.max_speckle);
    }
    out
}

/// Side of the square window of the adaptive threshold in pixels. About two character heights
/// of 3.5 mm text at 300 dpi.
pub const BINARIZE_WINDOW: u32 = 41;

/// A pixel is ink if it is this share darker than the mean of its window.
pub const BINARIZE_OFFSET: f64 = 0.15;

/// 3 by 3 median filter; the border repeats the edge pixels.
pub fn median3(img: &GrayImage) -> GrayImage {
    let (w, h) = img.dimensions();
    let mut out = GrayImage::new(w, h);
    if w == 0 || h == 0 {
        return out;
    }
    let at = |x: i64, y: i64| -> u8 {
        #[allow(
            clippy::cast_sign_loss,
            clippy::cast_possible_truncation,
            reason = "clamped"
        )]
        let (cx, cy) = (
            x.clamp(0, i64::from(w) - 1) as u32,
            y.clamp(0, i64::from(h) - 1) as u32,
        );
        img.get_pixel(cx, cy).0[0]
    };
    for y in 0..h {
        for x in 0..w {
            let mut v = [0u8; 9];
            let mut i = 0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    v[i] = at(i64::from(x) + dx, i64::from(y) + dy);
                    i += 1;
                }
            }
            v.sort_unstable();
            out.put_pixel(x, y, Luma([v[4]]));
        }
    }
    out
}

/// Adaptive threshold (mean of a `window` by `window` square, FR-REC-05): a pixel becomes black
/// (0) if it is more than `offset` (share, 0 to 1) darker than the mean around it, else white.
/// Uneven lighting of a photo or a yellowed scan does not turn whole areas black.
pub fn binarize(img: &GrayImage, window: u32, offset: f64) -> GrayImage {
    let (w, h) = img.dimensions();
    let (wu, hu) = (w as usize, h as usize);
    let mut out = GrayImage::from_pixel(w, h, Luma([WHITE]));
    if wu == 0 || hu == 0 {
        return out;
    }
    // Integral image with one row and column of zeros in front.
    let mut sum = vec![0u64; (wu + 1) * (hu + 1)];
    for y in 0..hu {
        let mut row = 0u64;
        for x in 0..wu {
            #[allow(clippy::cast_possible_truncation, reason = "x < width, y < height")]
            let v = u64::from(img.get_pixel(x as u32, y as u32).0[0]);
            row += v;
            sum[(y + 1) * (wu + 1) + x + 1] = sum[y * (wu + 1) + x + 1] + row;
        }
    }
    let half = (window / 2) as usize;
    let factor = 1.0 - offset.clamp(0.0, 1.0);
    for y in 0..hu {
        let (y0, y1) = (y.saturating_sub(half), (y + half + 1).min(hu));
        for x in 0..wu {
            let (x0, x1) = (x.saturating_sub(half), (x + half + 1).min(wu));
            let total = sum[y1 * (wu + 1) + x1] + sum[y0 * (wu + 1) + x0]
                - sum[y0 * (wu + 1) + x1]
                - sum[y1 * (wu + 1) + x0];
            let count = ((x1 - x0) * (y1 - y0)) as u64;
            #[allow(clippy::cast_possible_truncation, reason = "x < width, y < height")]
            let v = u64::from(img.get_pixel(x as u32, y as u32).0[0]);
            #[allow(clippy::cast_precision_loss, reason = "sums of a few million bytes")]
            let dark = (v * count) as f64 <= total as f64 * factor;
            if dark {
                #[allow(clippy::cast_possible_truncation, reason = "x < width, y < height")]
                out.put_pixel(x as u32, y as u32, Luma([0]));
            }
        }
    }
    out
}

/// Removes ink regions (8 neighbours, value below [`INK`]) of at most `max_area` pixels: dust
/// and scanner noise. Larger regions (characters, lines) stay.
pub fn remove_speckles(img: &GrayImage, max_area: u32) -> GrayImage {
    let (w, h) = img.dimensions();
    let mask: Vec<bool> = img.pixels().map(|p| p.0[0] < INK).collect();
    let mut out = img.clone();
    for region in crate::boxes::components(&mask, w, h) {
        if region.len() <= max_area as usize {
            for (x, y) in region {
                out.put_pixel(x, y, Luma([WHITE]));
            }
        }
    }
    out
}

/// `img` turned by `degrees` counterclockwise as seen, about its center, on a canvas of the
/// same size. New pixels are white. Nearest neighbour sampling, so values are kept as they are.
pub fn rotate(img: &GrayImage, degrees: f64) -> GrayImage {
    let (w, h) = img.dimensions();
    if degrees == 0.0 {
        return img.clone();
    }
    let mut out = GrayImage::from_pixel(w, h, Luma([WHITE]));
    let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
    // Source of each output pixel: the output point turned back by -degrees.
    let (sin, cos) = (-degrees).to_radians().sin_cos();
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (f64::from(x) + 0.5 - cx, f64::from(y) + 0.5 - cy);
            let sx = cx + dx * cos + dy * sin;
            let sy = cy - dx * sin + dy * cos;
            if sx < 0.0 || sy < 0.0 {
                continue;
            }
            #[allow(
                clippy::cast_sign_loss,
                clippy::cast_possible_truncation,
                reason = "checked"
            )]
            let (ix, iy) = (sx.floor() as u32, sy.floor() as u32);
            if ix < w && iy < h {
                out.put_pixel(x, y, *img.get_pixel(ix, iy));
            }
        }
    }
    out
}

/// Largest skew [`estimate_skew`] looks for, in degrees either way.
pub const MAX_SKEW: f64 = 5.0;

/// Most ink pixels the skew estimate looks at; more are thinned out evenly.
const SKEW_SAMPLES: usize = 200_000;

/// The skew of the text lines of `img` in degrees, counterclockwise as seen, within
/// `max_degrees` either way (FR-REC-05). Projection profiles: the angle at which the ink,
/// projected across the lines, piles up most sharply. Coarse steps of 0.5 degrees, then 0.05.
/// Zero for an image without ink.
pub fn estimate_skew(img: &GrayImage, max_degrees: f64) -> f64 {
    let (w, h) = img.dimensions();
    let mut ink: Vec<(f64, f64)> = Vec::new();
    for (x, y, p) in img.enumerate_pixels() {
        if p.0[0] < INK {
            ink.push((f64::from(x) + 0.5, f64::from(y) + 0.5));
        }
    }
    if ink.is_empty() {
        return 0.0;
    }
    if ink.len() > SKEW_SAMPLES {
        let step = ink.len().div_ceil(SKEW_SAMPLES);
        ink = ink.into_iter().step_by(step).collect();
    }
    let diagonal = f64::from(w).hypot(f64::from(h));
    let score = |angle: f64| -> f64 {
        // Lines with skew s run along (cos s, -sin s); across them the coordinate
        // x sin s + y cos s is constant.
        let (sin, cos) = angle.to_radians().sin_cos();
        #[allow(
            clippy::cast_sign_loss,
            clippy::cast_possible_truncation,
            reason = "bounded"
        )]
        let bins = (2.0 * diagonal).ceil() as usize + 2;
        let mut histogram = vec![0u32; bins];
        for &(x, y) in &ink {
            #[allow(
                clippy::cast_sign_loss,
                clippy::cast_possible_truncation,
                reason = "shifted"
            )]
            let at = (x * sin + y * cos + diagonal).round().max(0.0) as usize;
            if let Some(slot) = histogram.get_mut(at) {
                *slot += 1;
            }
        }
        histogram.iter().map(|&c| f64::from(c) * f64::from(c)).sum()
    };
    let search = |from: f64, to: f64, step: f64| -> f64 {
        let mut best: (f64, f64) = (f64::NEG_INFINITY, 0.0);
        #[allow(
            clippy::cast_sign_loss,
            clippy::cast_possible_truncation,
            reason = "small"
        )]
        let steps = ((to - from) / step).round() as i64;
        for i in 0..=steps {
            #[allow(clippy::cast_precision_loss, reason = "small")]
            let angle = from + step * i as f64;
            let s = score(angle);
            // Ties go to the angle nearest zero: no turn unless it helps.
            if s > best.0 || (s >= best.0 && angle.abs() < best.1.abs()) {
                best = (s, angle);
            }
        }
        best.1
    };
    let coarse = search(-max_degrees, max_degrees, 0.5);
    let fine = search(coarse - 0.5, coarse + 0.5, 0.05);
    (fine * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(w: u32, h: u32) -> GrayImage {
        GrayImage::from_pixel(w, h, Luma([WHITE]))
    }

    fn fill(img: &mut GrayImage, x0: u32, y0: u32, w: u32, h: u32, v: u8) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                img.put_pixel(x, y, Luma([v]));
            }
        }
    }

    fn ink_count(img: &GrayImage) -> usize {
        img.pixels().filter(|p| p.0[0] < INK).count()
    }

    // FR-REC-05: the median removes lone pixels and keeps solid shapes, table driven.
    #[test]
    fn median_removes_salt_and_pepper() {
        // (description, dark rectangles as (x, y, w, h), ink pixels after the filter)
        type Rects<'a> = &'a [(u32, u32, u32, u32)];
        let cases: [(&str, Rects<'_>, usize); 4] = [
            ("empty", &[], 0),
            ("one pixel", &[(5, 5, 1, 1)], 0),
            ("two pixels", &[(5, 5, 2, 1)], 0),
            ("solid block", &[(4, 4, 5, 5)], 21),
        ];
        for (name, rects, expected) in cases {
            let mut img = white(16, 16);
            for &(x, y, w, h) in rects {
                fill(&mut img, x, y, w, h, 0);
            }
            // A 5 by 5 block loses its four corners.
            assert_eq!(ink_count(&median3(&img)), expected, "{name}");
        }
        // A white pixel in a dark area is filled.
        let mut dark = GrayImage::from_pixel(8, 8, Luma([0]));
        dark.put_pixel(4, 4, Luma([WHITE]));
        assert_eq!(ink_count(&median3(&dark)), 64);
    }

    // FR-REC-05: the adaptive threshold finds text on an uneven background, table driven.
    #[test]
    fn binarize_follows_the_background() {
        // (background left, background right, text value, text found)
        for (left, right, text, found) in [
            (255u8, 255u8, 0u8, true),
            (250, 150, 100, true), // shadow on the right: text still darker than around it
            (200, 200, 190, false), // barely darker: not ink
            (255, 255, 255, false),
        ] {
            let mut img = GrayImage::new(120, 60);
            for (x, _, p) in img.enumerate_pixels_mut() {
                let t = f64::from(x) / 119.0;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let v = (f64::from(left) * (1.0 - t) + f64::from(right) * t).round() as u8;
                *p = Luma([v]);
            }
            // A text bar on the dark right part, one on the light left part.
            fill(&mut img, 10, 25, 20, 6, text);
            fill(&mut img, 90, 25, 20, 6, text);
            let out = binarize(&img, BINARIZE_WINDOW, BINARIZE_OFFSET);
            let bar = |x: u32| out.get_pixel(x, 28).0[0] == 0;
            assert_eq!((bar(20), bar(100)), (found, found), "{left} {right} {text}");
            // The background never turns black, also where it is dark.
            assert_eq!(out.get_pixel(100, 5).0[0], WHITE, "{left} {right} {text}");
            assert!(out.pixels().all(|p| p.0[0] == 0 || p.0[0] == WHITE));
        }
    }

    #[test]
    fn speckles_go_and_characters_stay() {
        let mut img = white(40, 40);
        fill(&mut img, 2, 2, 1, 1, 0); // 1 pixel
        fill(&mut img, 10, 10, 2, 2, 0); // 4 pixels
        fill(&mut img, 20, 20, 3, 2, 0); // 6 pixels
        fill(&mut img, 30, 5, 1, 30, 0); // a line
        let out = remove_speckles(&img, 4);
        assert_eq!(ink_count(&out), 6 + 30);
        assert_eq!(ink_count(&remove_speckles(&img, 0)), ink_count(&img));
    }

    #[test]
    fn rotate_turns_counterclockwise_about_the_center() {
        let mut img = white(21, 21);
        // A mark right of the center.
        fill(&mut img, 15, 10, 1, 1, 0);
        let turned = rotate(&img, 90.0);
        // Counterclockwise as seen: right of the center goes above it.
        assert_eq!(turned.get_pixel(10, 5).0[0], 0);
        assert_eq!(ink_count(&turned), 1);
        assert_eq!(rotate(&img, 0.0), img);
        // Values are kept as they are (no blending).
        let mut gray = white(30, 30);
        fill(&mut gray, 10, 10, 10, 10, 77);
        assert!(
            rotate(&gray, 7.0)
                .pixels()
                .all(|p| p.0[0] == 77 || p.0[0] == WHITE)
        );
    }

    /// Text like lines of ink turned by `skew` degrees.
    fn lines(skew: f64) -> GrayImage {
        let mut img = white(400, 300);
        for row in 0..8 {
            for word in 0..6 {
                fill(&mut img, 30 + word * 55, 40 + row * 30, 45, 9, 0);
            }
        }
        rotate(&img, skew)
    }

    // FR-REC-05: deskew finds the angle of the lines, table driven.
    #[test]
    fn skew_is_found() {
        for skew in [0.0, 1.0, -2.5, 4.0, 0.3] {
            let found = estimate_skew(&lines(skew), MAX_SKEW);
            assert!((found - skew).abs() <= 0.15, "{skew}: {found}");
        }
        assert_eq!(estimate_skew(&white(50, 50), MAX_SKEW), 0.0);
    }

    #[test]
    fn clean_runs_the_chosen_steps() {
        let mut img = GrayImage::from_pixel(60, 60, Luma([230]));
        fill(&mut img, 10, 10, 30, 8, 60);
        fill(&mut img, 50, 50, 1, 1, 0);
        assert_eq!(clean(&img, &Cleaning::NONE), img);
        let out = clean(&img, &Cleaning::SCAN);
        assert_eq!(out.get_pixel(20, 14).0[0], 0);
        assert_eq!(out.get_pixel(50, 50).0[0], WHITE);
        assert_eq!(out.get_pixel(5, 5).0[0], WHITE);
    }
}
