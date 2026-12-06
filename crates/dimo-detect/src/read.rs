//! Reading one callout text: parse, then interpret (spec 08 stages 6 and 7, FR-REC-08).
//!
//! Box select and text typed into the value field (M2 decision 5) both go through
//! [`read_callout`], so a typed `Ø30 H7 +0.0203 -0` gives the same values as a box around the
//! printed one.
//!
//! A.3: a text that is no callout but a feature control frame (`⌖ Ø0.1 Ⓜ A B`, or with cell
//! bars and ASCII names: `|POSITION|DIA 0.1 (M)|A|B|`) is read by [`read_frame`]: kind
//! `geometric` with the frame in [`Reading::geometric`] (FR-REC-06). The two grammars never
//! both accept a text, so the order of trying them does not matter.

use std::sync::OnceLock;

use dimo_core::characteristic::{CharacteristicKind, Classification, FieldValue, Length, Unit};
use dimo_core::derivation::{DerivationRule, ToleranceDerivation};
use dimo_core::geometric::GeometricFrame;
use dimo_core::proposal::{EngineVersion, ParseHint, ParseIssue};
use dimo_notation::{Callout, parse_callout, parse_frame};
use dimo_tolerance::Measures;
use rust_decimal::Decimal;

use crate::interpret::Interpreter;
use crate::symbols::SymbolSets;

/// Engine name of the callout parser, stored on proposals.
pub const PARSER_ENGINE: &str = "dimo-notation";

/// What one callout text says: the characteristic fields of a proposal (data model
/// `Proposal`) without source and placement.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// What the characteristic describes. Text that does not parse is a `note` when it holds a
    /// word of three or more letters, else `other`.
    pub kind: CharacteristicKind,
    /// The text as read, trimmed.
    pub requirement_text: String,
    /// Nominal value.
    pub nominal: Option<Decimal>,
    /// Unit of nominal, deviations and limits.
    pub unit: Option<Unit>,
    /// Upper deviation.
    pub upper_dev: Option<Decimal>,
    /// Lower deviation.
    pub lower_dev: Option<Decimal>,
    /// Upper limit.
    pub upper_limit: Option<Decimal>,
    /// Lower limit.
    pub lower_limit: Option<Decimal>,
    /// Fit designation such as `H7`.
    pub fit: Option<String>,
    /// Which rule produced the limits.
    pub derivation: Option<ToleranceDerivation>,
    /// Number of features (`4X`), at least 1.
    pub quantity: u32,
    /// False for reference and basic dimensions (D-25, FR-CHR-08).
    pub inspect: bool,
    /// Why the text could not be parsed. Then there are no values besides the text.
    pub parse_error: Option<ParseIssue>,
    /// Assumptions of the parser to check.
    pub parse_hints: Vec<ParseHint>,
    /// Parser and interpreter that made this reading.
    pub engines: Vec<EngineVersion>,
    /// What the interpreter could not decide (not stored in the project).
    pub notes: Vec<dimo_tolerance::Note>,
    /// The shorter leg the reading was made with (T2.9a), stored with the limits it gives. Kept
    /// as given even when it selected no table row (a callout that is not an angle, or an angle
    /// with a written tolerance), so a leg the user entered is never dropped by retyping the
    /// text; whether it was used shows in the derivation's range and the explanation.
    pub shorter_leg: Option<Length>,
    /// The feature control frame, if the text is one (FR-REC-06). Then the kind is `geometric`,
    /// the upper limit is the tolerance of the first segment and the lower limit is zero.
    pub geometric: Option<GeometricFrame>,
    /// `critical` if the text carried one of the critical markers of the profile (D-26), else
    /// `none`. The marker itself is not part of `requirement_text`.
    pub classification: Classification,
}

/// The shipped symbol sets, read once.
fn shipped_symbols() -> &'static SymbolSets {
    static SETS: OnceLock<SymbolSets> = OnceLock::new();
    SETS.get_or_init(SymbolSets::shipped)
}

