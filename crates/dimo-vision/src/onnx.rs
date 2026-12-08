//! The PP-OCR engine on ONNX Runtime (cargo feature `ocr`, experimental; D-40, FR-REC-04).
//!
//! [`OnnxOcr::load`] reads the detection and recognition models and the character list from
//! a local folder, each checked against the manifest ([`crate::models`]), and loads the ONNX
//! Runtime library from a path the caller names. Nothing is downloaded; telemetry of the
//! runtime is switched off (NFR-SEC-02). The pre and post processing is in [`crate::ppocr`].
//!
//! Rotated text (FR-REC-04): the detection model gives boxes at any angle and each box is cut
//! out turned upright. A box whose long side stands upright is read bottom to top (the usual
//! direction of vertical dimension text) and, with [`OnnxOptions::try_turned`], also top to
//! bottom; the surer reading wins. Text turned by 180 degrees in a box that lies horizontal is
//! read as it stands: there is no direction classifier yet.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use dimo_core::confidence::Permille;
use dimo_core::geometry::OrientedBox;
use image::GrayImage;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

use crate::boxes::signed_angle;
use crate::engine::{OcrEngine, OcrError, Recognized};
use crate::models::Manifest;
use crate::ppocr::{
    Charset, DbParams, REC_HEIGHT, REC_MAX_WIDTH, ctc_decode, db_boxes, det_input, rec_crop,
    rec_input,
};

/// Engine name stored on proposals.
pub const ENGINE: &str = "dimo-ppocr-onnx";

/// Settings of the engine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnnxOptions {
    /// Longest side of the detection input; a tile of 2048 pixels is read at full size.
    pub det_max_side: u32,
    /// Box extraction from the probability map.
    pub db: DbParams,
    /// Threads of each model; 0 lets the runtime choose.
    pub threads: usize,
    /// Decode only the characters of technical drawings (spec 08 stage 2).
    pub drawing_characters: bool,
    /// Read upright boxes in both directions and keep the surer reading.
    pub try_turned: bool,
}

impl Default for OnnxOptions {
    fn default() -> Self {
        Self {
            det_max_side: crate::tiling::TILE,
            db: DbParams::default(),
            threads: 0,
            drawing_characters: true,
            try_turned: true,
        }
    }
}

fn runtime(e: impl std::fmt::Display) -> OcrError {
    OcrError::Runtime(e.to_string())
}

/// The one runtime environment of the process (the runtime allows only one), with the result
/// of the first load.
static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();

/// Loads the runtime library at `library` once per process. Later calls get the result of the
/// first one, whatever path they name.
fn environment(library: &Path) -> Result<&'static Environment, OcrError> {
    let loaded = ENVIRONMENT.get_or_init(|| {
        // The runtime panics instead of failing when its API level is too old; keep that
        // inside the engine.
        catch_unwind(AssertUnwindSafe(|| {
            ort::init_from(library)
                .map_err(|e| e.to_string())?
                .with_name("dimo")
                .with_telemetry(false)
                .build()
                .map_err(|e| e.to_string())
        }))
        .unwrap_or_else(|_| {
            Err(format!(
                "{} is not a usable ONNX Runtime library (version 1.17 or later is needed)",
                library.display()
            ))
        })
    });
    loaded.as_ref().map_err(|e| OcrError::Runtime(e.clone()))
}

/// The PP-OCR engine. See the module docs.
pub struct OnnxOcr {
    det: Mutex<Session>,
    rec: Mutex<Session>,
    charset: Charset,
    version: String,
    options: OnnxOptions,
}

impl std::fmt::Debug for OnnxOcr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnnxOcr")
            .field("version", &self.version)
            .field("classes", &self.charset.len())
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

fn session(env: &Environment, model: &[u8], threads: usize) -> Result<Session, OcrError> {
    let builder = Session::builder(env).map_err(runtime)?;
    let mut builder = if threads > 0 {
        builder.with_intra_threads(threads).map_err(runtime)?
    } else {
        builder
    };
    builder.commit_from_memory(model).map_err(runtime)
}

/// Runs `session` on one NCHW input of `shape` and returns the shape and values of the first
/// output.
fn run(
    session: &Mutex<Session>,
    shape: [usize; 4],
    data: Vec<f32>,
) -> Result<(Vec<i64>, Vec<f32>), OcrError> {
    let tensor = Tensor::from_array((shape, data)).map_err(runtime)?;
    let mut session = session
        .lock()
        .map_err(|_| OcrError::Engine("an earlier run panicked".into()))?;
    let outputs = session.run(ort::inputs![tensor]).map_err(runtime)?;
    let (out_shape, values) = outputs[0].try_extract_tensor::<f32>().map_err(runtime)?;
    Ok((out_shape.to_vec(), values.to_vec()))
}

