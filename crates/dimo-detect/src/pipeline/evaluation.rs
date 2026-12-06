//! Auto detect evaluation (A.2, spec 08 Evaluation, NFR-REC-01, NFR-REC-03, NFR-REC-04).
//!
//! Auto detect runs on every sheet of a drawing with a truth file, with nothing in the project
//! yet, and the proposals are compared with the truth. [`Stages`] says which pipeline: the
//! dimensions alone (task A.2, the special stage [`NoSpecial`]) or the full pipeline of a
//! detection job ([`detect_document`]: annotations and dimensions, linked across sheets).
//!
//! - **Recall.** A truth characteristic is found when a proposal has the centre of its source
//!   region inside the truth region (grown by [`MATCH_MARGIN`]). Each proposal counts for one
//!   truth entry at most, the nearest pairs first. Recall is reported over all truth
//!   characteristics and over the dimensions alone (entries with a nominal). With
//!   [`Stages::Dimensions`] notes and other free text are never proposed, so they are misses in
//!   the first number and left out of the second.
//! - **Precision.** The share of proposals that match a truth entry. A proposal that matches
//!   none is a false positive.
//! - **Field accuracy** of the found dimensions: kind, nominal, both limits, and everything
//!   box select is compared on ([`crate::evaluation::compare`]: kind, nominal, limits,
//!   tolerance rule, inspect flag). A callout found only in part (the main text without its
//!   deviations) counts as found with wrong fields.
//! - **Calibration.** Proposals by band of their overall confidence
//!   ([`BANDS`](super::confidence::BANDS)) and how many of each band are correct: matched and
//!   right in every compared field. A false positive is not correct.
//!
//! As in the box select evaluation, an angle under a general tolerance is read again with the
//! shorter leg of the truth (the leg is not on the sheet, the user enters it on the card,
//! T2.9a) before its limits are compared.
//!
//! The numbers say what the pipeline does on these drawings. The synthetic drawings are
//! simple (one callout per cell, a dimension line each); they show regressions, not how real
//! drawings behave.

use std::fmt::Write as _;

use dimo_core::characteristic::Unit;
use dimo_core::geometry::Point;
use dimo_core::id::SheetId;
use dimo_core::sheet::SheetKind;
use dimo_core::truth::{TruthCharacteristic, TruthFile};
use dimo_core::{Environment as _, FixedEnvironment};
use dimo_pdf::{Document, PdfError};
use dimo_tolerance::Note;

use super::confidence::{BANDS, HIGH_CONFIDENCE};
use super::document::{DocumentContext, DocumentError, DocumentSheet, detect_document};
use super::special::NoSpecial;
use super::{DetectContext, DetectScope, DetectionResult, box_contains, detect_sheet};
use crate::box_select::Proposed;
use crate::evaluation::{Category, Tally, classify, compare, enter_shorter_leg};
use crate::interpret::Interpreter;

/// How far outside a truth region the centre of a proposal may lie, in sheet units.
pub const MATCH_MARGIN: f64 = 2.0;

/// Recall on vector sheets with text that NFR-REC-01 asks for, in percent.
pub const REQUIRED_RECALL_PERCENT: u32 = 98;

/// The proposal that was found for a truth characteristic.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per compared field of the report"
)]
pub struct Found {
    /// Text of the proposal.
    pub text: String,
    /// Overall confidence of the proposal in permille.
    pub confidence: u16,
    /// The kind matches.
    pub kind: bool,
    /// The nominal matches.
    pub nominal: bool,
    /// Both limits match.
    pub limits: bool,
    /// The proposal was read again with the shorter leg of the truth.
    pub leg_entered: bool,
    /// What differs from the truth in the compared fields; `None` when all match.
    pub failure: Option<String>,
}

/// One truth characteristic and what detection made of it.
#[derive(Debug, Clone, PartialEq)]
pub struct TruthOutcome {
    /// Truth id.
    pub id: String,
    /// Requirement text of the truth.
    pub text: String,
    /// Callout category of the truth entry.
    pub category: Category,
    /// The truth entry is a dimension (it has a nominal), not free text.
    pub dimension: bool,
    /// The matching proposal, `None` for a miss.
    pub found: Option<Found>,
}

