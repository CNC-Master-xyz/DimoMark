//! A deterministic OCR engine for tests.
//!
//! [`paint`] draws each [`FakeItem`] as a filled box whose gray value is the index of the item
//! (0 to [`MAX_ITEMS`] - 1) on white paper. [`FakeOcr`] finds the boxes again by their gray
//! values and reads each box as the text of its item. That works on any crop and any turn with
//! nearest neighbour sampling ([`crate::preprocess::rotate`]), so tiles, deskew and the mapping to sheet
//! space are tested without a model. It must not get images that were binarized or filtered.

use dimo_core::confidence::Permille;
use dimo_core::geometry::{OrientedBox, Point};
use image::{GrayImage, Luma};

use crate::boxes::{min_area_box, rotate_point, text_box};
use crate::engine::{OcrEngine, OcrError, Recognized};
use crate::preprocess::WHITE;

/// Most items one fake page can hold: their gray values stay below 200, paper is white.
pub const MAX_ITEMS: usize = 200;

/// A text printed on a fake page.
#[derive(Debug, Clone, PartialEq)]
pub struct FakeItem {
    /// The text the engine reads.
    pub text: String,
    /// Where the text is, in pixel space of the page.
    pub region: OrientedBox,
    /// The confidence the engine reports.
    pub confidence: Permille,
}

/// Draws `items` on a white page of `width` by `height` pixels: a pixel belongs to an item if
/// its center lies in the item's box. Items after [`MAX_ITEMS`] are not drawn.
pub fn paint(width: u32, height: u32, items: &[FakeItem]) -> GrayImage {
    let mut page = GrayImage::from_pixel(width, height, Luma([WHITE]));
    for (code, item) in items.iter().take(MAX_ITEMS).enumerate() {
        #[allow(clippy::cast_possible_truncation, reason = "below MAX_ITEMS")]
        let value = code as u8;
        let b = item.region;
        let (x0, y0, x1, y1) = crate::boxes::bounds(&b);
        #[allow(
            clippy::cast_sign_loss,
            clippy::cast_possible_truncation,
            reason = "clamped"
        )]
        let (px0, py0, px1, py1) = (
            x0.floor().max(0.0) as u32,
            y0.floor().max(0.0) as u32,
            (x1.ceil().max(0.0) as u32).min(width),
            (y1.ceil().max(0.0) as u32).min(height),
        );
        for y in py0..py1 {
            for x in px0..px1 {
                let p = Point {
                    x: f64::from(x) + 0.5,
                    y: f64::from(y) + 0.5,
                };
                // Into the frame of the box: turn back by its angle.
                let q = rotate_point(p, b.center, -b.angle);
                if (q.x - b.center.x).abs() <= b.size.width / 2.0
                    && (q.y - b.center.y).abs() <= b.size.height / 2.0
                {
                    page.put_pixel(x, y, Luma([value]));
                }
            }
        }
    }
    page
}

/// The deterministic test engine. See the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct FakeOcr {
    items: Vec<FakeItem>,
}

impl FakeOcr {
    /// An engine that knows the items of a page made with [`paint`].
    pub fn new(items: Vec<FakeItem>) -> Self {
        Self { items }
    }

    fn item_at(&self, img: &GrayImage, at: Point) -> Option<&FakeItem> {
        if at.x < 0.0 || at.y < 0.0 {
            return None;
        }
        #[allow(
            clippy::cast_sign_loss,
            clippy::cast_possible_truncation,
            reason = "checked"
        )]
        let (x, y) = (at.x.floor() as u32, at.y.floor() as u32);
        if x >= img.width() || y >= img.height() {
            return None;
        }
        self.items.get(usize::from(img.get_pixel(x, y).0[0]))
    }
}

impl OcrEngine for FakeOcr {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn model_version(&self) -> &'static str {
        "1"
    }

    fn detect(&self, img: &GrayImage) -> Result<Vec<OrientedBox>, OcrError> {
        let mut pixels: Vec<Vec<(u32, u32)>> = vec![Vec::new(); self.items.len().min(MAX_ITEMS)];
        for (x, y, p) in img.enumerate_pixels() {
            if let Some(list) = pixels.get_mut(usize::from(p.0[0])) {
                list.push((x, y));
            }
        }
        Ok(pixels
            .iter()
            .filter_map(|list| min_area_box(list).map(text_box))
            .collect())
    }

    fn recognize(
        &self,
        img: &GrayImage,
        boxes: &[OrientedBox],
    ) -> Result<Vec<Recognized>, OcrError> {
        Ok(boxes
            .iter()
            .map(|b| match self.item_at(img, b.center) {
                Some(item) => Recognized {
                    text: item.text.clone(),
                    confidence: item.confidence,
                    turned: false,
                },
                None => Recognized {
                    text: String::new(),
                    confidence: Permille::MIN,
                    turned: false,
                },
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::read_image;
    use dimo_core::geometry::Size;

    #[test]
    fn the_fake_reads_what_was_painted() {
        let items = vec![
            FakeItem {
                text: "Ø12 H7".into(),
                region: OrientedBox {
                    center: Point { x: 40.0, y: 20.0 },
                    size: Size {
                        width: 50.0,
                        height: 10.0,
                    },
                    angle: 0.0,
                },
                confidence: Permille::saturating(870),
            },
            FakeItem {
                text: "25".into(),
                region: OrientedBox {
                    center: Point { x: 90.0, y: 60.0 },
                    size: Size {
                        width: 30.0,
                        height: 10.0,
                    },
                    angle: 90.0,
                },
                confidence: Permille::saturating(990),
            },
        ];
        let page = paint(120, 100, &items);
        let lines = read_image(&FakeOcr::new(items.clone()), &page).unwrap();
        assert_eq!(lines.len(), 2);
        for (line, item) in lines.iter().zip(&items) {
            assert_eq!(line.text, item.text);
            assert_eq!(line.confidence, item.confidence);
            assert_eq!(line.region.angle, item.region.angle);
            assert!((line.region.center.x - item.region.center.x).abs() < 0.6);
            assert!((line.region.size.width - item.region.size.width).abs() < 1.1);
        }
        assert_eq!(
            read_image(&FakeOcr::new(items), &paint(10, 10, &[])).unwrap(),
            []
        );
    }
}
