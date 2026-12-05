//! Title block: region and fields (FR-DOC-08, spec 08 stage 3).
//!
//! # Region
//!
//! The title block is the group of connected ruled lines that reaches the configured corner of
//! the drawing frame (of the sheet, when no frame was found), holds text, and is not larger
//! than a title block can be. Tolerance and note cells ruled together with it belong to it.
//! Without ruled lines in the corner there is no title block.
//!
//! # Fields
//!
//! A field is found by its label ([`LayoutWords`], a data file). The value is, in this order:
//!
//! 1. the rest of the label's own text (`SCALE 1:2`),
//! 2. the other text in the label's cell, right of the label on its line or below it, as long
//!    as no other label is closer to it,
//! 3. the text of the next cell to the right, or else below, if that cell has no label.
//!
//! An empty field (a label without a value) is not reported. Units, projection method and
//! general tolerance are also found without a label, by phrase (`DIMENSIONS ARE IN
//! MILLIMETERS`, `THIRD ANGLE PROJECTION`) or by pattern (`ISO 2768-mK`). Scale, units,
//! projection and general tolerance are reported only when their value can be read.

use dimo_core::Rect;
use dimo_core::sheet::Scale;
use dimo_pdf::TextRun;

use super::lines::{AxisLines, Component, Line, TOUCH};
use super::words::{LabelKind, LayoutWords};
use super::{
    GeneralTolerance, LayoutOptions, TitleBlock, TitleBlockField, TitleFieldKind, TitleFieldValue,
    bottom, contains, holds_center, right, union,
};

/// With a frame, the title block reaches the frame corner within this distance.
const CORNER_REACH: f64 = 4.0;
/// Without a frame, it reaches the sheet corner within this share of the shorter sheet side.
const CORNER_REACH_SHARE: f64 = 0.08;
/// A title block is at most this share of the drawing area high.
const MAX_HEIGHT_SHARE: f64 = 0.5;
/// A title block covers at most this share of the drawing area.
const MAX_AREA_SHARE: f64 = 0.4;
/// Fewest texts in a title block.
const MIN_RUNS: usize = 3;

const CONFIDENCE_INLINE: f64 = 0.9;
const CONFIDENCE_CELL: f64 = 0.85;
const CONFIDENCE_NEXT_CELL: f64 = 0.6;
const CONFIDENCE_PHRASE: f64 = 0.85;
const CONFIDENCE_LOOSE: f64 = 0.5;

/// Finds the title block. Returns it with the index of its component in `components`.
pub(crate) fn detect(
    runs: &[TextRun],
    ruled: &AxisLines,
    components: &[Component],
    reference: Rect,
    has_frame: bool,
    options: &LayoutOptions,
) -> Option<(TitleBlock, usize)> {
    let reach = if has_frame {
        CORNER_REACH
    } else {
        CORNER_REACH_SHARE * reference.size.width.min(reference.size.height)
    };
    let corner = options.title_block_corner;
    let reaches_corner = |b: &Rect| {
        let x = if corner.is_right() {
            right(b) >= right(&reference) - reach
        } else {
            b.origin.x <= reference.origin.x + reach
        };
        let y = if corner.is_bottom() {
            bottom(b) >= bottom(&reference) - reach
        } else {
            b.origin.y <= reference.origin.y + reach
        };
        x && y
    };
    let area = reference.size.width * reference.size.height;
    let mut best: Option<(usize, usize)> = None;
    for (index, component) in components.iter().enumerate() {
        let b = component.bounds;
        if !reaches_corner(&b)
            || component.h.len() + component.v.len() < 4
            || b.size.height > MAX_HEIGHT_SHARE * reference.size.height
            || b.size.width * b.size.height > MAX_AREA_SHARE * area
        {
            continue;
        }
        let count = runs
            .iter()
            .filter(|run| holds_center(&b, &run.bbox))
            .count();
        if count >= MIN_RUNS && best.is_none_or(|(_, most)| count > most) {
            best = Some((index, count));
        }
    }
    let (index, _) = best?;
    let component = &components[index];
    // The block shares its outer edges with the frame: extend the region to the corner.
    let mut region = component.bounds;
    if has_frame {
        let corner_point = Rect::new(
            if corner.is_right() {
                right(&reference)
            } else {
                reference.origin.x
            },
            if corner.is_bottom() {
                bottom(&reference)
            } else {
                reference.origin.y
            },
            0.0,
            0.0,
        );
        region = union(&region, &corner_point);
    }
    let inside: Vec<&TextRun> = runs
        .iter()
        .filter(|run| holds_center(&region, &run.bbox))
        .collect();
    let cells = Cells::new(ruled, component, region);
    let (fields, labels) = read_fields(&inside, &cells, &options.words);
    // Ruled lines in the corner with text are most likely the title block; known labels in it
    // make it sure.
    let confidence = match labels {
        0 => 0.5,
        1 | 2 => 0.75,
        _ => 0.95,
    };
    Some((
        TitleBlock {
            region,
            confidence,
            fields,
        },
        index,
    ))
}

