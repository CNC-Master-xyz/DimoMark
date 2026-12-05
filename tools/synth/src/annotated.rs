//! A.3: synthetic sheets with feature control frames, basic dimensions, datum feature labels,
//! a note list and flag notes, with known truth.
//!
//! [`generate_annotated`] writes a document of two sheets from a seed:
//!
//! - Sheet 1: feature control frames (single, composite, multi-segment, one turned by 90
//!   degrees, one hanging below a dimension text, in some seeds one whose symbol is drawn as
//!   lines), basic dimensions in tight boxes, a datum feature label, plain dimension texts, a
//!   note list in which one number stands in a flag, and that flag next to a dimension.
//! - Sheet 2: one more frame and basic dimension, a flag of a note of sheet 1 that stands
//!   alone, and a flag without a note.
//!
//! The truth holds every frame as the data model stores it (`GeometricFrame`), so a reader is
//! compared with what was drawn and not with a text form.
//!
//! The symbols are written as single byte codes of the standard font with a `ToUnicode` map to
//! their Unicode characters. A viewer shows a stand-in glyph; text extraction gives the
//! symbol. This models a drawing whose symbols are text, not one whose symbols are line work.
//!
//! This generator is separate from [`generate_with`](crate::generate_with): the output of
//! that function for a seed does not change.

use std::fmt::Write as _;

use dimo_core::geometric::{
    DatumModifier, DatumReference, FrameKind, FrameSegment, GeometricFrame, GeometricSymbol,
    ToleranceModifier, ZoneShape,
};
use dimo_core::geometry::{OrientedBox, Point, Size};
use rust_decimal::Decimal;

use super::{Rng, SHEET_HEIGHT, SHEET_WIDTH, line, pdf_y, r2, stream};

/// Prefix of the names of annotated drawings.
pub const ANNOTATED_PREFIX: &str = "synth_annotated_";

/// Text size in frames and notes.
const SMALL: f64 = 8.0;
/// Text size of dimensions.
const MAIN: f64 = 10.0;
/// Height of a frame cell.
const CELL: f64 = 14.0;
/// Space left and right of a cell text.
const PAD: f64 = 3.5;

const OSLASH: char = '\u{00D8}';
const PLUS_MINUS: char = '\u{00B1}';
const CIRCLED_M: char = '\u{24C2}';
const CIRCLED_L: char = '\u{24C1}';

/// Which datums a symbol takes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Datums {
    Never,
    Maybe,
    Always,
}

/// Symbol, its Unicode character, its datums and whether a diameter zone is drawn with it.
const SYMBOLS: [(GeometricSymbol, char, Datums, bool); 14] = [
    (
        GeometricSymbol::Straightness,
        '\u{23E4}',
        Datums::Never,
        true,
    ),
    (GeometricSymbol::Flatness, '\u{23E5}', Datums::Never, false),
    (
        GeometricSymbol::Circularity,
        '\u{25CB}',
        Datums::Never,
        false,
    ),
    (
        GeometricSymbol::Cylindricity,
        '\u{232D}',
        Datums::Never,
        false,
    ),
    (
        GeometricSymbol::ProfileLine,
        '\u{2312}',
        Datums::Maybe,
        false,
    ),
    (
        GeometricSymbol::ProfileSurface,
        '\u{2313}',
        Datums::Maybe,
        false,
    ),
    (
        GeometricSymbol::Parallelism,
        '\u{2225}',
        Datums::Always,
        true,
    ),
    (
        GeometricSymbol::Perpendicularity,
        '\u{27C2}',
        Datums::Always,
        true,
    ),
    (
        GeometricSymbol::Angularity,
        '\u{2220}',
        Datums::Always,
        false,
    ),
    (GeometricSymbol::Position, '\u{2316}', Datums::Always, true),
    (
        GeometricSymbol::Concentricity,
        '\u{25CE}',
        Datums::Always,
        true,
    ),
    (GeometricSymbol::Symmetry, '\u{232F}', Datums::Always, false),
    (
        GeometricSymbol::CircularRunout,
        '\u{2197}',
        Datums::Always,
        false,
    ),
    (
        GeometricSymbol::TotalRunout,
        '\u{2330}',
        Datums::Always,
        false,
    ),
];
/// Position among [`SYMBOLS`] of the position symbol.
const POSITION: usize = 9;

