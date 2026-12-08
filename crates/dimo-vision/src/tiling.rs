//! Reading a large image in tiles (D-41, NFR-PERF-03).
//!
//! An A0 sheet at 300 dpi has some 140 million pixels. It is read in square tiles of
//! [`TILE`] pixels that overlap by [`OVERLAP`] pixels; only one tile is in memory at a time.
//!
//! Merging without duplicates: the overlaps are split down the middle, so every point of the
//! image belongs to the *core* of exactly one tile. A tile keeps a line only if the center of
//! the line lies in its core and the line does not touch an inner edge of the tile (there it
//! may be cut off; the neighbour sees it whole). Lines of the same text whose bounds overlap
//! by more than half are kept once, the surer one. A line longer than the overlap that crosses
//! an inner edge can be lost.

use dimo_core::geometry::{OrientedBox, Point};
use image::GrayImage;

use crate::boxes::{bounds, bounds_iou, rotate_point, signed_angle};
use crate::engine::{OcrEngine, OcrError, OcrLine, read_image};
use crate::preprocess::{Cleaning, clean, rotate};

/// Side of a tile in pixels (D-41).
pub const TILE: u32 = 2048;

/// Overlap of neighbouring tiles in pixels: about 43 mm at 300 dpi, longer than most callouts.
pub const OVERLAP: u32 = 512;

/// Distance from an inner tile edge in pixels within which a line counts as cut off.
const EDGE_MARGIN: f64 = 2.0;

/// Lines of the same text whose bounds overlap by more than this are one line.
const DUPLICATE_IOU: f64 = 0.5;

/// A rectangle of whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PixelRect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// One tile of a [`tile_grid`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    /// The pixels of the tile in the whole image.
    pub rect: PixelRect,
    /// The part of the image this tile owns, as `(x0, y0, x1, y1)`, end exclusive. The cores
    /// of a grid cover the image without overlap.
    pub core: (f64, f64, f64, f64),
    /// Whether the left, top, right and bottom edges are inner edges (a neighbour is there).
    pub inner: [bool; 4],
}

/// Start positions of tiles of `tile` pixels with `overlap` along `len` pixels: the last tile
/// ends at the image edge.
fn starts(len: u32, tile: u32, overlap: u32) -> Vec<u32> {
    if len <= tile {
        return vec![0];
    }
    let stride = tile.saturating_sub(overlap).max(1);
    let mut out = Vec::new();
    let mut at = 0u32;
    while at + tile < len {
        out.push(at);
        at += stride;
    }
    out.push(len - tile);
    out.dedup();
    out
}

/// Borders between the cores along one axis: the middle of each overlap.
fn cores(starts: &[u32], tile: u32, len: u32) -> Vec<(f64, f64)> {
    let ends: Vec<u32> = starts.iter().map(|&s| (s + tile).min(len)).collect();
    (0..starts.len())
        .map(|i| {
            let from = if i == 0 {
                0.0
            } else {
                f64::from(starts[i] + ends[i - 1]) / 2.0
            };
            let to = if i + 1 == starts.len() {
                f64::from(len)
            } else {
                f64::from(starts[i + 1] + ends[i]) / 2.0
            };
            (from, to)
        })
        .collect()
}

/// The tiles of an image of `width` by `height` pixels, rows top to bottom, each row left to
/// right.
pub fn tile_grid(width: u32, height: u32, tile: u32, overlap: u32) -> Vec<Tile> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let tile = tile.max(1);
    let (xs, ys) = (starts(width, tile, overlap), starts(height, tile, overlap));
    let (xc, yc) = (cores(&xs, tile, width), cores(&ys, tile, height));
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for (j, &y) in ys.iter().enumerate() {
        for (i, &x) in xs.iter().enumerate() {
            out.push(Tile {
                rect: PixelRect {
                    x,
                    y,
                    width: tile.min(width - x),
                    height: tile.min(height - y),
                },
                core: (xc[i].0, yc[j].0, xc[i].1, yc[j].1),
                inner: [i > 0, j > 0, i + 1 < xs.len(), j + 1 < ys.len()],
            });
        }
    }
    out
}

