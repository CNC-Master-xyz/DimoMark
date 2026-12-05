//! Confidence of an auto detect proposal (spec 08 stage 8, FR-REC-10).
//!
//! Rule based: every field gets the value of the rule that applies to it, from the one table
//! [`WEIGHTS`]. The overall confidence is the lowest field value, because a proposal is right
//! only if every field is right. The values are in permille ([`Permille`]).
//!
//! What goes in:
//!
//! - **Source kind.** Text objects of the PDF are trusted more than OCR. A character without a
//!   Unicode value (U+FFFD) lowers the text.
//! - **Grouping quality** ([`GroupQuality`]): one run is surest, joined runs a little less,
//!   a callout cut out of a longer cluster less, a callout with unread words beside it least.
//! - **Parse completeness.** A proposal here always parses (text that does not parse is
//!   reported as uncovered, not proposed), so completeness shows in what the parser had to
//!   assume: its hints (decimal comma, inch from notation) and in what marks the kind. A bare
//!   number is a linear size only by default; without line work near it (see
//!   [`super::evidence`]) it may as well be an item number or a label.
//! - **Semantic checks.** Lower limit below upper, deviations written upper first, the fit
//!   known to the fit table, the size inside the table, a thread pitch that can belong to the
//!   diameter, an angle within 0 to 360 degrees, no leading zeros, a nominal above zero.
//! - **Interpretation.** Limits the tolerance engine could not derive (an angle without its
//!   shorter leg, a fit pair) lower the tolerance field.
//!
//! The weights are first guesses, not fitted values. `dimo-cli eval auto-detect` prints how
//! often proposals of each band ([`BANDS`]) are correct on the corpus and on synthetic
//! drawings. NFR-REC-04 (99 percent correct above the high threshold) is a claim about real
//! drawings and is not made here.

use dimo_core::characteristic::{DimensionRole, Unit};
use dimo_core::confidence::{Confidence, ConfidenceField, FieldConfidence, Permille};
use dimo_core::derivation::{DerivationHint, DerivationRule};
use dimo_core::proposal::ParseHint;
use dimo_notation::{Callout, Kind, Tolerance, parse_callout};
use rust_decimal::Decimal;

use crate::grouping::GroupQuality;
use crate::read::Reading;

/// Where the text of a callout came from, as far as confidence cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// Text objects of the PDF.
    PdfText,
    /// Optical character recognition (task A.30).
    Ocr,
}

/// Every weight of the confidence rules, in permille. One place to change them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weights {
    /// Text read from PDF text objects.
    pub text_pdf: u16,
    /// Text read by OCR.
    pub text_ocr: u16,
    /// Text with a character that has no Unicode value.
    pub text_unmapped: u16,
    /// Region of a callout that is one run.
    pub region_single: u16,
    /// Region of runs joined on one line (prefix, suffix).
    pub region_joined: u16,
    /// Region with stacked deviations joined to the main text.
    pub region_stacked: u16,
    /// Region of a limit dimension joined from two lines.
    pub region_limit_pair: u16,
    /// Region cut out of a cluster that holds several callouts.
    pub region_split: u16,
    /// Region with unread text beside it in the same cluster.
    pub region_leftover: u16,
    /// Kind written on the callout (`Ø`, `R`, `M`, `°`, a chamfer).
    pub kind_marked: u16,
    /// Linear size with a written tolerance, fit, quantity or reference parentheses.
    pub kind_toleranced: u16,
    /// Bare number with line work near it.
    pub kind_bare_at_line: u16,
    /// Bare number with no line near it.
    pub kind_bare_alone: u16,
    /// Thread whose pitch cannot belong to its diameter.
    pub kind_thread_pitch: u16,
    /// Nominal read without assumptions.
    pub nominal: u16,
    /// Nominal with a decimal comma.
    pub nominal_decimal_comma: u16,
    /// Nominal in inch notation (fraction, no leading zero).
    pub nominal_inch_notation: u16,
    /// Nominal written with leading zeros (`01`).
    pub nominal_leading_zero: u16,
    /// Nominal zero or below.
    pub nominal_zero: u16,
    /// Angle outside 0 to 360 degrees.
    pub nominal_angle_range: u16,
    /// Unit written on the callout, or degrees of an angle.
    pub unit_written: u16,
    /// Unit taken from the sheet.
    pub unit_drawing: u16,
    /// Inch read from the notation alone.
    pub unit_inch_notation: u16,
    /// Tolerance written on the callout, limits in order.
    pub tolerance_explicit: u16,
    /// Written deviations in the wrong order (lower above upper).
    pub tolerance_inverted: u16,
    /// Limits that leave no band (upper not above lower, `±0`).
    pub tolerance_empty: u16,
    /// Limits from the fit table.
    pub tolerance_fit: u16,
    /// Printed deviations that differ from the fit table (kept as printed).
    pub tolerance_fit_differs: u16,
    /// Fit not in the fit table: no limits.
    pub tolerance_fit_unknown: u16,
    /// Size outside the ranges of the table that applies.
    pub tolerance_outside_table: u16,
    /// Limits from the general tolerance, a drawing rule, a decimal rule or a custom table.
    pub tolerance_general: u16,
    /// No tolerance on the callout and none defined for the drawing.
    pub tolerance_none_defined: u16,
    /// No interpretation at all (the fallback interpreter on a callout without tolerance).
    pub tolerance_not_interpreted: u16,
    /// The engine could not decide (shorter leg or thickness unknown, fit pair).
    pub tolerance_undecided: u16,
    /// Reference or basic dimension: no tolerance by definition.
    pub tolerance_not_inspected: u16,
    /// Fit known to the fit table.
    pub fit_known: u16,
    /// Fit that was not checked against a table.
    pub fit_unchecked: u16,
    /// Fit not in the fit table.
    pub fit_unknown: u16,
    /// Quantity written on the callout.
    pub quantity: u16,
    /// Reference dimension by its parentheses or `REF`.
    pub role_reference: u16,
    /// Basic dimension by a frame around the text.
    pub role_basic: u16,
}

