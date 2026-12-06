//! The placeholder syntax and the list of placeholder names (FR-EXP-05).
//!
//! A placeholder is `{{name}}` in the text of a cell. The name is lower case letters, digits,
//! underscores and dots; spaces inside the braces and capitals are tolerated. The names are
//! listed in [`catalogue`] and documented in the user guide; a test keeps both in step.

use dimo_core::TitleBlockKey;

/// Where a placeholder can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    /// Anywhere in the workbook: one value for the whole file.
    Anywhere,
    /// Only in a characteristic row: the value of the characteristic of this copy of the row.
    Row,
}

/// Most result columns and part columns a template may name (`sample.N`, `c.result.N`).
pub const MAX_SAMPLE_NUMBER: usize = 200;

/// A project or report value, the same everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "named like the placeholder")]
pub enum Global {
    PartNumber,
    PartName,
    Customer,
    OrderReference,
    DrawingFile,
    Revision,
    DrawingSha256,
    ReportNumber,
    ReportDate,
    Company,
    InspectedBy,
    ApprovedBy,
    Remarks,
    Verdict,
    CharacteristicCount,
    SampleCount,
    PassCount,
    FailCount,
    NotEvaluatedCount,
    MissingCount,
}

/// A value of one part (sample) column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "named like the placeholder")]
pub enum SampleField {
    Serial,
    Date,
    Inspector,
    Gauges,
    Comment,
    Verdict,
}

/// A value of the characteristic of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs, reason = "named like the placeholder")]
pub enum RowField {
    Index,
    Number,
    Kind,
    Requirement,
    Quantity,
    Nominal,
    UpperDeviation,
    LowerDeviation,
    LowerLimit,
    UpperLimit,
    Unit,
    Fit,
    Rule,
    RuleDetail,
    Method,
    Gauge,
    Classification,
    Verdict,
}

/// What a name stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// A project or report value.
    Global(Global),
    /// A title block field of the drawing.
    Title(TitleBlockKey),
    /// A value of part column `N` (from 1).
    Sample(usize, SampleField),
    /// A value of the characteristic of the row.
    Row(RowField),
    /// The result of part `N` (from 1) for the characteristic of the row.
    Result(usize),
    /// The verdict of that result.
    ResultVerdict(usize),
}

impl Field {
    /// Where the placeholder can be used.
    pub const fn scope(self) -> Scope {
        match self {
            Self::Global(_) | Self::Title(_) | Self::Sample(..) => Scope::Anywhere,
            Self::Row(_) | Self::Result(_) | Self::ResultVerdict(_) => Scope::Row,
        }
    }

    /// True if the value is a number that a cell holding only this placeholder stores as a
    /// number (rule 5: the digits are the exact decimal text).
    pub const fn numeric(self) -> bool {
        matches!(
            self,
            Self::Global(
                Global::CharacteristicCount
                    | Global::SampleCount
                    | Global::PassCount
                    | Global::FailCount
                    | Global::NotEvaluatedCount
                    | Global::MissingCount
            ) | Self::Row(
                RowField::Index
                    | RowField::Number
                    | RowField::Quantity
                    | RowField::Nominal
                    | RowField::UpperDeviation
                    | RowField::LowerDeviation
                    | RowField::LowerLimit
                    | RowField::UpperLimit
            ) | Self::Result(_)
        )
    }
}

const GLOBALS: &[(&str, Global)] = &[
    ("part_number", Global::PartNumber),
    ("part_name", Global::PartName),
    ("customer", Global::Customer),
    ("order_reference", Global::OrderReference),
    ("drawing_file", Global::DrawingFile),
    ("revision", Global::Revision),
    ("drawing_sha256", Global::DrawingSha256),
    ("report_number", Global::ReportNumber),
    ("report_date", Global::ReportDate),
    ("company", Global::Company),
    ("inspected_by", Global::InspectedBy),
    ("approved_by", Global::ApprovedBy),
    ("remarks", Global::Remarks),
    ("verdict", Global::Verdict),
    ("characteristic_count", Global::CharacteristicCount),
    ("sample_count", Global::SampleCount),
    ("pass_count", Global::PassCount),
    ("fail_count", Global::FailCount),
    ("not_evaluated_count", Global::NotEvaluatedCount),
    ("missing_count", Global::MissingCount),
];