/// How [`read_tiled`] reads an image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TiledRead {
    /// Side of a tile in pixels.
    pub tile: u32,
    /// Overlap of neighbouring tiles in pixels.
    pub overlap: u32,
    /// Skew of the whole image ([`crate::preprocess::estimate_skew`]); each tile is turned
    /// back by it before reading. Zero for none.
    pub skew: f64,
    /// Cleaning of each tile.
    pub cleaning: Cleaning,
}

impl Default for TiledRead {
    fn default() -> Self {
        Self {
            tile: TILE,
            overlap: OVERLAP,
            skew: 0.0,
            cleaning: Cleaning::NONE,
        }
    }
}

/// Reads an image of `width` by `height` pixels tile by tile. `render` gives the pixels of one
/// tile (white outside the image); `cancelled` is asked before each tile. The lines are in pixel
/// space of the whole image, merged without duplicates (see the module docs), sorted top to
/// bottom, then left to right.
pub fn read_tiled(
    engine: &dyn OcrEngine,
    width: u32,
    height: u32,
    options: &TiledRead,
    render: &mut dyn FnMut(PixelRect) -> Result<GrayImage, OcrError>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<OcrLine>, OcrError> {
    let mut kept: Vec<OcrLine> = Vec::new();
    for tile in tile_grid(width, height, options.tile, options.overlap) {
        if cancelled() {
            return Err(OcrError::Cancelled);
        }
        let pixels = render(tile.rect)?;
        if pixels.dimensions() != (tile.rect.width, tile.rect.height) {
            return Err(OcrError::Render(format!(
                "tile of {}x{} pixels for {}x{}",
                pixels.width(),
                pixels.height(),
                tile.rect.width,
                tile.rect.height
            )));
        }
        let turned = if options.skew == 0.0 {
            pixels
        } else {
            rotate(&pixels, -options.skew)
        };
        let cleaned = clean(&turned, &options.cleaning);
        for line in read_image(engine, &cleaned)? {
            if let Some(line) = keep(&tile, line, options.skew) {
                kept.push(line);
            }
        }
    }
    Ok(merge(kept))
}

/// The line of `tile` (pixel space of the tile, turned back by `skew`) in pixel space of the
/// whole image, if the tile owns it.
fn keep(tile: &Tile, line: OcrLine, skew: f64) -> Option<OcrLine> {
    let r = tile.rect;
    let (w, h) = (f64::from(r.width), f64::from(r.height));
    // Cut off at an inner edge? Turning the tile moves its edges by up to this much.
    let (x0, y0, x1, y1) = bounds(&line.region);
    let slack = EDGE_MARGIN + w.max(h) * skew.to_radians().sin().abs();
    let [left, top, right, bottom] = tile.inner;
    if (left && x0 < slack)
        || (top && y0 < slack)
        || (right && x1 > w - slack)
        || (bottom && y1 > h - slack)
    {
        return None;
    }
    let local = rotate_point(
        line.region.center,
        Point {
            x: w / 2.0,
            y: h / 2.0,
        },
        skew,
    );
    let center = Point {
        x: local.x + f64::from(r.x),
        y: local.y + f64::from(r.y),
    };
    let (cx0, cy0, cx1, cy1) = tile.core;
    if center.x < cx0 || center.x >= cx1 || center.y < cy0 || center.y >= cy1 {
        return None;
    }
    Some(OcrLine {
        region: OrientedBox {
            center,
            size: line.region.size,
            angle: signed_angle(line.region.angle + skew),
        },
        ..line
    })
}

/// Drops repeated lines (same text, bounds overlap by more than half; the surer one stays,
/// the first on a tie) and sorts top to bottom, then left to right.
fn merge(lines: Vec<OcrLine>) -> Vec<OcrLine> {
    let mut out: Vec<OcrLine> = Vec::with_capacity(lines.len());
    for line in lines {
        if let Some(same) = out
            .iter_mut()
            .find(|o| o.text == line.text && bounds_iou(&o.region, &line.region) > DUPLICATE_IOU)
        {
            if line.confidence > same.confidence {
                *same = line;
            }
            continue;
        }
        out.push(line);
    }
    out.sort_by(|a, b| {
        a.region
            .center
            .y
            .total_cmp(&b.region.center.y)
            .then(a.region.center.x.total_cmp(&b.region.center.x))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeItem, FakeOcr, paint};
    use dimo_core::confidence::Permille;
    use dimo_core::geometry::Size;

    #[test]
    fn starts_cover_the_length() {
        assert_eq!(starts(100, 2048, 512), [0]);
        assert_eq!(starts(2048, 2048, 512), [0]);
        assert_eq!(starts(3000, 2048, 512), [0, 952]);
        assert_eq!(starts(5000, 2048, 512), [0, 1536, 2952]);
    }

    // D-41: the cores of the tiles cover the image once.
    #[test]
    fn cores_partition_the_image() {
        for (w, h) in [(100, 80), (5000, 3000), (9933, 14043), (2049, 2048)] {
            let grid = tile_grid(w, h, TILE, OVERLAP);
            let area: f64 = grid
                .iter()
                .map(|t| (t.core.2 - t.core.0) * (t.core.3 - t.core.1))
                .sum();
            assert!((area - f64::from(w) * f64::from(h)).abs() < 1e-6, "{w}x{h}");
            for t in &grid {
                assert!(t.rect.width <= TILE && t.rect.height <= TILE);
                // The core lies inside the tile, at least half the overlap from inner edges.
                let (x0, y0, x1, y1) = t.core;
                assert!(x0 >= f64::from(t.rect.x) && x1 <= f64::from(t.rect.x + t.rect.width));
                assert!(y0 >= f64::from(t.rect.y) && y1 <= f64::from(t.rect.y + t.rect.height));
                if t.inner[0] {
                    assert!(x0 - f64::from(t.rect.x) >= f64::from(OVERLAP) / 2.0 - 1.0);
                }
            }
        }
        // A0 at 300 dpi: 7 columns, 9 rows.
        assert_eq!(tile_grid(9933, 14043, TILE, OVERLAP).len(), 63);
        assert_eq!(tile_grid(0, 10, TILE, OVERLAP), []);
    }

    fn item(text: &str, x: f64, y: f64, w: f64, h: f64, angle: f64, confidence: u16) -> FakeItem {
        FakeItem {
            text: text.to_owned(),
            region: OrientedBox {
                center: Point { x, y },
                size: Size {
                    width: w,
                    height: h,
                },
                angle,
            },
            confidence: Permille::saturating(confidence),
        }
    }

    fn crop(img: &GrayImage, r: PixelRect) -> GrayImage {
        image::imageops::crop_imm(img, r.x, r.y, r.width, r.height).to_image()
    }

    fn texts(lines: &[OcrLine]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    // D-41: text in the overlaps and across tile edges is read once, at its place in the
    // whole image.
    #[test]
    fn tiles_merge_without_duplicates() {
        let items = vec![
            item("A", 50.0, 50.0, 40.0, 12.0, 0.0, 900),
            // In the overlap of the two columns and of the two rows.
            item("B", 160.0, 40.0, 40.0, 12.0, 0.0, 900),
            item("C", 40.0, 160.0, 40.0, 12.0, 0.0, 900),
            item("D", 160.0, 160.0, 40.0, 12.0, 0.0, 900),
            // Across the inner edge of the first column (x = 200).
            item("E", 200.0, 100.0, 40.0, 12.0, 0.0, 900),
            // Vertical text.
            item("F", 280.0, 260.0, 60.0, 12.0, 90.0, 800),
        ];
        let page = paint(320, 300, &items);
        let engine = FakeOcr::new(items.clone());
        let options = TiledRead {
            tile: 200,
            overlap: 80,
            ..TiledRead::default()
        };
        let lines = read_tiled(
            &engine,
            320,
            300,
            &options,
            &mut |r| Ok(crop(&page, r)),
            &|| false,
        )
        .unwrap();
        assert_eq!(texts(&lines), ["B", "A", "E", "C", "D", "F"]);
        for line in &lines {
            let want = items.iter().find(|i| i.text == line.text).unwrap();
            let got = line.region;
            assert!(
                (got.center.x - want.region.center.x).abs() <= 1.0
                    && (got.center.y - want.region.center.y).abs() <= 1.0
                    && (got.size.width - want.region.size.width).abs() <= 1.5
                    && (got.angle - want.region.angle).abs() <= 1e-6,
                "{line:?}"
            );
        }
        // One tile for the whole image gives the same.
        let whole = read_tiled(
            &engine,
            320,
            300,
            &TiledRead::default(),
            &mut |r| Ok(crop(&page, r)),
            &|| false,
        )
        .unwrap();
        assert_eq!(whole, lines);
    }

    // FR-REC-05: a skewed scan is read with each tile turned back; boxes land where the text
    // is in the scan and carry its angle.
    #[test]
    fn deskewed_tiles_map_back_to_the_scan() {
        let items = vec![
            item("LEFT", 80.0, 70.0, 60.0, 14.0, 3.0, 900),
            item("RIGHT", 230.0, 180.0, 60.0, 14.0, 3.0, 900),
        ];
        let page = paint(300, 260, &items);
        let engine = FakeOcr::new(items.clone());
        let options = TiledRead {
            tile: 180,
            overlap: 100,
            skew: 3.0,
            cleaning: Cleaning::NONE,
        };
        let lines = read_tiled(
            &engine,
            300,
            260,
            &options,
            &mut |r| Ok(crop(&page, r)),
            &|| false,
        )
        .unwrap();
        assert_eq!(texts(&lines), ["LEFT", "RIGHT"]);
        for (line, want) in lines.iter().zip(&items) {
            assert!(
                (line.region.center.x - want.region.center.x).abs() <= 1.5
                    && (line.region.center.y - want.region.center.y).abs() <= 1.5
                    && (line.region.angle - 3.0).abs() <= 1.0,
                "{line:?}"
            );
        }
    }

    #[test]
    fn a_cancelled_read_stops_and_a_bad_tile_fails() {
        let engine = FakeOcr::new(Vec::new());
        let page = paint(50, 50, &[]);
        let options = TiledRead::default();
        let cancelled = read_tiled(
            &engine,
            50,
            50,
            &options,
            &mut |r| Ok(crop(&page, r)),
            &|| true,
        );
        assert!(matches!(cancelled, Err(OcrError::Cancelled)));
        let wrong = read_tiled(
            &engine,
            50,
            50,
            &options,
            &mut |_| Ok(GrayImage::new(3, 3)),
            &|| false,
        );
        assert!(matches!(wrong, Err(OcrError::Render(_))));
    }

    #[test]
    fn duplicates_keep_the_surer_line() {
        let line = |text: &str, x: f64, confidence: u16| OcrLine {
            text: text.to_owned(),
            region: OrientedBox {
                center: Point { x, y: 10.0 },
                size: Size {
                    width: 20.0,
                    height: 8.0,
                },
                angle: 0.0,
            },
            confidence: Permille::saturating(confidence),
        };
        let merged = merge(vec![
            line("12", 10.0, 700),
            line("12", 11.0, 900),
            line("13", 11.0, 500),
            line("12", 60.0, 600),
        ]);
        let got: Vec<(&str, u16)> = merged
            .iter()
            .map(|l| (l.text.as_str(), l.confidence.get()))
            .collect();
        assert_eq!(got, [("12", 900), ("13", 500), ("12", 600)]);
    }
}