/// Statements found outside the title block, for kinds the title block does not give.
pub(crate) fn loose_fields(
    runs: &[TextRun],
    block_region: Option<Rect>,
    block: Option<&TitleBlock>,
    words: &LayoutWords,
) -> Vec<TitleBlockField> {
    let outside: Vec<&TextRun> = runs
        .iter()
        .filter(|run| !block_region.is_some_and(|region| holds_center(&region, &run.bbox)))
        .collect();
    let mut fields = Vec::new();
    for run in outside {
        for mut field in phrase_fields(run, words) {
            field.confidence = CONFIDENCE_LOOSE;
            fields.push(field);
        }
    }
    let mut fields = best_per_kind(&fields);
    fields.retain(|field| !block.is_some_and(|b| b.fields.iter().any(|f| f.kind == field.kind)));
    fields
}

/// The cells of a title block: the rectangles between its ruled lines.
struct Cells {
    h: Vec<Line>,
    v: Vec<Line>,
    region: Rect,
}

impl Cells {
    fn new(ruled: &AxisLines, component: &Component, region: Rect) -> Self {
        let mut h: Vec<Line> = component.h.iter().map(|&i| ruled.h[i]).collect();
        let mut v: Vec<Line> = component.v.iter().map(|&i| ruled.v[i]).collect();
        // The edges of the region close the outer cells (they may be frame lines).
        let (x0, x1) = (region.origin.x, right(&region));
        let (y0, y1) = (region.origin.y, bottom(&region));
        for pos in [y0, y1] {
            h.push(Line {
                pos,
                lo: x0,
                hi: x1,
            });
        }
        for pos in [x0, x1] {
            v.push(Line {
                pos,
                lo: y0,
                hi: y1,
            });
        }
        Self { h, v, region }
    }

    /// The cell around a point.
    fn at(&self, x: f64, y: f64) -> Rect {
        let mut top = self.region.origin.y;
        let mut bot = bottom(&self.region);
        for line in self.h.iter().filter(|line| line.spans(x, TOUCH)) {
            if line.pos <= y && line.pos > top {
                top = line.pos;
            }
            if line.pos > y && line.pos < bot {
                bot = line.pos;
            }
        }
        let mut left = self.region.origin.x;
        let mut rgt = right(&self.region);
        for line in self.v.iter().filter(|line| line.spans(y, TOUCH)) {
            if line.pos <= x && line.pos > left {
                left = line.pos;
            }
            if line.pos > x && line.pos < rgt {
                rgt = line.pos;
            }
        }
        Rect::new(left, top, rgt - left, bot - top)
    }
}

/// A value candidate before it is given its meaning.
struct Raw {
    kind: TitleFieldKind,
    label: String,
    text: String,
    region: Rect,
    confidence: f64,
}

/// The texts of a title block with what is known about them.
struct BlockText<'a> {
    runs: &'a [&'a TextRun],
    /// Whether each run starts with a known label.
    is_label: Vec<bool>,
    /// Whether each run states a unit, a projection method or a general tolerance by itself.
    /// Such a text is never the value of another field.
    is_statement: Vec<bool>,
}

