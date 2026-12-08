//! Image preprocessing and OCR (A.30, experimental; FR-REC-04, FR-REC-05, FR-REC-11).
//!
//! - [`engine`]: the [`OcrEngine`] trait (spec 05) and the plain result types. OCR yields text,
//!   an oriented box and a confidence; exact values come from the parsers in `dimo-notation`.
//! - [`preprocess`]: deskew, denoise and binarize for scans, pure functions.
//! - [`tiling`]: large images in overlapping tiles of 2048 pixels, merged without duplicates
//!   (D-41).
//! - [`boxes`]: oriented text boxes in pixel space and their reading direction.
//! - [`fake`]: a deterministic engine for tests.
//! - [`ppocr`]: pre and post processing of the PP-OCR models (D-40), runtime free.
//! - [`models`]: the model manifest `data/models/manifest.toml` and its checksum gate (D-04).
//! - `onnx` (cargo feature `ocr`, off by default): the engine that runs the PP-OCR models with
//!   ONNX Runtime, loaded at run time from a local file. No network access.
//!
//! This crate knows images and pixels only. Sheet space, rendering and proposals are in
//! `dimo-detect` (`dimo_detect::ocr`).

pub mod boxes;
pub mod engine;
pub mod fake;
pub mod models;
#[cfg(feature = "ocr")]
pub mod onnx;
pub mod ppocr;
pub mod preprocess;
pub mod tiling;

pub use image;

pub use engine::{OcrEngine, OcrError, OcrLine, Recognized, read_image};
pub use fake::{FakeItem, FakeOcr};
pub use image::GrayImage;
pub use models::Manifest;
pub use preprocess::Cleaning;
pub use tiling::{PixelRect, TiledRead, read_tiled};
