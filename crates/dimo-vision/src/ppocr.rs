//! Pre and post processing of the PP-OCR text detection and recognition models (D-40),
//! without the inference runtime, so it is tested in every build.
//!
//! - **Detection** ([`det_input`], [`db_boxes`]): the gray image, scaled to sides that are
//!   multiples of 32, normalized per channel; the model returns a probability map of text.
//!   Regions above [`DbParams::threshold`] whose mean probability reaches
//!   [`DbParams::box_threshold`] become boxes ([`crate::boxes::min_area_box`]), grown by the
//!   unclip distance (area times [`DbParams::unclip_ratio`] over the perimeter) and scaled back.
//! - **Recognition** ([`rec_crop`], [`rec_input`], [`ctc_decode`]): each box is cut out turned
//!   upright, scaled to a height of [`REC_HEIGHT`] pixels and normalized to `[-1, 1]`; the model
//!   returns class probabilities per time step, decoded greedily (CTC: repeated classes
//!   collapse, class 0 is the blank) with the model's character list ([`Charset`]).
//!
//! A drawing uses few characters (spec 08 stage 2): [`Charset::restrict_to_drawings`] keeps
//! only those, so a smudge is not read as a rare character.

use dimo_core::geometry::{OrientedBox, Point, Size};
use image::{GrayImage, Luma};

use crate::boxes::{components, corners, grow, min_area_box, text_box};
use crate::preprocess::WHITE;

/// Per channel mean of the detection model input (on values from 0 to 1).
const DET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
/// Per channel standard deviation of the detection model input.
const DET_STD: [f32; 3] = [0.229, 0.224, 0.225];

/// The detection model input: NCHW, batch 1, three equal channels.
#[derive(Debug, Clone, PartialEq)]
pub struct DetInput {
    /// `3 * height * width` values.
    pub data: Vec<f32>,
    /// Width of the scaled image, a multiple of 32.
    pub width: u32,
    /// Height of the scaled image, a multiple of 32.
    pub height: u32,
    /// Original width over scaled width.
    pub scale_x: f64,
    /// Original height over scaled height.
    pub scale_y: f64,
}

/// A side scaled by `factor` and rounded to a multiple of 32, at least 32.
fn side32(side: u32, factor: f64) -> u32 {
    #[allow(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "bounded"
    )]
    let scaled = (f64::from(side) * factor / 32.0).round().max(1.0) as u32;
    scaled * 32
}

/// The input of the detection model for `img`: the longer side at most `max_side` pixels
/// (never enlarged), both sides multiples of 32.
pub fn det_input(img: &GrayImage, max_side: u32) -> DetInput {
    let (w, h) = img.dimensions();
    let longer = w.max(h).max(1);
    let factor = if longer > max_side {
        f64::from(max_side) / f64::from(longer)
    } else {
        1.0
    };
    let (sw, sh) = (side32(w, factor), side32(h, factor));
    let scaled = if (sw, sh) == (w, h) {
        img.clone()
    } else {
        image::imageops::resize(img, sw, sh, image::imageops::FilterType::Triangle)
    };
    let plane = (sw as usize) * (sh as usize);
    let mut data = vec![0f32; 3 * plane];
    for (i, p) in scaled.pixels().enumerate() {
        let v = f32::from(p.0[0]) / 255.0;
        for c in 0..3 {
            data[c * plane + i] = (v - DET_MEAN[c]) / DET_STD[c];
        }
    }
    DetInput {
        data,
        width: sw,
        height: sh,
        scale_x: f64::from(w.max(1)) / f64::from(sw),
        scale_y: f64::from(h.max(1)) / f64::from(sh),
    }
}

/// Settings of the box extraction from the probability map (the published PP-OCR defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DbParams {
    /// A pixel is text if its probability is above this.
    pub threshold: f32,
    /// A region is kept if its mean probability is at least this.
    pub box_threshold: f32,
    /// How far a region is grown: area times this over perimeter.
    pub unclip_ratio: f64,
    /// Regions whose short side is below this many pixels are dropped.
    pub min_side: f64,
}

impl Default for DbParams {
    fn default() -> Self {
        Self {
            threshold: 0.3,
            box_threshold: 0.6,
            unclip_ratio: 1.5,
            min_side: 3.0,
        }
    }
}