/// The weights auto detect uses.
pub const WEIGHTS: Weights = Weights {
    text_pdf: 990,
    text_ocr: 850,
    text_unmapped: 300,
    region_single: 980,
    region_joined: 960,
    region_stacked: 950,
    region_limit_pair: 900,
    region_split: 850,
    region_leftover: 650,
    kind_marked: 970,
    kind_toleranced: 960,
    kind_bare_at_line: 930,
    kind_bare_alone: 600,
    kind_thread_pitch: 400,
    nominal: 980,
    nominal_decimal_comma: 960,
    nominal_inch_notation: 900,
    nominal_leading_zero: 400,
    nominal_zero: 300,
    nominal_angle_range: 300,
    unit_written: 980,
    unit_drawing: 960,
    unit_inch_notation: 700,
    tolerance_explicit: 970,
    tolerance_inverted: 500,
    tolerance_empty: 300,
    tolerance_fit: 960,
    tolerance_fit_differs: 930,
    tolerance_fit_unknown: 400,
    tolerance_outside_table: 500,
    tolerance_general: 950,
    tolerance_none_defined: 900,
    tolerance_not_interpreted: 800,
    tolerance_undecided: 600,
    tolerance_not_inspected: 950,
    fit_known: 970,
    fit_unchecked: 800,
    fit_unknown: 400,
    quantity: 950,
    role_reference: 970,
    role_basic: 900,
};

/// Overall confidence from which a proposal counts as "high" in reports. A reporting
/// threshold, not a calibrated one (see the module docs).
pub const HIGH_CONFIDENCE: u16 = 900;

/// Lower bounds of the confidence bands of the calibration report, highest first.
pub const BANDS: [u16; 4] = [HIGH_CONFIDENCE, 750, 500, 0];

/// A thread pitch is plausible up to this share of the nominal diameter. ISO 261 coarse
/// pitches run from a quarter of the diameter (M1 x 0.25) down to a tenth (M64 x 6), fine
/// pitches are smaller; a third leaves room for small non ISO threads.
const MAX_PITCH_RATIO: Decimal = Decimal::from_parts(34, 0, 0, false, 2);

/// What the confidence of one proposal is made from.
#[derive(Debug, Clone, Copy)]
pub struct Evidence<'a> {
    /// The reading of the callout text. Its text parses.
    pub reading: &'a Reading,
    /// How the callout was grouped.
    pub quality: GroupQuality,
    /// A basic dimension frame was found around the text.
    pub framed: bool,
    /// Where the text came from.
    pub source: SourceKind,
    /// A line lies within reach of the text (see [`super::evidence`]).
    pub near_line: bool,
}

/// The confidence of a proposal, per field and overall (FR-REC-10). See the module docs.
pub fn score(evidence: &Evidence<'_>) -> Confidence {
    score_with(evidence, &WEIGHTS)
}

