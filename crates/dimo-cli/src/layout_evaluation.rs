//! `dimo-cli eval layout` (A.1): the layout analysis (sheet kind, zone grid, title block
//! region and fields; FR-DOC-03, FR-DOC-06, FR-DOC-08) on the corpus and on synthetic drawings
//! with a frame and a title block, compared item by item
//! (`dimo_detect::layout::evaluation`). Here and not in `dimo-detect`, because only the CLI
//! may depend on the generator (rust.md dependency direction).
//!
//! The run also measures how long reading the vector paths and analyzing the layout take, on
//! the corpus sheets and on one A0 sheet of the stress generator.

use std::fmt::Write as _;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dimo_detect::layout::evaluation::{LayoutEvaluation, LayoutTruth, SheetResult, compare};
use dimo_detect::layout::{LayoutInput, LayoutOptions, SheetLayout, analyze_layout};
use dimo_pdf::{Document, PdfEngine};

use crate::evaluation::{EvalError, SYNTH_COUNT};

/// Synthetic drawings of the layout evaluation: these seeds, [`SYNTH_COUNT`] callouts each,
/// with a frame, zone labels and a title block.
pub const LAYOUT_SEEDS: RangeInclusive<u64> = 1..=40;
/// Prefix of the synthetic drawing names.
pub const SYNTH_PREFIX: &str = "synth_layout_";

/// How long the steps of the layout analysis took on one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Timing {
    /// Drawing name.
    pub drawing: String,
    /// Sheet size in sheet units.
    pub size: (f64, f64),
    /// Line segments read.
    pub segments: usize,
    /// Text runs read.
    pub runs: usize,
    /// Whether the path limit was hit.
    pub truncated: bool,
    /// Loading the page and classifying the sheet.
    pub classify: Duration,
    /// Extracting the text runs.
    pub text: Duration,
    /// Reading the vector paths.
    pub paths: Duration,
    /// The layout analysis itself.
    pub analysis: Duration,
    /// What was found, in one line.
    pub found: String,
}

/// The result of `eval layout`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutRun {
    /// Found against expected.
    pub evaluation: LayoutEvaluation,
    /// Timings of the corpus sheets and the stress sheet.
    pub timings: Vec<Timing>,
}

