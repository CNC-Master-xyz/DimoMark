//! `dimo-cli eval frames` (A.3): the annotation detection (feature control frames, basic
//! dimensions, datum feature labels, notes and flag notes; FR-REC-06, FR-CHR-03 to FR-CHR-08)
//! on synthetic documents with known truth and on the corpus drawings. Here and not in
//! `dimo-detect`, because only the CLI may depend on the generator (rust.md dependency
//! direction).
//!
//! What the numbers say: the synthetic documents are drawn by the generator of this
//! repository, with symbols written as text. They show that the reader finds and parses what
//! the generator draws; they do not show how it does on drawings of other CAD systems. The
//! corpus has no feature control frame yet, so the M4 criterion "95 percent of corpus frames"
//! cannot be measured on real drawings. The report says so.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dimo_core::characteristic::{CharacteristicKind, DimensionRole, Unit};
use dimo_core::geometry::Point;
use dimo_core::id::SheetId;
use dimo_core::proposal::Proposal;
use dimo_core::truth::TruthFile;
use dimo_core::{Environment, FixedEnvironment};
use dimo_detect::layout::{LayoutInput, LayoutOptions, analyze_layout};
use dimo_detect::{
    AnnotationContext, AnnotationInput, CalloutOnly, DocumentAnnotations, NoteWords,
    SheetAnnotations, SymbolSets, detect_annotations, link_annotations,
};
use dimo_pdf::{Document, PdfEngine, TextRun};
use dimo_synth::annotated::{AnnotatedDrawing, AnnotatedSheet};

use crate::evaluation::EvalError;

/// Synthetic documents of the evaluation: these seeds.
pub const FRAME_SEEDS: RangeInclusive<u64> = 1..=40;
/// Share of the frames with a text symbol that must be read completely (M4 criterion, here on
/// synthetic frames).
pub const FRAME_TARGET_PERCENT: f64 = 95.0;
/// A found region belongs to an expected one if their centers are this close, in sheet units.
const SAME_PLACE: f64 = 3.0;

/// Expected against found for one kind of item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tally {
    /// Items in the truth.
    pub expected: usize,
    /// Items found as expected.
    pub correct: usize,
}

impl Tally {
    fn add(&mut self, correct: bool) {
        self.expected += 1;
        self.correct += usize::from(correct);
    }

    /// Share of correct items in percent; 100 if nothing was expected.
    pub fn percent(&self) -> f64 {
        if self.expected == 0 {
            return 100.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let share = self.correct as f64 / self.expected as f64;
        share * 100.0
    }

    /// True if every expected item was found.
    pub fn complete(&self) -> bool {
        self.correct == self.expected
    }
}

/// What the detection made of one corpus sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct CorpusSheet {
    /// Drawing name.
    pub drawing: String,
    /// Zero based sheet.
    pub sheet: usize,
    /// Kind and text of every proposal.
    pub proposals: Vec<(CharacteristicKind, String)>,
    /// Flag marks found outside note lists.
    pub flags: usize,
    /// Datum feature labels found.
    pub datum_features: usize,
}

/// How long the annotation detection took on one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Timing {
    /// Drawing name.
    pub drawing: String,
    /// Line segments of the sheet.
    pub segments: usize,
    /// Text runs of the sheet.
    pub runs: usize,
    /// Whether the path limit was hit.
    pub truncated: bool,
    /// The annotation detection, without reading the PDF and without the layout analysis.
    pub detection: Duration,
    /// Proposals made.
    pub proposals: usize,
}