/// Text boxes from the probability map `prob` (`width * height` values, rows top to bottom)
/// of a [`det_input`] with scale factors `scale_x`, `scale_y`; boxes in pixel space of the
/// original image, each in its reading direction ([`text_box`]), in the order of their first
/// pixel.
pub fn db_boxes(
    prob: &[f32],
    width: u32,
    height: u32,
    scale_x: f64,
    scale_y: f64,
    params: &DbParams,
) -> Vec<OrientedBox> {
    let mask: Vec<bool> = prob.iter().map(|&p| p > params.threshold).collect();
    let mut out = Vec::new();
    for region in components(&mask, width, height) {
        #[allow(clippy::cast_precision_loss, reason = "pixel counts")]
        let mean = region
            .iter()
            .map(|&(x, y)| prob[(y as usize) * (width as usize) + x as usize])
            .sum::<f32>()
            / region.len() as f32;
        if mean < params.box_threshold {
            continue;
        }
        let Some(b) = min_area_box(&region) else {
            continue;
        };
        if b.size.width.min(b.size.height) < params.min_side {
            continue;
        }
        let area = b.size.width * b.size.height;
        let perimeter = 2.0 * (b.size.width + b.size.height);
        let grown = grow(&b, area * params.unclip_ratio / perimeter);
        if grown.size.width.min(grown.size.height) < params.min_side + 2.0 {
            continue;
        }
        out.push(text_box(scale_box(&grown, scale_x, scale_y)));
    }
    out
}

/// `b` with x scaled by `sx` and y by `sy` (the scale of a [`DetInput`] back to the image).
pub fn scale_box(b: &OrientedBox, sx: f64, sy: f64) -> OrientedBox {
    let c = corners(b).map(|p| Point {
        x: p.x * sx,
        y: p.y * sy,
    });
    let center = Point {
        x: f64::midpoint(c[0].x, c[2].x),
        y: f64::midpoint(c[0].y, c[2].y),
    };
    let (ux, uy) = (c[1].x - c[0].x, c[1].y - c[0].y);
    let (vx, vy) = (c[3].x - c[0].x, c[3].y - c[0].y);
    OrientedBox {
        center,
        size: Size {
            width: ux.hypot(uy),
            height: vx.hypot(vy),
        },
        angle: (-uy).atan2(ux).to_degrees(),
    }
}

/// Height of the recognition model input in pixels (PP-OCRv3 and later).
pub const REC_HEIGHT: u32 = 48;

/// Widest recognition input in pixels; longer lines are squeezed.
pub const REC_MAX_WIDTH: u32 = 1280;

/// Narrowest recognition input in pixels.
const REC_MIN_WIDTH: u32 = 16;

/// The text of `b` in `img`, turned so it reads left to right, scaled to `height` pixels high
/// with the aspect kept (width between 16 and `max_width`). Bilinear; white outside `img`.
#[allow(clippy::many_single_char_names, reason = "geometry")]
pub fn rec_crop(img: &GrayImage, b: &OrientedBox, height: u32, max_width: u32) -> GrayImage {
    let aspect = if b.size.height > 0.0 {
        b.size.width / b.size.height
    } else {
        1.0
    };
    #[allow(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "clamped"
    )]
    let width = (f64::from(height) * aspect).round().clamp(
        f64::from(REC_MIN_WIDTH),
        f64::from(max_width.max(REC_MIN_WIDTH)),
    ) as u32;
    let mut out = GrayImage::from_pixel(width, height, Luma([WHITE]));
    let (sin, cos) = b.angle.to_radians().sin_cos();
    let (ux, uy) = (cos, -sin); // reading direction
    let (vx, vy) = (sin, cos); // down the line
    for v in 0..height {
        let t = (f64::from(v) + 0.5) / f64::from(height) * b.size.height - b.size.height / 2.0;
        for u in 0..width {
            let s = (f64::from(u) + 0.5) / f64::from(width) * b.size.width - b.size.width / 2.0;
            let x = b.center.x + s * ux + t * vx;
            let y = b.center.y + s * uy + t * vy;
            out.put_pixel(u, v, Luma([bilinear(img, x, y)]));
        }
    }
    out
}