const TOLERANCES: [&str; 8] = ["0.01", "0.02", "0.05", "0.08", "0.1", "0.2", "0.25", "0.5"];
const DIMENSIONS: [&str; 6] = [
    "4X \u{00D8}6.6",
    "\u{00D8}20 H7",
    "2X M8",
    "\u{00D8}12 \u{00B1}0.05",
    "35 \u{00B1}0.1",
    "R5",
];
const BASICS: [&str; 6] = ["25.4", "40", "\u{00D8}60", "12.5", "100", "R20"];
const NOTES: [&str; 6] = [
    "ALL DIMENSIONS IN MILLIMETRES",
    "REMOVE ALL BURRS",
    "HARDEN TO 58 HRC",
    "SURFACES MARKED TO BE GROUND",
    "PART TO BE CLEAN AND FREE OF OIL",
    "MARK PART NUMBER ON THIS FACE",
];

/// A frame of the truth.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameTruth {
    /// The frame on the sheet, in its reading direction.
    pub region: OrientedBox,
    /// The frame as the data model stores it.
    pub frame: GeometricFrame,
    /// True if the symbol is drawn as lines and not written as text. A reader without a symbol
    /// classifier cannot read such a frame.
    pub drawn_symbol: bool,
    /// The dimension text the frame hangs below, if any.
    pub attached_to: Option<String>,
}

/// A note of the truth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteTruth {
    /// The number in the list.
    pub number: u32,
    /// The text without the number.
    pub text: String,
    /// True if the number stands in a flag.
    pub flagged: bool,
}

/// A flag mark of the truth that is not the number of a note in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagTruth {
    /// The number in the flag.
    pub number: u32,
    /// The dimension text the flag stands next to, if any.
    pub attached_to: Option<String>,
    /// Zero based sheet of the note the flag means; `None` if the document has no such note.
    pub note_sheet: Option<usize>,
}

/// The truth of one sheet.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AnnotatedSheet {
    /// Feature control frames.
    pub frames: Vec<FrameTruth>,
    /// Basic dimensions: text and box.
    pub basic_dimensions: Vec<(String, OrientedBox)>,
    /// Letters of the datum feature labels.
    pub datum_features: Vec<String>,
    /// The note list, top to bottom.
    pub notes: Vec<NoteTruth>,
    /// Flag marks outside the note list.
    pub flags: Vec<FlagTruth>,
    /// Plain dimension texts: no annotation may be made of them.
    pub dimensions: Vec<String>,
}

/// A generated document with annotations and its truth.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnotatedDrawing {
    /// `synth_annotated_<seed>`.
    pub name: String,
    /// The PDF, two sheets.
    pub pdf: Vec<u8>,
    /// The truth per sheet.
    pub sheets: Vec<AnnotatedSheet>,
    /// The truth as JSON (format version 1), ending with a line break.
    pub truth_json: String,
}

/// Where something is drawn: the top left corner of its own frame of reference on the sheet,
/// and whether that frame is turned by 90 degrees counterclockwise (read bottom to top).
#[derive(Clone, Copy)]
struct At {
    x: f64,
    y: f64,
    rotated: bool,
}

impl At {
    fn upright(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            rotated: false,
        }
    }

    /// Local `u` (along the reading direction) and `v` (down) on the sheet.
    fn sheet(self, u: f64, v: f64) -> (f64, f64) {
        if self.rotated {
            (r2(self.x + v), r2(self.y - u))
        } else {
            (r2(self.x + u), r2(self.y + v))
        }
    }

    fn region(self, width: f64, height: f64) -> OrientedBox {
        let (x, y) = self.sheet(width / 2.0, height / 2.0);
        OrientedBox {
            center: Point { x, y },
            size: Size {
                width: r2(width),
                height: r2(height),
            },
            angle: if self.rotated { 90.0 } else { 0.0 },
        }
    }
}

fn seg(out: &mut String, at: At, from: (f64, f64), to: (f64, f64)) {
    let (x0, y0) = at.sheet(from.0, from.1);
    let (x1, y1) = at.sheet(to.0, to.1);
    line(out, x0, y0, x1, y1);
}

/// The outline of a rectangle in local coordinates.
fn rect(out: &mut String, at: At, u: (f64, f64), v: (f64, f64)) {
    seg(out, at, (u.0, v.0), (u.1, v.0));
    seg(out, at, (u.1, v.0), (u.1, v.1));
    seg(out, at, (u.1, v.1), (u.0, v.1));
    seg(out, at, (u.0, v.1), (u.0, v.0));
}