/// A proposal that matches no truth characteristic.
#[derive(Debug, Clone, PartialEq)]
pub struct FalsePositive {
    /// Text of the proposal.
    pub text: String,
    /// Centre of its source region.
    pub center: Point,
    /// Overall confidence in permille.
    pub confidence: u16,
}

/// The evaluation of one sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetResult {
    /// Name of the drawing.
    pub drawing: String,
    /// The set the drawing belongs to, such as `corpus` or `synthetic`. A report row.
    pub set: String,
    /// Sheet index in the drawing.
    pub sheet: u32,
    /// Sheet kind of the truth file.
    pub kind: SheetKind,
    /// One outcome per truth characteristic of the sheet.
    pub truths: Vec<TruthOutcome>,
    /// Proposals that match no truth characteristic.
    pub false_positives: Vec<FalsePositive>,
    /// Number of proposals.
    pub proposals: usize,
    /// Number of text runs of the sheet.
    pub runs: usize,
    /// Number of uncovered text runs outside layout regions.
    pub uncovered: usize,
}

/// Counts over some sheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Metrics {
    /// Sheets.
    pub sheets: usize,
    /// Truth characteristics found, of all.
    pub recall: Tally,
    /// Truth dimensions found, of all dimensions.
    pub dimension_recall: Tally,
    /// Proposals that match a truth characteristic, of all proposals.
    pub precision: Tally,
    /// Found dimensions with the right kind.
    pub kind: Tally,
    /// Found dimensions with the right nominal.
    pub nominal: Tally,
    /// Found dimensions with both limits right.
    pub limits: Tally,
    /// Found dimensions right in every compared field.
    pub all_fields: Tally,
}

/// One band of the calibration table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Band {
    /// Lowest overall confidence of the band in permille.
    pub from: u16,
    /// Highest overall confidence of the band in permille.
    pub to: u16,
    /// Correct proposals of all proposals in the band.
    pub correct: Tally,
}

/// All results of one evaluation run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AutoEvaluation {
    /// One result per sheet, in run order.
    pub sheets: Vec<SheetResult>,
}

fn overall(p: &Proposed) -> u16 {
    p.proposal
        .confidence
        .as_ref()
        .map_or(0, |c| c.overall.get())
}

/// Which pipeline an evaluation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stages {
    /// Plain dimensions only, sheet by sheet ([`detect_sheet`] with [`NoSpecial`]): auto detect
    /// as task A.2 built it.
    Dimensions,
    /// The full pipeline of a detection job ([`detect_document`]): frames, basic dimensions,
    /// notes, title block statements and flag notes, then the dimensions.
    Full,
}

/// The detection results of the truth sheets, in truth order.
fn detect_truth_sheets(
    doc: &Document,
    truth: &TruthFile,
    interpreter: &dyn Interpreter,
    stages: Stages,
) -> Result<Vec<DetectionResult>, PdfError> {
    let thickness = truth
        .tolerance_settings
        .as_ref()
        .and_then(|settings| settings.thickness);
    // Proposals are compared field by field; the sheet ids only keep the sheets apart.
    let mut env = FixedEnvironment::new();
    let ids: Vec<SheetId> = truth
        .sheets
        .iter()
        .map(|_| SheetId::from_uuid(env.new_uuid()))
        .collect();
    match stages {
        Stages::Dimensions => truth
            .sheets
            .iter()
            .zip(&ids)
            .map(|(sheet, &id)| {
                let context = DetectContext {
                    thickness,
                    special: &NoSpecial,
                    ..DetectContext::new(id, interpreter, Unit::Mm, 1)
                };
                detect_sheet(doc, sheet.index as usize, &context, &DetectScope::Sheet)
                    .map(|d| d.result)
            })
            .collect(),
        Stages::Full => {
            let sheets: Vec<DocumentSheet> = truth
                .sheets
                .iter()
                .zip(&ids)
                .map(|(sheet, &id)| DocumentSheet {
                    id,
                    index: sheet.index as usize,
                    unit: Unit::Mm,
                    ignored: Vec::new(),
                    scope: DetectScope::Sheet,
                    balloons: Vec::new(),
                })
                .collect();
            let context = DocumentContext {
                thickness,
                ..DocumentContext::new(interpreter, 1)
            };
            match detect_document(doc, &sheets, &context, &mut |_| {}, &|| false) {
                Ok(found) => Ok(found.sheets.into_iter().map(|s| s.result).collect()),
                Err(DocumentError::Pdf { source, .. }) => Err(source),
                // Not reached, nothing cancels this job. Should it happen, the evaluation
                // fails instead of comparing the truth with no proposals.
                Err(DocumentError::Cancelled) => {
                    Err(PdfError::Render("detection job cancelled".to_owned()))
                }
            }
        }
    }
}