/// Reads `text` as a feature control frame (FR-REC-06): cells divided by `|` or spaces,
/// segments by `;` or a line break, symbols as Unicode characters, ASCII names or the tokens
/// of `symbols` (FR-REC-12). `None` if the text is no complete frame.
///
/// The reading has kind `geometric`, the frame in `geometric`, the tolerance of the first
/// segment as upper limit, zero as lower limit, `drawing_unit` as unit and an explicit
/// derivation. A frame whose first tolerance is not read (`?`) has no limits.
pub fn read_frame(text: &str, drawing_unit: Unit, symbols: &SymbolSets) -> Option<Reading> {
    let text = text.trim();
    let frame = parse_frame(&symbols.replace_tokens(text)).ok()?;
    frame.validate().ok()?;
    let tolerance = frame.segments.first().and_then(|s| s.tolerance);
    Some(Reading {
        kind: CharacteristicKind::Geometric,
        requirement_text: text.to_owned(),
        nominal: None,
        unit: Some(drawing_unit),
        upper_dev: None,
        lower_dev: None,
        upper_limit: tolerance,
        lower_limit: tolerance.map(|_| Decimal::ZERO),
        fit: None,
        derivation: tolerance.map(|_| ToleranceDerivation::new(DerivationRule::Explicit)),
        quantity: 1,
        inspect: true,
        parse_error: None,
        parse_hints: Vec::new(),
        engines: vec![EngineVersion::new(PARSER_ENGINE, env!("CARGO_PKG_VERSION"))],
        notes: Vec::new(),
        shorter_leg: None,
        geometric: Some(frame),
        classification: Classification::None,
    })
}

/// True if `text` names its symbol with a word and carries other text in a tolerance cell:
/// `SYM 2 PLACES` or `ANG 45 TYP` read as a frame by the grammar, but are notes. A frame
/// written with a symbol character or with cell bars is taken as written.
fn loose_words(text: &str, reading: &Reading) -> bool {
    let marked = text.chars().any(|c| {
        c == dimo_notation::frame::CELL_SEPARATOR || dimo_notation::symbol_of_char(c).is_some()
    });
    !marked
        && reading
            .geometric
            .as_ref()
            .is_some_and(|frame| frame.segments.iter().any(|s| !s.extra.is_empty()))
}

/// Parses and interprets one callout text (FR-REC-02, ADR 0006: a reading changes nothing in
/// the project). `basic_frame` is true when the PDF draws a basic dimension frame around the
/// text (M2 decision 6). `drawing_unit` is the unit of the sheet (D-20). `measures` holds what
/// the user entered besides the text, such as the shorter leg of an angle (T2.9a).
///
/// A text that is no callout but a feature control frame is read with [`read_frame`] and the
/// shipped symbol sets.
pub fn read_callout(
    text: &str,
    basic_frame: bool,
    drawing_unit: Unit,
    interpreter: &dyn Interpreter,
    measures: &Measures,
) -> Reading {
    read_callout_marked(text, basic_frame, drawing_unit, interpreter, measures, &[])
}