/// Single byte code of a character (see the module docs).
fn code(c: char) -> u8 {
    if let Some(index) = SYMBOLS.iter().position(|s| s.1 == c) {
        // 14 symbols from 0x90.
        #[allow(clippy::cast_possible_truncation)]
        return 0x90 + index as u8;
    }
    match c {
        '\u{2212}' => 0x80,
        OSLASH => 0x81,
        PLUS_MINUS => 0x82,
        CIRCLED_M => 0xA0,
        CIRCLED_L => 0xA1,
        c if c.is_ascii() => c as u8,
        other => unreachable!("character {other:?} has no code in the generator"),
    }
}

/// Advance width in 1/1000 em, close enough to lay out cells. Symbols are drawn with the
/// glyph of `O`.
fn width(c: char) -> f64 {
    match c {
        ' ' | '.' | ',' | ':' | 'I' => 278.0,
        '-' => 333.0,
        PLUS_MINUS => 584.0,
        '0'..='9' => 556.0,
        'M' => 833.0,
        'W' => 944.0,
        c if c.is_ascii_uppercase() => 722.0,
        c if c.is_ascii() => 556.0,
        _ => 778.0,
    }
}

fn text_width(s: &str, size: f64) -> f64 {
    s.chars().map(|c| width(c) * size / 1000.0).sum()
}

/// Writes `text` with its left end at local `u` and its baseline at local `v`.
fn put(out: &mut String, at: At, text: &str, u: f64, v: f64, size: f64) {
    let hex: String = text.chars().fold(String::new(), |mut hex, c| {
        let _ = write!(hex, "{:02X}", code(c));
        hex
    });
    let (x, y) = at.sheet(u, v);
    if at.rotated {
        let _ = writeln!(
            out,
            "BT /F1 {size:.1} Tf 0 1 -1 0 {x:.2} {:.2} Tm <{hex}> Tj ET",
            pdf_y(y)
        );
    } else {
        let _ = writeln!(
            out,
            "BT /F1 {size:.1} Tf {x:.2} {:.2} Td <{hex}> Tj ET",
            pdf_y(y)
        );
    }
}

fn pick<T: Copy>(rng: &mut Rng, items: &[T]) -> T {
    // The lists have a handful of entries.
    #[allow(clippy::cast_possible_truncation)]
    let last = items.len() as u32 - 1;
    items[rng.range(0, last) as usize]
}

fn chance(rng: &mut Rng, one_in: u32) -> bool {
    rng.range(1, one_in) == 1
}

fn decimal(text: &str) -> Decimal {
    // The tolerance list holds plain decimals.
    text.parse().unwrap_or_default()
}

/// A random segment with the symbol at `symbol` of [`SYMBOLS`] and `datums` datum references.
fn segment(rng: &mut Rng, symbol: usize, datums: usize, tolerance: &str) -> FrameSegment {
    let (which, _, _, diameter) = SYMBOLS[symbol];
    let mut segment = FrameSegment::new(which, Some(decimal(tolerance)));
    if diameter && datums > 0 && chance(rng, 2) {
        segment.zone_shape = ZoneShape::Diameter;
    }
    if symbol == POSITION && chance(rng, 2) {
        segment.modifiers.push(if chance(rng, 4) {
            ToleranceModifier::LeastMaterial
        } else {
            ToleranceModifier::MaximumMaterial
        });
    }
    let mut labels = ["A", "B", "C"].into_iter().take(datums).map(|label| {
        let modifiers = if symbol == POSITION && label != "A" && chance(rng, 4) {
            vec![DatumModifier::MaximumMaterial]
        } else {
            Vec::new()
        };
        DatumReference {
            label: label.to_owned(),
            modifiers,
        }
    });
    segment.primary = labels.next();
    segment.secondary = labels.next();
    segment.tertiary = labels.next();
    segment
}

fn datum_count(rng: &mut Rng, symbol: usize) -> usize {
    match SYMBOLS[symbol].2 {
        Datums::Never => 0,
        Datums::Maybe => rng.range(0, 2) as usize,
        Datums::Always if symbol == POSITION => rng.range(1, 3) as usize,
        Datums::Always => rng.range(1, 2) as usize,
    }
}

fn symbol_index(rng: &mut Rng) -> usize {
    rng.range(0, 13) as usize
}

