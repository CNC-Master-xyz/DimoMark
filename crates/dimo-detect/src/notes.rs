//! Notes of a sheet (FR-CHR-05, FR-CHR-07): note blocks split into one note per requirement,
//! and single statements that are requirements (title block and general notes).
//!
//! # Note blocks
//!
//! A text run that is a heading word alone (`NOTES`, `HINWEISE`, ...; the words are data, see
//! [`NoteWords`]) starts a block. The lines below it, starting near its left edge and
//! following each other without a larger gap, are its lines. A block may lie anywhere, also
//! inside the title block region.
//!
//! The lines are split into notes by their numbering only, never by sentences (FR-CHR-05):
//!
//! - A line that starts with a number (`1.`, `2)`, `3:`, a number in its own text run, or a
//!   number that continues the count) starts a note. Lines without a number continue the note
//!   above them.
//! - Without numbers, lines that start with a dash or bullet start a note the same way.
//! - Without numbers and bullets, every line is a note of its own. A note wrapped over two
//!   lines cannot be told from two notes then.
//!
//! `NOTE: TEXT` on one line is a block with one note.
//!
//! # Statements
//!
//! Outside note blocks, a text that holds a requirement phrase of the words file (such as
//! `BREAK ALL SHARP EDGES`) is a note. Two such texts directly below each other are one note
//! printed on two lines. The title block fields material, surface finish and
//! general tolerance found by the layout analysis are statements too (FR-CHR-07): material as
//! a material or process requirement, surface finish as a surface texture requirement, both
//! to be inspected; the general tolerance as a note that is not inspected by default, because
//! it is a rule for other characteristics and not a feature to measure.
//!
//! Only upright text is read as a note block. When unsure, nothing is reported.

use dimo_core::characteristic::CharacteristicKind;
use dimo_core::geometry::Rect;
use dimo_pdf::TextRun;
use serde::Deserialize;

use crate::layout::{SheetLayout, TitleFieldKind};
use crate::spatial::Turn;

const SHIPPED: &str = include_str!("../../../data/notes/note-words.toml");

/// The format version this code reads.
pub const NOTE_WORDS_FORMAT_VERSION: u32 = 1;

/// A line of a block starts at most this many font sizes left of the heading ...
const INDENT_LEFT_EM: f64 = 2.5;
/// ... and at most this many right of it.
const INDENT_RIGHT_EM: f64 = 4.0;
/// A gap between two lines of more than this many line heights ends the block.
const LINE_GAP: f64 = 1.8;
/// Text runs of one line are at most this many font sizes apart.
const WORD_GAP_EM: f64 = 3.0;
/// Most lines of one block.
const MAX_LINES: usize = 80;

/// Why a note words file was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoteWordsError {
    /// The file is not valid TOML or has unknown keys.
    #[error("note words file: {0}")]
    Parse(String),
    /// The file has a format version this build cannot read.
    #[error("note words file has format version {found}, this version reads {expected}")]
    Version {
        /// Version in the file.
        found: u32,
        /// Version this build reads.
        expected: u32,
    },
    /// A statement entry names a kind other than `note`, `material_process` or
    /// `surface_texture`.
    #[error("note words file: unknown statement kind `{0}`")]
    Kind(String),
}

/// The words of the note detection: headings and requirement phrases. They live in
/// `data/notes/note-words.toml`; the shipped file is embedded, a user file in the same format
/// adds entries ([`NoteWords::extend`]; FR-REC-12).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteWords {
    /// Normalized headings.
    headings: Vec<String>,
    /// Normalized phrases, longest first.
    statements: Vec<(String, CharacteristicKind)>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format_version: u32,
    #[serde(default)]
    headings: Vec<String>,
    #[serde(default)]
    statement: Vec<StatementEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatementEntry {
    kind: String,
    phrases: Vec<String>,
}

impl NoteWords {
    /// The shipped words. The shipped file is checked by a test; if it were broken, the result
    /// is empty and an error is logged.
    pub fn shipped() -> Self {
        Self::from_toml(SHIPPED).unwrap_or_else(|e| {
            tracing::error!("shipped note words are invalid: {e}");
            Self::default()
        })
    }

