//! The OCR engine interface (spec 05 "Engines behind traits", FR-REC-11).
//!
//! An [`OcrEngine`] finds text boxes in a gray image and reads them. Everything around it
//! (preprocessing, tiles, sheet space, proposals) is the same for every engine, so another
//! model, an operating system OCR service or a test engine plugs in without changes
//! elsewhere. OCR yields text, a box and a confidence; exact values come from the parsers.

use dimo_core::confidence::Permille;
use dimo_core::geometry::OrientedBox;
use image::GrayImage;

/// Why OCR failed.
#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    /// A model or runtime file could not be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// What went wrong.
        #[source]
        source: std::io::Error,
    },
    /// The model manifest is not valid.
    #[error("model manifest: {0}")]
    Manifest(String),
    /// A model file has no checksum in the manifest. Unchecked models are never loaded (D-40).
    #[error("model file {file} has no sha256 in the manifest; run the fetch script and enter it")]
    MissingChecksum {
        /// File name.
        file: String,
    },
    /// A model file differs from the manifest.
    #[error("model file {file} has sha256 {actual}, the manifest expects {expected}")]
    ChecksumMismatch {
        /// File name.
        file: String,
        /// Checksum in the manifest.
        expected: String,
        /// Checksum of the file.
        actual: String,
    },
    /// The inference runtime failed or could not be loaded.
    #[error("OCR runtime: {0}")]
    Runtime(String),
    /// The engine broke its contract (for example fewer readings than boxes).
    #[error("OCR engine: {0}")]
    Engine(String),
    /// The image of a tile could not be made.
    #[error("cannot render the image to read: {0}")]
    Render(String),
    /// The caller cancelled.
    #[error("OCR was cancelled")]
    Cancelled,
}

/// What an engine read in one box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recognized {
    /// The text, empty if nothing was read.
    pub text: String,
    /// How sure the engine is, from 0 to 1000.
    pub confidence: Permille,
    /// The text reads against the direction of its box (turned by 180 degrees): vertical text
    /// read top to bottom instead of bottom to top.
    pub turned: bool,
}

/// A recognized line of text: text, oriented box and confidence. The box is in the space the
/// function that returns it names (pixel space of an image, or sheet space).
#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    /// The text as read.
    pub text: String,
    /// Box around the text in its reading direction (angle as in sheet space).
    pub region: OrientedBox,
    /// Confidence of the engine.
    pub confidence: Permille,
}

/// A pluggable OCR backend (FR-REC-11). Boxes are in pixel space of `img` ([`crate::boxes`]).
pub trait OcrEngine: Send + Sync + std::fmt::Debug {
    /// Engine name, stored on proposals as the OCR text source.
    fn name(&self) -> &str;

    /// Version of the models, stored on proposals with the name.
    fn model_version(&self) -> &str;

    /// Finds the text boxes of `img`, each in its reading direction.
    fn detect(&self, img: &GrayImage) -> Result<Vec<OrientedBox>, OcrError>;

    /// Reads each box of `boxes` in `img`: one result per box, in the same order. An engine
    /// that reads a box better turned by 180 degrees says so with [`Recognized::turned`].
    fn recognize(
        &self,
        img: &GrayImage,
        boxes: &[OrientedBox],
    ) -> Result<Vec<Recognized>, OcrError>;
}

/// Detects and reads the lines of `img` with `engine`. Boxes without text are left out.
pub fn read_image(engine: &dyn OcrEngine, img: &GrayImage) -> Result<Vec<OcrLine>, OcrError> {
    let boxes = engine.detect(img)?;
    if boxes.is_empty() {
        return Ok(Vec::new());
    }
    let read = engine.recognize(img, &boxes)?;
    if read.len() != boxes.len() {
        return Err(OcrError::Engine(format!(
            "{} readings for {} boxes",
            read.len(),
            boxes.len()
        )));
    }
    Ok(boxes
        .into_iter()
        .zip(read)
        .filter_map(|(mut region, r)| {
            let text = r.text.trim().to_owned();
            if r.turned {
                region.angle = crate::boxes::signed_angle(region.angle + 180.0);
            }
            (!text.is_empty()).then_some(OcrLine {
                text,
                region,
                confidence: r.confidence,
            })
        })
        .collect())
}
