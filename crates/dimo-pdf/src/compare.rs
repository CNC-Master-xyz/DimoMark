//! Raster difference of two drawing sheets (FR-RVC-02): where the ink of a new drawing revision
//! differs from the old one.
//!
//! Both sheets are rendered through the normal render path ([`RasterSource::render_region`]) at
//! one low, fixed resolution ([`DiffOptions::zoom`], capped by [`DiffOptions::max_side`]), the old
//! one through the alignment of the sheet pair ([`SheetMap`]), so pixel `(i, j)` of both images
//! shows the same point of the new sheet. A pixel is ink when its luminance is below
//! [`DiffOptions::ink_below`]. Ink of one image with no ink of the other within
//! [`DiffOptions::tolerance_px`] pixels is a difference, so a shift of a pixel or anti-aliasing
//! does not count. Differences are counted in square cells of [`DiffOptions::cell_px`] pixels;
//! cells with at least [`DiffOptions::min_pixels`] differences are marked, touching marked cells
//! are joined, and each group becomes one rectangle in sheet space of the new sheet.
//!
//! Everything after rendering is integer arithmetic in a fixed order, so the same two sheets
//! give the same rectangles on every run. Memory is bounded by two images of at most
//! `max_side` pixels per side.

use dimo_core::{Point, Rect, Size};

use crate::error::PdfError;
use crate::raster::RgbaImage;
use crate::source::RasterSource;

/// Maps points of an old sheet onto the new sheet: `new = scale * old + offset`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetMap {
    /// Uniform scale, positive.
    pub scale: f64,
    /// Shift along x after scaling, in sheet units of the new sheet.
    pub dx: f64,
    /// Shift along y after scaling.
    pub dy: f64,
}

impl SheetMap {
    /// The map that changes nothing.
    pub const IDENTITY: Self = Self {
        scale: 1.0,
        dx: 0.0,
        dy: 0.0,
    };

    /// The point of the new sheet for point `p` of the old sheet.
    pub fn apply(&self, p: Point) -> Point {
        Point {
            x: self.scale * p.x + self.dx,
            y: self.scale * p.y + self.dy,
        }
    }

    /// The point of the old sheet for point `p` of the new sheet.
    pub fn invert(&self, p: Point) -> Point {
        Point {
            x: (p.x - self.dx) / self.scale,
            y: (p.y - self.dy) / self.scale,
        }
    }

    /// The rectangle of the new sheet for rectangle `r` of the old sheet.
    pub fn apply_rect(&self, r: Rect) -> Rect {
        let o = self.apply(r.origin);
        Rect::new(
            o.x,
            o.y,
            r.size.width * self.scale,
            r.size.height * self.scale,
        )
    }

    /// True if the map is usable: finite numbers and a positive scale.
    pub fn is_valid(&self) -> bool {
        self.scale.is_finite() && self.scale > 0.0 && self.dx.is_finite() && self.dy.is_finite()
    }
}

/// Settings of [`raster_difference`]. The defaults are the ones the app uses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffOptions {
    /// Pixels per sheet unit: 0.5 is 36 dpi.
    pub zoom: f64,
    /// Longest image side in pixels; larger sheets are rendered at a lower zoom.
    pub max_side: u32,
    /// A pixel is ink if its luminance (0 to 255) is below this.
    pub ink_below: u8,
    /// Ink within this many pixels in the other image counts as the same.
    pub tolerance_px: u32,
    /// Side of a counting cell in pixels.
    pub cell_px: u32,
    /// Differing pixels a cell needs to be marked.
    pub min_pixels: u32,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            zoom: 0.5,
            max_side: 1600,
            ink_below: 160,
            tolerance_px: 1,
            cell_px: 6,
            min_pixels: 3,
        }
    }
}

/// A rectangle of whole pixels: columns `x..x + width`, rows `y..y + height`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    /// First column.
    pub x: u32,
    /// First row.
    pub y: u32,
    /// Columns.
    pub width: u32,
    /// Rows.
    pub height: u32,
}