fn single(rng: &mut Rng) -> GeometricFrame {
    let symbol = symbol_index(rng);
    let datums = datum_count(rng, symbol);
    let tolerance = pick(rng, &TOLERANCES);
    GeometricFrame {
        kind: FrameKind::Single,
        segments: vec![segment(rng, symbol, datums, tolerance)],
    }
}

/// A composite position or profile frame: the lower segment is tighter and names fewer datums.
fn composite(rng: &mut Rng) -> GeometricFrame {
    let symbol = if chance(rng, 3) { 5 } else { POSITION };
    let upper = rng.range(4, 7) as usize;
    let lower = rng.range(0, 3) as usize;
    let datums = rng.range(2, 3) as usize;
    GeometricFrame {
        kind: FrameKind::Composite,
        segments: vec![
            segment(rng, symbol, datums, TOLERANCES[upper]),
            segment(rng, symbol, datums - 1, TOLERANCES[lower]),
        ],
    }
}

/// Two complete segments below each other, each with its own symbol.
fn multi_segment(rng: &mut Rng) -> GeometricFrame {
    let lower = pick(rng, &[6_usize, 7, 1]);
    let lower_datums = datum_count(rng, lower);
    let (wide, tight) = (pick(rng, &TOLERANCES[3..]), pick(rng, &TOLERANCES[..3]));
    GeometricFrame {
        kind: FrameKind::MultiSegment,
        segments: vec![
            segment(rng, POSITION, 2, wide),
            segment(rng, lower, lower_datums, tight),
        ],
    }
}

fn symbol_char(symbol: GeometricSymbol) -> char {
    SYMBOLS.iter().find(|s| s.0 == symbol).map_or('?', |s| s.1)
}

/// The texts of the cells of a segment after the symbol cell, as a drawing prints them.
/// `spaced` puts a space in front of the modifiers.
fn cell_texts(segment: &FrameSegment, spaced: bool) -> Vec<String> {
    let gap = if spaced { " " } else { "" };
    let mut tolerance = String::new();
    if segment.zone_shape == ZoneShape::Diameter {
        tolerance.push(OSLASH);
    }
    if let Some(value) = segment.tolerance {
        let _ = write!(tolerance, "{value}");
    }
    for modifier in &segment.modifiers {
        let c = match modifier {
            ToleranceModifier::LeastMaterial => CIRCLED_L,
            _ => CIRCLED_M,
        };
        let _ = write!(tolerance, "{gap}{c}");
    }
    let mut cells = vec![tolerance];
    for datum in [&segment.primary, &segment.secondary, &segment.tertiary]
        .into_iter()
        .flatten()
    {
        let mut text = datum.label.clone();
        if !datum.modifiers.is_empty() {
            let _ = write!(text, "{gap}{CIRCLED_M}");
        }
        cells.push(text);
    }
    cells
}

/// How the symbol cell of a frame is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SymbolCell {
    Text,
    Drawn,
}