impl BlockText<'_> {
    /// The runs whose centre lies in `cell`.
    fn in_cell(&self, cell: &Rect) -> Vec<usize> {
        (0..self.runs.len())
            .filter(|&i| holds_center(cell, &self.runs[i].bbox))
            .collect()
    }

    /// The runs joined in reading order (lines top to bottom, then left to right) and the
    /// rectangle around them.
    fn join(&self, indexes: &[usize]) -> Option<(String, Rect)> {
        let runs = self.runs;
        let mut sorted = indexes.to_vec();
        sorted.sort_by(|&a, &b| {
            let (ra, rb) = (&runs[a].bbox, &runs[b].bbox);
            let same_line =
                (ra.center().y - rb.center().y).abs() <= 0.5 * ra.size.height.min(rb.size.height);
            if same_line {
                ra.origin.x.total_cmp(&rb.origin.x)
            } else {
                ra.center().y.total_cmp(&rb.center().y)
            }
        });
        let first = *sorted.first()?;
        let text = sorted
            .iter()
            .map(|&i| runs[i].text.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let region = sorted[1..]
            .iter()
            .fold(runs[first].bbox, |acc, &i| union(&acc, &runs[i].bbox));
        Some((text, region))
    }

    /// Whether run `i` can be a value of a field of `kind`.
    fn can_be_value(&self, i: usize, kind: TitleFieldKind) -> bool {
        let takes_statements = matches!(
            kind,
            TitleFieldKind::Units | TitleFieldKind::Projection | TitleFieldKind::GeneralTolerance
        );
        !self.is_label[i] && (takes_statements || !self.is_statement[i])
    }

    /// The value of the label run `index` of a field of `kind` that has no inline value: from
    /// its own cell, or from the next cell to the right or below. Returns text, region and
    /// confidence.
    fn value_of(
        &self,
        index: usize,
        kind: TitleFieldKind,
        cells: &Cells,
    ) -> Option<(String, Rect, f64)> {
        let runs = self.runs;
        let run = runs[index];
        let c = run.bbox.center();
        let cell = cells.at(c.x, c.y);
        let members = self.in_cell(&cell);
        let distance = |label: usize, value: usize| {
            let (l, v) = (runs[label].bbox.center(), runs[value].bbox.center());
            (l.x - v.x).hypot(l.y - v.y)
        };
        let values: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| self.can_be_value(i, kind))
            .filter(|&i| {
                // Right of the label on its line, or below it, and this label is the nearest
                // one. Text above a label is never its value (a note over a label that has
                // no value, as on the corpus drawing).
                let v = runs[i].bbox.center();
                let on_line = v.y >= run.bbox.origin.y - 0.5 * run.bbox.size.height
                    && v.y <= bottom(&run.bbox) + 0.5 * run.bbox.size.height;
                let placed = (on_line && v.x > right(&run.bbox)) || v.y > bottom(&run.bbox);
                let nearest = members
                    .iter()
                    .filter(|&&other| self.is_label[other] && other != index)
                    .all(|&other| distance(index, i) <= distance(other, i));
                placed && nearest
            })
            .collect();
        if let Some((text, region)) = self.join(&values) {
            return Some((text, region, CONFIDENCE_CELL));
        }
        if members.iter().any(|&i| i != index && !self.is_label[i]) {
            // The cell has text that belongs to another label.
            return None;
        }
        // The next cell to the right, then the one below.
        let probes = [
            (right(&cell) + 2.0 * TOUCH, c.y),
            (c.x, bottom(&cell) + 2.0 * TOUCH),
        ];
        probes.into_iter().find_map(|(x, y)| {
            if !contains(&cells.region, x, y, 0.0) {
                return None;
            }
            let next = self.in_cell(&cells.at(x, y));
            if next.iter().any(|&i| !self.can_be_value(i, kind)) {
                return None;
            }
            let (text, region) = self.join(&next)?;
            Some((text, region, CONFIDENCE_NEXT_CELL))
        })
    }
}

/// Reads the fields of the title block. Also returns the number of known labels in it.
fn read_fields(
    runs: &[&TextRun],
    cells: &Cells,
    words: &LayoutWords,
) -> (Vec<TitleBlockField>, usize) {
    let matches: Vec<_> = runs
        .iter()
        .map(|run| words.match_label(&run.text))
        .collect();
    let labels = matches.iter().flatten().count();
    let block = BlockText {
        runs,
        is_label: matches.iter().map(Option::is_some).collect(),
        is_statement: runs
            .iter()
            .map(|run| !phrase_fields(run, words).is_empty())
            .collect(),
    };
    let mut raw: Vec<Raw> = Vec::new();
    for (index, found) in matches.iter().enumerate() {
        let Some(found) = found else { continue };
        let LabelKind::Field(kind) = found.kind else {
            continue;
        };
        let value = match &found.inline {
            Some(inline) => Some((inline.clone(), runs[index].bbox, CONFIDENCE_INLINE)),
            None => block.value_of(index, kind, cells),
        };
        if let Some((text, region, confidence)) = value {
            raw.push(Raw {
                kind,
                label: found.label.clone(),
                text,
                region,
                confidence,
            });
        }
    }

    let mut fields: Vec<TitleBlockField> = raw
        .into_iter()
        .filter_map(|raw| typed(raw, words))
        .collect();
    for run in runs {
        fields.extend(phrase_fields(run, words));
    }
    (best_per_kind(&fields), labels)
}