/// Regions of the new sheet whose ink differs from the old sheet, see the module docs. `map`
/// takes points of the old sheet onto the new one. Rectangles are in sheet space of the new
/// sheet, sorted top to bottom, then left to right.
pub fn raster_difference(
    old: &dyn RasterSource,
    old_sheet: usize,
    new: &dyn RasterSource,
    new_sheet: usize,
    map: SheetMap,
    options: &DiffOptions,
) -> Result<Vec<Rect>, PdfError> {
    if !map.is_valid() {
        return Err(PdfError::InvalidRender(
            "the sheet map is not usable".into(),
        ));
    }
    let size = new.sheet_size(new_sheet)?;
    let zoom = diff_zoom(size, options);
    let new_image = new.render_region(new_sheet, Rect::full(size), zoom)?;
    // The part of the old sheet that the map puts onto the new sheet, at the zoom that gives
    // the same pixel grid.
    let origin = map.invert(Point { x: 0.0, y: 0.0 });
    let old_region = Rect::new(
        origin.x,
        origin.y,
        size.width / map.scale,
        size.height / map.scale,
    );
    let old_image = old.render_region(old_sheet, old_region, zoom * map.scale)?;
    let cells = ink_difference(&old_image, &new_image, options);
    Ok(cells
        .into_iter()
        .map(|c| {
            Rect::new(
                f64::from(c.x) / zoom,
                f64::from(c.y) / zoom,
                f64::from(c.width) / zoom,
                f64::from(c.height) / zoom,
            )
        })
        .collect())
}

/// The zoom of a sheet of `size`: [`DiffOptions::zoom`], lowered so the longer side fits
/// [`DiffOptions::max_side`].
pub fn diff_zoom(size: Size, options: &DiffOptions) -> f64 {
    let longest = size.width.max(size.height).max(1.0);
    options
        .zoom
        .min(f64::from(options.max_side.max(1)) / longest)
}

/// Groups of differing ink between two images of the same pixel grid, as pixel rectangles
/// (see the module docs). Images of different sizes are compared on their common part.
pub fn ink_difference(old: &RgbaImage, new: &RgbaImage, options: &DiffOptions) -> Vec<PixelRect> {
    let width = old.width().min(new.width());
    let height = old.height().min(new.height());
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let old_ink = ink_mask(old, width, height, options.ink_below);
    let new_ink = ink_mask(new, width, height, options.ink_below);
    let r = options.tolerance_px;
    let old_near = dilate(&old_ink, width, height, r);
    let new_near = dilate(&new_ink, width, height, r);
    let cell = options.cell_px.max(1);
    let (cols, rows) = (width.div_ceil(cell), height.div_ceil(cell));
    let mut counts = vec![0u32; (cols * rows) as usize];
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) as usize;
            if (new_ink[i] && !old_near[i]) || (old_ink[i] && !new_near[i]) {
                counts[((y / cell) * cols + x / cell) as usize] += 1;
            }
        }
    }
    let marked: Vec<bool> = counts.iter().map(|&c| c >= options.min_pixels).collect();
    groups(&marked, cols, rows)
        .into_iter()
        .map(|(c0, r0, c1, r1)| {
            let x = c0 * cell;
            let y = r0 * cell;
            PixelRect {
                x,
                y,
                width: ((c1 + 1) * cell).min(width) - x,
                height: ((r1 + 1) * cell).min(height) - y,
            }
        })
        .collect()
}

/// Ink pixels of the top left `width` by `height` part of `image`. Transparent pixels are
/// paper.
fn ink_mask(image: &RgbaImage, width: u32, height: u32, ink_below: u8) -> Vec<bool> {
    let bytes = image.as_bytes();
    let stride = image.width() as usize * 4;
    let mut out = Vec::with_capacity((width * height) as usize);
    for y in 0..height as usize {
        let row = &bytes[y * stride..];
        for x in 0..width as usize {
            let p = &row[x * 4..x * 4 + 4];
            // Integer luminance (ITU-R BT.601 weights), blended onto white by alpha.
            let luma =
                (299 * u32::from(p[0]) + 587 * u32::from(p[1]) + 114 * u32::from(p[2])) / 1000;
            let alpha = u32::from(p[3]);
            let on_white = (luma * alpha + 255 * (255 - alpha)) / 255;
            out.push(on_white < u32::from(ink_below));
        }
    }
    out
}

/// The mask grown by `r` pixels in every direction (a square window), in two passes.
fn dilate(mask: &[bool], width: u32, height: u32, r: u32) -> Vec<bool> {
    if r == 0 {
        return mask.to_vec();
    }
    let (w, h, r) = (width as usize, height as usize, r as usize);
    let mut rows = vec![false; mask.len()];
    for y in 0..h {
        for x in 0..w {
            let lo = x.saturating_sub(r);
            let hi = (x + r).min(w - 1);
            rows[y * w + x] = mask[y * w + lo..=y * w + hi].iter().any(|&b| b);
        }
    }
    let mut out = vec![false; mask.len()];
    for y in 0..h {
        let lo = y.saturating_sub(r);
        let hi = (y + r).min(h - 1);
        for x in 0..w {
            out[y * w + x] = (lo..=hi).any(|yy| rows[yy * w + x]);
        }
    }
    out
}

