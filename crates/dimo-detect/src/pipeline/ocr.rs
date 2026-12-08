//! Text by OCR for sheets without PDF text (A.30, experimental; spec 08 stage 2, FR-REC-04,
//! FR-REC-05).
//!
//! [`ocr_sheet`] renders a sheet of any [`RasterSource`] (a PDF page or a scan) at
//! [`OCR_DPI`] tile by tile and reads it with an [`OcrEngine`] (`dimo_vision`): scans are
//! deskewed and cleaned first ([`OcrSettings::for_kind`]). The lines come back in sheet space
//! (rule 4). [`prepare_ocr_sheet`] turns them into the runs the detection pipeline takes, so
//! [`super::document::detect_prepared`] works on a raster sheet as on a PDF sheet; afterwards
//! [`apply_ocr`] marks the proposals of the sheet as read by OCR and lowers their confidence:
//!
//! - the text source of every proposal is `TextSource::Ocr` with engine and model version;
//! - the confidence of the requirement text is the lowest of its rule value (OCR text,
//!   [`super::confidence::WEIGHTS`]`.text_ocr`) and the engine confidence of the OCR lines
//!   whose center lies in the source region of the proposal; the overall confidence stays the
//!   lowest field (spec 08 stage 8).
//!
//! A raster sheet has no vector line work: frames, flags and line evidence are not found on
//! it (no line detection on rasters yet), so bare numbers get the confidence of a number
//! without a line near it.

use dimo_core::characteristic::TextSource;
use dimo_core::confidence::{ConfidenceField, Permille};
use dimo_core::geometry::{OrientedBox, Rect, Size};
use dimo_core::sheet::SheetKind;
use dimo_pdf::{RasterSource, RegionRun, TextRun, VectorPaths};
use dimo_vision::boxes::bounds;
use dimo_vision::image::{GrayImage, Luma};
use dimo_vision::preprocess::{MAX_SKEW, estimate_skew};
use dimo_vision::tiling::{OVERLAP, TILE};
use dimo_vision::{Cleaning, OcrEngine, OcrError, OcrLine, PixelRect, TiledRead, read_tiled};

use crate::layout::{LayoutInput, analyze_layout};

use super::box_contains;
use super::confidence::SourceKind;
use super::document::{DocumentContext, DocumentSheet, PreparedSheet, SheetOutcome, prepare_sheet};

/// Resolution OCR reads a sheet at (D-41: 300 to 400 dpi equivalent).
pub const OCR_DPI: f64 = 300.0;

/// Resolution of the overview the skew is measured on.
const OVERVIEW_DPI: f64 = 75.0;

/// Font name of OCR runs.
pub const OCR_FONT: &str = "OCR";

/// How [`ocr_sheet`] reads a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OcrSettings {
    /// Pixels per inch of the image OCR reads.
    pub dpi: f64,
    /// Measure the skew of the sheet and turn the tiles back (FR-REC-05).
    pub deskew: bool,
    /// Cleaning of each tile (FR-REC-05).
    pub cleaning: Cleaning,
    /// Tile side in pixels (D-41).
    pub tile: u32,
    /// Tile overlap in pixels.
    pub overlap: u32,
}

impl OcrSettings {
    /// The settings for a sheet of `kind`: scans are deskewed and cleaned, a rendered PDF page
    /// (text as curves) is read as it is (spec 08 stage 1).
    pub fn for_kind(kind: SheetKind) -> Self {
        let scan = kind == SheetKind::Raster;
        Self {
            dpi: OCR_DPI,
            deskew: scan,
            cleaning: if scan { Cleaning::SCAN } else { Cleaning::NONE },
            tile: TILE,
            overlap: OVERLAP,
        }
    }
}

/// The text OCR read on one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrText {
    /// Engine name ([`OcrEngine::name`]).
    pub engine: String,
    /// Model version ([`OcrEngine::model_version`]).
    pub model_version: String,
    /// The lines in sheet space, top to bottom.
    pub lines: Vec<OcrLine>,
    /// The skew that was measured and taken out, in degrees counterclockwise; 0 without
    /// deskew.
    pub skew: f64,
}

/// Gray value of an RGBA pixel laid over white paper.
fn gray(p: &[u8]) -> u8 {
    let luma = (299 * u32::from(p[0]) + 587 * u32::from(p[1]) + 114 * u32::from(p[2])) / 1000;
    let a = u32::from(p[3]);
    #[allow(clippy::cast_possible_truncation, reason = "at most 255")]
    let v = ((luma * a + 255 * (255 - a)) / 255) as u8;
    v
}