impl OnnxOcr {
    /// Loads the models of the shipped manifest from `models` and the runtime library at
    /// `runtime_library`. Refuses models without a checksum in the manifest or that differ
    /// from it.
    pub fn load(
        models: &Path,
        runtime_library: &Path,
        options: OnnxOptions,
    ) -> Result<Self, OcrError> {
        let manifest = Manifest::shipped()?;
        let files = manifest.models.verified(models)?;
        let env = environment(runtime_library)?;
        let det = session(env, &files.detection, options.threads)?;
        let rec = Mutex::new(session(env, &files.recognition, options.threads)?);
        // The number of classes shows in the output of a blank line.
        let blank = GrayImage::from_pixel(REC_HEIGHT, REC_HEIGHT, image::Luma([255]));
        let (shape, _) = run(
            &rec,
            [1, 3, REC_HEIGHT as usize, REC_HEIGHT as usize],
            rec_input(&blank),
        )?;
        let classes = shape
            .last()
            .and_then(|&c| usize::try_from(c).ok())
            .ok_or_else(|| OcrError::Engine(format!("recognition output shape {shape:?}")))?;
        let charset = Charset::from_dictionary(&files.dictionary, classes).ok_or_else(|| {
            OcrError::Engine(format!(
                "the character list does not fit the {classes} classes of the recognition model"
            ))
        })?;
        let charset = if options.drawing_characters {
            charset.restrict_to_drawings()
        } else {
            charset
        };
        tracing::info!(version = manifest.version, classes, "OCR models loaded");
        Ok(Self {
            det: Mutex::new(det),
            rec,
            charset,
            version: manifest.version,
            options,
        })
    }

    /// Reads one box: the text and its confidence from 0 to 1.
    fn read_box(&self, img: &GrayImage, b: &OrientedBox) -> Result<(String, f32), OcrError> {
        let crop = rec_crop(img, b, REC_HEIGHT, REC_MAX_WIDTH);
        let shape = [1, 3, crop.height() as usize, crop.width() as usize];
        let (out_shape, scores) = run(&self.rec, shape, rec_input(&crop))?;
        let steps = out_shape
            .get(1)
            .and_then(|&s| usize::try_from(s).ok())
            .unwrap_or(0);
        ctc_decode(&scores, steps, &self.charset)
            .ok_or_else(|| OcrError::Engine(format!("recognition output shape {out_shape:?}")))
    }
}

/// A confidence from 0 to 1 as permille.
fn permille(p: f32) -> Permille {
    #[allow(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "clamped"
    )]
    let value = (p.clamp(0.0, 1.0) * 1000.0).round() as u16;
    Permille::saturating(value)
}

impl OcrEngine for OnnxOcr {
    fn name(&self) -> &'static str {
        ENGINE
    }

    fn model_version(&self) -> &str {
        &self.version
    }

    fn detect(&self, img: &GrayImage) -> Result<Vec<OrientedBox>, OcrError> {
        let input = det_input(img, self.options.det_max_side);
        let (w, h) = (input.width as usize, input.height as usize);
        let (shape, prob) = run(&self.det, [1, 3, h, w], input.data)?;
        if prob.len() != w * h {
            return Err(OcrError::Engine(format!(
                "detection output shape {shape:?} for {w}x{h}"
            )));
        }
        Ok(db_boxes(
            &prob,
            input.width,
            input.height,
            input.scale_x,
            input.scale_y,
            &self.options.db,
        ))
    }

    fn recognize(
        &self,
        img: &GrayImage,
        boxes: &[OrientedBox],
    ) -> Result<Vec<Recognized>, OcrError> {
        boxes
            .iter()
            .map(|b| {
                let (text, p) = self.read_box(img, b)?;
                let upright = b.angle.abs() > 45.0;
                if self.options.try_turned && upright {
                    let turned = OrientedBox {
                        angle: signed_angle(b.angle + 180.0),
                        ..*b
                    };
                    let (other, q) = self.read_box(img, &turned)?;
                    if q > p {
                        return Ok(Recognized {
                            text: other,
                            confidence: permille(q),
                            turned: true,
                        });
                    }
                }
                Ok(Recognized {
                    text,
                    confidence: permille(p),
                    turned: false,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confidences_become_permille() {
        assert_eq!(permille(0.9).get(), 900);
        assert_eq!(permille(1.5).get(), 1000);
        assert_eq!(permille(-1.0).get(), 0);
    }

    // D-40: unchecked models are refused before the runtime is touched.
    #[test]
    fn models_without_checksums_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let result = OnnxOcr::load(
            dir.path(),
            Path::new("no-such-runtime"),
            OnnxOptions::default(),
        );
        // Empty checksums in the manifest refuse; filled in ones find no file in an empty
        // folder.
        assert!(matches!(
            result,
            Err(OcrError::MissingChecksum { .. } | OcrError::Io { .. })
        ));
        assert!(ENVIRONMENT.get().is_none());
    }
}
