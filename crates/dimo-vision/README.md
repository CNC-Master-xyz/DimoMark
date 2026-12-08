# dimo-vision

Image preprocessing, the OCR engine trait with its backends, and the symbol classifier.

Since A.30 (experimental, ADR 0012):

- `engine`: the `OcrEngine` trait (`detect` text boxes, `recognize` their text) and `read_image`.
  An engine sees gray pixels and returns boxes in those pixels; nothing here knows sheet space.
- `preprocess`: median filter, adaptive binarization, speckle removal, rotation and skew estimate
  for scans.
- `tiling`: D-41 tiles (2048 px, 512 px overlap) and `read_tiled`, which deskews each tile, maps
  the lines back and merges the lines that two tiles both saw.
- `fake`: `FakeOcr`, a deterministic engine that reads gray coded boxes, for tests without models.
- `ppocr`: pre and post processing of PP-OCR detection and recognition models (DB boxes, CTC).
- `models`: the model manifest `data/models/manifest.toml` and the checksum gate. A model file
  whose checksum is empty or differs is refused.
- `onnx` (cargo feature `ocr`, off by default): the PP-OCR engine on ONNX Runtime through `ort`
  with `load-dynamic`. The runtime library is loaded from a path at run time; the build downloads
  nothing and the runtime's telemetry is turned off.

Sheet space, confidence and the detection pipeline are in `dimo-detect` (`pipeline::ocr`).
