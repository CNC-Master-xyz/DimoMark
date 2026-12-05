//! Feature control frames as text (spec 08 stages 4 and 6, FR-REC-06, FR-CHR-03).
//!
//! [`parse_frame`] reads a frame written on one line into the stored form
//! [`GeometricFrame`]; [`parse_frame_cells`] reads the cell texts found inside a drawn frame;
//! [`frame_to_canonical`] prints a frame back. Parsing the canonical text gives back an equal
//! frame (property tests).
//!
//! # Text form
//!
//! ```text
//! frame      = segment { (";" | line break) segment }
//! segment    = [symbol] tolerance { datum }          cells divided by "|" or by spaces
//! symbol     = a symbol character (⌖ ⏥ ⟂ ...) or a word (POS, FLAT, PERP, ...)
//! tolerance  = [zone] (value | "?") { modifier | extra }
//! zone       = "Ø" | "⌀" | "ø" | "DIA" | "SØ" | "S⌀"
//! modifier   = Ⓜ Ⓛ Ⓢ Ⓡ Ⓟ Ⓕ Ⓣ Ⓤ | "(M)" ... "(U)" | MMC | LMC | RFS | ST | CF | CZ | SZ
//! extra      = any other text without spaces, such as the height after Ⓟ, "ACS" or "/100"
//! datum      = letters ["-" letters] { Ⓜ | Ⓛ | Ⓢ | "(M)" | "(L)" | "(S)" | MMC | LMC | RFS | ▷ }
//! ```
//!
//! Examples: `⌖|Ø0.05 Ⓜ|A|B Ⓜ|C`, the same typed without the special characters as
//! `POS DIA 0.05 (M) A B(M) C`, a composite frame `⌖|Ø0.5|A|B ; Ø0.1|A`, a multi-segment frame
//! `⌖|0.2|A ; ⟂|0.05|A`.
//!
//! - With `|` the cells are what is between the bars; bars around the whole segment are
//!   allowed. Without any `|` the words are sorted into cells: the first word that looks like
//!   a datum (one or two capital letters, or two such groups joined by `-`) starts the datum
//!   cells. Use `|` when a tolerance cell holds such a word.
//! - The first segment needs a symbol. A later segment with its own symbol makes a
//!   multi-segment frame, a later segment without one shares the symbol above it and makes a
//!   composite frame (FR-CHR-03). Mixing both is an error.
//! - `?` stands for a tolerance value that could not be read.
//! - Values accept a decimal point or comma and a missing leading zero.
//!
//! Symbols of fonts that use private code points or letters for them are translated before
//! parsing, by the caller, from mapping data files (FR-REC-12; `dimo-detect` reads
//! `data/symbols`). This module knows the Unicode characters and the words listed in
//! [`SYMBOL_WORDS`] only.

use std::fmt::Write as _;

use dimo_core::geometric::{
    DatumModifier, DatumReference, FrameKind, FrameSegment, GeometricFrame, GeometricSymbol,
    ToleranceModifier, ZoneShape,
};
use rust_decimal::Decimal;

use crate::error::ParseError;

/// Divides the cells of a segment.
pub const CELL_SEPARATOR: char = '|';
/// Divides the segments of a frame on one line. A line break does the same.
pub const SEGMENT_SEPARATOR: char = ';';

/// Every geometric characteristic symbol with its Unicode character, in the order of
/// [`GeometricSymbol`]. The first character of an entry is the canonical one.
pub const SYMBOL_CHARS: &[(GeometricSymbol, &[char])] = &[
    (GeometricSymbol::Straightness, &['\u{23E4}']),
    (GeometricSymbol::Flatness, &['\u{23E5}', '\u{25B1}']),
    (GeometricSymbol::Circularity, &['\u{25CB}', '\u{25EF}']),
    (GeometricSymbol::Cylindricity, &['\u{232D}']),
    (GeometricSymbol::ProfileLine, &['\u{2312}']),
    (GeometricSymbol::ProfileSurface, &['\u{2313}']),
    (GeometricSymbol::Parallelism, &['\u{2225}', '\u{2AFD}']),
    (GeometricSymbol::Perpendicularity, &['\u{27C2}', '\u{22A5}']),
    (GeometricSymbol::Angularity, &['\u{2220}']),
    (GeometricSymbol::Position, &['\u{2316}']),
    (GeometricSymbol::Concentricity, &['\u{25CE}']),
    (GeometricSymbol::Symmetry, &['\u{232F}']),
    (GeometricSymbol::CircularRunout, &['\u{2197}']),
    (GeometricSymbol::TotalRunout, &['\u{2330}']),
];