/// The result of `eval frames`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FramesRun {
    /// Synthetic documents read.
    pub documents: usize,
    /// Frames whose symbol is text: found with exactly the frame of the truth, datums
    /// included.
    pub frames: Tally,
    /// Frames whose symbol is drawn as lines: found and reported as not read. They cannot be
    /// parsed without a symbol classifier.
    pub drawn_frames: Tally,
    /// Frames below a dimension text: attached to that text.
    pub attachments: Tally,
    /// Basic dimensions: proposed with role basic, not inspected.
    pub basic_dimensions: Tally,
    /// Datum feature labels: found and not proposed.
    pub datum_features: Tally,
    /// Notes: one proposal per note with its text; kind flag note where a flag carries it.
    pub notes: Tally,
    /// Flag marks with a note: linked to the right note, on the same or another sheet.
    pub flag_links: Tally,
    /// Flag marks without a note: reported as unmatched, nothing proposed.
    pub flags_without_note: Tally,
    /// Plain dimension texts: left to the dimension detection.
    pub dimensions_left: Tally,
    /// Proposals on synthetic sheets that match nothing in the truth.
    pub extra: usize,
    /// One line per item that was not found as expected.
    pub misses: Vec<String>,
    /// Notes of the corpus truth: proposed with their text.
    pub corpus_notes: Tally,
    /// Feature control frames in the corpus truth.
    pub corpus_frames_expected: usize,
    /// The corpus sheets.
    pub corpus: Vec<CorpusSheet>,
    /// Timings.
    pub timings: Vec<Timing>,
}

impl FramesRun {
    /// True if the synthetic frames with a text symbol reach [`FRAME_TARGET_PERCENT`] and
    /// every corpus note was proposed.
    pub fn passed(&self) -> bool {
        self.frames.percent() >= FRAME_TARGET_PERCENT && self.corpus_notes.complete()
    }

    /// The report.
    pub fn report(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "Annotation detection on {} synthetic documents (two sheets each)",
            self.documents
        );
        let mut all = self.frames;
        all.expected += self.drawn_frames.expected;
        let rows: [(&str, Tally); 9] = [
            ("frames with a text symbol, read completely", self.frames),
            ("all frames, read completely", all),
            (
                "frames with a drawn symbol, reported as unread",
                self.drawn_frames,
            ),
            ("frames attached to their dimension", self.attachments),
            ("basic dimensions", self.basic_dimensions),
            ("datum feature labels", self.datum_features),
            ("notes", self.notes),
            ("flags linked to their note", self.flag_links),
            ("flags without a note, left alone", self.flags_without_note),
        ];
        for (label, tally) in rows {
            let _ = writeln!(
                out,
                "  {label}: {} of {} ({:.1} %)",
                tally.correct,
                tally.expected,
                tally.percent()
            );
        }
        let _ = writeln!(
            out,
            "  plain dimension texts left alone: {} of {}",
            self.dimensions_left.correct, self.dimensions_left.expected
        );
        let _ = writeln!(out, "  proposals without a truth item: {}", self.extra);
        if !self.misses.is_empty() {
            let _ = writeln!(out, "Not as expected:");
            for miss in &self.misses {
                let _ = writeln!(out, "  {miss}");
            }
        }
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Corpus: {} feature control frames in the truth files, {} of {} notes proposed",
            self.corpus_frames_expected, self.corpus_notes.correct, self.corpus_notes.expected
        );
        for sheet in &self.corpus {
            let _ = writeln!(
                out,
                "  {} sheet {}: {} proposals, {} flag marks, {} datum feature labels",
                sheet.drawing,
                sheet.sheet + 1,
                sheet.proposals.len(),
                sheet.flags,
                sheet.datum_features
            );
            for (kind, text) in &sheet.proposals {
                let _ = writeln!(out, "    {kind:?}: {text}");
            }
        }
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "M4 criterion (frames parsed completely including datums on 95 percent of corpus frames): {}",
            if self.corpus_frames_expected == 0 {
                "not measurable, the corpus has no frame. The numbers above are synthetic."
            } else {
                "see the corpus lines above."
            }
        );
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Timing of the annotation detection (this machine, this build)"
        );
        for t in &self.timings {
            let _ = writeln!(
                out,
                "  {}: {} segments{}, {} text runs, {} proposals: {:.1} ms",
                t.drawing,
                t.segments,
                if t.truncated { " (truncated)" } else { "" },
                t.runs,
                t.proposals,
                t.detection.as_secs_f64() * 1000.0
            );
        }
        out
    }
}

/// One sheet after detection.
struct Read {
    runs: Vec<TextRun>,
    timing: Timing,
}