/// [`read_callout`] with the critical markers of the project profile (FR-SET-01, D-26,
/// `Profile::classification.critical_markers`). A marker in the text, such as `CC` or `▼`,
/// gives the reading the classification `critical` and is taken out of the text before it is
/// parsed (see [`strip_markers`]), so `Ø30 H7 CC` reads like `Ø30 H7`.
pub fn read_callout_marked(
    text: &str,
    basic_frame: bool,
    drawing_unit: Unit,
    interpreter: &dyn Interpreter,
    measures: &Measures,
    critical_markers: &[String],
) -> Reading {
    let (text, marked) = strip_markers(text.trim(), critical_markers);
    let text = text.as_str();
    let classification = if marked {
        Classification::Critical
    } else {
        Classification::None
    };
    let mut engines = vec![EngineVersion::new(PARSER_ENGINE, env!("CARGO_PKG_VERSION"))];
    let mut callout = match parse_callout(text) {
        Ok(callout) => callout,
        Err(error) => {
            if let Some(mut frame) = read_frame(text, drawing_unit, shipped_symbols())
                && !loose_words(text, &frame)
            {
                frame.shorter_leg = measures.shorter_leg;
                return frame;
            }
            return Reading {
                kind: if has_word(text) {
                    CharacteristicKind::Note
                } else {
                    CharacteristicKind::Other
                },
                requirement_text: text.to_owned(),
                nominal: None,
                unit: None,
                upper_dev: None,
                lower_dev: None,
                upper_limit: None,
                lower_limit: None,
                fit: None,
                derivation: None,
                quantity: 1,
                inspect: true,
                parse_error: Some(ParseIssue {
                    position: u32::try_from(error.position).unwrap_or(u32::MAX),
                    expected: error.expected,
                }),
                parse_hints: Vec::new(),
                engines,
                notes: Vec::new(),
                shorter_leg: measures.shorter_leg,
                geometric: None,
                classification,
            };
        }
    };
    callout.basic |= basic_frame;
    let interpretation = interpreter.interpret(&callout, drawing_unit, measures);
    engines.push(interpreter.engine());
    Reading {
        kind: callout.characteristic_kind(),
        requirement_text: text.to_owned(),
        nominal: interpretation.nominal,
        unit: interpretation.unit,
        upper_dev: interpretation.upper_dev,
        lower_dev: interpretation.lower_dev,
        upper_limit: interpretation.upper_limit,
        lower_limit: interpretation.lower_limit,
        fit: callout.fit.as_ref().map(ToString::to_string),
        derivation: interpretation.derivation,
        quantity: callout.quantity.unwrap_or(1).max(1),
        inspect: !(callout.reference || callout.basic),
        parse_error: None,
        parse_hints: hints(text, &callout),
        engines,
        notes: interpretation.notes,
        shorter_leg: measures.shorter_leg,
        geometric: None,
        classification,
    }
}

/// Takes the critical `markers` out of `text` and says whether one was there.
///
/// A marker made of letters or digits (`CC`) counts only as a word of its own: the characters
/// next to it are no letters or digits, so `CC` matches in `Ø30 CC` and `<CC>` but not in
/// `ACC`. Other markers (`▼`) match wherever they stand. Blanks left by the removal collapse
/// to one. A text that is nothing but markers is returned unchanged and unmarked: there is no
/// callout to classify. Empty `markers` return the text as it is.
pub fn strip_markers(text: &str, markers: &[String]) -> (String, bool) {
    let mut markers: Vec<&str> = markers
        .iter()
        .map(String::as_str)
        .filter(|m| !m.is_empty())
        .collect();
    if markers.is_empty() {
        return (text.to_owned(), false);
    }
    // Longest first, so `CC` wins over `C`.
    markers.sort_by_key(|m| std::cmp::Reverse(m.len()));
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut kept = String::new();
    let mut found = false;
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        let hit = markers.iter().find(|m| {
            let rest = &text[at..];
            if !rest.starts_with(**m) {
                return false;
            }
            let before = text[..at].chars().next_back();
            let after = rest[m.len()..].chars().next();
            let first = m.chars().next().is_some_and(char::is_alphanumeric);
            let last = m.chars().next_back().is_some_and(char::is_alphanumeric);
            let touches_before = first && before.is_some_and(char::is_alphanumeric);
            let touches_after = last && after.is_some_and(char::is_alphanumeric);
            !touches_before && !touches_after
        });
        if let Some(marker) = hit {
            found = true;
            let end = at + marker.len();
            while i < chars.len() && chars[i].0 < end {
                i += 1;
            }
        } else {
            kept.push(c);
            i += 1;
        }
    }
    let cleaned = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if found && !cleaned.is_empty() {
        (cleaned, true)
    } else {
        (text.to_owned(), false)
    }
}

/// True if `text` is nothing but critical `markers`: every word of it (split at blanks) is one
/// of them. Auto detect reads such a text run as the marker of the callout next to it.
pub fn is_marker_text(text: &str, markers: &[String]) -> bool {
    let mut words = text.split_whitespace().peekable();
    words.peek().is_some() && words.all(|word| markers.iter().any(|m| !m.is_empty() && m == word))
}

