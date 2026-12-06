//! `dimo-cli eval auto-detect` (A.2): auto detect (FR-REC-03, FR-REC-09, FR-REC-10) with the
//! real tolerance engine on the corpus and on synthetic drawings, compared with the truth
//! (`dimo_detect::pipeline::evaluation`): recall, precision, field accuracy and a calibration
//! table. Here and not in `dimo-detect`, because only the CLI may depend on the generator
//! (rust.md dependency direction).
//!
//! Four sets of drawings:
//!
//! - `corpus`: every `*.truth.json` of the corpus.
//! - `synthetic`: the callout sheets of the box select evaluation, nothing but callouts and
//!   their dimension lines.
//! - `synthetic layout`: the same callouts on a sheet with a frame, zone labels and a title
//!   block, whose text must not become proposals.
//! - `synthetic clutter`: the layout sheets with the extras of `dimo_synth::clutter`:
//!   neighbouring dimensions and a hole callout in three text objects (with truth), and text
//!   that is no dimension (free numbers, roughness values, view labels). The report says how
//!   many of those distractors were proposed, per kind.
//!
//! With [`Stages::Full`] (the default of the command) every drawing runs through the full
//! pipeline of a detection job (`dimo_detect::detect_document`: frames, notes, title block
//! statements and flag notes, then the dimensions); with [`Stages::Dimensions`]
//! (`--dimensions-only`) through the dimension detection of A.2 alone, for comparison.
//!
//! The run also measures how long the steps of detection take, on the corpus sheets, on the
//! first synthetic sheet and on one A0 sheet of the stress generator (some thousand text runs).

use std::fmt::Write as _;
use std::ops::RangeInclusive;
use std::path::Path;
use std::time::{Duration, Instant};

use dimo_core::characteristic::Unit;
use dimo_core::id::SheetId;
use dimo_core::truth::TruthFile;
use dimo_core::{Environment as _, FixedEnvironment};
use dimo_detect::evaluation::engine_for;
use dimo_detect::pipeline::confidence::{HIGH_CONFIDENCE, SourceKind};
use dimo_detect::pipeline::evaluation::{AutoEvaluation, SheetResult, Stages, evaluate_drawing};
use dimo_detect::pipeline::special::{NoSpecial, default_stage};
use dimo_detect::pipeline::{DetectContext, DetectScope, SheetInput, detect_tokens, whole_sheet};
use dimo_detect::{Interpreter, LayoutInput, LayoutOptions, ToleranceEngine, analyze_layout};
use dimo_pdf::{Document, PdfEngine, TextRun};
use dimo_synth::Distractor;

use crate::evaluation::{EvalError, SYNTH_COUNT, corpus_drawings};

/// Synthetic drawings of the evaluation: these seeds, [`SYNTH_COUNT`] callouts each, once
/// plain and once with a frame and a title block.
pub const AUTO_SEEDS: RangeInclusive<u64> = 1..=40;
/// Report row of the corpus drawings.
pub const SET_CORPUS: &str = "corpus";
/// Report row of the plain synthetic drawings.
pub const SET_SYNTHETIC: &str = "synthetic";
/// Report row of the synthetic drawings with a frame and a title block.
pub const SET_SYNTHETIC_LAYOUT: &str = "synthetic layout";

/// Report row of the synthetic drawings with a layout and clutter.
pub const SET_SYNTHETIC_CLUTTER: &str = "synthetic clutter";

/// What became of the distractors of one kind (text that is no dimension).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistractorTally {
    /// Label of the kind.
    pub kind: &'static str,
    /// Distractors drawn.
    pub drawn: usize,
    /// Distractors that were proposed: false positives.
    pub proposed: usize,
    /// Of those, proposals in the high confidence band.
    pub proposed_high: usize,
}

/// How long the steps of auto detect took on one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Timing {
    /// Drawing name.
    pub drawing: String,
    /// Text runs of the sheet.
    pub runs: usize,
    /// Line segments of the sheet.
    pub segments: usize,
    /// Proposals made.
    pub proposals: usize,
    /// Text runs covered by nothing.
    pub uncovered: usize,
    /// Loading the page, classifying the sheet and reading the runs with their boxes.
    pub text: Duration,
    /// Reading the vector paths.
    pub paths: Duration,
    /// The layout analysis.
    pub layout: Duration,
    /// Grouping, parsing, interpreting and scoring: `detect_tokens`, with the annotations of
    /// the sheet in the full pipeline.
    pub detection: Duration,
}