/// `region` of `sheet` rendered at `zoom` as a gray image of exactly `width` by `height`
/// pixels (white where the renderer gave fewer).
fn render_gray(
    source: &dyn RasterSource,
    sheet: usize,
    region: Rect,
    zoom: f64,
    width: u32,
    height: u32,
) -> Result<GrayImage, OcrError> {
    let rgba = source
        .render_region(sheet, region, zoom)
        .map_err(|e| OcrError::Render(e.to_string()))?;
    let mut out = GrayImage::from_pixel(width, height, Luma([255]));
    let bytes = rgba.as_bytes();
    let row = rgba.width() as usize * 4;
    for y in 0..height.min(rgba.height()) {
        for x in 0..width.min(rgba.width()) {
            let i = y as usize * row + x as usize * 4;
            if let Some(p) = bytes.get(i..i + 4) {
                out.put_pixel(x, y, Luma([gray(p)]));
            }
        }
    }
    Ok(out)
}

/// Pixels of `length` sheet units at `zoom`.
fn pixels(length: f64, zoom: f64) -> u32 {
    #[allow(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "sheet size"
    )]
    let px = (length * zoom).ceil().max(1.0) as u32;
    px
}

/// Reads `sheet` of `source` with `engine` (see the module docs). `cancelled` is asked before
/// each tile.
pub fn ocr_sheet(
    source: &dyn RasterSource,
    sheet: usize,
    engine: &dyn OcrEngine,
    settings: &OcrSettings,
    cancelled: &dyn Fn() -> bool,
) -> Result<OcrText, OcrError> {
    let size = source
        .sheet_size(sheet)
        .map_err(|e| OcrError::Render(e.to_string()))?;
    let skew = if settings.deskew {
        let zoom = OVERVIEW_DPI / 72.0;
        let overview = render_gray(
            source,
            sheet,
            Rect::new(0.0, 0.0, size.width, size.height),
            zoom,
            pixels(size.width, zoom),
            pixels(size.height, zoom),
        )?;
        estimate_skew(&overview, MAX_SKEW)
    } else {
        0.0
    };
    let zoom = settings.dpi / 72.0;
    let (width, height) = (pixels(size.width, zoom), pixels(size.height, zoom));
    let options = TiledRead {
        tile: settings.tile,
        overlap: settings.overlap,
        skew,
        cleaning: settings.cleaning,
    };
    let mut render = |r: PixelRect| {
        let region = Rect::new(
            f64::from(r.x) / zoom,
            f64::from(r.y) / zoom,
            f64::from(r.width) / zoom,
            f64::from(r.height) / zoom,
        );
        render_gray(source, sheet, region, zoom, r.width, r.height)
    };
    let lines = read_tiled(engine, width, height, &options, &mut render, cancelled)?
        .into_iter()
        .map(|line| OcrLine {
            region: OrientedBox {
                center: dimo_core::geometry::Point {
                    x: line.region.center.x / zoom,
                    y: line.region.center.y / zoom,
                },
                size: Size {
                    width: line.region.size.width / zoom,
                    height: line.region.size.height / zoom,
                },
                angle: line.region.angle,
            },
            ..line
        })
        .collect();
    Ok(OcrText {
        engine: engine.name().to_owned(),
        model_version: engine.model_version().to_owned(),
        lines,
        skew,
    })
}

/// The OCR lines as text runs of the detection pipeline: the box of a line is the frame of
/// its run, its height the font size.
pub fn ocr_runs(lines: &[OcrLine]) -> Vec<RegionRun> {
    lines
        .iter()
        .map(|line| {
            let (x0, y0, x1, y1) = bounds(&line.region);
            RegionRun {
                run: TextRun {
                    text: line.text.clone(),
                    bbox: Rect::new(x0, y0, x1 - x0, y1 - y0),
                    rotation: line.region.angle.rem_euclid(360.0),
                    font_name: OCR_FONT.to_owned(),
                    font_size: line.region.size.height,
                },
                frame: line.region,
                framed: false,
            }
        })
        .collect()
}

/// Step 1 of a detection for a sheet read by OCR: runs, layout (without line work) and
/// annotations, with the source kind OCR.
pub fn prepare_ocr_sheet(
    sheet: DocumentSheet,
    size: Size,
    text: &OcrText,
    context: &DocumentContext<'_>,
) -> PreparedSheet {
    let runs = ocr_runs(&text.lines);
    let paths = VectorPaths::default();
    let plain: Vec<TextRun> = runs.iter().map(|r| r.run.clone()).collect();
    let layout = analyze_layout(
        &LayoutInput {
            size,
            kind: SheetKind::Raster,
            runs: &plain,
            paths: &paths,
        },
        context.layout,
    );
    prepare_sheet(sheet, size, runs, paths, layout, SourceKind::Ocr, context)
}