/// [`score`] with other weights.
pub fn score_with(evidence: &Evidence<'_>, w: &Weights) -> Confidence {
    let reading = evidence.reading;
    let callout = parse_callout(&reading.requirement_text).ok();
    let mut fields: Vec<(ConfidenceField, u16)> = Vec::new();

    // Text: source kind and unmapped characters.
    let mut text = match evidence.source {
        SourceKind::PdfText => w.text_pdf,
        SourceKind::Ocr => w.text_ocr,
    };
    if reading
        .requirement_text
        .contains(char::REPLACEMENT_CHARACTER)
    {
        text = text.min(w.text_unmapped);
    }
    fields.push((ConfidenceField::RequirementText, text));

    // Region: grouping quality.
    let q = evidence.quality;
    let mut region = if q.limit_pair {
        w.region_limit_pair
    } else if q.stacked {
        w.region_stacked
    } else if q.runs > 1 {
        w.region_joined
    } else {
        w.region_single
    };
    if q.split {
        region = region.min(w.region_split);
    }
    if q.leftover {
        region = region.min(w.region_leftover);
    }
    fields.push((ConfidenceField::Region, region));

    if let Some(c) = &callout {
        fields.push((ConfidenceField::Kind, kind(c, evidence.near_line, w)));
        fields.push((
            ConfidenceField::Nominal,
            nominal(c, &reading.requirement_text, &reading.parse_hints, w),
        ));
    }

    // Unit.
    let inch_assumed = reading.parse_hints.contains(&ParseHint::InchFromNotation);
    let unit = if inch_assumed {
        w.unit_inch_notation
    } else if callout.as_ref().is_some_and(|c| c.unit.is_some()) || reading.unit == Some(Unit::Deg)
    {
        w.unit_written
    } else {
        w.unit_drawing
    };
    fields.push((ConfidenceField::Unit, unit));

    fields.push((
        ConfidenceField::Tolerance,
        tolerance(reading, callout.as_ref(), w),
    ));

    let unknown_fit = hints(reading)
        .iter()
        .any(|h| matches!(h, DerivationHint::UnknownFit { .. }));
    if reading.fit.is_some() {
        let fit = if unknown_fit {
            w.fit_unknown
        } else if reading.derivation.is_some() {
            w.fit_known
        } else {
            w.fit_unchecked
        };
        fields.push((ConfidenceField::Fit, fit));
    }
    if callout.as_ref().is_some_and(|c| c.quantity.is_some()) {
        fields.push((ConfidenceField::Quantity, w.quantity));
    }
    match DimensionRole::of(reading.derivation.as_ref()) {
        _ if evidence.framed => fields.push((ConfidenceField::Role, w.role_basic)),
        DimensionRole::Reference => fields.push((ConfidenceField::Role, w.role_reference)),
        _ if callout.as_ref().is_some_and(|c| c.reference) => {
            fields.push((ConfidenceField::Role, w.role_reference));
        }
        _ => {}
    }

    let overall = fields.iter().map(|(_, v)| *v).min().unwrap_or(0);
    Confidence::new(
        Permille::saturating(overall),
        fields.into_iter().map(|(field, value)| FieldConfidence {
            field,
            value: Permille::saturating(value),
        }),
    )
}

fn hints(reading: &Reading) -> &[DerivationHint] {
    reading
        .derivation
        .as_ref()
        .map_or(&[][..], |d| d.hints.as_slice())
}

fn kind(c: &Callout, near_line: bool, w: &Weights) -> u16 {
    match &c.kind {
        Kind::Thread {
            pitch: Some(pitch), ..
        } if pitch.value <= Decimal::ZERO || pitch.value > c.nominal.value * MAX_PITCH_RATIO => {
            w.kind_thread_pitch
        }
        Kind::Linear => {
            let written = c.tolerance.is_some()
                || c.fit.is_some()
                || c.quantity.is_some()
                || c.reference
                || c.unit.is_some()
                || !c.suffixes.is_empty();
            if written {
                w.kind_toleranced
            } else if near_line {
                w.kind_bare_at_line
            } else {
                w.kind_bare_alone
            }
        }
        _ => w.kind_marked,
    }
}

/// True if a number in `text` is written with a leading zero before another digit (`01`,
/// `007`). `0.5` and `10.05` are not.
fn has_leading_zero(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len().saturating_sub(1)).any(|i| {
        chars[i] == '0'
            && chars[i + 1].is_ascii_digit()
            && (i == 0 || !(chars[i - 1].is_ascii_digit() || matches!(chars[i - 1], '.' | ',')))
    })
}

