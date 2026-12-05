# Test corpus

Drawings used for recognition development and regression tests (see [08 Recognition pipeline](../docs/spec/08-recognition-pipeline.md)).

```
corpus/
  drawings/      source files (PDF, TIFF, PNG)
  truth/         ground truth per drawing: <name>.truth.json (schema: docs/schema/truth.schema.json)
                 and layout truth: <name>.layout.json (zone grid, title block region and fields)
  notes/         observations per drawing: sheet kind, baseline results, pitfalls
  PROVENANCE.md  origin and license of every file
```

Rules: every file needs a provenance entry before it is committed. Only self-made drawings or drawings with an explicit permissive license.

A truth file may name the project `tolerance_settings` its expected limits assume (for example ISO 2768-1 class m). Without it the limits assume a new project: no general tolerance, so untoleranced dimensions have no limits.

`cargo run -p dimo-cli -- eval box-select` runs box select with the tolerance engine on every truth region of the corpus and of a fixed set of synthetic drawings and reports per callout category (M2 exit criterion). CI runs it through `scripts/check.sh`.

`cargo run -p dimo-cli -- eval layout` compares the layout analysis (sheet kind, zone grid, title block region and fields) with every `<name>.layout.json` and with synthetic drawings that have a frame and a title block. The format is `dimo_detect::layout::evaluation::LayoutTruth`; a field that is not listed is expected to be absent.

`cargo run -p dimo-cli -- eval auto-detect` runs auto detect with the tolerance engine on every sheet of the corpus and of three fixed sets of synthetic drawings (callouts only; callouts with a frame and a title block; the same with neighbouring dimensions, hole callouts in several text runs and text that is no dimension) and compares the proposals with the truth: recall, precision, field accuracy and a calibration table per set and sheet kind, what became of the text that is no dimension, the misses and false positives of the corpus (`--details` lists those of the synthetic drawings too), and timings. A regression test in `dimo-cli` runs the same evaluation.