/// Draws a frame with its top left corner at `at` and returns its region.
fn draw_frame(
    out: &mut String,
    at: At,
    frame: &GeometricFrame,
    symbol_cell: SymbolCell,
    spaced: bool,
) -> OrientedBox {
    let baseline = |row: f64| row * CELL + 10.5;
    let symbol_text = |out: &mut String, symbol: GeometricSymbol, v: f64| {
        if symbol_cell == SymbolCell::Text {
            let text = symbol_char(symbol).to_string();
            let u = (CELL - text_width(&text, SMALL)) / 2.0;
            put(out, at, &text, u, v, SMALL);
        } else {
            // A cross of two strokes stands for any drawn symbol.
            seg(out, at, (4.0, v - 3.5), (10.0, v - 3.5));
            seg(out, at, (7.0, v - 6.5), (7.0, v - 0.5));
        }
    };
    let rows: Vec<Vec<String>> = frame
        .segments
        .iter()
        .map(|s| cell_texts(s, spaced))
        .collect();
    let composite = frame.kind == FrameKind::Composite;
    // Column widths: shared by all rows of a composite frame, own per row otherwise.
    let widths = |row: &[String]| -> Vec<f64> {
        row.iter()
            .map(|text| r2(text_width(text, SMALL) + 2.0 * PAD))
            .collect()
    };
    let shared: Vec<f64> = if composite {
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        (0..columns)
            .map(|c| {
                rows.iter()
                    .filter_map(|row| row.get(c))
                    .map(|text| r2(text_width(text, SMALL) + 2.0 * PAD))
                    .fold(0.0, f64::max)
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut total: f64 = 0.0;
    #[allow(clippy::cast_precision_loss)]
    for (index, row) in rows.iter().enumerate() {
        let top = index as f64 * CELL;
        let own = widths(row);
        let columns: &[f64] = if composite {
            &shared[..row.len()]
        } else {
            &own
        };
        let mut u = CELL;
        // The cells right of the symbol cell.
        for (text, w) in row.iter().zip(columns) {
            rect(out, at, (u, u + w), (top, top + CELL));
            put(out, at, text, u + PAD, baseline(index as f64), SMALL);
            u += w;
        }
        total = total.max(u);
        if !composite {
            rect(out, at, (0.0, CELL), (top, top + CELL));
            symbol_text(out, frame.segments[index].symbol, baseline(index as f64));
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let height = rows.len() as f64 * CELL;
    if composite {
        // One symbol cell as high as all rows.
        rect(out, at, (0.0, CELL), (0.0, height));
        symbol_text(out, frame.segments[0].symbol, height / 2.0 + 3.5);
    }
    at.region(total, height)
}

/// A tight box around `text` with the top left corner of the text at `x`, `y`.
fn boxed(out: &mut String, text: &str, x: f64, y: f64) -> OrientedBox {
    let at = At::upright(x - 2.0, y - 2.0);
    let width = r2(text_width(text, MAIN) + 4.0);
    rect(out, at, (0.0, width), (0.0, 14.0));
    put(out, at, text, 2.0, 10.0, MAIN);
    at.region(width, 14.0)
}

/// A triangle around a number whose text of `size` has its top left corner at `x`, `y`.
fn flag(out: &mut String, number: u32, x: f64, y: f64, size: f64) {
    let text = number.to_string();
    let at = At::upright(x, y);
    put(out, at, &text, 0.0, 0.8 * size, size);
    let middle = text_width(&text, size) / 2.0;
    let corners = [
        (middle - size, 1.2 * size),
        (middle + size, 1.2 * size),
        (middle, -0.8 * size),
    ];
    for i in 0..3 {
        seg(out, at, corners[i], corners[(i + 1) % 3]);
    }
}

/// Draws the note list and returns the number that stands in a flag.
fn note_list(out: &mut String, rng: &mut Rng, truth: &mut AnnotatedSheet) -> u32 {
    let count = rng.range(3, 4);
    let flagged = rng.range(1, count);
    let first = rng.range(0, 5) as usize;
    let at = At::upright(60.0, 420.0);
    put(out, at, "NOTES:", 0.0, 6.4, SMALL);
    for number in 1..=count {
        let text = NOTES[(first + number as usize) % NOTES.len()];
        let top = 420.0 + f64::from(number) * 18.0;
        if number == flagged {
            flag(out, number, 62.0, top, SMALL);
            put(out, At::upright(80.0, top), text, 0.0, 6.4, SMALL);
        } else {
            let line = format!("{number}. {text}");
            put(out, At::upright(60.0, top), &line, 0.0, 6.4, SMALL);
        }
        truth.notes.push(NoteTruth {
            number,
            text: text.to_owned(),
            flagged: number == flagged,
        });
    }
    flagged
}

fn first_sheet(rng: &mut Rng, seed: u64) -> (String, AnnotatedSheet) {
    let mut out = String::new();
    let mut truth = AnnotatedSheet::default();
    let slot = |index: usize| {
        #[allow(clippy::cast_precision_loss)]
        let (column, row) = ((index % 3) as f64, (index / 3) as f64);
        At::upright(60.0 + column * 250.0, 70.0 + row * 90.0)
    };
    let mut add = |out: &mut String,
                   rng: &mut Rng,
                   at: At,
                   frame: GeometricFrame,
                   cell: SymbolCell,
                   attached_to: Option<String>| {
        let spaced = chance(rng, 2);
        let region = draw_frame(out, at, &frame, cell, spaced);
        truth.frames.push(FrameTruth {
            region,
            frame,
            drawn_symbol: cell == SymbolCell::Drawn,
            attached_to,
        });
    };

    // A frame below a dimension text.
    let carrier = pick(rng, &DIMENSIONS[..3]);
    let at = slot(0);
    put(&mut out, at, carrier, 2.0, -3.0, SMALL);
    let frame = single(rng);
    add(
        &mut out,
        rng,
        at,
        frame,
        SymbolCell::Text,
        Some(carrier.to_owned()),
    );
    let frame = composite(rng);
    add(&mut out, rng, slot(1), frame, SymbolCell::Text, None);
    let frame = multi_segment(rng);
    add(&mut out, rng, slot(2), frame, SymbolCell::Text, None);
    for index in 3..6 {
        let frame = single(rng);
        add(&mut out, rng, slot(index), frame, SymbolCell::Text, None);
    }
    if seed.is_multiple_of(3) {
        let frame = single(rng);
        add(&mut out, rng, slot(6), frame, SymbolCell::Drawn, None);
    }
    if chance(rng, 2) {
        let frame = single(rng);
        add(&mut out, rng, slot(7), frame, SymbolCell::Text, None);
    }
    // A frame turned by 90 degrees at the right edge.
    let turned = At {
        x: 770.0,
        y: 300.0,
        rotated: true,
    };
    let frame = single(rng);
    add(&mut out, rng, turned, frame, SymbolCell::Text, None);

    // Basic dimensions, a datum feature label and plain dimensions.
    let first = rng.range(0, 5) as usize;
    for (index, x) in [60.0, 200.0, 340.0].into_iter().enumerate() {
        let text = BASICS[(first + index) % BASICS.len()];
        let region = boxed(&mut out, text, x, 342.0);
        truth.basic_dimensions.push((text.to_owned(), region));
    }
    let letter = pick(rng, &["A", "B", "C"]);
    boxed(&mut out, letter, 480.0, 342.0);
    truth.datum_features.push(letter.to_owned());
    let plain = pick(rng, &DIMENSIONS[3..]);
    put(&mut out, At::upright(540.0, 342.0), plain, 0.0, 8.0, MAIN);
    truth.dimensions.push(plain.to_owned());
    truth.dimensions.push(carrier.to_owned());

    let flagged = note_list(&mut out, rng, &mut truth);
    // The flag next to a dimension.
    let marked = pick(rng, &DIMENSIONS[3..5]);
    flag(&mut out, flagged, 640.0, 342.0, MAIN);
    put(&mut out, At::upright(662.0, 342.0), marked, 0.0, 8.0, MAIN);
    truth.dimensions.push(marked.to_owned());
    truth.flags.push(FlagTruth {
        number: flagged,
        attached_to: Some(marked.to_owned()),
        note_sheet: Some(0),
    });
    (out, truth)
}

/// The second sheet. `alone` is the number of a note of sheet 1 whose flag stands alone here;
/// `missing` is a flag number without a note.
fn second_sheet(rng: &mut Rng, alone: u32, missing: u32) -> (String, AnnotatedSheet) {
    let mut out = String::new();
    let mut truth = AnnotatedSheet::default();
    let frame = single(rng);
    let spaced = chance(rng, 2);
    let region = draw_frame(
        &mut out,
        At::upright(60.0, 70.0),
        &frame,
        SymbolCell::Text,
        spaced,
    );
    truth.frames.push(FrameTruth {
        region,
        frame,
        drawn_symbol: false,
        attached_to: None,
    });
    let text = pick(rng, &BASICS);
    let region = boxed(&mut out, text, 60.0, 342.0);
    truth.basic_dimensions.push((text.to_owned(), region));
    flag(&mut out, alone, 300.0, 200.0, MAIN);
    truth.flags.push(FlagTruth {
        number: alone,
        attached_to: None,
        note_sheet: Some(0),
    });
    flag(&mut out, missing, 420.0, 200.0, MAIN);
    truth.flags.push(FlagTruth {
        number: missing,
        attached_to: None,
        note_sheet: None,
    });
    (out, truth)
}

fn to_unicode() -> String {
    let mut map = String::from(
        "/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
/CMapName /Adobe-Identity-UCS def
/CMapType 2 def
1 begincodespacerange
<00> <FF>
endcodespacerange
1 beginbfrange
<20> <7E> <0020>
endbfrange
",
    );
    let mut entries: Vec<(u8, u32)> = vec![
        (0x80, 0x2212),
        (0x81, OSLASH as u32),
        (0x82, PLUS_MINUS as u32),
        (0xA0, CIRCLED_M as u32),
        (0xA1, CIRCLED_L as u32),
    ];
    entries.extend(SYMBOLS.iter().map(|s| (code(s.1), s.1 as u32)));
    entries.sort_unstable();
    let _ = writeln!(map, "{} beginbfchar", entries.len());
    for (code, unicode) in entries {
        let _ = writeln!(map, "<{code:02X}> <{unicode:04X}>");
    }
    map.push_str(
        "endbfchar
endcmap
CMapName currentdict /CMap defineresource pop
end
end
",
    );
    map
}

/// Assembles the PDF by hand: no compression, no Info, no ID, no dates.
fn write_pdf(pages: &[String]) -> Vec<u8> {
    let font = 3 + 2 * pages.len();
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 3 + 2 * i))
        .collect();
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
    ];
    for (i, content) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {SHEET_WIDTH} {SHEET_HEIGHT}] /Resources << /Font << /F1 {font} 0 R >> >> /Contents {} 0 R >>",
            4 + 2 * i
        ));
        objects.push(stream(content));
    }
    // Symbols and circled letters are drawn with the glyph of `O`.
    let stand_in = |count: usize| vec!["/O"; count].join(" ");
    objects.push(format!(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding /Differences [128 /minus /Oslash /plusminus 144 {} 160 {}] >> /ToUnicode {} 0 R >>",
        stand_in(SYMBOLS.len()),
        stand_in(2),
        font + 1
    ));
    objects.push(stream(&to_unicode()));

    let mut pdf = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = pdf.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(table, "{offset:010} 00000 n ");
    }
    let _ = write!(
        table,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );
    pdf.extend_from_slice(table.as_bytes());
    pdf
}