fn nominal(c: &Callout, text: &str, parse_hints: &[ParseHint], w: &Weights) -> u16 {
    let mut value = w.nominal;
    if parse_hints.contains(&ParseHint::DecimalComma) {
        value = value.min(w.nominal_decimal_comma);
    }
    if c.nominal.is_inch_notation() {
        value = value.min(w.nominal_inch_notation);
    }
    if has_leading_zero(text) {
        value = value.min(w.nominal_leading_zero);
    }
    if c.nominal.value <= Decimal::ZERO {
        value = value.min(w.nominal_zero);
    }
    if c.kind == Kind::Angle && c.nominal.value > Decimal::from(360) {
        value = value.min(w.nominal_angle_range);
    }
    value
}

fn tolerance(reading: &Reading, callout: Option<&Callout>, w: &Weights) -> u16 {
    if !reading.inspect {
        return w.tolerance_not_inspected;
    }
    let hints = hints(reading);
    let mut value = match reading.derivation.as_ref().map(|d| &d.rule) {
        None => match callout.and_then(|c| c.tolerance.as_ref()) {
            Some(_) => w.tolerance_explicit,
            None => w.tolerance_not_interpreted,
        },
        Some(DerivationRule::Explicit | DerivationRule::Manual) => w.tolerance_explicit,
        Some(DerivationRule::Fit { .. }) => w.tolerance_fit,
        Some(
            DerivationRule::General { .. }
            | DerivationRule::DrawingRule { .. }
            | DerivationRule::DecimalRule { .. }
            | DerivationRule::CustomTable { .. },
        ) => w.tolerance_general,
        Some(DerivationRule::NoToleranceDefined) => w.tolerance_none_defined,
    };
    for hint in hints {
        value = value.min(match hint {
            DerivationHint::FitDeviationsDiffer { .. } => w.tolerance_fit_differs,
            DerivationHint::UnknownFit { .. } => w.tolerance_fit_unknown,
            DerivationHint::SizeOutsideTable { .. } => w.tolerance_outside_table,
            DerivationHint::ReferenceDimension | DerivationHint::BasicDimension => {
                w.tolerance_not_inspected
            }
        });
    }
    if !reading.notes.is_empty() {
        value = value.min(w.tolerance_undecided);
    }
    match callout.and_then(|c| c.tolerance.as_ref()) {
        Some(Tolerance::Deviations { upper, lower }) if upper.value < lower.value => {
            value = value.min(w.tolerance_inverted);
        }
        Some(Tolerance::Symmetric(t)) if t.value.is_zero() => {
            value = value.min(w.tolerance_empty);
        }
        _ => {}
    }
    if let (Some(upper), Some(lower)) = (reading.upper_limit, reading.lower_limit)
        && upper <= lower
    {
        value = value.min(w.tolerance_empty);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpret::CalloutOnly;
    use crate::read::read_callout;
    use dimo_tolerance::Measures;

    fn evidence_of(reading: &Reading) -> Evidence<'_> {
        Evidence {
            reading,
            quality: GroupQuality {
                runs: 1,
                ..GroupQuality::default()
            },
            framed: false,
            source: SourceKind::PdfText,
            near_line: true,
        }
    }

    fn read(text: &str) -> Reading {
        read_callout(text, false, Unit::Mm, &CalloutOnly, &Measures::default())
    }

    fn overall(c: &Confidence) -> u16 {
        c.overall.get()
    }

    fn field(c: &Confidence, f: ConfidenceField) -> Option<u16> {
        c.field(f).map(Permille::get)
    }

    // FR-REC-10: per field and overall; the overall value is the weakest field.
    #[test]
    fn a_clean_toleranced_callout_is_high() {
        let reading = read("Ø30 H7 +0.0203 -0");
        let c = score(&evidence_of(&reading));
        assert!(c.is_valid());
        assert_eq!(field(&c, ConfidenceField::Kind), Some(WEIGHTS.kind_marked));
        assert_eq!(
            field(&c, ConfidenceField::Tolerance),
            Some(WEIGHTS.tolerance_explicit)
        );
        assert_eq!(field(&c, ConfidenceField::Fit), Some(WEIGHTS.fit_known));
        assert_eq!(field(&c, ConfidenceField::Quantity), None);
        assert_eq!(field(&c, ConfidenceField::Role), None);
        let lowest = c.fields.iter().map(|f| f.value.get()).min().unwrap();
        assert_eq!(overall(&c), lowest);
        assert!(overall(&c) >= HIGH_CONFIDENCE);
    }

    #[test]
    fn a_bare_number_needs_a_line_nearby() {
        let reading = read("42");
        let at_line = score(&evidence_of(&reading));
        let alone = score(&Evidence {
            near_line: false,
            ..evidence_of(&reading)
        });
        assert_eq!(
            field(&at_line, ConfidenceField::Kind),
            Some(WEIGHTS.kind_bare_at_line)
        );
        assert_eq!(overall(&alone), WEIGHTS.kind_bare_alone);
        // A marked kind does not need the line.
        let reading = read("Ø42");
        let alone = score(&Evidence {
            near_line: false,
            ..evidence_of(&reading)
        });
        assert_eq!(
            field(&alone, ConfidenceField::Kind),
            Some(WEIGHTS.kind_marked)
        );
    }

    #[test]
    fn source_kind_and_grouping_lower_confidence() {
        let reading = read("12.5±0.1");
        let base = score(&evidence_of(&reading));
        let ocr = score(&Evidence {
            source: SourceKind::Ocr,
            ..evidence_of(&reading)
        });
        assert!(overall(&ocr) < overall(&base));
        assert_eq!(
            field(&ocr, ConfidenceField::RequirementText),
            Some(WEIGHTS.text_ocr)
        );
        let leftover = score(&Evidence {
            quality: GroupQuality {
                runs: 1,
                leftover: true,
                ..GroupQuality::default()
            },
            ..evidence_of(&reading)
        });
        assert_eq!(overall(&leftover), WEIGHTS.region_leftover);
        let stacked = score(&Evidence {
            quality: GroupQuality {
                runs: 3,
                stacked: true,
                ..GroupQuality::default()
            },
            ..evidence_of(&reading)
        });
        assert_eq!(
            field(&stacked, ConfidenceField::Region),
            Some(WEIGHTS.region_stacked)
        );
    }

    #[test]
    fn semantic_checks_lower_their_field() {
        let cases: [(&str, ConfidenceField, u16); 8] = [
            // Deviations written lower first.
            (
                "25 -0.2 +0.1",
                ConfidenceField::Tolerance,
                WEIGHTS.tolerance_inverted,
            ),
            ("25±0", ConfidenceField::Tolerance, WEIGHTS.tolerance_empty),
            (
                "12.02/12.02",
                ConfidenceField::Tolerance,
                WEIGHTS.tolerance_empty,
            ),
            // A pitch of half the diameter is no thread.
            ("M8x4", ConfidenceField::Kind, WEIGHTS.kind_thread_pitch),
            (
                "400°",
                ConfidenceField::Nominal,
                WEIGHTS.nominal_angle_range,
            ),
            (
                "007",
                ConfidenceField::Nominal,
                WEIGHTS.nominal_leading_zero,
            ),
            ("0", ConfidenceField::Nominal, WEIGHTS.nominal_zero),
            ("Ø.250", ConfidenceField::Unit, WEIGHTS.unit_inch_notation),
        ];
        for (text, f, want) in cases {
            let reading = read(text);
            assert!(reading.parse_error.is_none(), "{text}");
            let c = score(&evidence_of(&reading));
            assert_eq!(field(&c, f), Some(want), "{text}");
            assert!(overall(&c) <= want, "{text}");
        }
        assert_eq!(
            field(
                &score(&evidence_of(&read("M8x1.25-6H"))),
                ConfidenceField::Kind
            ),
            Some(WEIGHTS.kind_marked)
        );
        assert!(!has_leading_zero("10.05 +0.0203 -0"));
    }

    #[test]
    fn roles_and_quantity_get_a_field() {
        let reading = read("(42)");
        let c = score(&evidence_of(&reading));
        assert_eq!(
            field(&c, ConfidenceField::Role),
            Some(WEIGHTS.role_reference)
        );
        assert_eq!(
            field(&c, ConfidenceField::Tolerance),
            Some(WEIGHTS.tolerance_not_inspected)
        );
        let reading = read_callout("40", true, Unit::Mm, &CalloutOnly, &Measures::default());
        let c = score(&Evidence {
            framed: true,
            ..evidence_of(&reading)
        });
        assert_eq!(field(&c, ConfidenceField::Role), Some(WEIGHTS.role_basic));
        let c = score(&evidence_of(&read("4X Ø6.6 THRU")));
        assert_eq!(field(&c, ConfidenceField::Quantity), Some(WEIGHTS.quantity));
    }
}