impl Reading {
    /// The fields to set on a characteristic for this reading, as one `update_fields` or
    /// `add_characteristic` command (M2 decision 5). A text that does not parse sets only the
    /// requirement text, as before T2.6. The shorter leg is set with the limits it gives. The
    /// frame is always set: retyping a frame into a dimension removes the frame.
    pub fn field_values(&self) -> Vec<FieldValue> {
        let mut values = vec![FieldValue::RequirementText(self.requirement_text.clone())];
        if self.parse_error.is_some() {
            return values;
        }
        values.extend([
            FieldValue::Kind(self.kind),
            FieldValue::Nominal(self.nominal.into()),
            FieldValue::Unit(self.unit),
            FieldValue::UpperDev(self.upper_dev.into()),
            FieldValue::LowerDev(self.lower_dev.into()),
            FieldValue::UpperLimit(self.upper_limit.into()),
            FieldValue::LowerLimit(self.lower_limit.into()),
            FieldValue::Fit(self.fit.clone()),
            FieldValue::Quantity(self.quantity),
            FieldValue::Inspect(self.inspect),
            FieldValue::Derivation(self.derivation.clone()),
            FieldValue::ShorterLeg(self.shorter_leg),
            FieldValue::Geometric(self.geometric.clone()),
        ]);
        // Never resets: text without a marker leaves the classification as it is.
        if self.classification != Classification::None {
            values.push(FieldValue::Classification(self.classification));
        }
        values
    }
}

/// True if the text holds a word of at least three letters (free text, not a callout).
fn has_word(text: &str) -> bool {
    text.split(|c: char| !c.is_alphabetic())
        .any(|word| word.chars().count() >= 3)
}