fn region_json(region: &OrientedBox) -> serde_json::Value {
    serde_json::json!({
        "center": { "x": region.center.x, "y": region.center.y },
        "size": { "width": region.size.width, "height": region.size.height },
        "angle": region.angle,
    })
}

fn truth_json(seed: u64, sheets: &[AnnotatedSheet]) -> String {
    let sheets: Vec<serde_json::Value> = sheets
        .iter()
        .enumerate()
        .map(|(index, sheet)| {
            serde_json::json!({
                "index": index,
                "frames": sheet.frames.iter().map(|f| serde_json::json!({
                    "region": region_json(&f.region),
                    "frame": serde_json::to_value(&f.frame).unwrap_or_default(),
                    "drawn_symbol": f.drawn_symbol,
                    "attached_to": f.attached_to,
                })).collect::<Vec<_>>(),
                "basic_dimensions": sheet.basic_dimensions.iter().map(|(text, region)| {
                    serde_json::json!({ "text": text, "region": region_json(region) })
                }).collect::<Vec<_>>(),
                "datum_features": sheet.datum_features,
                "notes": sheet.notes.iter().map(|n| serde_json::json!({
                    "number": n.number,
                    "text": n.text,
                    "flagged": n.flagged,
                })).collect::<Vec<_>>(),
                "flags": sheet.flags.iter().map(|f| serde_json::json!({
                    "number": f.number,
                    "attached_to": f.attached_to,
                    "note_sheet": f.note_sheet,
                })).collect::<Vec<_>>(),
                "dimensions": sheet.dimensions,
            })
        })
        .collect();
    let json = serde_json::json!({
        "format_version": 1,
        "generator": "dimo-synth annotated",
        "seed": seed,
        "sheets": sheets,
    });
    let mut text = serde_json::to_string_pretty(&json).unwrap_or_default();
    text.push('\n');
    text
}

/// Generates the annotated document of `seed`. The same seed and tool version always give
/// byte identical files.
pub fn generate_annotated(seed: u64) -> AnnotatedDrawing {
    // Another stream than the dimension generator of the same seed.
    let mut rng = Rng(seed ^ 0xA3A3_5EED_0000_0003);
    let (first, first_truth) = first_sheet(&mut rng, seed);
    // A plain numbered note of sheet 1 for the flag that stands alone on sheet 2.
    let alone = first_truth
        .notes
        .iter()
        .find(|n| !n.flagged)
        .map_or(1, |n| n.number);
    let (second, second_truth) = second_sheet(&mut rng, alone, 9);
    let sheets = vec![first_truth, second_truth];
    AnnotatedDrawing {
        name: format!("{ANNOTATED_PREFIX}{seed}"),
        pdf: write_pdf(&[first, second]),
        truth_json: truth_json(seed, &sheets),
        sheets,
    }
}