impl Timing {
    /// All steps together.
    pub fn total(&self) -> Duration {
        self.text + self.paths + self.layout + self.detection
    }
}

/// The result of `eval auto-detect`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AutoRun {
    /// The pipeline that ran.
    pub stages: Option<Stages>,
    /// Found against expected.
    pub evaluation: AutoEvaluation,
    /// Timings of the corpus sheets, the first synthetic sheet and the stress sheet.
    pub timings: Vec<Timing>,
    /// The distractors of the clutter set, per kind.
    pub distractors: Vec<DistractorTally>,
}

impl AutoRun {
    /// The report: the evaluation (misses, false positives and wrong fields of the corpus,
    /// of the synthetic drawings too with `details`), then the timings.
    pub fn report(&self, details: bool) -> String {
        let mut out = format!(
            "Pipeline: {}\n",
            match self.stages {
                Some(Stages::Dimensions) => "dimensions only (A.2, --dimensions-only)",
                _ => "full (annotations and dimensions, detect_document)",
            }
        );
        out.push_str(&self.evaluation.report(|set| details || set == SET_CORPUS));
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Distractors of the set {SET_SYNTHETIC_CLUTTER} (text that is no dimension; a proposal there is a false positive; high means confidence {HIGH_CONFIDENCE} and above)"
        );
        let _ = writeln!(
            out,
            "{:<32} {:>6} {:>9} {:>9}",
            "kind", "drawn", "proposed", "high"
        );
        for d in &self.distractors {
            let _ = writeln!(
                out,
                "{:<32} {:>6} {:>9} {:>9}",
                d.kind, d.drawn, d.proposed, d.proposed_high
            );
        }
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Timing (this machine, {} build; text includes loading the page and classifying the sheet)",
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        );
        for t in &self.timings {
            let _ = writeln!(
                out,
                "{}: {} text runs, {} segments, {} proposals, {} uncovered: text {:.1} ms, paths {:.1} ms, layout {:.1} ms, detection {:.1} ms, total {:.1} ms",
                t.drawing,
                t.runs,
                t.segments,
                t.proposals,
                t.uncovered,
                ms(t.text),
                ms(t.paths),
                ms(t.layout),
                ms(t.detection),
                ms(t.total())
            );
        }
        out
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Runs auto detect on one sheet step by step and measures each step.
fn time_sheet(
    doc: &Document,
    name: &str,
    sheet: usize,
    interpreter: &dyn Interpreter,
    stages: Stages,
) -> Result<Timing, EvalError> {
    let pdf = |source| EvalError::Pdf {
        drawing: name.to_owned(),
        source,
    };
    let start = Instant::now();
    let size = doc.sheet_size(sheet).map_err(pdf)?;
    let kind = doc.analyze_sheet(sheet).map_err(pdf)?.kind;
    let text = doc.region_text(sheet, whole_sheet(size)).map_err(pdf)?;
    let text_time = start.elapsed();
    let start = Instant::now();
    let paths = doc.vector_paths(sheet).map_err(pdf)?;
    let paths_time = start.elapsed();
    let start = Instant::now();
    let plain: Vec<TextRun> = text.runs.iter().map(|r| r.run.clone()).collect();
    let layout = analyze_layout(
        &LayoutInput {
            size,
            kind,
            runs: &plain,
            paths: &paths,
        },
        &LayoutOptions::default(),
    );
    let layout_time = start.elapsed();
    let start = Instant::now();
    let sheet_id = SheetId::from_uuid(FixedEnvironment::new().new_uuid());
    let result = detect_tokens(
        &SheetInput {
            size,
            runs: &text.runs,
            paths: &paths,
            layout: &layout,
            source: SourceKind::PdfText,
        },
        &DetectContext {
            special: match stages {
                Stages::Dimensions => &NoSpecial,
                Stages::Full => default_stage(),
            },
            ..DetectContext::new(sheet_id, interpreter, Unit::Mm, 1)
        },
        &DetectScope::Sheet,
    );
    let detection = start.elapsed();
    Ok(Timing {
        drawing: name.to_owned(),
        runs: text.runs.len(),
        segments: paths.segments.len(),
        proposals: result.proposals.len(),
        uncovered: result.uncovered.len(),
        text: text_time,
        paths: paths_time,
        layout: layout_time,
        detection,
    })
}