/// Detects and links the annotations of every sheet of `doc`.
fn annotate(
    doc: &Document,
    name: &str,
) -> Result<(Vec<Read>, Vec<SheetAnnotations>, DocumentAnnotations), EvalError> {
    let pdf = |source| EvalError::Pdf {
        drawing: name.to_owned(),
        source,
    };
    let (symbols, words) = (SymbolSets::shipped(), NoteWords::shipped());
    let context = AnnotationContext {
        interpreter: &CalloutOnly,
        drawing_unit: Unit::Mm,
        thickness: None,
        job_id: Some(1),
        symbols: &symbols,
        words: &words,
    };
    let options = LayoutOptions::default();
    let mut env = FixedEnvironment::new();
    let (mut read, mut sheets) = (Vec::new(), Vec::new());
    for sheet in 0..doc.sheet_count() {
        let size = doc.sheet_size(sheet).map_err(pdf)?;
        let kind = doc.analyze_sheet(sheet).map_err(pdf)?.kind;
        let runs = doc.text_runs(sheet).map_err(pdf)?;
        let paths = doc.vector_paths(sheet).map_err(pdf)?;
        let layout = analyze_layout(
            &LayoutInput {
                size,
                kind,
                runs: &runs,
                paths: &paths,
            },
            &options,
        );
        let start = Instant::now();
        let found = detect_annotations(
            AnnotationInput {
                sheet: SheetId::from_uuid(env.new_uuid()),
                runs: &runs,
                paths: &paths,
                layout: &layout,
            },
            &context,
        );
        let detection = start.elapsed();
        let timing = Timing {
            drawing: format!("{name} sheet {}", sheet + 1),
            segments: paths.segments.len(),
            runs: runs.len(),
            truncated: paths.truncated,
            detection,
            proposals: found.proposals.len(),
        };
        read.push(Read { runs, timing });
        sheets.push(found);
    }
    let linked = link_annotations(&sheets);
    Ok((read, sheets, linked))
}

fn near(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() <= SAME_PLACE && (a.y - b.y).abs() <= SAME_PLACE
}

/// One sheet of a synthetic document with what was found on it.
#[derive(Clone, Copy)]
struct SheetCase<'a> {
    name: &'a str,
    index: usize,
    truth: &'a AnnotatedSheet,
    all: &'a [AnnotatedSheet],
    read: &'a Read,
    found: &'a SheetAnnotations,
    linked: &'a DocumentAnnotations,
}