/// The value of `img` at the point `(x, y)` of pixel space, bilinear; white outside.
#[allow(clippy::many_single_char_names, reason = "geometry")]
fn bilinear(img: &GrayImage, x: f64, y: f64) -> u8 {
    let (w, h) = (i64::from(img.width()), i64::from(img.height()));
    let (fx, fy) = (x - 0.5, y - 0.5);
    #[allow(clippy::cast_possible_truncation, reason = "floor of a pixel position")]
    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
    let (ax, ay) = (fx - fx.floor(), fy - fy.floor());
    let at = |xi: i64, yi: i64| -> f64 {
        if xi < 0 || yi < 0 || xi >= w || yi >= h {
            f64::from(WHITE)
        } else {
            #[allow(
                clippy::cast_sign_loss,
                clippy::cast_possible_truncation,
                reason = "checked"
            )]
            f64::from(img.get_pixel(xi as u32, yi as u32).0[0])
        }
    };
    let v = at(x0, y0) * (1.0 - ax) * (1.0 - ay)
        + at(x0 + 1, y0) * ax * (1.0 - ay)
        + at(x0, y0 + 1) * (1.0 - ax) * ay
        + at(x0 + 1, y0 + 1) * ax * ay;
    #[allow(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "0 to 255"
    )]
    let out = v.round().clamp(0.0, 255.0) as u8;
    out
}

/// The recognition model input of one crop: NCHW, batch 1, three equal channels, values
/// `(v / 255 - 0.5) / 0.5`.
pub fn rec_input(crop: &GrayImage) -> Vec<f32> {
    let plane = (crop.width() as usize) * (crop.height() as usize);
    let mut data = vec![0f32; 3 * plane];
    for (i, p) in crop.pixels().enumerate() {
        let v = (f32::from(p.0[0]) / 255.0 - 0.5) / 0.5;
        for c in 0..3 {
            data[c * plane + i] = v;
        }
    }
    data
}

/// The characters of a recognition model: class 0 is the CTC blank, class `i + 1` is
/// character `i` of the dictionary file, and models that read spaces have a space as the last
/// class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charset {
    /// The character of each class; the blank is `None`.
    classes: Vec<Option<String>>,
    /// Classes decoding may choose.
    allowed: Vec<bool>,
}

/// Characters a technical drawing uses besides ASCII (spec 08 stage 2).
const DRAWING_EXTRA: &str = "±°×Ø⌀øµΦφ∅′″";

impl Charset {
    /// The character list of the dictionary file `text` (one character per line) for a model
    /// with `classes` output classes: `lines + 2` with the space class, `lines + 1` without.
    /// `None` if the counts do not fit.
    pub fn from_dictionary(text: &str, classes: usize) -> Option<Self> {
        let lines: Vec<&str> = text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        // A file that ends with a line break has an empty last entry.
        let lines: &[&str] = match lines.split_last() {
            Some((&"", rest)) => rest,
            _ => &lines,
        };
        let space = if classes == lines.len() + 2 {
            true
        } else if classes == lines.len() + 1 {
            false
        } else {
            return None;
        };
        let mut list: Vec<Option<String>> = Vec::with_capacity(classes);
        list.push(None);
        list.extend(lines.iter().map(|l| Some((*l).to_owned())));
        if space {
            list.push(Some(" ".to_owned()));
        }
        Some(Self {
            allowed: vec![true; list.len()],
            classes: list,
        })
    }

    /// Number of classes, the blank included.
    pub fn len(&self) -> usize {
        self.classes.len()
    }

    /// True if there is no class at all.
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }

    /// Allows only characters of `keep` (and the blank).
    #[must_use]
    pub fn restrict(mut self, keep: impl Fn(&str) -> bool) -> Self {
        for (allowed, class) in self.allowed.iter_mut().zip(&self.classes) {
            *allowed = class.as_deref().is_none_or(&keep);
        }
        self
    }

    /// Allows only what a technical drawing uses: printable ASCII and the drawing symbols.
    #[must_use]
    pub fn restrict_to_drawings(self) -> Self {
        self.restrict(|s| {
            s.chars()
                .all(|c| (' '..='~').contains(&c) || DRAWING_EXTRA.contains(c))
        })
    }
}