/// Auto detect on every sheet of `truth` in `doc`, interpreted by `interpreter`, compared with
/// the truth. `drawing` names the drawing and `set` its report row; `stages` says which
/// pipeline runs.
pub fn evaluate_drawing(
    doc: &Document,
    truth: &TruthFile,
    drawing: &str,
    set: &str,
    interpreter: &dyn Interpreter,
    stages: Stages,
) -> Result<Vec<SheetResult>, PdfError> {
    let thickness = truth
        .tolerance_settings
        .as_ref()
        .and_then(|settings| settings.thickness);
    let results = detect_truth_sheets(doc, truth, interpreter, stages)?;
    let mut out = Vec::new();
    for (sheet, result) in truth.sheets.iter().zip(results) {
        let truths: Vec<&TruthCharacteristic> = truth
            .characteristics
            .iter()
            .filter(|c| c.sheet == sheet.index)
            .collect();

        // Pairs of truth and proposal, the nearest first.
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for (t, c) in truths.iter().enumerate() {
            for (p, proposed) in result.proposals.iter().enumerate() {
                let center = proposed.proposal.source.region.center;
                if box_contains(&c.region, center, MATCH_MARGIN) {
                    let d = (center.x - c.region.center.x).hypot(center.y - c.region.center.y);
                    pairs.push((d, t, p));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut of_truth: Vec<Option<usize>> = vec![None; truths.len()];
        let mut taken = vec![false; result.proposals.len()];
        for (_, t, p) in pairs {
            if of_truth[t].is_none() && !taken[p] {
                of_truth[t] = Some(p);
                taken[p] = true;
            }
        }

        let outcomes = truths
            .iter()
            .zip(&of_truth)
            .map(|(c, matched)| TruthOutcome {
                id: c.id.clone(),
                text: c.requirement_text.clone(),
                category: classify(c),
                dimension: c.nominal.is_some(),
                found: matched.map(|p| {
                    let proposed = &result.proposals[p];
                    let confidence = overall(proposed);
                    let mut leg_entered = false;
                    let proposal = match c.shorter_leg {
                        Some(leg) if proposed.notes.contains(&Note::ShorterLegUnknown) => {
                            leg_entered = true;
                            enter_shorter_leg(
                                proposed.proposal.clone(),
                                leg,
                                thickness,
                                interpreter,
                            )
                        }
                        _ => proposed.proposal.clone(),
                    };
                    Found {
                        text: proposal.requirement_text.clone(),
                        confidence,
                        kind: proposal.kind == c.kind,
                        nominal: proposal.nominal == c.nominal,
                        limits: proposal.upper_limit == c.upper_limit
                            && proposal.lower_limit == c.lower_limit,
                        leg_entered,
                        failure: compare(std::slice::from_ref(&proposal), c),
                    }
                }),
            })
            .collect();
        let false_positives = result
            .proposals
            .iter()
            .zip(&taken)
            .filter(|(_, taken)| !**taken)
            .map(|(p, _)| FalsePositive {
                text: p.proposal.requirement_text.clone(),
                center: p.proposal.source.region.center,
                confidence: overall(p),
            })
            .collect();
        out.push(SheetResult {
            drawing: drawing.to_owned(),
            set: set.to_owned(),
            sheet: sheet.index,
            kind: sheet.kind,
            truths: outcomes,
            false_positives,
            proposals: result.proposals.len(),
            runs: result.runs,
            uncovered: result
                .uncovered
                .iter()
                .filter(|u| u.reason == super::UncoveredReason::NotACallout)
                .count(),
        });
    }
    Ok(out)
}

fn add(tally: &mut Tally, correct: bool) {
    tally.count += 1;
    tally.correct += usize::from(correct);
}

impl Metrics {
    /// The counts over `sheets`.
    pub fn of<'a>(sheets: impl IntoIterator<Item = &'a SheetResult>) -> Self {
        let mut m = Metrics::default();
        for sheet in sheets {
            m.sheets += 1;
            for t in &sheet.truths {
                add(&mut m.recall, t.found.is_some());
                if !t.dimension {
                    continue;
                }
                add(&mut m.dimension_recall, t.found.is_some());
                if let Some(found) = &t.found {
                    add(&mut m.kind, found.kind);
                    add(&mut m.nominal, found.nominal);
                    add(&mut m.limits, found.limits);
                    add(&mut m.all_fields, found.failure.is_none());
                }
            }
            m.precision.count += sheet.proposals;
            m.precision.correct += sheet.proposals - sheet.false_positives.len();
        }
        m
    }
}

fn kind_label(kind: SheetKind) -> &'static str {
    match kind {
        SheetKind::VectorText => "vector_text",
        SheetKind::VectorOutlined => "vector_outlined",
        SheetKind::Raster => "raster",
    }
}

impl AutoEvaluation {
    /// The counts over the sheets `keep` accepts.
    pub fn metrics(&self, keep: impl Fn(&SheetResult) -> bool) -> Metrics {
        Metrics::of(self.sheets.iter().filter(|s| keep(s)))
    }

    /// The counts over the sheets of one set.
    pub fn set(&self, set: &str) -> Metrics {
        self.metrics(|s| s.set == set)
    }

    /// The counts over the vector sheets with text: what NFR-REC-01 is about.
    pub fn vector_text(&self) -> Metrics {
        self.metrics(|s| s.kind == SheetKind::VectorText)
    }

    /// The report rows: every set and sheet kind that occurs, in first seen order.
    pub fn rows(&self) -> Vec<(String, SheetKind)> {
        let mut rows: Vec<(String, SheetKind)> = Vec::new();
        for s in &self.sheets {
            if !rows
                .iter()
                .any(|(set, kind)| *set == s.set && *kind == s.kind)
            {
                rows.push((s.set.clone(), s.kind));
            }
        }
        rows
    }

    /// The calibration table over the sheets `keep` accepts: proposals per confidence band
    /// and how many are correct.
    pub fn calibration(&self, keep: impl Fn(&SheetResult) -> bool) -> Vec<Band> {
        let mut bands: Vec<Band> = BANDS
            .iter()
            .enumerate()
            .map(|(i, from)| Band {
                from: *from,
                to: if i == 0 { 1000 } else { BANDS[i - 1] - 1 },
                correct: Tally::default(),
            })
            .collect();
        let mut count = |confidence: u16, correct: bool| {
            if let Some(band) = bands.iter_mut().find(|b| confidence >= b.from) {
                add(&mut band.correct, correct);
            }
        };
        for sheet in self.sheets.iter().filter(|s| keep(s)) {
            for found in sheet.truths.iter().filter_map(|t| t.found.as_ref()) {
                count(found.confidence, found.failure.is_none());
            }
            for extra in &sheet.false_positives {
                count(extra.confidence, false);
            }
        }
        bands
    }

    /// True when the recall over all truth characteristics of the vector sheets with text
    /// reaches [`REQUIRED_RECALL_PERCENT`].
    pub fn reaches_recall(&self) -> bool {
        self.vector_text().recall.reaches(REQUIRED_RECALL_PERCENT)
    }

    /// The report as plain text. Misses, false positives and wrong fields are listed for
    /// every drawing whose set `details` accepts.
    #[allow(clippy::too_many_lines, reason = "one linear report")]
    pub fn report(&self, details: impl Fn(&str) -> bool) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "Auto detect evaluation (FR-REC-03, FR-REC-09, FR-REC-10; NFR-REC-01: at least {REQUIRED_RECALL_PERCENT} percent recall on vector PDFs with text)"
        );
        let _ = writeln!(
            out,
            "Found: a proposal has its centre in the truth region. Recall counts all truth characteristics, dim recall the dimensions alone (notes and other free text are not proposed by this pipeline). Precision: proposals that match a truth entry. Field columns: found dimensions with the right kind, nominal, both limits, and all compared fields (kind, nominal, limits, tolerance rule, inspect)."
        );
        let _ = writeln!(
            out,
            "Angles under a general tolerance are read again with the shorter leg of the truth before the limits are compared, as in the box select evaluation."
        );
        let _ = writeln!(
            out,
            "Caveats: one corpus drawing; its truth values are not yet reviewed by the owner. The synthetic drawings are simple and made by this project's own generator. Every tolerance table is a draft (D-43)."
        );
        let _ = writeln!(out);
        let header = format!(
            "{:<28} {:>6} {:>6} {:>6} {:>7} {:>6} {:>7} {:>6} {:>7} {:>6} {:>7} {:>6} {:>6}",
            "set, sheet kind",
            "sheets",
            "truth",
            "found",
            "recall",
            "dims",
            "dim rec",
            "props",
            "precis",
            "kind",
            "nominal",
            "limits",
            "all"
        );
        let _ = writeln!(out, "{header}");
        let row = |out: &mut String, label: &str, m: &Metrics| {
            let _ = writeln!(
                out,
                "{label:<28} {:>6} {:>6} {:>6} {:>7} {:>6} {:>7} {:>6} {:>7} {:>6} {:>7} {:>6} {:>6}",
                m.sheets,
                m.recall.count,
                m.recall.correct,
                m.recall.percent(),
                m.dimension_recall.count,
                m.dimension_recall.percent(),
                m.precision.count,
                m.precision.percent(),
                m.kind.percent(),
                m.nominal.percent(),
                m.limits.percent(),
                m.all_fields.percent()
            );
        };
        for (set, kind) in self.rows() {
            let m = self.metrics(|s| s.set == set && s.kind == kind);
            row(&mut out, &format!("{set}, {}", kind_label(kind)), &m);
        }
        row(&mut out, "all, vector_text", &self.vector_text());
        let _ = writeln!(out);

        let _ = writeln!(
            out,
            "Calibration: proposals by overall confidence (permille) and how many are correct (matched and right in all compared fields). The weights are rule based first guesses; high means {HIGH_CONFIDENCE} and above."
        );
        let _ = writeln!(
            out,
            "{:<28} {:>10} {:>9} {:>8} {:>8}",
            "set", "band", "proposals", "correct", "percent"
        );
        let mut sets: Vec<String> = Vec::new();
        for (set, _) in self.rows() {
            if !sets.contains(&set) {
                sets.push(set);
            }
        }
        for set in &sets {
            for band in self.calibration(|s| s.set == *set) {
                let _ = writeln!(
                    out,
                    "{set:<28} {:>10} {:>9} {:>8} {:>8}",
                    format!("{}-{}", band.from, band.to),
                    band.correct.count,
                    band.correct.correct,
                    band.correct.percent()
                );
            }
        }
        let _ = writeln!(out);
        let vector = self.vector_text();
        let _ = writeln!(
            out,
            "NFR-REC-01 on this data (all sets, vector_text): recall {} percent of all truth characteristics, {} percent of the dimensions: {}",
            vector.recall.percent(),
            vector.dimension_recall.percent(),
            if self.reaches_recall() {
                "reached"
            } else {
                "not reached"
            }
        );

        let listed: Vec<&SheetResult> = self.sheets.iter().filter(|s| details(&s.set)).collect();
        let misses: Vec<(&SheetResult, &TruthOutcome)> = listed
            .iter()
            .flat_map(|s| s.truths.iter().map(move |t| (*s, t)))
            .filter(|(_, t)| t.found.is_none())
            .collect();
        let _ = writeln!(out);
        let _ = writeln!(out, "Misses ({}):", misses.len());
        for (s, t) in misses {
            let _ = writeln!(
                out,
                "  {} {} [{}] {:?}",
                s.drawing,
                t.id,
                t.category.label(),
                t.text
            );
        }
        let extras: Vec<(&SheetResult, &FalsePositive)> = listed
            .iter()
            .flat_map(|s| s.false_positives.iter().map(move |f| (*s, f)))
            .collect();
        let _ = writeln!(out, "False positives ({}):", extras.len());
        for (s, f) in extras {
            let _ = writeln!(
                out,
                "  {} {:?} at ({:.0}, {:.0}), confidence {}",
                s.drawing, f.text, f.center.x, f.center.y, f.confidence
            );
        }
        let wrong: Vec<(&SheetResult, &TruthOutcome, &Found)> = listed
            .iter()
            .flat_map(|s| s.truths.iter().map(move |t| (*s, t)))
            .filter_map(|(s, t)| {
                t.found
                    .as_ref()
                    .filter(|f| f.failure.is_some())
                    .map(|f| (s, t, f))
            })
            .collect();
        let _ = writeln!(out, "Found with wrong fields ({}):", wrong.len());
        for (s, t, f) in wrong {
            let _ = writeln!(
                out,
                "  {} {} [{}] {:?}, confidence {}: {}",
                s.drawing,
                t.id,
                t.category.label(),
                t.text,
                f.confidence,
                f.failure.as_deref().unwrap_or_default()
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(id: &str, dimension: bool, found: Option<Found>) -> TruthOutcome {
        TruthOutcome {
            id: id.to_owned(),
            text: id.to_owned(),
            category: Category::LinearGeneral,
            dimension,
            found,
        }
    }

    fn found(confidence: u16, failure: Option<&str>) -> Found {
        Found {
            text: "50".to_owned(),
            confidence,
            kind: true,
            nominal: true,
            limits: failure.is_none(),
            leg_entered: false,
            failure: failure.map(str::to_owned),
        }
    }

    fn sheet(set: &str) -> SheetResult {
        SheetResult {
            drawing: format!("{set}_1"),
            set: set.to_owned(),
            sheet: 0,
            kind: SheetKind::VectorText,
            truths: vec![
                outcome("c01", true, Some(found(950, None))),
                outcome("c02", true, Some(found(800, Some("upper 1, want 2")))),
                outcome("c03", true, None),
                outcome("c04", false, None),
            ],
            false_positives: vec![FalsePositive {
                text: "7".to_owned(),
                center: Point { x: 1.0, y: 2.0 },
                confidence: 600,
            }],
            proposals: 3,
            runs: 9,
            uncovered: 2,
        }
    }

    #[test]
    fn metrics_count_recall_precision_and_fields() {
        let evaluation = AutoEvaluation {
            sheets: vec![sheet("corpus"), sheet("synthetic")],
        };
        let m = evaluation.set("corpus");
        assert_eq!(m.sheets, 1);
        assert_eq!((m.recall.correct, m.recall.count), (2, 4));
        assert_eq!(
            (m.dimension_recall.correct, m.dimension_recall.count),
            (2, 3)
        );
        assert_eq!((m.precision.correct, m.precision.count), (2, 3));
        assert_eq!((m.limits.correct, m.limits.count), (1, 2));
        assert_eq!((m.kind.correct, m.all_fields.correct), (2, 1));
        assert_eq!(evaluation.vector_text().recall.count, 8);
        assert!(!evaluation.reaches_recall());
        assert_eq!(evaluation.rows().len(), 2);
    }

    #[test]
    fn calibration_puts_proposals_into_bands() {
        let evaluation = AutoEvaluation {
            sheets: vec![sheet("corpus")],
        };
        let bands = evaluation.calibration(|_| true);
        let rows: Vec<(u16, u16, usize, usize)> = bands
            .iter()
            .map(|b| (b.from, b.to, b.correct.count, b.correct.correct))
            .collect();
        assert_eq!(
            rows,
            [
                (900, 1000, 1, 1),
                (750, 899, 1, 0),
                (500, 749, 1, 0),
                (0, 499, 0, 0)
            ]
        );
    }

    #[test]
    fn the_report_lists_misses_only_for_the_asked_sets() {
        let evaluation = AutoEvaluation {
            sheets: vec![sheet("corpus"), sheet("synthetic")],
        };
        let report = evaluation.report(|set| set == "corpus");
        assert!(report.contains("Misses (2):"), "{report}");
        assert!(report.contains("False positives (1):"), "{report}");
        assert!(report.contains("Found with wrong fields (1):"), "{report}");
        assert!(report.contains("corpus_1 c03"), "{report}");
        assert!(!report.contains("synthetic_1 c03"), "{report}");
        assert!(report.contains("not reached"), "{report}");
    }
}