    /// Reads a note words file.
    pub fn from_toml(text: &str) -> Result<Self, NoteWordsError> {
        let file: File = toml::from_str(text).map_err(|e| NoteWordsError::Parse(e.to_string()))?;
        if file.format_version != NOTE_WORDS_FORMAT_VERSION {
            return Err(NoteWordsError::Version {
                found: file.format_version,
                expected: NOTE_WORDS_FORMAT_VERSION,
            });
        }
        let mut words = Self {
            headings: file
                .headings
                .iter()
                .map(|h| normalize(h))
                .filter(|h| !h.is_empty())
                .collect(),
            statements: Vec::new(),
        };
        for entry in file.statement {
            let kind = match entry.kind.as_str() {
                "note" => CharacteristicKind::Note,
                "material_process" => CharacteristicKind::MaterialProcess,
                "surface_texture" => CharacteristicKind::SurfaceTexture,
                other => return Err(NoteWordsError::Kind(other.to_owned())),
            };
            words.statements.extend(
                entry
                    .phrases
                    .iter()
                    .map(|p| (normalize(p), kind))
                    .filter(|(p, _)| !p.is_empty()),
            );
        }
        words.sort();
        Ok(words)
    }

    /// Adds the entries of `other` (a user file). On equal phrases the entry of `other` wins.
    pub fn extend(&mut self, other: Self) {
        self.headings.extend(other.headings);
        let mut statements = other.statements;
        statements.extend(std::mem::take(&mut self.statements));
        self.statements = statements;
        self.sort();
    }

    fn sort(&mut self) {
        self.headings.sort();
        self.headings.dedup();
        self.statements
            .sort_by_key(|(p, _)| (std::cmp::Reverse(p.chars().count()), p.clone()));
        self.statements.dedup_by(|later, first| later.0 == first.0);
    }

    /// Number of headings.
    pub fn heading_count(&self) -> usize {
        self.headings.len()
    }

    /// Whether `text` is a heading: `Some(None)` for a heading alone, `Some(Some(rest))` for
    /// `HEADING: rest` on one line.
    pub fn heading(&self, text: &str) -> Option<Option<String>> {
        if self.headings.contains(&normalize(text)) {
            return Some(None);
        }
        let (head, rest) = text.split_once(':')?;
        let rest = rest.trim();
        (!rest.is_empty() && self.headings.contains(&normalize(head)))
            .then(|| Some(rest.to_owned()))
    }

    /// The kind of requirement a text states with one of the phrases.
    pub fn statement(&self, text: &str) -> Option<CharacteristicKind> {
        let text = normalize(text);
        self.statements
            .iter()
            .find(|(phrase, _)| contains_words(&text, phrase))
            .map(|(_, kind)| *kind)
    }
}

/// Upper case, single spaces, no colon or full stop at the end.
fn normalize(text: &str) -> String {
    text.to_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches([':', '.'])
        .trim()
        .to_owned()
}

/// Whether `phrase` occurs in `text` as whole words.
fn contains_words(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + phrase.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// One note of a block: one requirement (FR-CHR-05).
#[derive(Debug, Clone, PartialEq)]
pub struct NoteItem {
    /// The number of the note in its list, if it has one.
    pub number: Option<u32>,
    /// The text without its number, lines joined with a space.
    pub text: String,
    /// The rectangle around the note, number included, in sheet space.
    pub region: Rect,
    /// Indices of the text runs of the note, ascending.
    pub runs: Vec<usize>,
    /// Index of the run that holds only the number, if the number is a text of its own (a
    /// flag shape may be drawn around it, FR-CHR-06).
    pub number_run: Option<usize>,
}

/// A block of notes under a heading.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteBlock {
    /// Index of the heading run.
    pub heading_run: usize,
    /// The notes, top to bottom.
    pub items: Vec<NoteItem>,
}

/// Where a statement was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementSource {
    /// A requirement phrase of the words file.
    Phrase,
    /// A title block field found by the layout analysis.
    Field(TitleFieldKind),
}

