//! Sheet classification (FR-DOC-03, recognition stage 1).
//!
//! The kind decides the recognition path: text runs from the PDF, or render and OCR. It is
//! decided from two independent kinds of evidence (spec 08, stage 1: never trust a single
//! library's text extraction):
//!
//! 1. **The page content.** PDFium's page objects are the parsed content stream: one text object
//!    per text showing operator inside `BT`/`ET`, with its render mode (`Tr`) and font (`Tf`),
//!    plus path and image objects. Form `XObjects` are walked recursively. This says whether text
//!    exists, whether it is visible, which fonts it uses, and how much of the sheet is image.
//! 2. **The decoded characters.** The Unicode values PDFium extracts for the visible text. A
//!    character is unmapped when PDFium has no usable Unicode value for it: zero, U+FFFD,
//!    control characters, private use code points. This catches fonts whose codes PDFium can
//!    only pass through as raw character codes (see the `/ToUnicode` notes below).
//!
//! 3. **Outlined glyphs.** Text exported as curves is a large number of small filled closed
//!    paths. [`SheetAnalysis::outline_contours`] counts the closed sub paths of filled path
//!    objects at most [`GLYPH_MAX_SIDE`] high that hold a curve or at least six points (arrow
//!    heads are triangles and do not count). Counting stops at [`MAX_OUTLINE_CONTOURS`].
//!
//! # Rule
//!
//! - `vector_text`: visible text objects exist, at least [`MIN_TEXT_CHARS`] of their
//!   characters are readable, and at most half of them are unmapped, unless outlined glyphs
//!   dominate (next rule).
//! - `vector_outlined`, although readable text exists: at least [`MIN_OUTLINE_CONTOURS`]
//!   glyph contours and at least [`OUTLINE_CONTOURS_PER_CHAR`] of them per readable character.
//!   Such a sheet has a few real text objects (a stamp, a title) and its callouts as curves.
//! - `raster`: otherwise, if images cover at least [`RASTER_COVERAGE`] of the sheet and
//!   there are fewer than [`MIN_OUTLINE_CONTOURS`] glyph contours.
//! - `vector_outlined`: everything else, including text that exists but cannot be decoded
//!   (it must be read by OCR like outlined text) and empty sheets.
//!
//! Mixed sheets (text for most callouts, some outlined) are `vector_text`; the spec handles
//! them per region later. Thresholds are first guesses, to be calibrated on the corpus. Text
//! drawn with stroked single line fonts (many tiny open polylines) cannot be told from
//! geometry here and is not counted.
//!
//! # `/ToUnicode`
//!
//! PDFium does not expose font dictionaries, so the presence of a `/ToUnicode` `CMap` cannot be
//! read directly. What matters for the recognition path is whether the decoded values are usable,
//! which the unmapped share measures. Findings on how PDFium decodes Type0 fonts with
//! `Identity-H` and a missing or invalid `/ToUnicode` are in `corpus/notes/test_drawing_1.md`.

use dimo_core::Rect;
use dimo_core::sheet::SheetKind;
use pdfium_render::prelude::{
    PdfPage, PdfPageObject, PdfPageObjectCommon, PdfPageObjectsCommon, PdfPagePathObject,
    PdfPageTextChar, PdfPathFillMode,
};

use crate::PdfError;
use crate::page_space::PageToSheet;
use crate::text::{page_to_sheet, strip_subset_tag, text_error};
use crate::vector::{Matrix, sub_paths};

/// Fewer readable characters than this are not enough for `vector_text` (page numbers, stamps).
pub const MIN_TEXT_CHARS: usize = 10;
/// Share of the sheet area covered by images from which a sheet without text is `raster`.
pub const RASTER_COVERAGE: f64 = 0.5;
/// A filled path object whose shorter side is at most this long (sheet units, 14 mm) can be
/// an outlined glyph or a word of them.
pub const GLYPH_MAX_SIDE: f64 = 40.0;
/// Fewer glyph contours than this never make a sheet `vector_outlined` on their own.
pub const MIN_OUTLINE_CONTOURS: usize = 200;
/// Glyph contours per readable character from which outlined text dominates the sheet.
pub const OUTLINE_CONTOURS_PER_CHAR: usize = 4;
/// Counting glyph contours stops here; more do not change the decision for any real sheet
/// and the cost stays bounded.
pub const MAX_OUTLINE_CONTOURS: usize = 20_000;
/// Form `XObjects` nested deeper than this are not inspected (guards against cycles).
const MAX_FORM_DEPTH: usize = 32;