/// Bounding boxes (first column, first row, last column, last row) of groups of marked cells
/// that touch, also across corners, in the order of their first cell (row major).
fn groups(marked: &[bool], cols: u32, rows: u32) -> Vec<(u32, u32, u32, u32)> {
    let mut seen = vec![false; marked.len()];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..marked.len() {
        if !marked[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let first = u32::try_from(start).unwrap_or(u32::MAX);
        let mut bounds = (first % cols, first / cols, first % cols, first / cols);
        while let Some(i) = stack.pop() {
            let i = u32::try_from(i).unwrap_or(u32::MAX);
            let (c, r) = (i % cols, i / cols);
            bounds = (
                bounds.0.min(c),
                bounds.1.min(r),
                bounds.2.max(c),
                bounds.3.max(r),
            );
            for nr in r.saturating_sub(1)..=(r + 1).min(rows - 1) {
                for nc in c.saturating_sub(1)..=(c + 1).min(cols - 1) {
                    let j = (nr * cols + nc) as usize;
                    if marked[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        out.push(bounds);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white image with black boxes `(x, y, w, h)`.
    fn image(width: u32, height: u32, boxes: &[(u32, u32, u32, u32)]) -> RgbaImage {
        let mut pixels = vec![255u8; (width * height * 4) as usize];
        for &(bx, by, bw, bh) in boxes {
            for y in by..by + bh {
                for x in bx..bx + bw {
                    let i = ((y * width + x) * 4) as usize;
                    pixels[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        RgbaImage::from_raw(width, height, pixels).unwrap()
    }

    #[test]
    fn equal_images_have_no_difference() {
        let a = image(60, 40, &[(5, 5, 20, 2), (30, 10, 3, 20)]);
        assert_eq!(
            ink_difference(&a, &a.clone(), &DiffOptions::default()),
            Vec::new()
        );
    }

    #[test]
    fn a_shift_within_the_tolerance_is_no_difference() {
        let a = image(60, 40, &[(5, 5, 20, 2)]);
        let b = image(60, 40, &[(6, 6, 20, 2)]);
        assert_eq!(ink_difference(&a, &b, &DiffOptions::default()), Vec::new());
    }

    #[test]
    fn added_and_removed_ink_give_one_rectangle_each() {
        let old = image(120, 60, &[(5, 5, 20, 4), (80, 40, 10, 10)]);
        let new = image(120, 60, &[(5, 5, 20, 4), (40, 10, 12, 8)]);
        let rects = ink_difference(&old, &new, &DiffOptions::default());
        assert_eq!(
            rects,
            vec![
                PixelRect {
                    x: 36,
                    y: 6,
                    width: 18,
                    height: 12
                },
                PixelRect {
                    x: 78,
                    y: 36,
                    width: 12,
                    height: 18
                },
            ]
        );
        // Deterministic: the same input gives the same output.
        assert_eq!(rects, ink_difference(&old, &new, &DiffOptions::default()));
    }

    #[test]
    fn a_few_stray_pixels_do_not_count() {
        let old = image(60, 40, &[]);
        let new = image(60, 40, &[(30, 20, 1, 1)]);
        assert_eq!(
            ink_difference(&old, &new, &DiffOptions::default()),
            Vec::new()
        );
    }

    #[test]
    fn sheet_maps_apply_and_invert() {
        let map = SheetMap {
            scale: 2.0,
            dx: 10.0,
            dy: -4.0,
        };
        let p = map.apply(Point { x: 3.0, y: 5.0 });
        assert_eq!((p.x, p.y), (16.0, 6.0));
        let back = map.invert(p);
        assert_eq!((back.x, back.y), (3.0, 5.0));
        assert_eq!(
            map.apply_rect(Rect::new(1.0, 1.0, 2.0, 3.0)),
            Rect::new(12.0, -2.0, 4.0, 6.0)
        );
        assert!(!SheetMap { scale: 0.0, ..map }.is_valid());
    }

    #[test]
    fn zoom_is_capped_for_large_sheets() {
        let options = DiffOptions::default();
        let a4 = Size {
            width: 842.0,
            height: 595.0,
        };
        assert!((diff_zoom(a4, &options) - 0.5).abs() < 1e-12);
        let a0 = Size {
            width: 3370.0,
            height: 2384.0,
        };
        assert!((diff_zoom(a0, &options) - 1600.0 / 3370.0).abs() < 1e-12);
    }
}