/// Gives a labelled value its meaning; `None` if the kind needs one and the text has none.
fn typed(raw: Raw, words: &LayoutWords) -> Option<TitleBlockField> {
    let value = match raw.kind {
        TitleFieldKind::Scale => TitleFieldValue::Scale(parse_scale(&raw.text)?),
        TitleFieldKind::Units => TitleFieldValue::Unit(
            words
                .unit_value(&raw.text)
                .or_else(|| words.unit_phrase(&raw.text))?,
        ),
        TitleFieldKind::Projection => TitleFieldValue::Projection(
            words.projection_phrase(&format!("{} {}", raw.label, raw.text))?,
        ),
        TitleFieldKind::GeneralTolerance => {
            TitleFieldValue::GeneralTolerance(parse_general_tolerance(&raw.text)?)
        }
        TitleFieldKind::PartNumber
        | TitleFieldKind::Revision
        | TitleFieldKind::Material
        | TitleFieldKind::Title
        | TitleFieldKind::SurfaceFinish => TitleFieldValue::Text,
    };
    // A revision is a short index; a long text under a revision label is something else.
    let confidence = if raw.kind == TitleFieldKind::Revision && raw.text.chars().count() > 6 {
        raw.confidence * 0.5
    } else {
        raw.confidence
    };
    Some(TitleBlockField {
        kind: raw.kind,
        text: raw.text,
        value,
        region: raw.region,
        confidence,
    })
}

/// Fields a text states without a label: unit and projection phrases, a general tolerance.
fn phrase_fields(run: &TextRun, words: &LayoutWords) -> Vec<TitleBlockField> {
    let mut out = Vec::new();
    let mut push = |kind: TitleFieldKind, value: TitleFieldValue| {
        out.push(TitleBlockField {
            kind,
            text: run.text.trim().to_owned(),
            value,
            region: run.bbox,
            confidence: CONFIDENCE_PHRASE,
        });
    };
    if let Some(unit) = words.unit_phrase(&run.text) {
        push(TitleFieldKind::Units, TitleFieldValue::Unit(unit));
    }
    if let Some(method) = words.projection_phrase(&run.text) {
        push(
            TitleFieldKind::Projection,
            TitleFieldValue::Projection(method),
        );
    }
    if let Some(tolerance) = parse_general_tolerance(&run.text) {
        push(
            TitleFieldKind::GeneralTolerance,
            TitleFieldValue::GeneralTolerance(tolerance),
        );
    }
    out
}

/// Keeps the most confident field of every kind, in the order of [`TitleFieldKind::ALL`].
/// A general tolerance with classes beats one without.
fn best_per_kind(fields: &[TitleBlockField]) -> Vec<TitleBlockField> {
    let rank = |field: &TitleBlockField| {
        let complete = match &field.value {
            TitleFieldValue::GeneralTolerance(t) => {
                u8::from(t.linear_class.is_some()) + u8::from(t.geometric_class.is_some())
            }
            _ => 0,
        };
        (complete, field.confidence)
    };
    let mut out: Vec<TitleBlockField> = Vec::new();
    for kind in TitleFieldKind::ALL {
        let best = fields
            .iter()
            .filter(|field| field.kind == kind)
            // The first of equals wins: `max_by` returns the last, so compare reversed.
            .rev()
            .max_by(|a, b| {
                let (ra, rb) = (rank(a), rank(b));
                ra.0.cmp(&rb.0).then(ra.1.total_cmp(&rb.1))
            });
        if let Some(best) = best {
            out.push(best.clone());
        }
    }
    out
}

/// Reads a scale such as `1:2`, `2 : 1` or `1/5`.
fn parse_scale(text: &str) -> Option<Scale> {
    let (a, b) = text.trim().split_once([':', '/'])?;
    let scale = Scale {
        drawing: a.trim().parse().ok()?,
        actual: b.trim().parse().ok()?,
    };
    scale.is_valid().then_some(scale)
}