/// Marks the proposals of `outcome` as read by OCR and lowers their text confidence to the
/// engine confidence of their lines (see the module docs).
pub fn apply_ocr(outcome: &mut SheetOutcome, text: &OcrText) {
    for proposed in &mut outcome.result.proposals {
        let proposal = &mut proposed.proposal;
        proposal.source.text_source = TextSource::Ocr {
            engine: text.engine.clone(),
            model_version: text.model_version.clone(),
        };
        let region = proposal.source.region;
        let lowest = text
            .lines
            .iter()
            .filter(|l| box_contains(&region, l.region.center, 0.0))
            .map(|l| l.confidence)
            .min();
        if let (Some(lowest), Some(confidence)) = (lowest, proposal.confidence.as_mut()) {
            lower(confidence, lowest);
        }
    }
}

/// Lowers the requirement text field and the overall value of `confidence` to `to`.
fn lower(confidence: &mut dimo_core::confidence::Confidence, to: Permille) {
    for field in &mut confidence.fields {
        if field.field == ConfidenceField::RequirementText {
            field.value = field.value.min(to);
        }
    }
    confidence.overall = confidence.overall.min(to);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpret::CalloutOnly;
    use crate::pipeline::DetectScope;
    use crate::pipeline::document::detect_prepared;
    use dimo_core::characteristic::Unit;
    use dimo_core::geometry::Point;
    use dimo_core::id::SheetId;
    use dimo_core::{Environment as _, FixedEnvironment, Sha256Hex};
    use dimo_pdf::{PdfError, RgbaImage};
    use dimo_vision::boxes::rotate_point;
    use dimo_vision::{FakeItem, FakeOcr};

    const SIZE: Size = Size {
        width: 842.0,
        height: 595.0,
    };

    /// Text of a test sheet: text, center, angle, engine confidence.
    struct Printed {
        text: &'static str,
        center: Point,
        angle: f64,
        confidence: u16,
    }

    fn frame(p: &Printed) -> OrientedBox {
        #[allow(clippy::cast_precision_loss)]
        let width = 6.0 * p.text.chars().count() as f64;
        OrientedBox {
            center: p.center,
            size: Size {
                width,
                height: 10.0,
            },
            angle: p.angle,
        }
    }

    /// A raster sheet that draws each text as a box filled with the gray value of its index
    /// (the code `FakeOcr` reads), exactly at any zoom.
    #[derive(Debug)]
    struct CodedSheet {
        hash: Sha256Hex,
        boxes: Vec<OrientedBox>,
    }

    impl RasterSource for CodedSheet {
        fn kind(&self) -> dimo_pdf::SourceKind {
            dimo_pdf::SourceKind::Image
        }
        fn content_hash(&self) -> &Sha256Hex {
            &self.hash
        }
        fn sheet_count(&self) -> usize {
            1
        }
        fn sheet_size(&self, sheet: usize) -> Result<Size, PdfError> {
            if sheet == 0 {
                Ok(SIZE)
            } else {
                Err(PdfError::SheetOutOfRange {
                    index: sheet,
                    count: 1,
                })
            }
        }
        fn render_region(
            &self,
            _sheet: usize,
            region: Rect,
            zoom: f64,
        ) -> Result<RgbaImage, PdfError> {
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let (w, h) = (
                (region.size.width * zoom).round() as u32,
                (region.size.height * zoom).round() as u32,
            );
            let mut pixels = vec![255u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let p = Point {
                        x: region.origin.x + (f64::from(x) + 0.5) / zoom,
                        y: region.origin.y + (f64::from(y) + 0.5) / zoom,
                    };
                    if let Some(code) = self.boxes.iter().position(|b| box_contains(b, p, 0.0)) {
                        let i = ((y * w + x) * 4) as usize;
                        #[allow(clippy::cast_possible_truncation)]
                        pixels[i..i + 3].fill(code as u8);
                    }
                }
            }
            Ok(RgbaImage::from_raw(w, h, pixels).unwrap())
        }
        fn sheet_kind(&self, _sheet: usize) -> Result<SheetKind, PdfError> {
            Ok(SheetKind::Raster)
        }
    }

    fn printed() -> Vec<Printed> {
        let at = |x, y| Point { x, y };
        vec![
            Printed {
                text: "Ø12 H7",
                center: at(120.0, 100.0),
                angle: 0.0,
                confidence: 960,
            },
            Printed {
                text: "25 ±0.1",
                center: at(400.0, 300.0),
                angle: 0.0,
                confidence: 500,
            },
            Printed {
                text: "R5",
                center: at(700.0, 450.0),
                angle: 0.0,
                confidence: 990,
            },
            // Vertical dimension text across the middle of the sheet (tile borders).
            Printed {
                text: "40 ±0.2",
                center: at(421.0, 150.0),
                angle: 90.0,
                confidence: 990,
            },
        ]
    }

    fn sheet() -> DocumentSheet {
        let mut env = FixedEnvironment::new();
        DocumentSheet {
            id: SheetId::from_uuid(env.new_uuid()),
            index: 0,
            unit: Unit::Mm,
            ignored: Vec::new(),
            scope: DetectScope::Sheet,
            balloons: Vec::new(),
        }
    }

    /// The text twin: the same texts as PDF text runs.
    fn twin(printed: &[Printed], context: &DocumentContext<'_>) -> PreparedSheet {
        let lines: Vec<OcrLine> = printed
            .iter()
            .map(|p| OcrLine {
                text: p.text.to_owned(),
                region: frame(p),
                confidence: Permille::MAX,
            })
            .collect();
        let runs = ocr_runs(&lines);
        let plain: Vec<TextRun> = runs.iter().map(|r| r.run.clone()).collect();
        let paths = VectorPaths::default();
        let layout = analyze_layout(
            &LayoutInput {
                size: SIZE,
                kind: SheetKind::VectorText,
                runs: &plain,
                paths: &paths,
            },
            context.layout,
        );
        prepare_sheet(
            sheet(),
            SIZE,
            runs,
            paths,
            layout,
            SourceKind::PdfText,
            context,
        )
    }

    fn engine(printed: &[Printed]) -> FakeOcr {
        FakeOcr::new(
            printed
                .iter()
                .map(|p| FakeItem {
                    text: p.text.to_owned(),
                    region: frame(p),
                    confidence: Permille::saturating(p.confidence),
                })
                .collect(),
        )
    }

    fn coded(boxes: Vec<OrientedBox>) -> CodedSheet {
        CodedSheet {
            hash: Sha256Hex::of(b"coded"),
            boxes,
        }
    }

    fn fake_settings(deskew: bool) -> OcrSettings {
        OcrSettings {
            deskew,
            // The fake engine reads gray codes; cleaning would turn them black.
            cleaning: Cleaning::NONE,
            ..OcrSettings::for_kind(SheetKind::Raster)
        }
    }

    // A.30, spec 08: a raster sheet read by OCR gives the same proposals as its text twin; the
    // proposals say OCR, and a low engine confidence lowers theirs.
    #[test]
    fn a_raster_sheet_gives_the_proposals_of_its_text_twin() {
        let printed = printed();
        let context = DocumentContext::new(&CalloutOnly, 1);
        let source = coded(printed.iter().map(frame).collect());
        let engine = engine(&printed);
        let text = ocr_sheet(&source, 0, &engine, &fake_settings(false), &|| false).unwrap();
        assert_eq!(text.lines.len(), 4, "{:?}", text.lines);
        assert_eq!((text.engine.as_str(), text.skew), ("fake", 0.0));

        let prepared = prepare_ocr_sheet(sheet(), SIZE, &text, &context);
        let mut found = detect_prepared(&[prepared], &context, &mut |_| {}, &|| false).unwrap();
        apply_ocr(&mut found.sheets[0], &text);
        let expected = detect_prepared(&[twin(&printed, &context)], &context, &mut |_| {}, &|| {
            false
        })
        .unwrap();

        let ocr: Vec<_> = found.proposals().map(|p| &p.proposal).collect();
        let pdf: Vec<_> = expected.proposals().map(|p| &p.proposal).collect();
        assert_eq!(ocr.len(), 4);
        assert_eq!(ocr.len(), pdf.len());
        for (o, p) in ocr.iter().zip(&pdf) {
            assert_eq!(
                (
                    o.kind,
                    &o.requirement_text,
                    o.nominal,
                    o.upper_limit,
                    o.lower_limit
                ),
                (
                    p.kind,
                    &p.requirement_text,
                    p.nominal,
                    p.upper_limit,
                    p.lower_limit
                )
            );
            let (a, b) = (o.source.region, p.source.region);
            assert!(
                (a.center.x - b.center.x).abs() < 0.5
                    && (a.center.y - b.center.y).abs() < 0.5
                    && (a.angle - b.angle).abs() < 1e-9,
                "{a:?} {b:?}"
            );
            assert_eq!(
                o.source.text_source,
                TextSource::Ocr {
                    engine: "fake".into(),
                    model_version: "1".into()
                }
            );
            let (oc, pc) = (
                o.confidence.as_ref().unwrap(),
                p.confidence.as_ref().unwrap(),
            );
            assert!(oc.is_valid());
            // OCR text is trusted less than PDF text.
            assert!(oc.overall <= pc.overall, "{oc:?} {pc:?}");
            assert!(
                oc.field(ConfidenceField::RequirementText).unwrap()
                    < pc.field(ConfidenceField::RequirementText).unwrap()
            );
        }
        // The line read with 500 permille gives its proposal at most that.
        let low = ocr
            .iter()
            .find(|p| p.requirement_text == "25 ±0.1")
            .unwrap();
        let low = low.confidence.as_ref().unwrap();
        assert_eq!(low.overall.get(), 500);
        assert_eq!(
            low.field(ConfidenceField::RequirementText).unwrap().get(),
            500
        );
    }

    // FR-REC-05: a scan turned by 2 degrees is deskewed and read at the right places.
    #[test]
    fn a_skewed_scan_is_read_in_place() {
        // A notes block gives the skew estimate lines to measure, as on a real sheet.
        let mut printed = printed();
        for row in 0..10u8 {
            printed.push(Printed {
                text: "DEBURR ALL EDGES 0.2 X 45",
                center: Point {
                    x: 560.0,
                    y: 60.0 + 14.0 * f64::from(row),
                },
                angle: 0.0,
                confidence: 990,
            });
        }
        let center = Point {
            x: SIZE.width / 2.0,
            y: SIZE.height / 2.0,
        };
        let skew = 2.0;
        let boxes: Vec<OrientedBox> = printed
            .iter()
            .map(|p| {
                let b = frame(p);
                OrientedBox {
                    center: rotate_point(b.center, center, skew),
                    angle: b.angle + skew,
                    ..b
                }
            })
            .collect();
        let source = coded(boxes.clone());
        let text = ocr_sheet(&source, 0, &engine(&printed), &fake_settings(true), &|| {
            false
        })
        .unwrap();
        assert!((text.skew - skew).abs() <= 0.3, "{}", text.skew);
        assert_eq!(text.lines.len(), printed.len());
        for b in &boxes {
            let line = text
                .lines
                .iter()
                .find(|l| {
                    (l.region.center.x - b.center.x).abs() < 1.0
                        && (l.region.center.y - b.center.y).abs() < 1.0
                })
                .unwrap_or_else(|| panic!("nothing read at {b:?}: {:?}", text.lines));
            assert!((line.region.angle - b.angle).abs() < 1.0, "{line:?}");
        }
    }

    #[test]
    fn ocr_stops_when_cancelled_and_runs_carry_the_box() {
        let printed = printed();
        let source = coded(printed.iter().map(frame).collect());
        let stopped = ocr_sheet(
            &source,
            0,
            &engine(&printed),
            &fake_settings(false),
            &|| true,
        );
        assert!(matches!(stopped, Err(OcrError::Cancelled)));
        assert!(matches!(
            ocr_sheet(
                &source,
                3,
                &engine(&printed),
                &fake_settings(false),
                &|| false
            ),
            Err(OcrError::Render(_))
        ));

        let runs = ocr_runs(&[OcrLine {
            text: "40".into(),
            region: OrientedBox {
                center: Point { x: 100.0, y: 50.0 },
                size: Size {
                    width: 12.0,
                    height: 10.0,
                },
                angle: -90.0,
            },
            confidence: Permille::MAX,
        }]);
        assert_eq!(runs[0].run.rotation, 270.0);
        assert_eq!(runs[0].run.font_size, 10.0);
        assert_eq!(runs[0].run.bbox, Rect::new(95.0, 44.0, 10.0, 12.0));
        assert_eq!(runs[0].frame.angle, -90.0);
    }

    #[test]
    fn scans_are_cleaned_and_pdf_pages_are_not() {
        let scan = OcrSettings::for_kind(SheetKind::Raster);
        assert!(scan.deskew && scan.cleaning == Cleaning::SCAN);
        let page = OcrSettings::for_kind(SheetKind::VectorOutlined);
        assert!(!page.deskew && page.cleaning == Cleaning::NONE);
        assert_eq!(page.dpi, OCR_DPI);
        // Paper white, ink black, transparent counts as white.
        assert_eq!(gray(&[255, 255, 255, 255]), 255);
        assert_eq!(gray(&[0, 0, 0, 255]), 0);
        assert_eq!(gray(&[0, 0, 0, 0]), 255);
    }
}