impl LayoutRun {
    /// The report: the evaluation (all checks of corpus sheets, failed checks of synthetic
    /// sheets unless `details`), then the timings.
    pub fn report(&self, details: bool) -> String {
        let show = |sheet: &SheetResult| details || !sheet.drawing.starts_with(SYNTH_PREFIX);
        let mut out = self.evaluation.report_with(&show);
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Timing (this machine, this build; classify includes loading the page)"
        );
        for t in &self.timings {
            let _ = writeln!(
                out,
                "{}: {:.0} x {:.0}, {} segments{}, {} text runs: classify {:.1} ms, text {:.1} ms, paths {:.1} ms, layout {:.1} ms",
                t.drawing,
                t.size.0,
                t.size.1,
                t.segments,
                if t.truncated { " (truncated)" } else { "" },
                t.runs,
                ms(t.classify),
                ms(t.text),
                ms(t.paths),
                ms(t.analysis)
            );
            let _ = writeln!(out, "  found: {}", t.found);
        }
        out
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// One line on what a layout holds.
fn summary(layout: &SheetLayout) -> String {
    format!(
        "{:?}, frame {}, zone grid {}, title block {} ({} fields), {} loose fields, {} tables, {} views",
        layout.kind,
        if layout.frame.is_some() { "yes" } else { "no" },
        layout.zone_grid.as_ref().map_or("no".to_owned(), |z| {
            format!("{} x {}", z.grid.columns(), z.grid.rows())
        }),
        if layout.title_block.is_some() {
            "yes"
        } else {
            "no"
        },
        layout.title_block.as_ref().map_or(0, |b| b.fields.len()),
        layout.loose_fields.len(),
        layout.tables.len(),
        layout.views.len()
    )
}

/// Analyzes one sheet step by step and measures each step.
fn analyze(
    doc: &Document,
    name: &str,
    sheet: usize,
    options: &LayoutOptions,
) -> Result<(SheetLayout, Timing), EvalError> {
    let pdf = |source| EvalError::Pdf {
        drawing: name.to_owned(),
        source,
    };
    let size = doc.sheet_size(sheet).map_err(pdf)?;
    let start = Instant::now();
    let kind = doc.analyze_sheet(sheet).map_err(pdf)?.kind;
    let classify = start.elapsed();
    let start = Instant::now();
    let runs = doc.text_runs(sheet).map_err(pdf)?;
    let text = start.elapsed();
    let start = Instant::now();
    let paths = doc.vector_paths(sheet).map_err(pdf)?;
    let read = start.elapsed();
    let start = Instant::now();
    let layout = analyze_layout(
        &LayoutInput {
            size,
            kind,
            runs: &runs,
            paths: &paths,
        },
        options,
    );
    let analysis = start.elapsed();
    let timing = Timing {
        drawing: name.to_owned(),
        size: (size.width, size.height),
        segments: paths.segments.len(),
        runs: runs.len(),
        truncated: paths.truncated,
        classify,
        text,
        paths: read,
        analysis,
        found: summary(&layout),
    };
    Ok((layout, timing))
}

fn read_layout_truth(path: &Path, text: &str) -> Result<LayoutTruth, EvalError> {
    let layout = |message: String| EvalError::Layout {
        path: path.to_owned(),
        message,
    };
    let truth: LayoutTruth = serde_json::from_str(text).map_err(|e| layout(e.to_string()))?;
    truth.validate().map_err(|e| layout(e.to_string()))?;
    Ok(truth)
}

/// Runs the evaluation on every `*.layout.json` in `<corpus>/truth` (the drawing is
/// `<corpus>/drawings/<name>.pdf`) and on the synthetic layout drawings of `seeds`, and
/// measures the stress sheet if `stress` is set.
pub fn run(
    engine: &PdfEngine,
    corpus: &Path,
    seeds: RangeInclusive<u64>,
    stress: bool,
) -> Result<LayoutRun, EvalError> {
    let options = LayoutOptions::default();
    let mut result = LayoutRun::default();
    let open = |name: &str, pdf: Vec<u8>| {
        engine.open(pdf).map_err(|source| EvalError::Pdf {
            drawing: name.to_owned(),
            source,
        })
    };
    let check = |result: &mut LayoutRun,
                 name: &str,
                 doc: &Document,
                 truth: &LayoutTruth,
                 timed: bool|
     -> Result<(), EvalError> {
        for sheet in &truth.sheets {
            let (layout, timing) = analyze(doc, name, sheet.index as usize, &options)?;
            result.evaluation.sheets.push(compare(name, &layout, sheet));
            if timed {
                result.timings.push(timing);
            }
        }
        Ok(())
    };

    for path in layout_files(&corpus.join("truth"))? {
        let text = std::fs::read_to_string(&path).map_err(|source| EvalError::Io {
            path: path.clone(),
            source,
        })?;
        let truth = read_layout_truth(&path, &text)?;
        let name = path
            .file_name()
            .map(|n| {
                n.to_string_lossy()
                    .trim_end_matches(".layout.json")
                    .to_owned()
            })
            .unwrap_or_default();
        let pdf_path = corpus.join("drawings").join(format!("{name}.pdf"));
        let pdf = std::fs::read(&pdf_path).map_err(|source| EvalError::Io {
            path: pdf_path,
            source,
        })?;
        check(&mut result, &name, &open(&name, pdf)?, &truth, true)?;
    }
    for seed in seeds {
        let synth = |message: String| EvalError::Synth { seed, message };
        let drawing = dimo_synth::generate_with(
            seed,
            SYNTH_COUNT,
            dimo_synth::Options {
                layout: true,
                ..dimo_synth::Options::default()
            },
        )
        .map_err(|e| synth(e.to_string()))?;
        let json = drawing
            .layout_json
            .as_deref()
            .ok_or_else(|| synth("the generator returned no layout".to_owned()))?;
        let truth = read_layout_truth(Path::new(&drawing.name), json)?;
        let doc = open(&drawing.name, drawing.pdf)?;
        // The first synthetic sheet stands for the others in the timings.
        check(&mut result, &drawing.name, &doc, &truth, seed == 1)?;
    }
    if stress {
        let name = "stress sheet (A0)";
        let doc = open(name, dimo_synth::generate_stress(1, 1))?;
        result.timings.push(analyze(&doc, name, 0, &options)?.1);
    }
    Ok(result)
}

fn layout_files(dir: &Path) -> Result<Vec<PathBuf>, EvalError> {
    let io = |source| EvalError::Io {
        path: dir.to_owned(),
        source,
    };
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.to_string_lossy().ends_with(".layout.json") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}