/// What a sheet contains and the kind derived from it.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetAnalysis {
    /// The derived kind (see the module docs for the rule).
    pub kind: SheetKind,
    /// Text objects in the content stream, including form `XObjects`.
    pub text_objects: usize,
    /// Text objects with an invisible render mode (OCR layers of scans).
    pub invisible_text_objects: usize,
    /// Fonts used by text objects, sorted by name.
    pub fonts: Vec<FontInfo>,
    /// Non whitespace characters PDFium decoded from visible text.
    pub chars: usize,
    /// Of [`Self::chars`], those without a usable Unicode value.
    pub unmapped_chars: usize,
    /// Path objects (lines, curves, outlined glyphs).
    pub path_objects: usize,
    /// Closed contours of small filled paths that look like outlined glyphs (see the module
    /// docs), at most [`MAX_OUTLINE_CONTOURS`].
    pub outline_contours: usize,
    /// Image objects.
    pub image_objects: usize,
    /// Share of the sheet area covered by images, 0 to 1 (overlaps counted once per image,
    /// capped at 1).
    pub image_coverage: f64,
}

/// A font used by text on the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontInfo {
    /// Base font name without the subset tag.
    pub name: String,
    /// Whether the font program is embedded in the PDF.
    pub embedded: bool,
    /// Number of text objects using it.
    pub text_objects: usize,
}

/// Counts gathered from one sheet, before the decision.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Evidence {
    pub visible_text_objects: usize,
    pub chars: usize,
    pub unmapped_chars: usize,
    pub image_coverage: f64,
    pub outline_contours: usize,
}

/// The classification rule (see the module docs).
pub(crate) fn decide(e: &Evidence) -> SheetKind {
    let readable = e.chars.saturating_sub(e.unmapped_chars);
    let has_text =
        e.visible_text_objects > 0 && readable >= MIN_TEXT_CHARS && e.unmapped_chars * 2 <= e.chars;
    let outlined = e.outline_contours >= MIN_OUTLINE_CONTOURS;
    if has_text && !(outlined && e.outline_contours >= OUTLINE_CONTOURS_PER_CHAR * readable) {
        SheetKind::VectorText
    } else if e.image_coverage >= RASTER_COVERAGE && !outlined {
        SheetKind::Raster
    } else {
        SheetKind::VectorOutlined
    }
}

/// Whether a sub path of a small filled path counts as a glyph contour: it holds a curve or
/// has at least six points. Triangles (arrow heads) and rectangles (thick lines) do not.
pub(crate) fn is_glyph_contour(points: usize, curved: bool) -> bool {
    curved || points >= 6
}