/// Greedy CTC decoding of `steps` time steps of `charset.len()` class scores each (`scores`,
/// step after step). Scores that are not probabilities (a row that does not sum to 1) go
/// through a softmax first. Returns the text and its confidence, the mean probability of the
/// characters read (0 for no characters). `None` if the sizes do not fit.
pub fn ctc_decode(scores: &[f32], steps: usize, charset: &Charset) -> Option<(String, f32)> {
    let classes = charset.len();
    if classes == 0 || scores.len() != steps * classes {
        return None;
    }
    let mut text = String::new();
    let mut probs: Vec<f32> = Vec::new();
    let mut previous: Option<usize> = None;
    let mut row = vec![0f32; classes];
    for step in scores.chunks_exact(classes) {
        row.copy_from_slice(step);
        let sum: f32 = row.iter().sum();
        if (sum - 1.0).abs() > 0.01 || row.iter().any(|&p| p < 0.0) {
            softmax(&mut row);
        }
        let best = row
            .iter()
            .enumerate()
            .filter(|(i, _)| charset.allowed[*i])
            .fold(None::<(usize, f32)>, |best, (i, &p)| match best {
                Some((_, bp)) if bp >= p => best,
                _ => Some((i, p)),
            });
        let Some((class, p)) = best else {
            continue;
        };
        if class != 0
            && previous != Some(class)
            && let Some(Some(c)) = charset.classes.get(class)
        {
            text.push_str(c);
            probs.push(p);
        }
        previous = Some(class);
    }
    #[allow(clippy::cast_precision_loss, reason = "a few characters")]
    let confidence = if probs.is_empty() {
        0.0
    } else {
        probs.iter().sum::<f32>() / probs.len() as f32
    };
    Some((text, confidence))
}