/// Compares one sheet of a synthetic document with its truth. `matched` collects the
/// positions of the proposals that belong to a truth item.
#[allow(clippy::too_many_lines)] // One block per kind of item; splitting it hides the list.
fn compare_sheet(run: &mut FramesRun, case: &SheetCase<'_>, matched: &mut BTreeSet<usize>) {
    let SheetCase {
        name,
        index,
        truth,
        all,
        read,
        found,
        linked,
    } = *case;
    let offset = linked.sheet_offsets[index];
    let own = || {
        linked.proposals[offset..offset + found.proposals.len()]
            .iter()
            .enumerate()
            .map(move |(i, p)| (offset + i, p))
    };
    let place = format!("{name} sheet {}", index + 1);
    let text_of = |run: usize| read.runs.get(run).map_or("", |r| r.text.trim());
    let note_text = |sheet: Option<usize>, number: u32| {
        sheet
            .and_then(|s| all.get(s))
            .and_then(|s| s.notes.iter().find(|n| n.number == number))
            .map(|n| n.text.as_str())
    };

    for frame in &truth.frames {
        let hit = own().find(|(_, p)| {
            p.kind == CharacteristicKind::Geometric
                && near(p.source.region.center, frame.region.center)
        });
        let expected = serde_json::to_string(&frame.frame).unwrap_or_default();
        let correct = match hit {
            Some((position, proposal)) => {
                matched.insert(position);
                if frame.drawn_symbol {
                    proposal.geometric.is_none() && proposal.parse_error.is_some()
                } else {
                    proposal.geometric.as_ref() == Some(&frame.frame)
                }
            }
            None => false,
        };
        if frame.drawn_symbol {
            run.drawn_frames.add(correct);
        } else {
            run.frames.add(correct);
        }
        if !correct {
            run.misses.push(format!(
                "{place}: frame {expected}{}: found {}",
                if frame.drawn_symbol {
                    " (drawn symbol)"
                } else {
                    ""
                },
                hit.map_or("nothing".to_owned(), |(_, p)| format!(
                    "`{}`",
                    p.requirement_text
                ))
            ));
        }
        if let Some(carrier) = &frame.attached_to {
            let attached = hit.is_some_and(|(position, _)| {
                linked.frame_attachments.iter().any(|a| {
                    a.proposal == position
                        && a.dimension.sheet == index
                        && text_of(a.dimension.run) == carrier
                })
            });
            run.attachments.add(attached);
            if !attached {
                run.misses
                    .push(format!("{place}: frame not attached to `{carrier}`"));
            }
        }
    }

    for (text, region) in &truth.basic_dimensions {
        let hit = own().find(|(_, p)| {
            p.role == DimensionRole::Basic && near(p.source.region.center, region.center)
        });
        let correct = hit.is_some_and(|(position, p)| {
            matched.insert(position);
            p.requirement_text == *text && !p.inspect
        });
        run.basic_dimensions.add(correct);
        if !correct {
            run.misses
                .push(format!("{place}: basic dimension `{text}` not proposed"));
        }
    }

    for letter in &truth.datum_features {
        let correct = found.datum_features.iter().any(|d| d.text == *letter)
            && !own().any(|(_, p)| p.requirement_text == *letter);
        run.datum_features.add(correct);
        if !correct {
            run.misses
                .push(format!("{place}: datum feature label `{letter}` not found"));
        }
    }

    for note in &truth.notes {
        let hit = own().find(|(_, p)| p.requirement_text == note.text);
        let correct = hit.is_some_and(|(position, p)| {
            matched.insert(position);
            if note.flagged {
                p.kind == CharacteristicKind::FlagNote
            } else {
                matches!(
                    p.kind,
                    CharacteristicKind::Note | CharacteristicKind::FlagNote
                )
            }
        });
        run.notes.add(correct);
        if !correct {
            run.misses.push(format!(
                "{place}: note {} `{}`: found {}",
                note.number,
                note.text,
                hit.map_or("nothing".to_owned(), |(_, p)| format!("{:?}", p.kind))
            ));
        }
    }

    for flag in &truth.flags {
        let Some(note) = note_text(flag.note_sheet, flag.number) else {
            let correct = linked
                .unmatched_flags
                .iter()
                .any(|u| u.sheet == index && u.flag.number == flag.number);
            run.flags_without_note.add(correct);
            if !correct {
                run.misses.push(format!(
                    "{place}: flag {} without a note was not reported as unmatched",
                    flag.number
                ));
            }
            continue;
        };
        let is_note = |position: usize| {
            linked
                .proposals
                .get(position)
                .is_some_and(|p| p.requirement_text == note)
        };
        let correct = if let Some(carrier) = &flag.attached_to {
            linked.flag_attachments.iter().any(|a| {
                a.dimension.sheet == index
                    && text_of(a.dimension.run) == carrier
                    && is_note(a.proposal)
            })
        } else {
            linked.flag_links.iter().any(|link| {
                let from = link.from as usize;
                let here = linked
                    .proposals
                    .get(from)
                    .is_some_and(|p| p.source.sheet == found.sheet);
                if here && is_note(link.to as usize) {
                    matched.insert(from);
                    true
                } else {
                    false
                }
            })
        };
        run.flag_links.add(correct);
        if !correct {
            run.misses.push(format!(
                "{place}: flag {} not linked to its note `{note}`",
                flag.number
            ));
        }
    }

    for text in &truth.dimensions {
        let claimed = found
            .claimed_runs
            .iter()
            .any(|&run| text_of(run) == text.as_str());
        run.dimensions_left.add(!claimed);
        if claimed {
            run.misses
                .push(format!("{place}: dimension text `{text}` was claimed"));
        }
    }
}