const TITLE: &[(&str, TitleBlockKey)] = &[
    ("title.part_number", TitleBlockKey::PartNumber),
    ("title.part_name", TitleBlockKey::PartName),
    ("title.revision", TitleBlockKey::Revision),
    ("title.material", TitleBlockKey::Material),
    ("title.general_tolerance", TitleBlockKey::GeneralTolerance),
    ("title.units", TitleBlockKey::Units),
    ("title.projection", TitleBlockKey::Projection),
    ("title.scale", TitleBlockKey::Scale),
    ("title.surface_texture", TitleBlockKey::SurfaceTexture),
];

const SAMPLES: &[(&str, SampleField)] = &[
    ("serial", SampleField::Serial),
    ("date", SampleField::Date),
    ("inspector", SampleField::Inspector),
    ("gauges", SampleField::Gauges),
    ("comment", SampleField::Comment),
    ("verdict", SampleField::Verdict),
];

const ROWS: &[(&str, RowField)] = &[
    ("c.index", RowField::Index),
    ("c.number", RowField::Number),
    ("c.kind", RowField::Kind),
    ("c.requirement", RowField::Requirement),
    ("c.quantity", RowField::Quantity),
    ("c.nominal", RowField::Nominal),
    ("c.upper_deviation", RowField::UpperDeviation),
    ("c.lower_deviation", RowField::LowerDeviation),
    ("c.lower_limit", RowField::LowerLimit),
    ("c.upper_limit", RowField::UpperLimit),
    ("c.unit", RowField::Unit),
    ("c.fit", RowField::Fit),
    ("c.rule", RowField::Rule),
    ("c.rule_detail", RowField::RuleDetail),
    ("c.method", RowField::Method),
    ("c.gauge", RowField::Gauge),
    ("c.classification", RowField::Classification),
    ("c.verdict", RowField::Verdict),
];

/// The field a placeholder name stands for, `None` for a name this version does not know. The
/// name is compared in lower case.
pub fn parse_name(name: &str) -> Option<Field> {
    let name = name.to_ascii_lowercase();
    if let Some((_, g)) = GLOBALS.iter().find(|(n, _)| *n == name) {
        return Some(Field::Global(*g));
    }
    if let Some((_, k)) = TITLE.iter().find(|(n, _)| *n == name) {
        return Some(Field::Title(*k));
    }
    if let Some((_, r)) = ROWS.iter().find(|(n, _)| *n == name) {
        return Some(Field::Row(*r));
    }
    if let Some(rest) = name.strip_prefix("c.result.") {
        return number(rest).map(Field::Result);
    }
    if let Some(rest) = name.strip_prefix("c.result_verdict.") {
        return number(rest).map(Field::ResultVerdict);
    }
    let rest = name.strip_prefix("sample.")?;
    let (n, field) = rest.split_once('.')?;
    let (_, field) = SAMPLES.iter().find(|(f, _)| *f == field)?;
    Some(Field::Sample(number(n)?, *field))
}

/// A part number of a name: digits without sign, 1 to [`MAX_SAMPLE_NUMBER`].
fn number(text: &str) -> Option<usize> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: usize = text.parse().ok()?;
    (1..=MAX_SAMPLE_NUMBER).contains(&n).then_some(n)
}

/// One entry of the documented list of placeholders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldDoc {
    /// The name as the user writes it between the braces; `N` stands for a part number.
    pub name: &'static str,
    /// Where it can be used.
    pub scope: Scope,
    /// True if a cell holding only this placeholder gets a number.
    pub numeric: bool,
}

/// Every placeholder name, in the order of the user guide.
pub fn catalogue() -> Vec<FieldDoc> {
    let mut list = Vec::new();
    let mut add = |name: &'static str, field: Field| {
        list.push(FieldDoc {
            name,
            scope: field.scope(),
            numeric: field.numeric(),
        });
    };
    for (name, g) in GLOBALS {
        add(name, Field::Global(*g));
    }
    for (name, k) in TITLE {
        add(name, Field::Title(*k));
    }
    for (name, f) in [
        ("sample.N.serial", SampleField::Serial),
        ("sample.N.date", SampleField::Date),
        ("sample.N.inspector", SampleField::Inspector),
        ("sample.N.gauges", SampleField::Gauges),
        ("sample.N.comment", SampleField::Comment),
        ("sample.N.verdict", SampleField::Verdict),
    ] {
        add(name, Field::Sample(1, f));
    }
    for (name, r) in ROWS {
        add(name, Field::Row(*r));
    }
    add("c.result.N", Field::Result(1));
    add("c.result_verdict.N", Field::ResultVerdict(1));
    list
}