/// Whether PDFium found no usable Unicode value for a decoded character.
pub(crate) fn is_unmapped(value: u32) -> bool {
    match char::from_u32(value) {
        None => true,
        Some(c) => {
            c == '\0'
                || c == char::REPLACEMENT_CHARACTER
                || (c.is_control() && !c.is_whitespace())
                || matches!(c, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{10FFFF}')
        }
    }
}

/// Analyzes the loaded page of `sheet`. Runs on the render thread.
pub(crate) fn analyze_sheet(page: &PdfPage<'_>, sheet: usize) -> Result<SheetAnalysis, PdfError> {
    let sheet_rect = Rect::new(
        0.0,
        0.0,
        f64::from(page.width().value),
        f64::from(page.height().value),
    );
    let sheet_area = sheet_rect.size.width * sheet_rect.size.height;
    let mut walk = Walk::new(page_to_sheet(page)?, sheet_rect);
    for object in page.objects().iter() {
        walk.visit(&object, false, 0);
    }

    let text = page.text().map_err(text_error)?;
    let (mut chars, mut unmapped_chars) = (0, 0);
    for ch in text.chars().iter() {
        if counts_as_char(&ch) {
            chars += 1;
            if is_unmapped(ch.unicode_value()) {
                unmapped_chars += 1;
            }
        }
    }

    let image_coverage = if sheet_area > 0.0 {
        (walk.image_area / sheet_area).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let evidence = Evidence {
        visible_text_objects: walk.text_objects - walk.invisible_text_objects,
        chars,
        unmapped_chars,
        image_coverage,
        outline_contours: walk.outline_contours,
    };
    let kind = decide(&evidence);
    if walk.text_objects > walk.invisible_text_objects && kind != SheetKind::VectorText {
        tracing::warn!(
            sheet,
            text_objects = walk.text_objects,
            chars,
            unmapped_chars,
            "sheet has visible text objects whose characters cannot be decoded"
        );
    }
    let mut fonts: Vec<FontInfo> = walk.fonts.into_values().collect();
    fonts.sort_by(|a, b| a.name.cmp(&b.name).then(a.embedded.cmp(&b.embedded)));
    Ok(SheetAnalysis {
        kind,
        text_objects: walk.text_objects,
        invisible_text_objects: walk.invisible_text_objects,
        fonts,
        chars,
        unmapped_chars,
        path_objects: walk.path_objects,
        outline_contours: walk.outline_contours,
        image_objects: walk.image_objects,
        image_coverage,
    })
}

/// Visible, non generated, non whitespace characters count for classification.
fn counts_as_char(ch: &PdfPageTextChar<'_>) -> bool {
    !ch.is_generated().unwrap_or(false)
        && ch.text_object().is_ok_and(|object| object.is_visible())
        && !ch.unicode_char().is_some_and(char::is_whitespace)
}

struct Walk {
    to_sheet: PageToSheet,
    sheet: Rect,
    text_objects: usize,
    invisible_text_objects: usize,
    path_objects: usize,
    outline_contours: usize,
    image_objects: usize,
    image_area: f64,
    fonts: std::collections::BTreeMap<(String, bool), FontInfo>,
}

impl Walk {
    fn new(to_sheet: PageToSheet, sheet: Rect) -> Self {
        Self {
            to_sheet,
            sheet,
            text_objects: 0,
            invisible_text_objects: 0,
            path_objects: 0,
            outline_contours: 0,
            image_objects: 0,
            image_area: 0.0,
            fonts: std::collections::BTreeMap::new(),
        }
    }

    /// Counts one object. Bounds of objects inside a form `XObject` are in form space, so
    /// images inside a form count with the area of the outermost form, once per form.
    fn visit(&mut self, object: &PdfPageObject<'_>, in_form: bool, depth: usize) {
        match object {
            PdfPageObject::Text(text) => {
                self.text_objects += 1;
                if !text.is_visible() {
                    self.invisible_text_objects += 1;
                }
                let font = text.font();
                let name = strip_subset_tag(&font.name()).to_owned();
                let embedded = font.is_embedded().unwrap_or(false);
                self.fonts
                    .entry((name.clone(), embedded))
                    .or_insert(FontInfo {
                        name,
                        embedded,
                        text_objects: 0,
                    })
                    .text_objects += 1;
            }
            PdfPageObject::Path(path) => {
                self.path_objects += 1;
                if self.outline_contours < MAX_OUTLINE_CONTOURS {
                    self.outline_contours += self.glyph_contours(object, path);
                }
            }
            PdfPageObject::Image(_) => {
                self.image_objects += 1;
                if !in_form {
                    self.image_area += self.area_on_sheet(object);
                }
            }
            PdfPageObject::XObjectForm(form) if depth < MAX_FORM_DEPTH => {
                let images_before = self.image_objects;
                for child in form.iter() {
                    self.visit(&child, true, depth + 1);
                }
                if !in_form && self.image_objects > images_before {
                    self.image_area += self.area_on_sheet(object);
                }
            }
            _ => {}
        }
    }

    /// Closed contours of a filled path object that is small enough to be outlined text. The
    /// size test uses the object's own bounds; inside a form `XObject` they are in form space,
    /// which is close enough for a threshold of this kind.
    fn glyph_contours(&self, object: &PdfPageObject<'_>, path: &PdfPagePathObject<'_>) -> usize {
        if !path
            .fill_mode()
            .is_ok_and(|mode| mode != PdfPathFillMode::None)
        {
            return 0;
        }
        let small = object.bounds().is_ok_and(|quad| {
            let width = f64::from(quad.right().value - quad.left().value).abs();
            let height = f64::from(quad.top().value - quad.bottom().value).abs();
            width.min(height) <= GLYPH_MAX_SIDE
        });
        if !small {
            return 0;
        }
        sub_paths(path, &Matrix::IDENTITY, &self.to_sheet)
            .iter()
            .filter(|sub| is_glyph_contour(sub.points.len(), sub.curved))
            .count()
    }

    /// Area of an object's bounds on the sheet, clipped to the sheet.
    fn area_on_sheet(&self, object: &PdfPageObject<'_>) -> f64 {
        object.bounds().map_or(0.0, |quad| {
            let r = self.to_sheet.rect(
                f64::from(quad.left().value),
                f64::from(quad.bottom().value),
                f64::from(quad.right().value),
                f64::from(quad.top().value),
            );
            let s = self.sheet;
            let w = (r.origin.x + r.size.width).min(s.origin.x + s.size.width)
                - r.origin.x.max(s.origin.x);
            let h = (r.origin.y + r.size.height).min(s.origin.y + s.size.height)
                - r.origin.y.max(s.origin.y);
            w.max(0.0) * h.max(0.0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence(text_objects: usize, chars: usize, unmapped: usize, images: f64) -> Evidence {
        Evidence {
            visible_text_objects: text_objects,
            chars,
            unmapped_chars: unmapped,
            image_coverage: images,
            outline_contours: 0,
        }
    }

    #[test]
    fn outlined_glyphs_outweigh_a_little_text() {
        let with = |chars: usize, contours: usize, images: f64| Evidence {
            outline_contours: contours,
            ..evidence(3, chars, 0, images)
        };
        // A stamp of 30 characters next to 400 outlined glyph contours.
        assert_eq!(decide(&with(30, 400, 0.0)), SheetKind::VectorOutlined);
        // Real text for the callouts and a logo drawn as curves.
        assert_eq!(decide(&with(380, 400, 0.0)), SheetKind::VectorText);
        // Too few contours to say anything.
        assert_eq!(decide(&with(30, 150, 0.0)), SheetKind::VectorText);
        // Outlined text over a background image is not a scan.
        assert_eq!(decide(&with(0, 400, 0.9)), SheetKind::VectorOutlined);
        assert_eq!(decide(&with(0, 100, 0.9)), SheetKind::Raster);
    }

    #[test]
    fn arrow_heads_and_bars_are_not_glyph_contours() {
        // Points include the repeated start of a closed sub path.
        assert!(!is_glyph_contour(4, false));
        assert!(!is_glyph_contour(5, false));
        assert!(is_glyph_contour(6, false));
        assert!(is_glyph_contour(4, true));
    }

    #[test]
    fn readable_text_is_vector_text() {
        assert_eq!(decide(&evidence(74, 400, 0, 0.0)), SheetKind::VectorText);
        // Text over a large image still has a usable text layer.
        assert_eq!(decide(&evidence(5, 40, 0, 0.9)), SheetKind::VectorText);
        // A few symbol font characters do not matter.
        assert_eq!(decide(&evidence(5, 40, 10, 0.0)), SheetKind::VectorText);
    }

    #[test]
    fn undecodable_text_is_not_vector_text() {
        assert_eq!(
            decide(&evidence(20, 100, 80, 0.0)),
            SheetKind::VectorOutlined
        );
        assert_eq!(decide(&evidence(20, 100, 80, 0.8)), SheetKind::Raster);
        // Text objects whose characters PDFium cannot extract at all.
        assert_eq!(decide(&evidence(20, 0, 0, 0.0)), SheetKind::VectorOutlined);
    }

    #[test]
    fn little_or_no_text_depends_on_images() {
        assert_eq!(decide(&evidence(0, 0, 0, 0.0)), SheetKind::VectorOutlined);
        assert_eq!(decide(&evidence(1, 6, 0, 0.0)), SheetKind::VectorOutlined);
        assert_eq!(decide(&evidence(1, 6, 0, 0.95)), SheetKind::Raster);
        assert_eq!(decide(&evidence(0, 0, 0, 0.5)), SheetKind::Raster);
        assert_eq!(decide(&evidence(0, 0, 0, 0.49)), SheetKind::VectorOutlined);
    }

    #[test]
    fn unmapped_values() {
        for v in [
            0, 0x1, 0x1F, 0x7F, 0xFFFD, 0xE000, 0xF8FF, 0xF0000, 0xD800, 0x11_0000,
        ] {
            assert!(is_unmapped(v), "{v:#x}");
        }
        for v in ['A', 'Ø', '\u{2212}', '°', '±', '⌀', ' ', '\n', '一'] {
            assert!(!is_unmapped(u32::from(v)), "{v:?}");
        }
    }
}