/// A single statement that is a requirement (FR-CHR-07).
#[derive(Debug, Clone, PartialEq)]
pub struct Statement {
    /// `note`, `material_process` or `surface_texture`.
    pub kind: CharacteristicKind,
    /// The text as printed.
    pub text: String,
    /// Where it is printed, in sheet space.
    pub region: Rect,
    /// Indices of its text runs, ascending.
    pub runs: Vec<usize>,
    /// How it was found.
    pub source: StatementSource,
    /// Whether it is inspected by default.
    pub inspect: bool,
}

/// What [`detect_notes`] found on a sheet.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NoteDetection {
    /// Note blocks, top to bottom.
    pub blocks: Vec<NoteBlock>,
    /// Single statements.
    pub statements: Vec<Statement>,
}

impl NoteDetection {
    /// Indices of all text runs that belong to something found here (headings included),
    /// ascending.
    pub fn claimed_runs(&self) -> Vec<usize> {
        let mut runs: Vec<usize> = self
            .blocks
            .iter()
            .flat_map(|b| {
                std::iter::once(b.heading_run).chain(b.items.iter().flat_map(|i| i.runs.clone()))
            })
            .chain(self.statements.iter().flat_map(|s| s.runs.clone()))
            .collect();
        runs.sort_unstable();
        runs.dedup();
        runs
    }
}

fn right(r: &Rect) -> f64 {
    r.origin.x + r.size.width
}

fn bottom(r: &Rect) -> f64 {
    r.origin.y + r.size.height
}

fn union(a: &Rect, b: &Rect) -> Rect {
    let (x0, y0) = (a.origin.x.min(b.origin.x), a.origin.y.min(b.origin.y));
    Rect::new(
        x0,
        y0,
        right(a).max(right(b)) - x0,
        bottom(a).max(bottom(b)) - y0,
    )
}

fn holds_center(outer: &Rect, inner: &Rect) -> bool {
    let c = inner.center();
    c.x >= outer.origin.x && c.x <= right(outer) && c.y >= outer.origin.y && c.y <= bottom(outer)
}

/// One text line of a block.
struct TextLine {
    /// Run indices, left to right.
    runs: Vec<usize>,
    bbox: Rect,
}

/// How a line starts.
enum Marker {
    /// A number: its value, the text after it, whether the number is a run of its own, and
    /// whether it is marked as a number by punctuation or by standing alone.
    Number {
        number: u32,
        rest: String,
        own_run: bool,
        strong: bool,
    },
    /// A dash or bullet and the text after it.
    Bullet(String),
    /// Plain text.
    None(String),
}

/// Reads the start of a line from the texts of its runs.
fn marker(pieces: &[&str]) -> Marker {
    let whole = pieces.join(" ");
    let Some(first) = pieces.first().map(|p| p.trim()) else {
        return Marker::None(whole);
    };
    let others = pieces[1..].join(" ");
    let digits = first.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits)
        && let Ok(number) = first[..digits].parse::<u32>()
        && number > 0
    {
        let after = &first[digits..];
        let punctuated = after.starts_with(['.', ')', ':']);
        let tail = if punctuated { &after[1..] } else { after };
        if tail.is_empty() {
            // The number stands alone in its run.
            return Marker::Number {
                number,
                rest: others,
                own_run: pieces.len() > 1,
                strong: true,
            };
        }
        if tail.starts_with(char::is_whitespace) {
            return Marker::Number {
                number,
                rest: format!("{} {others}", tail.trim()).trim().to_owned(),
                own_run: false,
                strong: punctuated,
            };
        }
    }
    for bullet in ["- ", "\u{2022} ", "\u{2013} ", "* "] {
        if let Some(rest) = first.strip_prefix(bullet) {
            return Marker::Bullet(format!("{} {others}", rest.trim()).trim().to_owned());
        }
    }
    if matches!(first, "-" | "\u{2022}" | "\u{2013}" | "*") && pieces.len() > 1 {
        return Marker::Bullet(others);
    }
    Marker::None(whole)
}