/// Words that stand for a symbol when the character cannot be typed. Matched without regard
/// to case, as whole words.
pub const SYMBOL_WORDS: &[(GeometricSymbol, &[&str])] = &[
    (GeometricSymbol::Straightness, &["STRAIGHTNESS", "STR"]),
    (GeometricSymbol::Flatness, &["FLATNESS", "FLAT"]),
    (
        GeometricSymbol::Circularity,
        &["CIRCULARITY", "ROUNDNESS", "CIRC"],
    ),
    (GeometricSymbol::Cylindricity, &["CYLINDRICITY", "CYL"]),
    (
        GeometricSymbol::ProfileLine,
        &["PROFILE OF A LINE", "LINE PROFILE", "PROFILE LINE"],
    ),
    (
        GeometricSymbol::ProfileSurface,
        &["PROFILE OF A SURFACE", "SURFACE PROFILE", "PROFILE SURFACE"],
    ),
    (GeometricSymbol::Parallelism, &["PARALLELISM", "PAR", "//"]),
    (
        GeometricSymbol::Perpendicularity,
        &["PERPENDICULARITY", "PERP"],
    ),
    (GeometricSymbol::Angularity, &["ANGULARITY", "ANG"]),
    (GeometricSymbol::Position, &["POSITION", "POS"]),
    (
        GeometricSymbol::Concentricity,
        &["CONCENTRICITY", "COAXIALITY", "CONC", "COAX"],
    ),
    (GeometricSymbol::Symmetry, &["SYMMETRY", "SYM"]),
    (
        GeometricSymbol::CircularRunout,
        &["CIRCULAR RUNOUT", "CIRCULAR RUN-OUT", "RUNOUT", "RUN-OUT"],
    ),
    (
        GeometricSymbol::TotalRunout,
        &["TOTAL RUNOUT", "TOTAL RUN-OUT"],
    ),
];

/// Tolerance modifiers: the letter of the circled character and the `(X)` form, the canonical
/// text, and the words that also stand for it.
const TOLERANCE_MODIFIERS: &[(ToleranceModifier, Option<char>, &str, &[&str])] = &[
    (
        ToleranceModifier::MaximumMaterial,
        Some('M'),
        "\u{24C2}",
        &["MMC"],
    ),
    (
        ToleranceModifier::LeastMaterial,
        Some('L'),
        "\u{24C1}",
        &["LMC"],
    ),
    (
        ToleranceModifier::RegardlessOfFeatureSize,
        Some('S'),
        "\u{24C8}",
        &["RFS"],
    ),
    (ToleranceModifier::Reciprocity, Some('R'), "\u{24C7}", &[]),
    (ToleranceModifier::ProjectedZone, Some('P'), "\u{24C5}", &[]),
    (ToleranceModifier::FreeState, Some('F'), "\u{24BB}", &[]),
    (ToleranceModifier::TangentPlane, Some('T'), "\u{24C9}", &[]),
    (
        ToleranceModifier::UnequallyDisposed,
        Some('U'),
        "\u{24CA}",
        &[],
    ),
    (ToleranceModifier::Statistical, None, "ST", &["<ST>", "ST"]),
    (
        ToleranceModifier::ContinuousFeature,
        None,
        "CF",
        &["<CF>", "CF"],
    ),
    (ToleranceModifier::CommonZone, None, "CZ", &["CZ"]),
    (ToleranceModifier::SeparateZones, None, "SZ", &["SZ"]),
];

/// Datum modifiers, like [`TOLERANCE_MODIFIERS`].
const DATUM_MODIFIERS: &[(DatumModifier, Option<char>, &str, &[&str])] = &[
    (
        DatumModifier::MaximumMaterial,
        Some('M'),
        "\u{24C2}",
        &["MMC"],
    ),
    (
        DatumModifier::LeastMaterial,
        Some('L'),
        "\u{24C1}",
        &["LMC"],
    ),
    (
        DatumModifier::RegardlessOfFeatureSize,
        Some('S'),
        "\u{24C8}",
        &["RFS"],
    ),
    (DatumModifier::Translation, None, "\u{25B7}", &["(>)"]),
];