/// Reads a general tolerance statement of ISO 2768 from a text: `ISO 2768-mK`, `ISO 2768 - m`,
/// `DIN ISO 2768-1 m`, `ISO 2768-2-K`, `ISO 2768 mittel`, `ISO 2768-fH-E`.
///
/// Returns the standard and the classes that are stated: the linear class `f`, `m`, `c` or `v`
/// (ISO 2768-1) and the geometrical class `H`, `K` or `L` (ISO 2768-2). `None` if the text does
/// not name the standard. A statement without a class is returned with both classes `None`.
pub fn parse_general_tolerance(text: &str) -> Option<GeneralTolerance> {
    let upper = text.to_uppercase();
    // The number directly after `ISO`, with only spaces between them.
    let number = upper
        .match_indices("2768")
        .map(|(at, _)| at)
        .find(|&at| upper[..at].trim_end().ends_with("ISO"))?;
    // The same offset is valid in `text` unless upper casing changed byte lengths before it;
    // class letters are case sensitive, so read them from the original where possible.
    let rest = if text.len() == upper.len() {
        &text[number + 4..]
    } else {
        &upper[number + 4..]
    };
    let separators = [' ', '-', '\u{2013}', '\u{2212}', ':', ',', '/', '\u{a0}'];
    let mut tokens = rest
        .split(separators)
        .filter(|token| !token.is_empty())
        .peekable();
    // An optional part number: `ISO 2768-1`, `ISO 2768-2`, also `T1`.
    let mut part = None;
    if let Some(&token) = tokens.peek() {
        let digits = token.trim_start_matches(['T', 't']);
        if digits == "1" || digits == "2" {
            part = Some(digits);
            tokens.next();
        }
    }
    let mut result = GeneralTolerance {
        standard: "ISO 2768".to_owned(),
        linear_class: None,
        geometric_class: None,
    };
    let linear = |c: char| matches!(c.to_ascii_lowercase(), 'f' | 'm' | 'c' | 'v');
    let geometric = |c: char| matches!(c.to_ascii_uppercase(), 'H' | 'K' | 'L');
    let lower = |c: char| Some(c.to_ascii_lowercase().to_string());
    let upper_class = |c: char| Some(c.to_ascii_uppercase().to_string());
    // Up to two class tokens: `mK`, `m K`, `m`, `K`, or a word for the linear class.
    for token in tokens.take(2) {
        let chars: Vec<char> = token.chars().collect();
        match chars.as_slice() {
            [a, b] if linear(*a) && geometric(*b) && result.linear_class.is_none() => {
                result.linear_class = lower(*a);
                result.geometric_class = upper_class(*b);
            }
            // One letter: `K` after part 2 or after a linear class is geometrical. Letters
            // are distinct between the two sets, so the letter alone decides otherwise.
            [a] if linear(*a) && result.linear_class.is_none() && part != Some("2") => {
                result.linear_class = lower(*a);
            }
            [a] if geometric(*a) && result.geometric_class.is_none() => {
                result.geometric_class = upper_class(*a);
            }
            _ => {
                let word = token.to_uppercase();
                let class = match word.as_str() {
                    "FINE" | "FEIN" => "f",
                    "MEDIUM" | "MITTEL" => "m",
                    "COARSE" | "GROB" => "c",
                    _ => break,
                };
                if result.linear_class.is_none() {
                    result.linear_class = Some(class.to_owned());
                }
            }
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::lines::components;
    use crate::layout::lines::tests::seg;
    use crate::layout::zones::tests::run;
    use crate::layout::{Corner, Projection};
    use dimo_core::characteristic::Unit;
    use dimo_pdf::LineSegment;

    fn class(linear: Option<&str>, geometric: Option<&str>) -> GeneralTolerance {
        GeneralTolerance {
            standard: "ISO 2768".to_owned(),
            linear_class: linear.map(str::to_owned),
            geometric_class: geometric.map(str::to_owned),
        }
    }

    #[test]
    fn general_tolerance_statements() {
        let cases = [
            ("ISO 2768-mK", Some(class(Some("m"), Some("K")))),
            ("ISO 2768 - mK", Some(class(Some("m"), Some("K")))),
            ("ISO2768-fH", Some(class(Some("f"), Some("H")))),
            ("DIN ISO 2768-1 m", Some(class(Some("m"), None))),
            ("ISO 2768-1-c", Some(class(Some("c"), None))),
            ("ISO 2768-2-K", Some(class(None, Some("K")))),
            ("ISO 2768 T1 m", Some(class(Some("m"), None))),
            ("ISO 2768-m", Some(class(Some("m"), None))),
            ("ISO 2768-m-K", Some(class(Some("m"), Some("K")))),
            ("ISO 2768-mK-E", Some(class(Some("m"), Some("K")))),
            (
                "Allgemeintoleranzen ISO 2768 mittel",
                Some(class(Some("m"), None)),
            ),
            (
                "GENERAL TOLERANCES ISO 2768-vL",
                Some(class(Some("v"), Some("L"))),
            ),
            ("TOLERANCES PER ISO 2768", Some(class(None, None))),
            ("ISO 2768-1", Some(class(None, None))),
            (
                "ISO 2768-mK UNLESS NOTED",
                Some(class(Some("m"), Some("K"))),
            ),
            ("ISO 8015", None),
            ("ISO 13920-B and 2768", None),
            ("2768", None),
            ("", None),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_general_tolerance(text), expected, "{text}");
        }
    }

    #[test]
    fn scales() {
        assert_eq!(parse_scale("1:1"), Some(Scale::FULL));
        assert_eq!(
            parse_scale(" 2 : 1 "),
            Some(Scale {
                drawing: 2,
                actual: 1
            })
        );
        assert_eq!(
            parse_scale("1/5"),
            Some(Scale {
                drawing: 1,
                actual: 5
            })
        );
        assert_eq!(parse_scale("0:1"), None);
        assert_eq!(parse_scale("NTS"), None);
        assert_eq!(parse_scale("1:2.5"), None);
    }

    const SHEET: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);
    const FRAME: Rect = Rect::new(20.0, 20.0, 760.0, 560.0);

    /// A title block in the lower right corner of [`FRAME`]: 300 wide, three rows of 20, the
    /// two lower rows split into three columns of 100. The right and bottom edges are the
    /// frame.
    fn block_lines() -> Vec<LineSegment> {
        vec![
            seg(480.0, 520.0, 780.0, 520.0),
            seg(480.0, 540.0, 780.0, 540.0),
            seg(480.0, 560.0, 780.0, 560.0),
            seg(480.0, 520.0, 480.0, 580.0),
            seg(580.0, 540.0, 580.0, 580.0),
            seg(680.0, 540.0, 680.0, 580.0),
        ]
    }

    fn detect_in(
        runs: &[TextRun],
        segments: &[LineSegment],
        has_frame: bool,
        corner: Corner,
    ) -> Option<TitleBlock> {
        let ruled = AxisLines::of(segments);
        let found = components(&ruled);
        let options = LayoutOptions {
            title_block_corner: corner,
            ..LayoutOptions::default()
        };
        let reference = if has_frame { FRAME } else { SHEET };
        detect(runs, &ruled, &found, reference, has_frame, &options).map(|(block, _)| block)
    }

    fn field(block: &TitleBlock, kind: TitleFieldKind) -> Option<&TitleBlockField> {
        block.fields.iter().find(|f| f.kind == kind)
    }

    #[test]
    fn fields_come_from_the_cell_inline_text_or_the_next_cell() {
        let runs = vec![
            // Top row: a note with a phrase and a general tolerance.
            run("ALL DIMENSIONS IN MM", 540.0, 526.0, 4.0),
            run("GENERAL TOLERANCES ISO 2768-mK", 700.0, 526.0, 4.0),
            run("FIRST ANGLE PROJECTION", 540.0, 534.0, 4.0),
            // Middle row: label above value, inline value, label with the value in the next
            // cell to the right.
            run("MATERIAL", 495.0, 544.0, 3.0),
            run("S235JR", 520.0, 553.0, 6.0),
            run("SCALE 1:2", 600.0, 550.0, 5.0),
            // Bottom row.
            run("DWG NO.", 495.0, 564.0, 3.0),
            run("DM-1042", 520.0, 573.0, 6.0),
            run("REV.", 590.0, 570.0, 3.0),
            run("C", 730.0, 570.0, 8.0),
        ];
        let block = detect_in(&runs, &block_lines(), true, Corner::LowerRight).unwrap();
        assert_eq!(block.region, Rect::new(480.0, 520.0, 300.0, 60.0));
        assert!(block.confidence > 0.9);

        let material = field(&block, TitleFieldKind::Material).unwrap();
        assert_eq!(material.text, "S235JR");
        assert_eq!(material.value, TitleFieldValue::Text);
        assert_eq!(material.region, runs[4].bbox);
        assert!((material.confidence - CONFIDENCE_CELL).abs() < 1e-9);

        let scale = field(&block, TitleFieldKind::Scale).unwrap();
        assert_eq!(
            scale.value,
            TitleFieldValue::Scale(Scale {
                drawing: 1,
                actual: 2
            })
        );
        assert!((scale.confidence - CONFIDENCE_INLINE).abs() < 1e-9);

        assert_eq!(
            field(&block, TitleFieldKind::PartNumber).unwrap().text,
            "DM-1042"
        );
        let revision = field(&block, TitleFieldKind::Revision).unwrap();
        assert_eq!(revision.text, "C");
        assert!((revision.confidence - CONFIDENCE_NEXT_CELL).abs() < 1e-9);

        assert_eq!(
            field(&block, TitleFieldKind::Units).unwrap().value,
            TitleFieldValue::Unit(Unit::Mm)
        );
        assert_eq!(
            field(&block, TitleFieldKind::Projection).unwrap().value,
            TitleFieldValue::Projection(Projection::FirstAngle)
        );
        assert_eq!(
            field(&block, TitleFieldKind::GeneralTolerance)
                .unwrap()
                .value,
            TitleFieldValue::GeneralTolerance(class(Some("m"), Some("K")))
        );
        // No title label: no title field.
        assert_eq!(field(&block, TitleFieldKind::Title), None);
    }

    #[test]
    fn a_statement_is_never_the_value_of_another_field() {
        // An empty revision cell above a cell with the unit phrase, and an empty material
        // cell left of the projection phrase.
        let runs = vec![
            run("MATERIAL", 495.0, 544.0, 3.0),
            run("THIRD ANGLE PROJECTION", 630.0, 550.0, 4.0),
            run("TITLE", 690.0, 544.0, 3.0),
            run("BRACKET", 720.0, 553.0, 6.0),
            run("REV.", 590.0, 564.0, 3.0),
            run("DWG NO.", 495.0, 564.0, 3.0),
            run("ALL DIMENSIONS IN MM", 730.0, 570.0, 4.0),
        ];
        let block = detect_in(&runs, &block_lines(), true, Corner::LowerRight).unwrap();
        let kinds: Vec<TitleFieldKind> = block.fields.iter().map(|f| f.kind).collect();
        assert_eq!(
            kinds,
            vec![
                TitleFieldKind::Units,
                TitleFieldKind::Projection,
                TitleFieldKind::Title
            ]
        );
    }

    #[test]
    fn empty_fields_and_neighbouring_labels_give_no_value() {
        let runs = vec![
            // Two labels share a cell without values, like MATERIAL and FINISH on the corpus
            // drawing.
            run("MATERIAL", 495.0, 544.0, 3.0),
            run("FINISH", 545.0, 544.0, 3.0),
            // The next cell holds another label with its value: not the value of MATERIAL.
            run("SHEET", 590.0, 544.0, 3.0),
            run("1 of 1", 620.0, 552.0, 6.0),
            run("DWG NO.", 495.0, 564.0, 3.0),
            run("REV.", 690.0, 564.0, 3.0),
            // A scale label whose value is not a scale.
            run("SCALE", 590.0, 564.0, 3.0),
            run("NTS", 620.0, 572.0, 6.0),
        ];
        let block = detect_in(&runs, &block_lines(), true, Corner::LowerRight).unwrap();
        assert_eq!(block.fields, vec![]);
        assert!(block.confidence > 0.9);
    }

    #[test]
    fn german_labels_and_a_value_next_to_another_labels_value() {
        let runs = vec![
            run("Werkstoff", 495.0, 544.0, 3.0),
            run("1.4301", 520.0, 553.0, 6.0),
            // Two labelled values in one cell: each value goes to the nearer label.
            run("Maßstab", 592.0, 544.0, 3.0),
            run("1:5", 592.0, 553.0, 6.0),
            run("Index", 650.0, 544.0, 3.0),
            run("B", 650.0, 553.0, 6.0),
            run("Zeichnungsnummer", 505.0, 564.0, 3.0),
            run("4711-0815", 520.0, 573.0, 6.0),
            run("Allgemeintoleranz", 606.0, 564.0, 3.0),
            run("ISO 2768-fH", 610.0, 573.0, 6.0),
            run("Maße in mm", 720.0, 570.0, 4.0),
        ];
        // Middle row without the divider at 680 for this block.
        let mut segments = block_lines();
        segments[5] = seg(680.0, 560.0, 680.0, 580.0);
        let block = detect_in(&runs, &segments, true, Corner::LowerRight).unwrap();
        let text = |kind| field(&block, kind).map(|f| f.text.as_str());
        assert_eq!(text(TitleFieldKind::Material), Some("1.4301"));
        assert_eq!(text(TitleFieldKind::Scale), Some("1:5"));
        assert_eq!(text(TitleFieldKind::Revision), Some("B"));
        assert_eq!(text(TitleFieldKind::PartNumber), Some("4711-0815"));
        assert_eq!(
            field(&block, TitleFieldKind::GeneralTolerance)
                .unwrap()
                .value,
            TitleFieldValue::GeneralTolerance(class(Some("f"), Some("H")))
        );
        assert_eq!(
            field(&block, TitleFieldKind::Units).unwrap().value,
            TitleFieldValue::Unit(Unit::Mm)
        );
    }

    #[test]
    fn region_needs_ruled_lines_in_the_configured_corner() {
        let runs = vec![
            run("MATERIAL", 495.0, 544.0, 3.0),
            run("S235JR", 520.0, 553.0, 6.0),
            run("SCALE 1:2", 600.0, 550.0, 5.0),
        ];
        assert!(detect_in(&runs, &block_lines(), true, Corner::LowerRight).is_some());
        assert_eq!(
            detect_in(&runs, &block_lines(), true, Corner::LowerLeft),
            None
        );
        assert_eq!(
            detect_in(&runs, &block_lines(), true, Corner::UpperRight),
            None
        );
        // Text without lines is not a title block.
        assert_eq!(detect_in(&runs, &[], true, Corner::LowerRight), None);
        // Lines without text neither.
        assert_eq!(
            detect_in(&[], &block_lines(), true, Corner::LowerRight),
            None
        );
        // A ruled region in the middle of the sheet neither.
        let moved: Vec<LineSegment> = block_lines()
            .iter()
            .map(|s| {
                seg(
                    s.from.x - 200.0,
                    s.from.y - 200.0,
                    s.to.x - 200.0,
                    s.to.y - 200.0,
                )
            })
            .collect();
        let moved_runs: Vec<TextRun> = runs
            .iter()
            .map(|r| {
                let c = r.bbox.center();
                run(&r.text, c.x - 200.0, c.y - 200.0, r.font_size)
            })
            .collect();
        assert_eq!(
            detect_in(&moved_runs, &moved, true, Corner::LowerRight),
            None
        );
    }

    #[test]
    fn without_a_frame_the_block_may_stand_off_the_sheet_corner() {
        let runs = vec![
            run("MATERIAL", 495.0, 544.0, 3.0),
            run("S235JR", 520.0, 553.0, 6.0),
            run("SCALE 1:2", 600.0, 550.0, 5.0),
        ];
        let mut segments = block_lines();
        // Its own right and bottom edges, 20 inside the sheet edge.
        segments.push(seg(780.0, 520.0, 780.0, 580.0));
        segments.push(seg(480.0, 580.0, 780.0, 580.0));
        let block = detect_in(&runs, &segments, false, Corner::LowerRight).unwrap();
        assert_eq!(block.region, Rect::new(480.0, 520.0, 300.0, 60.0));
        assert_eq!(
            field(&block, TitleFieldKind::Material).unwrap().text,
            "S235JR"
        );
    }

    #[test]
    fn loose_fields_come_from_notes_and_never_repeat_the_title_block() {
        let words = LayoutWords::shipped();
        let runs = vec![
            run("GENERAL TOLERANCES ISO 2768-mK", 200.0, 100.0, 5.0),
            run("THIRD ANGLE PROJECTION", 200.0, 110.0, 5.0),
            run("Ø30 H7", 300.0, 300.0, 5.0),
        ];
        let loose = loose_fields(&runs, None, None, &words);
        assert_eq!(loose.len(), 2);
        assert_eq!(loose[0].kind, TitleFieldKind::GeneralTolerance);
        assert!((loose[0].confidence - CONFIDENCE_LOOSE).abs() < 1e-9);
        let block = TitleBlock {
            region: Rect::new(480.0, 520.0, 300.0, 60.0),
            confidence: 0.9,
            fields: vec![loose[0].clone()],
        };
        let loose = loose_fields(&runs, Some(block.region), Some(&block), &words);
        assert_eq!(loose.len(), 1);
        assert_eq!(loose[0].kind, TitleFieldKind::Projection);
    }
}