fn softmax(row: &mut [f32]) {
    let max = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut sum = 0.0;
    for v in row.iter_mut() {
        *v = (*v - max).exp();
        sum += *v;
    }
    if sum > 0.0 {
        for v in row.iter_mut() {
            *v /= sum;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_input_has_sides_of_multiples_of_32() {
        // (width, height, max side) -> (scaled width, scaled height)
        for ((w, h, max), (sw, sh)) in [
            ((100, 50, 960), (96, 64)),
            ((2048, 2048, 2048), (2048, 2048)),
            ((2048, 1000, 960), (960, 480)),
            ((10, 10, 960), (32, 32)),
        ] {
            let input = det_input(&GrayImage::from_pixel(w, h, Luma([255])), max);
            assert_eq!((input.width, input.height), (sw, sh), "{w}x{h}");
            assert_eq!(input.data.len(), 3 * (sw * sh) as usize);
            assert!((input.scale_x - f64::from(w) / f64::from(sw)).abs() < 1e-12);
        }
        // White normalized per channel.
        let input = det_input(&GrayImage::from_pixel(32, 32, Luma([255])), 960);
        let plane = 32 * 32;
        assert!((input.data[0] - (1.0 - 0.485) / 0.229).abs() < 1e-5);
        assert!((input.data[2 * plane] - (1.0 - 0.406) / 0.225).abs() < 1e-5);
    }

    fn map(width: u32, height: u32, rects: &[(u32, u32, u32, u32, f32)]) -> Vec<f32> {
        let mut prob = vec![0.0f32; (width * height) as usize];
        for &(x0, y0, w, h, p) in rects {
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    prob[(y * width + x) as usize] = p;
                }
            }
        }
        prob
    }

    // The box extraction, table driven: kept regions, dropped weak and tiny ones, growth and
    // scale.
    #[test]
    fn boxes_come_from_the_probability_map() {
        let prob = map(
            100,
            60,
            &[
                (10, 10, 40, 8, 0.9),  // a line of text
                (70, 10, 6, 30, 0.95), // vertical text
                (10, 40, 30, 8, 0.4),  // too weak on average
                (60, 50, 2, 2, 0.99),  // too small
            ],
        );
        let boxes = db_boxes(&prob, 100, 60, 2.0, 2.0, &DbParams::default());
        assert_eq!(boxes.len(), 2, "{boxes:?}");
        let line = boxes[0];
        // 40 x 8 grows by 40 * 8 * 1.5 / 96 = 5 on each side, then doubles.
        assert_eq!(line.angle, 0.0);
        assert!((line.size.width - 100.0).abs() < 1e-6 && (line.size.height - 36.0).abs() < 1e-6);
        assert!((line.center.x - 60.0).abs() < 1e-6 && (line.center.y - 28.0).abs() < 1e-6);
        assert_eq!(boxes[1].angle, 90.0);
        assert!(boxes[1].size.width > boxes[1].size.height);
    }

    #[test]
    fn scaling_keeps_the_angle_for_equal_factors() {
        let b = OrientedBox {
            center: Point { x: 10.0, y: 20.0 },
            size: Size {
                width: 8.0,
                height: 2.0,
            },
            angle: 30.0,
        };
        let s = scale_box(&b, 2.0, 2.0);
        assert!((s.angle - 30.0).abs() < 1e-9);
        assert!((s.size.width - 16.0).abs() < 1e-9 && (s.center.y - 40.0).abs() < 1e-9);
    }

    // FR-REC-04: a turned box is cut out reading left to right.
    #[test]
    fn crops_are_turned_upright() {
        // Vertical text read bottom to top: ink at the bottom end of the box is its start.
        let mut img = GrayImage::from_pixel(40, 100, Luma([255]));
        for y in 80..90 {
            for x in 15..25 {
                img.put_pixel(x, y, Luma([0]));
            }
        }
        let b = OrientedBox {
            center: Point { x: 20.0, y: 50.0 },
            size: Size {
                width: 80.0,
                height: 20.0,
            },
            angle: 90.0,
        };
        let crop = rec_crop(&img, &b, 20, 400);
        assert_eq!(crop.dimensions(), (80, 20));
        // The ink is at the start (left) of the crop, not at its end.
        let dark = |x: u32| crop.get_pixel(x, 10).0[0] < 128;
        assert!(dark(5) && !dark(75));
        // Inputs are normalized to [-1, 1].
        let data = rec_input(&crop);
        assert_eq!(data.len(), 3 * 80 * 20);
        assert!(data.iter().all(|v| (-1.0..=1.0).contains(v)));
        // Very wide boxes are squeezed to the widest input.
        let wide = OrientedBox {
            size: Size {
                width: 2000.0,
                height: 10.0,
            },
            ..b
        };
        assert_eq!(rec_crop(&img, &wide, 48, 1280).width(), 1280);
    }

    fn charset() -> Charset {
        Charset::from_dictionary("0\n1\n2\nØ\n中\n", 7).unwrap()
    }

    #[test]
    fn dictionaries_fit_the_model() {
        assert_eq!(charset().len(), 7); // blank, 5 characters, space
        assert_eq!(Charset::from_dictionary("0\r\n1\r\n", 3).unwrap().len(), 3);
        assert!(Charset::from_dictionary("0\n1\n", 9).is_none());
    }

    // CTC decoding, table driven: repeats collapse, blanks separate, restricted classes are
    // never chosen.
    #[test]
    fn ctc_decoding() {
        // classes: 0 blank, 1 '0', 2 '1', 3 '2', 4 'Ø', 5 '中', 6 ' '
        let one_hot = |classes: &[usize]| -> Vec<f32> {
            classes
                .iter()
                .flat_map(|&c| (0..7).map(move |i| if i == c { 0.9 } else { 0.1 / 6.0 }))
                .collect()
        };
        for (steps, text) in [
            (vec![2, 2, 0, 2, 1], "110"),
            (vec![4, 3, 3, 6, 1], "Ø2 0"),
            (vec![0, 0, 0], ""),
            (vec![5, 1], "中0"),
        ] {
            let (got, confidence) = ctc_decode(&one_hot(&steps), steps.len(), &charset()).unwrap();
            assert_eq!(got, text, "{steps:?}");
            if !text.is_empty() {
                assert!((confidence - 0.9).abs() < 1e-5);
            }
        }
        // Restricted to drawings: the second best class wins instead of '中'.
        let mut scores = vec![0.0f32; 7];
        scores[5] = 0.6;
        scores[2] = 0.3;
        scores[0] = 0.1;
        let restricted = charset().restrict_to_drawings();
        assert_eq!(
            ctc_decode(&scores, 1, &restricted).unwrap(),
            ("1".to_owned(), 0.3)
        );
        // Logits go through a softmax.
        let (text, confidence) =
            ctc_decode(&[0.0, 5.0, 0.0, 0.0, 0.0, 0.0, 0.0], 1, &charset()).unwrap();
        assert_eq!(text, "0");
        assert!(confidence > 0.9 && confidence < 1.0);
        assert!(ctc_decode(&[0.0; 5], 1, &charset()).is_none());
    }
}