/// Words that are never a datum when a segment is written without `|`.
const NOT_A_DATUM: &[&str] = &[
    "MMC", "LMC", "RFS", "ST", "CF", "CZ", "SZ", "ACS", "ALS", "NC", "LE", "UF", "DIA", "MAX",
    "MIN", "REF",
];

const DIAMETER_SIGNS: &[char] = &['Ø', '⌀', 'ø'];

/// The canonical Unicode character of a symbol.
pub fn symbol_char(symbol: GeometricSymbol) -> char {
    SYMBOL_CHARS
        .iter()
        .find(|(s, _)| *s == symbol)
        .and_then(|(_, chars)| chars.first().copied())
        // Every symbol has an entry (test `every_symbol_has_a_character`).
        .unwrap_or('?')
}

/// The symbol a character stands for, if it is one of [`SYMBOL_CHARS`].
pub fn symbol_of_char(ch: char) -> Option<GeometricSymbol> {
    SYMBOL_CHARS
        .iter()
        .find(|(_, chars)| chars.contains(&ch))
        .map(|(s, _)| *s)
}

fn error(position: usize, expected: &str) -> ParseError {
    ParseError {
        position,
        expected: expected.to_owned(),
    }
}

/// Parse a feature control frame written on one line (see the module docs for the form).
///
/// The result passed [`GeometricFrame::validate`]. Never panics; error positions are byte
/// offsets into `text`.
pub fn parse_frame(text: &str) -> Result<GeometricFrame, ParseError> {
    let mut segments: Vec<FrameSegment> = Vec::new();
    let mut own_symbol: Vec<(bool, usize)> = Vec::new();
    let mut start = 0;
    for (index, ch) in text
        .char_indices()
        .chain(std::iter::once((text.len(), SEGMENT_SEPARATOR)))
    {
        if ch != SEGMENT_SEPARATOR && ch != '\n' && ch != '\r' {
            continue;
        }
        let piece = &text[start..index];
        let at = start + (piece.len() - piece.trim_start().len());
        start = index + ch.len_utf8();
        if piece.trim().is_empty() {
            continue;
        }
        if segments.len() == GeometricFrame::MAX_SEGMENTS {
            return Err(error(at, "at most eight segments"));
        }
        let above = segments.last().map(|s| s.symbol);
        let (symbol, body) = segment(piece, index - piece.len(), above.is_none())?;
        let Some(symbol_of_segment) = symbol.or(above) else {
            return Err(error(at, "a geometric characteristic symbol"));
        };
        own_symbol.push((symbol.is_some(), at));
        segments.push(FrameSegment {
            symbol: symbol_of_segment,
            ..body
        });
    }
    let kind = match own_symbol.as_slice() {
        [] => return Err(error(0, "a feature control frame")),
        [_] => FrameKind::Single,
        [_, later @ ..] => {
            let with = later.iter().filter(|(own, _)| *own).count();
            if with == later.len() {
                FrameKind::MultiSegment
            } else if with == 0 {
                FrameKind::Composite
            } else {
                let at = later.iter().find(|(own, _)| !*own).map_or(0, |(_, at)| *at);
                return Err(error(
                    at,
                    "a symbol in every segment (multi-segment) or only in the first (composite)",
                ));
            }
        }
    };
    let frame = GeometricFrame { kind, segments };
    // The grammar keeps the rules of the model; this catches anything it missed.
    frame.validate().map_err(|message| error(0, message))?;
    Ok(frame)
}

/// The text [`parse_frame_cells`] parses for these rows: cells joined with `|`, rows with
/// ` ; `. Error positions of [`parse_frame_cells`] are byte offsets into it.
pub fn join_frame_cells<S: AsRef<str>>(rows: &[Vec<S>]) -> String {
    let mut out = String::new();
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            out.push(' ');
            out.push(SEGMENT_SEPARATOR);
            out.push(' ');
        }
        // A bar in front keeps a row of one cell in cell form.
        out.push(CELL_SEPARATOR);
        for cell in row {
            out.push_str(cell.as_ref().trim());
            out.push(CELL_SEPARATOR);
        }
    }
    out
}