/// Finds the note blocks and requirement statements of a sheet. `runs` are the text runs of
/// the sheet, `layout` its layout (ruled tables are skipped, title block fields become
/// statements). Pure; see the module docs for the rules.
pub fn detect_notes(runs: &[TextRun], layout: &SheetLayout, words: &NoteWords) -> NoteDetection {
    let in_table = |run: &TextRun| {
        layout
            .tables
            .iter()
            .any(|table| holds_center(&table.region, &run.bbox))
    };
    let upright: Vec<usize> = (0..runs.len())
        .filter(|&i| {
            let run = &runs[i];
            Turn::of_rotation(run.rotation) == Some(Turn(0))
                && !run.text.trim().is_empty()
                && run.font_size > 0.0
                && !in_table(run)
        })
        .collect();

    let mut headings: Vec<(usize, Option<String>)> = upright
        .iter()
        .filter_map(|&i| words.heading(&runs[i].text).map(|inline| (i, inline)))
        .collect();
    headings.sort_by(|a, b| {
        let (a, b) = (&runs[a.0].bbox.origin, &runs[b.0].bbox.origin);
        (a.y, a.x)
            .partial_cmp(&(b.y, b.x))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut used = vec![false; runs.len()];
    for (index, _) in &headings {
        used[*index] = true;
    }
    let mut found = NoteDetection::default();
    for (heading, inline) in headings {
        let items = if let Some(text) = inline {
            vec![NoteItem {
                number: None,
                text,
                region: runs[heading].bbox,
                runs: vec![heading],
                number_run: None,
            }]
        } else {
            let lines = block_lines(runs, &upright, heading, &mut used);
            items(runs, &lines)
        };
        if !items.is_empty() {
            found.blocks.push(NoteBlock {
                heading_run: heading,
                items,
            });
        }
    }

    // Statements outside the blocks.
    for (index, run) in runs.iter().enumerate() {
        if used[index] || in_table(run) {
            continue;
        }
        if let Some(kind) = words.statement(&run.text) {
            used[index] = true;
            found.statements.push(Statement {
                kind,
                text: run.text.trim().to_owned(),
                region: run.bbox,
                runs: vec![index],
                source: StatementSource::Phrase,
                inspect: true,
            });
        }
    }
    merge_stacked(&mut found.statements, runs);
    for field in layout.fields() {
        let (kind, inspect) = match field.kind {
            TitleFieldKind::Material => (CharacteristicKind::MaterialProcess, true),
            TitleFieldKind::SurfaceFinish => (CharacteristicKind::SurfaceTexture, true),
            TitleFieldKind::GeneralTolerance => (CharacteristicKind::Note, false),
            _ => continue,
        };
        let inside: Vec<usize> = (0..runs.len())
            .filter(|&i| holds_center(&field.region, &runs[i].bbox))
            .collect();
        if field.text.trim().is_empty() || inside.iter().any(|&i| used[i]) {
            continue;
        }
        for &i in &inside {
            used[i] = true;
        }
        found.statements.push(Statement {
            kind,
            text: field.text.trim().to_owned(),
            region: field.region,
            runs: inside,
            source: StatementSource::Field(field.kind),
            inspect,
        });
    }
    found
}

/// Joins phrase statements of one kind that stand directly below each other into one: a
/// requirement printed on two lines (`BREAK ALL SHARP EDGES AND` above `REMOVE BURRS`) is one
/// note. Only lines that are statements themselves are joined, so no other text is swallowed.
fn merge_stacked(statements: &mut Vec<Statement>, runs: &[TextRun]) {
    let upright = |s: &Statement| s.runs.iter().all(|&i| runs[i].rotation.abs() <= 1.0);
    statements.sort_by(|a, b| {
        (a.region.origin.y, a.region.origin.x)
            .partial_cmp(&(b.region.origin.y, b.region.origin.x))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut merged: Vec<Statement> = Vec::with_capacity(statements.len());
    for next in statements.drain(..) {
        let joins = merged.iter().position(|above| {
            let (a, b) = (&above.region, &next.region);
            let gap = b.origin.y - (a.origin.y + a.size.height);
            let line = a.size.height.min(b.size.height);
            above.kind == next.kind
                && upright(above)
                && upright(&next)
                && gap > -0.3 * line
                && gap <= 0.8 * line
                && b.origin.x < a.origin.x + a.size.width
                && a.origin.x < b.origin.x + b.size.width
        });
        let Some(at) = joins else {
            merged.push(next);
            continue;
        };
        let above = &mut merged[at];
        let (a, b) = (above.region, next.region);
        let left = a.origin.x.min(b.origin.x);
        let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
        let bottom = b.origin.y + b.size.height;
        above.region = Rect::new(left, a.origin.y, right - left, bottom - a.origin.y);
        above.text = format!("{} {}", above.text, next.text);
        above.runs.extend(next.runs);
        above.runs.sort_unstable();
    }
    *statements = merged;
}

/// The lines below a heading, top to bottom. Marks their runs as used.
fn block_lines(
    runs: &[TextRun],
    upright: &[usize],
    heading: usize,
    used: &mut [bool],
) -> Vec<TextLine> {
    let head = &runs[heading];
    let em = head.font_size;
    let left_limit = head.bbox.origin.x - INDENT_LEFT_EM * em;
    let mut starts: Vec<usize> = upright
        .iter()
        .copied()
        .filter(|&i| {
            let b = &runs[i].bbox;
            !used[i]
                && b.origin.y > head.bbox.origin.y + 0.5 * head.bbox.size.height
                && b.origin.x >= left_limit
                && b.origin.x <= head.bbox.origin.x + INDENT_RIGHT_EM * em
        })
        .collect();
    starts.sort_by(|&a, &b| runs[a].bbox.origin.y.total_cmp(&runs[b].bbox.origin.y));

    let mut lines: Vec<TextLine> = Vec::new();
    let mut previous_bottom = bottom(&head.bbox);
    for start in starts {
        if used[start] {
            continue;
        }
        if lines.len() == MAX_LINES {
            break;
        }
        let anchor = runs[start].bbox;
        let height = anchor.size.height.max(runs[start].font_size);
        if anchor.origin.y - previous_bottom > LINE_GAP * height {
            break;
        }
        // The runs on the line of the anchor, left to right, without a wide gap.
        let mut on_line: Vec<usize> = upright
            .iter()
            .copied()
            .filter(|&i| {
                let b = &runs[i].bbox;
                let middle = b.center().y;
                !used[i]
                    && middle >= anchor.origin.y
                    && middle <= bottom(&anchor)
                    && b.origin.x >= left_limit
            })
            .collect();
        on_line.sort_by(|&a, &b| runs[a].bbox.origin.x.total_cmp(&runs[b].bbox.origin.x));
        let mut line = TextLine {
            runs: Vec::new(),
            bbox: runs[on_line.first().copied().unwrap_or(start)].bbox,
        };
        for i in on_line {
            let b = &runs[i].bbox;
            if !line.runs.is_empty() && b.origin.x - right(&line.bbox) > WORD_GAP_EM * em {
                break;
            }
            line.bbox = union(&line.bbox, b);
            line.runs.push(i);
            used[i] = true;
        }
        previous_bottom = bottom(&line.bbox);
        lines.push(line);
    }
    lines
}

/// Splits the lines of a block into notes by their numbering (FR-CHR-05).
fn items(runs: &[TextRun], lines: &[TextLine]) -> Vec<NoteItem> {
    let markers: Vec<Marker> = {
        let mut last: Option<u32> = None;
        lines
            .iter()
            .map(|line| {
                let pieces: Vec<&str> = line.runs.iter().map(|&i| runs[i].text.trim()).collect();
                match marker(&pieces) {
                    // A number without punctuation in running text counts only if it
                    // continues the count (`25 MM MAX` is no note 25).
                    Marker::Number { number, strong, .. }
                        if !strong && number != last.map_or(1, |n| n + 1) =>
                    {
                        Marker::None(pieces.join(" "))
                    }
                    Marker::Number {
                        number,
                        rest,
                        own_run,
                        strong,
                    } => {
                        last = Some(number);
                        Marker::Number {
                            number,
                            rest,
                            own_run,
                            strong,
                        }
                    }
                    other => other,
                }
            })
            .collect()
    };
    let numbered = markers.iter().any(|m| matches!(m, Marker::Number { .. }));
    let bulleted = !numbered && markers.iter().any(|m| matches!(m, Marker::Bullet(_)));

    let mut out: Vec<NoteItem> = Vec::new();
    // Whether the last item can take continuation lines.
    let mut open = false;
    for (line, marker) in lines.iter().zip(markers) {
        let start = |number: Option<u32>, text: String, number_run: Option<usize>| NoteItem {
            number,
            text,
            region: line.bbox,
            runs: line.runs.clone(),
            number_run,
        };
        let (item, opens) = match marker {
            Marker::Number {
                number,
                rest,
                own_run,
                ..
            } => (
                start(Some(number), rest, own_run.then(|| line.runs[0])),
                true,
            ),
            Marker::Bullet(rest) if bulleted => (start(None, rest, None), true),
            Marker::Bullet(text) | Marker::None(text) => {
                // In a numbered block a bullet line is running text.
                let text = if numbered || bulleted {
                    line.runs
                        .iter()
                        .map(|&i| runs[i].text.trim())
                        .collect::<Vec<_>>()
                        .join(" ")
                } else {
                    text
                };
                if open && let Some(current) = out.last_mut() {
                    if !current.text.is_empty() {
                        current.text.push(' ');
                    }
                    current.text.push_str(&text);
                    current.region = union(&current.region, &line.bbox);
                    current.runs.extend(line.runs.iter().copied());
                    continue;
                }
                (start(None, text, None), false)
            }
        };
        open = opens;
        out.push(item);
    }
    for item in &mut out {
        item.runs.sort_unstable();
    }
    out.retain(|item| !item.text.trim().is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{TitleBlock, TitleBlockField, TitleFieldValue};
    use dimo_core::sheet::SheetKind;

    fn layout() -> SheetLayout {
        SheetLayout {
            kind: SheetKind::VectorText,
            frame: None,
            zone_grid: None,
            title_block: None,
            loose_fields: Vec::new(),
            tables: Vec::new(),
            views: Vec::new(),
        }
    }

    /// An 8 unit text, 4 units per character, with its box from `x`, `y`.
    fn run(text: &str, x: f64, y: f64) -> TextRun {
        #[allow(clippy::cast_precision_loss)]
        let width = text.chars().count() as f64 * 4.0;
        TextRun {
            text: text.to_owned(),
            bbox: Rect::new(x, y, width, 8.0),
            rotation: 0.0,
            font_name: "Helvetica".to_owned(),
            font_size: 8.0,
        }
    }

    fn detect(runs: &[TextRun]) -> NoteDetection {
        detect_notes(runs, &layout(), &NoteWords::shipped())
    }

    fn texts(block: &NoteBlock) -> Vec<(Option<u32>, &str)> {
        block
            .items
            .iter()
            .map(|i| (i.number, i.text.as_str()))
            .collect()
    }

    #[test]
    fn shipped_words_load() {
        let words = NoteWords::from_toml(SHIPPED).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(words, NoteWords::shipped());
        assert!(words.heading_count() >= 8);
        assert_eq!(words.heading("Notes:"), Some(None));
        assert_eq!(words.heading("HINWEISE"), Some(None));
        assert_eq!(
            words.heading("NOTE: ALL FILLETS R2"),
            Some(Some("ALL FILLETS R2".to_owned()))
        );
        assert_eq!(words.heading("NOTED"), None);
        assert_eq!(words.heading("SCALE: 1:1"), None);
        // Corpus truth c24.
        assert_eq!(
            words.statement("BREAK ALL SHARP EDGES AND REMOVE BURRS"),
            Some(CharacteristicKind::Note)
        );
        assert_eq!(
            words.statement("Alle Kanten gebrochen 0,2"),
            Some(CharacteristicKind::Note)
        );
        assert_eq!(words.statement("DO NOT SCALE DRAWING"), None);
        assert_eq!(words.statement("DEBURRING TOOL"), None);
    }

    #[test]
    fn user_words_extend() {
        let mut words = NoteWords::shipped();
        let user = NoteWords::from_toml(
            "format_version = 1\nheadings = [\"Vorgaben\"]\n[[statement]]\nkind = \"material_process\"\nphrases = [\"gehärtet\", \"DEBURR\"]\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        words.extend(user);
        assert_eq!(words.heading("VORGABEN:"), Some(None));
        assert_eq!(
            words.statement("Gehärtet 58 HRC"),
            Some(CharacteristicKind::MaterialProcess)
        );
        // The user entry wins over the shipped one.
        assert_eq!(
            words.statement("DEBURR"),
            Some(CharacteristicKind::MaterialProcess)
        );
        assert!(matches!(
            NoteWords::from_toml("format_version = 3"),
            Err(NoteWordsError::Version { found: 3, .. })
        ));
        assert!(matches!(
            NoteWords::from_toml("format_version = 1\n[[statement]]\nkind = \"x\"\nphrases = []"),
            Err(NoteWordsError::Kind(_))
        ));
        assert!(matches!(
            NoteWords::from_toml("format_version = 1\nwords = []"),
            Err(NoteWordsError::Parse(_))
        ));
    }

    // FR-CHR-05: one note per numbered item, wrapped lines stay with their note.
    #[test]
    fn numbered_notes_are_split_per_number() {
        let runs = [
            run("NOTES:", 100.0, 100.0),
            run("1. ALL DIMENSIONS IN MM. DO NOT SCALE.", 100.0, 112.0),
            run("2) SURFACES MARKED X: Ra 1.6", 100.0, 124.0),
            run("25 MM FROM THE EDGE.", 112.0, 136.0),
            run("3", 100.0, 148.0),
            run("DEBURR THIS EDGE", 112.0, 148.0),
            run("4 PARTS TO BE CLEAN", 100.0, 160.0),
            run("UNRELATED TEXT", 100.0, 220.0),
            run("12.5", 400.0, 112.0),
        ];
        let found = detect(&runs);
        assert_eq!(found.blocks.len(), 1, "{found:?}");
        let block = &found.blocks[0];
        assert_eq!(
            texts(block),
            [
                (Some(1), "ALL DIMENSIONS IN MM. DO NOT SCALE."),
                (Some(2), "SURFACES MARKED X: Ra 1.6 25 MM FROM THE EDGE."),
                (Some(3), "DEBURR THIS EDGE"),
                (Some(4), "PARTS TO BE CLEAN"),
            ]
        );
        assert_eq!(block.items[1].runs, [2, 3]);
        assert_eq!(block.items[2].number_run, Some(4));
        assert_eq!(block.items[0].number_run, None);
        assert_eq!(block.items[1].region, Rect::new(100.0, 124.0, 112.0, 20.0));
        assert_eq!(found.claimed_runs(), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(found.statements.len(), 0);
    }

    #[test]
    fn unnumbered_and_bulleted_blocks() {
        let runs = [
            run("HINWEISE", 100.0, 100.0),
            run("ALLE KANTEN GEBROCHEN", 100.0, 112.0),
            run("OBERFLÄCHE GEBEIZT", 100.0, 124.0),
            run("Notes", 400.0, 100.0),
            run("- PAINT RAL 7035", 400.0, 112.0),
            run("AFTER WELDING", 408.0, 124.0),
            run("- MARK PART NUMBER", 400.0, 136.0),
            run("NOTE: ALL FILLETS R2", 700.0, 100.0),
        ];
        let found = detect(&runs);
        assert_eq!(found.blocks.len(), 3, "{found:?}");
        assert_eq!(
            texts(&found.blocks[0]),
            [
                (None, "ALLE KANTEN GEBROCHEN"),
                (None, "OBERFLÄCHE GEBEIZT")
            ]
        );
        assert_eq!(
            texts(&found.blocks[1]),
            [
                (None, "PAINT RAL 7035 AFTER WELDING"),
                (None, "MARK PART NUMBER")
            ]
        );
        assert_eq!(texts(&found.blocks[2]), [(None, "ALL FILLETS R2")]);
        // The phrase inside a block is a note of the block, not a statement as well.
        assert_eq!(found.statements.len(), 0);
    }

    // FR-CHR-07: requirement phrases and title block fields.
    #[test]
    fn statements_from_phrases_and_title_block_fields() {
        let runs = [
            run("BREAK ALL SHARP EDGES AND REMOVE BURRS", 600.0, 500.0),
            run("DO NOT SCALE DRAWING", 600.0, 512.0),
            run("S235JR", 700.0, 540.0),
            run("ISO 2768-mK", 700.0, 560.0),
            run("BRACKET", 700.0, 580.0),
        ];
        let field = |kind, index: usize| TitleBlockField {
            kind,
            text: runs[index].text.clone(),
            value: TitleFieldValue::Text,
            region: runs[index].bbox,
            confidence: 0.9,
        };
        let mut layout = layout();
        layout.title_block = Some(TitleBlock {
            region: Rect::new(590.0, 490.0, 300.0, 110.0),
            confidence: 0.9,
            fields: vec![
                field(TitleFieldKind::Material, 2),
                field(TitleFieldKind::GeneralTolerance, 3),
                field(TitleFieldKind::Title, 4),
            ],
        });
        let found = detect_notes(&runs, &layout, &NoteWords::shipped());
        assert_eq!(found.blocks.len(), 0);
        let got: Vec<(CharacteristicKind, &str, bool)> = found
            .statements
            .iter()
            .map(|s| (s.kind, s.text.as_str(), s.inspect))
            .collect();
        assert_eq!(
            got,
            [
                (
                    CharacteristicKind::Note,
                    "BREAK ALL SHARP EDGES AND REMOVE BURRS",
                    true
                ),
                (CharacteristicKind::MaterialProcess, "S235JR", true),
                (CharacteristicKind::Note, "ISO 2768-mK", false),
            ]
        );
        assert_eq!(
            found.statements[1].source,
            StatementSource::Field(TitleFieldKind::Material)
        );
        assert_eq!(found.claimed_runs(), [0, 2, 3]);
    }

    #[test]
    fn a_block_ends_at_a_gap_and_needs_lines() {
        let runs = [
            run("NOTES", 100.0, 100.0),
            run("1. FIRST", 100.0, 112.0),
            run("2. FAR BELOW", 100.0, 160.0),
            run("NOTES", 500.0, 100.0),
        ];
        let found = detect(&runs);
        assert_eq!(found.blocks.len(), 1);
        assert_eq!(texts(&found.blocks[0]), [(Some(1), "FIRST")]);
    }

    // Corpus truth c24: one requirement printed on two lines is one note.
    #[test]
    fn stacked_statement_lines_are_one_note() {
        let runs = [
            run("BREAK ALL SHARP EDGES AND", 100.0, 100.0),
            run("REMOVE BURRS", 124.0, 110.0),
            // Far below: a note of its own.
            run("DEBURR", 100.0, 160.0),
            // Beside, not below.
            run("REMOVE ALL BURRS", 400.0, 100.0),
            run("12.5", 100.0, 120.0),
        ];
        let found = detect(&runs);
        let texts: Vec<(&str, &[usize])> = found
            .statements
            .iter()
            .map(|s| (s.text.as_str(), s.runs.as_slice()))
            .collect();
        assert_eq!(
            texts,
            [
                ("BREAK ALL SHARP EDGES AND REMOVE BURRS", &[0, 1][..]),
                ("REMOVE ALL BURRS", &[3][..]),
                ("DEBURR", &[2][..]),
            ]
        );
        assert_eq!(
            found.statements[0].region,
            Rect::new(100.0, 100.0, 100.0, 18.0)
        );
    }
}