/// Adds the distractors of one drawing to the tallies: a false positive whose centre lies on
/// the text of a distractor (from its start to 70 units right of it, within 8 units of the
/// middle of its line) is that distractor proposed.
fn count_distractors(
    tallies: &mut Vec<DistractorTally>,
    distractors: &[Distractor],
    sheets: &[SheetResult],
) {
    for d in distractors {
        let kind = d.kind.label();
        let index = tallies
            .iter()
            .position(|t| t.kind == kind)
            .unwrap_or_else(|| {
                tallies.push(DistractorTally {
                    kind,
                    drawn: 0,
                    proposed: 0,
                    proposed_high: 0,
                });
                tallies.len() - 1
            });
        let tally = &mut tallies[index];
        tally.drawn += 1;
        let hit = sheets
            .iter()
            .flat_map(|s| s.false_positives.iter())
            .filter(|f| {
                f.center.x >= d.origin.x - 2.0
                    && f.center.x <= d.origin.x + 70.0
                    && (f.center.y - (d.origin.y - 3.0)).abs() <= 8.0
            })
            .map(|f| f.confidence)
            .max();
        if let Some(confidence) = hit {
            tally.proposed += 1;
            tally.proposed_high += usize::from(confidence >= HIGH_CONFIDENCE);
        }
    }
}

/// Runs the evaluation with the pipeline of `stages` on every `*.truth.json` in
/// `<corpus>/truth` and on the synthetic drawings of `seeds`, plain and with a layout, and
/// measures the stress sheet if `stress` is set.
pub fn run(
    engine: &PdfEngine,
    corpus: &Path,
    seeds: RangeInclusive<u64>,
    stress: bool,
    stages: Stages,
) -> Result<AutoRun, EvalError> {
    let mut result = AutoRun {
        stages: Some(stages),
        ..AutoRun::default()
    };
    let mut evaluate = |name: &str,
                        set: &str,
                        pdf: Vec<u8>,
                        truth: &TruthFile,
                        distractors: &[Distractor],
                        timed: bool|
     -> Result<(), EvalError> {
        let interpreter = engine_for(truth).map_err(|source| EvalError::Context {
            drawing: name.to_owned(),
            source,
        })?;
        let pdf_error = |source| EvalError::Pdf {
            drawing: name.to_owned(),
            source,
        };
        let doc = engine.open(pdf).map_err(pdf_error)?;
        let sheets =
            evaluate_drawing(&doc, truth, name, set, &interpreter, stages).map_err(pdf_error)?;
        count_distractors(&mut result.distractors, distractors, &sheets);
        result.evaluation.sheets.extend(sheets);
        if timed {
            for sheet in &truth.sheets {
                result.timings.push(time_sheet(
                    &doc,
                    name,
                    sheet.index as usize,
                    &interpreter,
                    stages,
                )?);
            }
        }
        Ok(())
    };

    for drawing in corpus_drawings(corpus)? {
        evaluate(
            &drawing.name,
            SET_CORPUS,
            drawing.pdf,
            &drawing.truth,
            &[],
            true,
        )?;
    }
    for (set, layout, clutter) in [
        (SET_SYNTHETIC, false, false),
        (SET_SYNTHETIC_LAYOUT, true, false),
        (SET_SYNTHETIC_CLUTTER, true, true),
    ] {
        for seed in seeds.clone() {
            let options = dimo_synth::Options { layout, clutter };
            let drawing = dimo_synth::generate_with(seed, SYNTH_COUNT, options).map_err(|e| {
                EvalError::Synth {
                    seed,
                    message: e.to_string(),
                }
            })?;
            // The first synthetic sheet with clutter stands for the others in the timings.
            let timed = clutter && seed == *seeds.start();
            evaluate(
                &drawing.name,
                set,
                drawing.pdf,
                &drawing.truth,
                &drawing.distractors,
                timed,
            )?;
        }
    }
    if stress {
        let name = "stress sheet (A0)";
        let interpreter = ToleranceEngine::of_project(&dimo_core::ToleranceSettings::default(), [])
            .map_err(|source| EvalError::Context {
                drawing: name.to_owned(),
                source,
            })?;
        let doc = engine
            .open(dimo_synth::generate_stress(1, 1))
            .map_err(|source| EvalError::Pdf {
                drawing: name.to_owned(),
                source,
            })?;
        result
            .timings
            .push(time_sheet(&doc, name, 0, &interpreter, stages)?);
    }
    Ok(result)
}