/// Parser assumptions visible in the text and the callout.
fn hints(text: &str, callout: &Callout) -> Vec<ParseHint> {
    let mut hints = Vec::new();
    if callout.is_inch() && callout.unit != Some(Unit::In) {
        hints.push(ParseHint::InchFromNotation);
    }
    let chars: Vec<char> = text.chars().collect();
    if chars
        .windows(3)
        .any(|w| w[0].is_ascii_digit() && w[1] == ',' && w[2].is_ascii_digit())
    {
        hints.push(ParseHint::DecimalComma);
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpret::CalloutOnly;
    use dimo_core::derivation::DerivationRule;

    fn read(text: &str) -> Reading {
        read_callout(text, false, Unit::Mm, &CalloutOnly, &Measures::default())
    }

    fn d(text: &str) -> Option<Decimal> {
        text.parse().ok()
    }

    // FR-REC-02: the fields of a proposal from the printed text.
    #[test]
    fn a_fit_with_printed_deviations() {
        let r = read(" Ø30 H7 +0.0203 -0 ");
        assert_eq!(r.kind, CharacteristicKind::Diameter);
        assert_eq!(r.requirement_text, "Ø30 H7 +0.0203 -0");
        assert_eq!(r.nominal, d("30"));
        assert_eq!(r.fit.as_deref(), Some("H7"));
        assert_eq!((r.upper_limit, r.lower_limit), (d("30.0203"), d("30")));
        assert_eq!(r.derivation.map(|d| d.rule), Some(DerivationRule::Explicit));
        assert_eq!(r.unit, Some(Unit::Mm));
        assert!(r.inspect && r.parse_error.is_none());
        let names: Vec<&str> = r.engines.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [PARSER_ENGINE, crate::interpret::CALLOUT_ONLY_ENGINE]
        );
    }

    #[test]
    fn quantity_reference_and_basic() {
        let r = read("4X Ø6.6 THRU");
        assert_eq!((r.quantity, r.inspect), (4, true));
        assert!(!read("(42)").inspect);
        let framed = read_callout("25", true, Unit::Mm, &CalloutOnly, &Measures::default());
        assert!(!framed.inspect);
        assert!(read("25").inspect);
    }

    // Spec 08 stage 6: a parse error keeps the text, has no limits and tells the position.
    #[test]
    fn parse_errors_keep_the_text() {
        let r = read("BREAK ALL SHARP EDGES");
        assert_eq!(r.kind, CharacteristicKind::Note);
        assert_eq!(r.requirement_text, "BREAK ALL SHARP EDGES");
        assert_eq!(
            (r.nominal, r.upper_limit, r.lower_limit),
            (None, None, None)
        );
        assert_eq!(r.parse_error.as_ref().map(|e| e.position), Some(0));
        assert_eq!(r.field_values().len(), 1);
        let r = read("Ø30 +");
        assert_eq!(r.kind, CharacteristicKind::Other);
        assert!(r.parse_error.is_some_and(|e| e.position > 0));
    }

    #[test]
    fn hints_for_comma_and_inch_notation() {
        assert_eq!(read("12,5±0,1").parse_hints, [ParseHint::DecimalComma]);
        assert_eq!(read("Ø.250").parse_hints, [ParseHint::InchFromNotation]);
        assert_eq!(read("Ø.250\"").parse_hints, Vec::<ParseHint>::new());
    }

    fn marked(text: &str, markers: &[&str]) -> Reading {
        let markers: Vec<String> = markers.iter().map(|m| (*m).to_owned()).collect();
        read_callout_marked(
            text,
            false,
            Unit::Mm,
            &CalloutOnly,
            &Measures::default(),
            &markers,
        )
    }

    // FR-SET-01, D-26: a critical marker of the profile classifies the callout and is not
    // part of the text that is read.
    #[test]
    fn a_critical_marker_classifies_the_callout() {
        let plain = read("Ø30 H7 +0.0203 -0");
        assert_eq!(plain.classification, Classification::None);
        for text in ["Ø30 H7 +0.0203 -0 CC", "CC Ø30 H7 +0.0203 -0"] {
            let r = marked(text, &["CC"]);
            assert_eq!(r.classification, Classification::Critical, "{text}");
            assert_eq!(r.requirement_text, "Ø30 H7 +0.0203 -0", "{text}");
            assert_eq!(r.nominal, plain.nominal);
            assert_eq!(r.upper_limit, plain.upper_limit);
            assert!(
                r.field_values()
                    .contains(&FieldValue::Classification(Classification::Critical))
            );
        }
        let r = marked("▼ 12.5 ±0.1", &["CC", "▼"]);
        assert_eq!(r.classification, Classification::Critical);
        assert_eq!(r.requirement_text, "12.5 ±0.1");
        assert_eq!(marked("▼12.5±0.1", &["▼"]).requirement_text, "12.5±0.1");
    }

    #[test]
    fn markers_are_not_found_inside_words_or_without_a_profile() {
        let r = marked("ACC 12", &["CC"]);
        assert_eq!(r.classification, Classification::None);
        assert_eq!(r.requirement_text, "ACC 12");
        assert_eq!(marked("12 CC", &[]).classification, Classification::None);
        assert_eq!(read("12 CC").classification, Classification::None);
        // Only the marker: nothing to classify.
        let r = marked("CC", &["CC"]);
        assert_eq!(
            (r.classification, r.requirement_text.as_str()),
            (Classification::None, "CC")
        );
        // A reading without a marker adds no classification field.
        assert!(
            !read("12")
                .field_values()
                .iter()
                .any(|v| matches!(v, FieldValue::Classification(_)))
        );
        // The longest marker wins.
        let r = marked("5 CC", &["C", "CC"]);
        assert_eq!(r.requirement_text, "5");
        // A marker next to text that does not parse still classifies.
        let r = marked("BREAK EDGES CC", &["CC"]);
        assert_eq!(r.classification, Classification::Critical);
        assert_eq!(r.requirement_text, "BREAK EDGES");
    }

    #[test]
    fn a_text_of_markers_only_is_a_marker_text() {
        let markers = ["CC".to_owned(), "▼".to_owned()];
        assert!(is_marker_text("CC", &markers));
        assert!(is_marker_text(" ▼ CC ", &markers));
        assert!(!is_marker_text("CC 12", &markers));
        assert!(!is_marker_text("ACC", &markers));
        assert!(!is_marker_text("", &markers));
        assert!(!is_marker_text("CC", &[]));
    }

    // M2 decision 5: typed text sets the same fields in one command.
    #[test]
    fn field_values_set_every_interpreted_field() {
        let values = read("Ø30 H7 +0.0203 -0").field_values();
        // 13 fields until A.3, which added the feature control frame as the last one.
        assert_eq!(values.len(), 14);
        assert_eq!(
            values[0],
            FieldValue::RequirementText("Ø30 H7 +0.0203 -0".into())
        );
        assert!(values.contains(&FieldValue::UpperLimit(d("30.0203").into())));
        assert!(values.contains(&FieldValue::Fit(Some("H7".into()))));
        assert_eq!(values[12], FieldValue::ShorterLeg(None));
        assert_eq!(values.last(), Some(&FieldValue::Geometric(None)));
    }

    // FR-REC-06: a typed feature control frame fills `geometric`.
    #[test]
    fn a_typed_frame_is_a_geometric_characteristic() {
        use dimo_core::geometric::{FrameKind, GeometricSymbol};
        for text in [
            "⌖ Ø0.1 Ⓜ A B",
            "|⌖|Ø0.1 Ⓜ|A|B|",
            "POSITION DIA 0.1 (M) A B",
            "Position Ø0,1 Ⓜ A B",
        ] {
            let r = read(text);
            assert_eq!(r.kind, CharacteristicKind::Geometric, "{text}");
            assert_eq!(r.requirement_text, text);
            assert_eq!(
                (r.nominal, r.upper_limit, r.lower_limit),
                (None, d("0.1"), d("0"))
            );
            assert_eq!(r.unit, Some(Unit::Mm));
            assert_eq!(
                r.derivation.as_ref().map(|d| &d.rule),
                Some(&DerivationRule::Explicit)
            );
            assert!(r.inspect && r.parse_error.is_none());
            let frame = r.geometric.as_ref().unwrap_or_else(|| panic!("{text}"));
            assert_eq!(frame.kind, FrameKind::Single);
            assert_eq!(frame.segments[0].symbol, GeometricSymbol::Position);
            assert_eq!(
                frame.segments[0].primary.as_ref().map(|d| d.label.as_str()),
                Some("A")
            );
            assert_eq!(dimo_notation::frame_to_canonical(frame), "⌖|Ø0.1 Ⓜ|A|B");
            assert_eq!(
                r.field_values().last(),
                Some(&FieldValue::Geometric(r.geometric.clone()))
            );
        }
        // Words of another language come from the symbol sets (FR-REC-12).
        let r = read("EBENHEIT 0,05");
        assert_eq!(
            r.geometric.map(|f| f.segments[0].symbol),
            Some(GeometricSymbol::Flatness)
        );
        // A composite frame: the second segment has no symbol of its own.
        let r = read("⌖ Ø0.5 A B C ; Ø0.1 A");
        assert_eq!(
            r.geometric.map(|f| (f.kind, f.segments.len())),
            Some((FrameKind::Composite, 2))
        );
        // No frame: a note stays a note, a broken callout stays unparsed.
        assert_eq!(read("FLAT WITHIN 0.05").geometric, None);
        // A symbol word with loose text behind the value is a note, not a frame.
        assert_eq!(read("SYM 2 PLACES").geometric, None);
        assert_eq!(read("ANG 45 TYP").geometric, None);
        assert!(read("⌖ 0.1 Ⓟ 10 A").geometric.is_some());
        assert_eq!(read("BREAK ALL SHARP EDGES").kind, CharacteristicKind::Note);
        assert_eq!(read("Ø30 +").geometric, None);
        // An unread tolerance gives the frame without limits.
        let r = read("⌖ ? A");
        assert!(r.geometric.is_some());
        assert_eq!(
            (r.upper_limit, r.lower_limit, r.derivation),
            (None, None, None)
        );
    }
}