/// A piece of a cell text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece<'a> {
    /// Text that is no placeholder.
    Text(&'a str),
    /// A well formed placeholder; `name` is trimmed, `raw` is the text with the braces.
    Placeholder {
        /// The name as written, trimmed.
        name: &'a str,
        /// The whole placeholder as written.
        raw: &'a str,
    },
    /// An opening `{{` without a usable name or without the closing `}}`.
    Bad(&'a str),
}

/// True if `c` may be part of a name.
const fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

/// Splits `text` into text and placeholders.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        if open > 0 {
            out.push(Piece::Text(&rest[..open]));
        }
        let tail = &rest[open..];
        let Some(close) = tail.find("}}") else {
            out.push(Piece::Bad(tail));
            rest = "";
            break;
        };
        let raw = &tail[..close + 2];
        let name = raw[2..raw.len() - 2].trim();
        if !name.is_empty() && name.chars().all(name_char) {
            out.push(Piece::Placeholder { name, raw });
        } else {
            out.push(Piece::Bad(raw));
        }
        rest = &tail[close + 2..];
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    #[test]
    fn names_parse() {
        let cases = [
            ("part_number", Some(Field::Global(Global::PartNumber))),
            ("Part_Number", Some(Field::Global(Global::PartNumber))),
            ("title.scale", Some(Field::Title(TitleBlockKey::Scale))),
            ("c.nominal", Some(Field::Row(RowField::Nominal))),
            ("c.result.1", Some(Field::Result(1))),
            ("c.result.200", Some(Field::Result(200))),
            ("c.result.201", None),
            ("c.result.0", None),
            ("c.result.", None),
            ("c.result.+1", None),
            ("c.result_verdict.12", Some(Field::ResultVerdict(12))),
            (
                "sample.3.serial",
                Some(Field::Sample(3, SampleField::Serial)),
            ),
            ("sample.x.serial", None),
            ("sample.3", None),
            ("sample.3.colour", None),
            ("nonsense", None),
            ("", None),
        ];
        for (name, expected) in cases {
            assert_eq!(parse_name(name), expected, "{name:?}");
        }
    }

    #[test]
    fn every_catalogue_name_parses() {
        for doc in catalogue() {
            let name = doc.name.replace('N', "2");
            let field = parse_name(&name).unwrap_or_else(|| panic!("{name} does not parse"));
            assert_eq!(field.scope(), doc.scope, "{name}");
            assert_eq!(field.numeric(), doc.numeric, "{name}");
        }
        let names: std::collections::BTreeSet<_> = catalogue().iter().map(|d| d.name).collect();
        assert_eq!(names.len(), catalogue().len(), "names are unique");
    }

    #[test]
    fn text_splits_into_pieces() {
        use Piece::{Bad, Placeholder, Text};
        let cases: Vec<(&str, Vec<Piece<'_>>)> = vec![
            ("plain", vec![Text("plain")]),
            ("", vec![]),
            (
                "{{part_number}}",
                vec![Placeholder {
                    name: "part_number",
                    raw: "{{part_number}}",
                }],
            ),
            (
                "No. {{ c.number }} of {{characteristic_count}}!",
                vec![
                    Text("No. "),
                    Placeholder {
                        name: "c.number",
                        raw: "{{ c.number }}",
                    },
                    Text(" of "),
                    Placeholder {
                        name: "characteristic_count",
                        raw: "{{characteristic_count}}",
                    },
                    Text("!"),
                ],
            ),
            ("a {{ b", vec![Text("a "), Bad("{{ b")]),
            ("{{}}", vec![Bad("{{}}")]),
            ("{{two words}}", vec![Bad("{{two words}}")]),
            ("{{a-b}}", vec![Bad("{{a-b}}")]),
            ("{{{x}}}", vec![Bad("{{{x}}"), Text("}")]),
            ("}} only", vec![Text("}} only")]),
        ];
        for (text, expected) in cases {
            assert_eq!(pieces(text), expected, "{text:?}");
        }
    }
}
