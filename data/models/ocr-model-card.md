# Model card: OCR models (draft, A.30)

Status: draft. Not checked by the owner. The model files are not committed and not shipped; they
are fetched by hand (`scripts/fetch-models.sh`, `manifest.toml`). Fill in the open fields from
the upstream documentation before an OCR build is given to users (clean room policy rule 5,
spec 10).

| Field | Value |
|---|---|
| Models | PP-OCRv5 mobile text detection and text recognition, as ONNX files, with their character list (`manifest.toml`) |
| Architecture | Detection: a segmentation network whose probability map is turned into boxes (DB post processing in `crates/dimo-vision/src/ppocr.rs`). Recognition: a sequence network decoded with CTC |
| Origin | Upstream open source OCR project, not trained by DimoMark. Sources in `manifest.toml`, not verified yet |
| License | Apache 2.0 according to the upstream project; to be confirmed with the files |
| Training data | Open: not recorded yet. Enter what the upstream project documents. If it documents none, say so here; then the models do not meet rule 5 and must not ship |
| Metrics on drawings | None measured. No evaluation on `corpus/` or synthetic drawings yet |
| Intended use | Printed text on technical drawings: dimensions, tolerances, notes, title block fields |
| Known limits | Not trained on drawings. Misreads characters such as 0 and O or 1 and l. Upside down horizontal text is not corrected (no direction classifier). Output is restricted to the characters of drawings (`Charset::restrict_to_drawings`) |