fn compare(
    run: &mut FramesRun,
    drawing: &AnnotatedDrawing,
    read: &[Read],
    sheets: &[SheetAnnotations],
    linked: &DocumentAnnotations,
) {
    let mut matched = BTreeSet::new();
    for (index, truth) in drawing.sheets.iter().enumerate() {
        let (Some(read), Some(found)) = (read.get(index), sheets.get(index)) else {
            run.misses
                .push(format!("{}: sheet {} is missing", drawing.name, index + 1));
            continue;
        };
        let case = SheetCase {
            name: &drawing.name,
            index,
            truth,
            all: &drawing.sheets,
            read,
            found,
            linked,
        };
        compare_sheet(run, &case, &mut matched);
    }
    let describe = |p: &Proposal| format!("{:?} `{}`", p.kind, p.requirement_text);
    for (position, proposal) in linked.proposals.iter().enumerate() {
        if !matched.contains(&position) {
            run.extra += 1;
            run.misses.push(format!(
                "{}: proposal without a truth item: {}",
                drawing.name,
                describe(proposal)
            ));
        }
    }
    run.documents += 1;
}

/// Runs the evaluation on the synthetic documents of `seeds` and on every drawing with a
/// truth file in `<corpus>/truth`, and measures the stress sheet if `stress` is set.
pub fn run(
    engine: &PdfEngine,
    corpus: &Path,
    seeds: RangeInclusive<u64>,
    stress: bool,
) -> Result<FramesRun, EvalError> {
    let mut result = FramesRun::default();
    let open = |name: &str, pdf: Vec<u8>| {
        engine.open(pdf).map_err(|source| EvalError::Pdf {
            drawing: name.to_owned(),
            source,
        })
    };

    for seed in seeds {
        let drawing = dimo_synth::generate_annotated(seed);
        let doc = open(&drawing.name, drawing.pdf.clone())?;
        let (read, sheets, linked) = annotate(&doc, &drawing.name)?;
        compare(&mut result, &drawing, &read, &sheets, &linked);
        if seed == 1 {
            result.timings.extend(read.into_iter().map(|r| r.timing));
        }
    }

    for path in truth_files(&corpus.join("truth"))? {
        let io = |path: &Path| {
            let path = path.to_owned();
            move |source| EvalError::Io { path, source }
        };
        let text = std::fs::read_to_string(&path).map_err(io(&path))?;
        let truth = TruthFile::from_json_str(&text).map_err(|source| EvalError::Truth {
            path: path.clone(),
            source,
        })?;
        let name = path
            .file_name()
            .map(|n| {
                n.to_string_lossy()
                    .trim_end_matches(".truth.json")
                    .to_owned()
            })
            .unwrap_or_default();
        let pdf_path = corpus.join(&truth.drawing.file);
        let pdf = std::fs::read(&pdf_path).map_err(io(&pdf_path))?;
        let doc = open(&name, pdf)?;
        let (read, sheets, linked) = annotate(&doc, &name)?;
        for (index, (found, read)) in sheets.iter().zip(read).enumerate() {
            let offset = linked.sheet_offsets[index];
            result.corpus.push(CorpusSheet {
                drawing: name.clone(),
                sheet: index,
                proposals: linked.proposals[offset..offset + found.proposals.len()]
                    .iter()
                    .map(|p| (p.kind, p.requirement_text.clone()))
                    .collect(),
                flags: found.flag_uses.len(),
                datum_features: found.datum_features.len(),
            });
            result.timings.push(read.timing);
        }
        for expected in &truth.characteristics {
            match expected.kind {
                CharacteristicKind::Geometric => result.corpus_frames_expected += 1,
                CharacteristicKind::Note | CharacteristicKind::FlagNote => {
                    // By text: the truth region is measured from glyph advances and
                    // need not be the box of the text run.
                    let found = linked
                        .proposals
                        .iter()
                        .any(|p| p.requirement_text == expected.requirement_text);
                    result.corpus_notes.add(found);
                    if !found {
                        result.misses.push(format!(
                            "{name}: note {} `{}` not proposed",
                            expected.id, expected.requirement_text
                        ));
                    }
                }
                _ => {}
            }
        }
    }

    if stress {
        let name = "stress (A0)";
        let doc = open(name, dimo_synth::generate_stress(1, 1))?;
        let (read, _, _) = annotate(&doc, name)?;
        result.timings.extend(read.into_iter().map(|r| r.timing));
    }
    Ok(result)
}

fn truth_files(dir: &Path) -> Result<Vec<PathBuf>, EvalError> {
    let io = |source| EvalError::Io {
        path: dir.to_owned(),
        source,
    };
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.to_string_lossy().ends_with(".truth.json") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}