/// Parse the cell texts of a drawn frame: one row per segment, top to bottom, the cells of a
/// row in reading order (spec 08 stage 4). The lower rows of a composite frame have no symbol
/// cell. A cell text must not hold `|`, `;` or a line break.
pub fn parse_frame_cells<S: AsRef<str>>(rows: &[Vec<S>]) -> Result<GeometricFrame, ParseError> {
    parse_frame(&join_frame_cells(rows))
}

/// The label of a datum feature symbol (a framed letter attached to a feature): one or two
/// capital letters. `None` for anything else.
pub fn parse_datum_label(text: &str) -> Option<String> {
    let text = text.trim();
    let letters = text.chars().count();
    ((1..=2).contains(&letters) && text.chars().all(|c| c.is_ascii_uppercase()))
        .then(|| text.to_owned())
}

/// Print a frame in its canonical text form. For a frame that passes
/// [`GeometricFrame::validate`] and whose extra texts are single words (no spaces, bars,
/// semicolons or modifier characters), [`parse_frame`] of the result gives back an equal frame.
///
/// Canonical choices: the Unicode symbol characters, cells divided by `|`, segments by ` ; `,
/// `Ø` and `SØ` for the zone, circled letters for modifiers, `?` for a value that could not be
/// read, modifiers before extra texts, a decimal point.
pub fn frame_to_canonical(frame: &GeometricFrame) -> String {
    let mut out = String::new();
    for (index, segment) in frame.segments.iter().enumerate() {
        if index > 0 {
            out.push_str(" ; ");
        }
        if index == 0 || frame.kind != FrameKind::Composite {
            out.push(symbol_char(segment.symbol));
            out.push(CELL_SEPARATOR);
        }
        match segment.zone_shape {
            ZoneShape::Width => {}
            ZoneShape::Diameter => out.push('Ø'),
            ZoneShape::SphericalDiameter => out.push_str("SØ"),
        }
        match segment.tolerance {
            Some(value) => {
                let _ = write!(out, "{value}");
            }
            None => out.push('?'),
        }
        for modifier in &segment.modifiers {
            out.push(' ');
            out.push_str(
                TOLERANCE_MODIFIERS
                    .iter()
                    .find(|(m, ..)| m == modifier)
                    .map_or("", |(_, _, text, _)| text),
            );
        }
        for extra in &segment.extra {
            out.push(' ');
            out.push_str(extra);
        }
        for datum in segment.datums() {
            out.push(CELL_SEPARATOR);
            out.push_str(&datum.label);
            for modifier in &datum.modifiers {
                out.push(' ');
                out.push_str(
                    DATUM_MODIFIERS
                        .iter()
                        .find(|(m, ..)| m == modifier)
                        .map_or("", |(_, _, text, _)| text),
                );
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Segments and cells

/// A piece of the parsed text with its byte offset in it.
#[derive(Debug, Clone, Copy)]
struct Cell<'a> {
    text: &'a str,
    at: usize,
}

impl Cell<'_> {
    /// The cell without outer whitespace.
    fn trimmed(self) -> Self {
        let lead = self.text.len() - self.text.trim_start().len();
        Cell {
            text: self.text.trim(),
            at: self.at + lead,
        }
    }

    fn after(self, offset: usize) -> Self {
        Cell {
            text: &self.text[offset..],
            at: self.at + offset,
        }
    }

    fn is_blank(self) -> bool {
        self.text.trim().is_empty()
    }
}

/// One segment: its own symbol, if it has one, and the rest. The symbol of the returned
/// segment is a placeholder. The first segment of a frame needs a symbol.
fn segment(
    text: &str,
    at: usize,
    needs_symbol: bool,
) -> Result<(Option<GeometricSymbol>, FrameSegment), ParseError> {
    let whole = Cell { text, at }.trimmed();
    let end = whole.at + whole.text.len();
    let (symbol, cells) = if whole.text.contains(CELL_SEPARATOR) {
        barred_cells(whole)
    } else {
        spaced_cells(whole)
    };
    if needs_symbol && symbol.is_none() {
        return Err(error(whole.at, "a geometric characteristic symbol"));
    }
    let Some((tolerance_cell, datum_cells)) = cells.split_first() else {
        return Err(error(end, "a tolerance value"));
    };
    let mut segment = FrameSegment::new(GeometricSymbol::Position, None);
    tolerance(*tolerance_cell, &mut segment)?;
    if let Some(fourth) = datum_cells.get(3) {
        return Err(error(fourth.at, "at most three datum references"));
    }
    let mut datums = datum_cells.iter().map(|cell| datum(*cell));
    segment.primary = datums.next().transpose()?;
    segment.secondary = datums.next().transpose()?;
    segment.tertiary = datums.next().transpose()?;
    Ok((symbol, segment))
}

/// Cells of a segment written with bars. Bars around the segment and empty cells at its end
/// are dropped; an empty cell in the middle stays and fails later with its position.
fn barred_cells(whole: Cell<'_>) -> (Option<GeometricSymbol>, Vec<Cell<'_>>) {
    let mut cells = Vec::new();
    let mut offset = 0;
    for part in whole.text.split(CELL_SEPARATOR) {
        cells.push(whole.after(offset).cut(part.len()).trimmed_keep_empty());
        offset += part.len() + CELL_SEPARATOR.len_utf8();
    }
    if cells.first().is_some_and(|c| c.is_blank()) {
        cells.remove(0);
    }
    while cells.last().is_some_and(|c| c.is_blank()) {
        cells.pop();
    }
    let Some(first) = cells.first().copied() else {
        return (None, cells);
    };
    match match_symbol(first.text) {
        Some((symbol, length)) => {
            // `⌖Ø0.1|A`: what follows the symbol in its cell is the tolerance cell.
            let rest = first.after(length).trimmed();
            if rest.text.is_empty() {
                cells.remove(0);
            } else {
                cells[0] = rest;
            }
            (Some(symbol), cells)
        }
        None => (None, cells),
    }
}

impl Cell<'_> {
    fn cut(self, length: usize) -> Self {
        Cell {
            text: &self.text[..length],
            at: self.at,
        }
    }

    /// Trimmed, but an empty cell keeps its position.
    fn trimmed_keep_empty(self) -> Self {
        if self.is_blank() {
            Cell {
                text: "",
                at: self.at,
            }
        } else {
            self.trimmed()
        }
    }
}

/// Cells of a segment written without bars: the symbol, then words. The first word that looks
/// like a datum, and every later one, starts a datum cell.
fn spaced_cells(whole: Cell<'_>) -> (Option<GeometricSymbol>, Vec<Cell<'_>>) {
    let (symbol, rest) = match match_symbol(whole.text) {
        Some((symbol, length)) => (Some(symbol), whole.after(length).trimmed()),
        None => (None, whole),
    };
    if rest.text.is_empty() {
        return (symbol, Vec::new());
    }
    // Byte offsets in `rest` where a cell starts.
    let mut starts = vec![0];
    let mut offset = 0;
    for (index, word) in rest.text.split_whitespace().enumerate() {
        // `split_whitespace` yields slices of `rest.text` in order.
        offset += rest.text[offset..].find(word).unwrap_or(0);
        if index > 0 && looks_like_datum(word) {
            starts.push(offset);
        }
        offset += word.len();
    }
    let mut cells = Vec::new();
    for (i, &from) in starts.iter().enumerate() {
        let to = starts.get(i + 1).copied().unwrap_or(rest.text.len());
        cells.push(rest.after(from).cut(to - from).trimmed());
    }
    (symbol, cells)
}

/// One or two capital letters, or such groups joined by `-`, with datum modifiers after them,
/// and not a word of [`NOT_A_DATUM`].
fn looks_like_datum(word: &str) -> bool {
    let label_length = word
        .find(|c: char| !(c.is_ascii_uppercase() || c == '-'))
        .unwrap_or(word.len());
    let (label, mut rest) = word.split_at(label_length);
    if label.is_empty()
        || NOT_A_DATUM.contains(&label)
        || !label.split('-').all(|group| (1..=2).contains(&group.len()))
    {
        return false;
    }
    while !rest.is_empty() {
        match match_modifier(rest, DATUM_MODIFIERS) {
            Some((_, length)) => rest = &rest[length..],
            None => return false,
        }
    }
    true
}

/// The symbol at the start of `text` and its length in bytes.
fn match_symbol(text: &str) -> Option<(GeometricSymbol, usize)> {
    let first = text.chars().next()?;
    if let Some(symbol) = symbol_of_char(first) {
        return Some((symbol, first.len_utf8()));
    }
    let mut best: Option<(GeometricSymbol, usize)> = None;
    for (symbol, words) in SYMBOL_WORDS {
        for word in *words {
            if starts_with_word(text, word) && best.is_none_or(|(_, length)| word.len() > length) {
                best = Some((*symbol, word.len()));
            }
        }
    }
    best
}

/// Whether `text` starts with `word`, ignoring ASCII case, and no letter or digit follows.
/// A word that ends in a sign (`//`, `(M)`, `<ST>`) needs no boundary.
fn starts_with_word(text: &str, word: &str) -> bool {
    let Some(head) = text.get(..word.len()) else {
        return false;
    };
    if !head.eq_ignore_ascii_case(word) {
        return false;
    }
    let ends_in_sign = word.chars().last().is_some_and(|c| !c.is_alphanumeric());
    ends_in_sign
        || !text[word.len()..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric)
}

/// The modifier at the start of `text` and its length in bytes.
fn match_modifier<M: Copy>(
    text: &str,
    table: &[(M, Option<char>, &str, &[&str])],
) -> Option<(M, usize)> {
    for (modifier, letter, canonical, words) in table {
        if text.starts_with(canonical) && !canonical.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Some((*modifier, canonical.len()));
        }
        if let Some(letter) = letter {
            let mut chars = text.chars();
            if chars.next() == Some('(')
                && chars.next().is_some_and(|c| c.eq_ignore_ascii_case(letter))
                && chars.next() == Some(')')
            {
                return Some((*modifier, 3));
            }
        }
        for word in *words {
            if starts_with_word(text, word) {
                return Some((*modifier, word.len()));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Cell contents

/// The cell after `length` bytes and the whitespace that follows.
fn skip(rest: Cell<'_>, length: usize) -> Cell<'_> {
    rest.after(length).trimmed_start()
}

/// Reads the tolerance cell into `segment`: zone, value, modifiers and extra texts.
fn tolerance(cell: Cell<'_>, segment: &mut FrameSegment) -> Result<(), ParseError> {
    let mut rest = cell.trimmed();
    if rest.text.is_empty() {
        return Err(error(cell.at, "a tolerance value"));
    }

    let mut chars = rest.text.chars();
    let (first, second) = (chars.next(), chars.next());
    if first == Some('S') && second.is_some_and(|c| DIAMETER_SIGNS.contains(&c)) {
        segment.zone_shape = ZoneShape::SphericalDiameter;
        rest = skip(rest, 1 + second.map_or(0, char::len_utf8));
    } else if let Some(sign) = first.filter(|c| DIAMETER_SIGNS.contains(c)) {
        segment.zone_shape = ZoneShape::Diameter;
        rest = skip(rest, sign.len_utf8());
    } else if rest
        .text
        .get(..3)
        .is_some_and(|head| head.eq_ignore_ascii_case("DIA"))
        && !rest.text[3..].starts_with(|c: char| c.is_alphabetic())
    {
        segment.zone_shape = ZoneShape::Diameter;
        rest = skip(rest, 3);
    }

    if rest.text.starts_with('?') {
        rest = skip(rest, 1);
    } else {
        let (value, length) = number(rest)?;
        if value <= Decimal::ZERO {
            return Err(error(rest.at, "a tolerance value above zero"));
        }
        segment.tolerance = Some(value);
        rest = skip(rest, length);
    }

    while !rest.text.is_empty() {
        if let Some((modifier, length)) = match_modifier(rest.text, TOLERANCE_MODIFIERS) {
            if segment.modifiers.len() == 16 {
                return Err(error(rest.at, "at most 16 modifiers"));
            }
            segment.modifiers.push(modifier);
            rest = skip(rest, length);
            continue;
        }
        // An extra text: up to the next space or circled modifier character.
        let mut length = 0;
        for (index, ch) in rest.text.char_indices() {
            let stop = ch.is_whitespace()
                || (index > 0 && match_modifier(&rest.text[index..], CIRCLED).is_some());
            if stop {
                break;
            }
            length = index + ch.len_utf8();
        }
        if length > 64 {
            return Err(error(rest.at, "extra text of at most 64 bytes"));
        }
        if segment.extra.len() == 16 {
            return Err(error(rest.at, "at most 16 extra texts"));
        }
        segment.extra.push(rest.text[..length].to_owned());
        rest = skip(rest, length);
    }
    Ok(())
}

/// The circled characters only, to end an extra text in front of one (`10Ⓜ`).
const CIRCLED: &[(ToleranceModifier, Option<char>, &str, &[&str])] = &[
    (ToleranceModifier::MaximumMaterial, None, "\u{24C2}", &[]),
    (ToleranceModifier::LeastMaterial, None, "\u{24C1}", &[]),
    (
        ToleranceModifier::RegardlessOfFeatureSize,
        None,
        "\u{24C8}",
        &[],
    ),
    (ToleranceModifier::Reciprocity, None, "\u{24C7}", &[]),
    (ToleranceModifier::ProjectedZone, None, "\u{24C5}", &[]),
    (ToleranceModifier::FreeState, None, "\u{24BB}", &[]),
    (ToleranceModifier::TangentPlane, None, "\u{24C9}", &[]),
    (ToleranceModifier::UnequallyDisposed, None, "\u{24CA}", &[]),
];

impl Cell<'_> {
    fn trimmed_start(self) -> Self {
        let lead = self.text.len() - self.text.trim_start().len();
        self.after(lead)
    }
}

/// A decimal number at the start of the cell: `0.05`, `0,05`, `.05`. Returns the value and its
/// length in bytes.
fn number(cell: Cell<'_>) -> Result<(Decimal, usize), ParseError> {
    let text = cell.text;
    let int = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let mut length = int;
    let mut frac = "";
    if text[int..].starts_with(['.', ',']) {
        let digits = &text[int + 1..];
        let count = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        if count > 0 {
            frac = &digits[..count];
            length = int + 1 + count;
        }
    }
    if int == 0 && frac.is_empty() {
        return Err(error(cell.at, "a tolerance value"));
    }
    let int_text = if int == 0 { "0" } else { &text[..int] };
    let written = if frac.is_empty() {
        int_text.to_owned()
    } else {
        format!("{int_text}.{frac}")
    };
    let value = Decimal::from_str_exact(&written)
        .map_err(|_| error(cell.at, "a number with at most 28 digits"))?;
    Ok((value, length))
}

/// Reads a datum cell: the letters and their modifiers.
fn datum(cell: Cell<'_>) -> Result<DatumReference, ParseError> {
    let cell = cell.trimmed_keep_empty();
    let text = cell.text;
    let mut length = 0;
    let mut previous = '-';
    for (index, ch) in text.char_indices() {
        let part_of_label = if previous == '-' {
            ch.is_ascii_uppercase()
        } else {
            ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '-'
        };
        if !part_of_label {
            break;
        }
        previous = ch;
        length = index + ch.len_utf8();
    }
    // A hyphen at the end belongs to nothing.
    let label = text[..length].trim_end_matches('-');
    if label.is_empty() {
        return Err(error(cell.at, "a datum letter"));
    }
    if label.len() > 16 {
        return Err(error(cell.at, "a datum label of at most 16 letters"));
    }
    let mut modifiers = Vec::new();
    let mut rest = cell.after(label.len()).trimmed_start();
    while !rest.text.is_empty() {
        let Some((modifier, length)) = match_modifier(rest.text, DATUM_MODIFIERS) else {
            return Err(error(rest.at, "a datum modifier or the end of the cell"));
        };
        if modifiers.len() == 4 {
            return Err(error(rest.at, "at most 4 datum modifiers"));
        }
        modifiers.push(modifier);
        rest = rest.after(length).trimmed_start();
    }
    Ok(DatumReference {
        label: label.to_owned(),
        modifiers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbol_has_a_character() {
        for (symbol, _) in SYMBOL_CHARS {
            assert_ne!(symbol_char(*symbol), '?');
            assert_eq!(symbol_of_char(symbol_char(*symbol)), Some(*symbol));
        }
        assert_eq!(SYMBOL_CHARS.len(), 14);
        assert_eq!(SYMBOL_WORDS.len(), 14);
    }
}
