# ADR 0012: OCR runtime loaded at run time, models fetched by hand

Status: proposed

## Context
Task A.30 adds experimental OCR (FR-REC-04, FR-REC-11) with ONNX Runtime through the `ort`
crate and the PP-OCR models (spec 06, D-40). Spec 06 says model files are downloaded at build
time from release assets with checksums and bundled into installers. The `ort` crate by default
downloads a prebuilt ONNX Runtime binary in its build script and links it, and turns on the
runtime's telemetry. Rule 9 and NFR-SEC-01/02 forbid network calls and telemetry; the alpha
build must not change for users who do not want OCR; the release assets with the models do not
exist yet, so no checksum is known.

## Decision
- OCR sits behind the cargo feature `ocr` of `dimo-vision` and the desktop crate. The default
  build does not compile `ort`.
- `ort` is used without default features and with `load-dynamic`: nothing is downloaded or
  linked at build time. The app loads the ONNX Runtime library at run time from a local path
  (API level 17, ONNX Runtime 1.17 or later) and switches the runtime's telemetry off.
- Models and the runtime are fetched by hand with `scripts/fetch-models.sh` or `.ps1` into the
  git ignored `vendor/` folder. The scripts print the SHA-256 of each file; the owner enters it
  in `data/models/manifest.toml`. The app refuses a model whose checksum is empty or differs.
- Bundling the models and the runtime into installers is left for a later decision, when the
  files are on release assets.

## Consequences
- The default build and the installers stay as they are; no build step touches the network.
- A user of an `ocr` build must place the runtime library and the model files in a folder
  before OCR works. The app says which files are missing.
- The runtime is a native library loaded at run time; a wrong or too old library fails when
  the engine loads and OCR stays off.
- The runtime library itself has no checksum in the app: the fetch scripts check the archive
  it comes from, and the app loads whatever library is in the OCR folder or `DIMO_ORT_LIBRARY`.
  A checksum per library file is left for the bundling decision.
- The runtime is loaded once per process. A library that failed to load needs a restart.
- OCR output may differ slightly between machines and runtime versions (float arithmetic,
  threads). It only feeds proposals, which the user reviews, never exports (FR-EXP-11).
- Spec 06 "model files downloaded at build time and bundled" does not hold for the alpha. If
  this ADR is accepted, the owner updates that line of spec 06.
- Alternatives not taken for the alpha: linking the runtime statically (larger build, build time
  download) and OCR services of the operating system (differ per platform). Both stay possible
  behind the `OcrEngine` trait.
