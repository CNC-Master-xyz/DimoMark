//! The values of the placeholders for one project (FR-EXP-05).
//!
//! They come from the report model of the inspection report, so a template shows what the
//! bundled reports show: the same rows in number order, the same results and verdicts, numbers
//! with the scale they were typed with. Words (verdicts, attribute results, rules) are the ones
//! of the bundled report labels, in the language of the export (D-32).

use std::collections::BTreeMap;

use dimo_core::decimal::parse_decimal;
use dimo_core::{Language, Project, ReportKind, Timestamp, TitleBlockKey};
use dimo_report::model::{Cell, CellType, CellVerdict, GroupVerdict, Row, SampleColumn};
use dimo_report::{ReportModel, ReportOptions};

use super::TemplateError;
use super::names::{Field, Global, RowField, SampleField};

/// The value of a placeholder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Value {
    /// The text, with the decimal separator of the export language.
    pub text: String,
    /// For a number: the exact decimal digits with a point, no plus sign (rule 5). A cell that
    /// holds only this placeholder stores them as a number.
    pub number: Option<String>,
}

impl Value {
    fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            number: None,
        }
    }

    /// A number in the report language; a text that is not a number stays text.
    fn decimal(text: &str, language: Language) -> Self {
        let digits = match language {
            Language::En => text.to_owned(),
            Language::De => text.replace(',', "."),
        };
        let digits = digits.strip_prefix('+').unwrap_or(&digits);
        Self {
            text: text.to_owned(),
            number: parse_decimal(digits).map(|_| digits.to_owned()),
        }
    }
}

/// Words of one language (the `verdicts`, `attributes` and `rules` of the bundled labels).
struct Words {
    pass: &'static str,
    fail: &'static str,
    open: &'static str,
    not_evaluated: &'static str,
    missing: &'static str,
    ok: &'static str,
    not_ok: &'static str,
    rules: [(&'static str, &'static str); 8],
}

const EN: Words = Words {
    pass: "Pass",
    fail: "Fail",
    open: "Open",
    not_evaluated: "Not evaluated",
    missing: "Missing",
    ok: "OK",
    not_ok: "Not OK",
    rules: [
        ("explicit", "Drawing"),
        ("fit", "Fit"),
        ("drawing_rule", "Drawing rule"),
        ("general", "General"),
        ("decimal_rule", "Decimals"),
        ("custom_table", "Table"),
        ("no_tolerance_defined", "No tolerance"),
        ("manual", "Manual"),
    ],
};

const DE: Words = Words {
    pass: "i.O.",
    fail: "n.i.O.",
    open: "Offen",
    not_evaluated: "Nicht bewertet",
    missing: "Fehlt",
    ok: "i.O.",
    not_ok: "n.i.O.",
    rules: [
        ("explicit", "Zeichnung"),
        ("fit", "Passung"),
        ("drawing_rule", "Zeichnungsregel"),
        ("general", "Allgemein"),
        ("decimal_rule", "Dezimalstellen"),
        ("custom_table", "Tabelle"),
        ("no_tolerance_defined", "Keine Toleranz"),
        ("manual", "Manuell"),
    ],
};

/// A serde code (`diameter`, `none`) as text.
fn code<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Everything the placeholders can show for one project and language.
#[derive(Debug)]
pub(super) struct Values {
    model: ReportModel,
    title: BTreeMap<TitleBlockKey, String>,
    language: Language,
}

impl Values {
    /// The values of `project`; `fallback_date` is the report date of a project without one.
    pub(super) fn new(
        project: &Project,
        language: Language,
        fallback_date: &Timestamp,
    ) -> Result<Self, TemplateError> {
        let options = ReportOptions {
            fallback_date: Some(fallback_date.clone()),
            ..ReportOptions::new(ReportKind::InspectionReport, language)
        };
        let model = ReportModel::build(project, &options)
            .map_err(|e| TemplateError::Data(e.to_string()))?;
        // The first sheet of the current revision that has the field.
        let mut title = BTreeMap::new();
        for sheet in project
            .current_revision()
            .map_or(&[][..], |r| &r.sheets[..])
        {
            for field in sheet.title_block.iter().flat_map(|t| &t.fields) {
                title.entry(field.key).or_insert_with(|| field.text.clone());
            }
        }
        Ok(Self {
            model,
            title,
            language,
        })
    }

    /// The number of characteristic rows.
    pub(super) fn row_count(&self) -> usize {
        self.model.rows.len()
    }

    fn words(&self) -> &'static Words {
        match self.language {
            Language::En => &EN,
            Language::De => &DE,
        }
    }

    fn group(&self, verdict: GroupVerdict) -> &'static str {
        let w = self.words();
        match verdict {
            GroupVerdict::Pass => w.pass,
            GroupVerdict::Fail => w.fail,
            GroupVerdict::Open => w.open,
        }
    }

    fn cell_verdict(&self, verdict: CellVerdict) -> &'static str {
        let w = self.words();
        match verdict {
            CellVerdict::Pass => w.pass,
            CellVerdict::Fail => w.fail,
            CellVerdict::NotEvaluated => w.not_evaluated,
            CellVerdict::Missing => w.missing,
        }
    }

    /// The value of `field`; `row` is the index of the characteristic for row fields. A value
    /// that does not exist (no such part, no such row) is empty.
    pub(super) fn get(&self, field: Field, row: Option<usize>) -> Value {
        match field {
            Field::Global(g) => self.global(g),
            Field::Title(key) => Value::text(self.title.get(&key).cloned().unwrap_or_default()),
            Field::Sample(n, f) => self
                .model
                .samples
                .get(n - 1)
                .map_or_else(Value::default, |s| self.sample(s, f)),
            Field::Row(f) => row
                .and_then(|i| self.model.rows.get(i).map(|r| (i, r)))
                .map_or_else(Value::default, |(i, r)| self.row(i, r, f)),
            Field::Result(n) => self.cell_of(row, n).map_or_else(Value::default, |c| {
                let w = self.words();
                match c.cell_type {
                    CellType::None => Value::default(),
                    CellType::Variable => Value::decimal(&c.value, self.language),
                    CellType::Attribute => {
                        Value::text(if c.value == "ok" { w.ok } else { w.not_ok })
                    }
                }
            }),
            Field::ResultVerdict(n) => self.cell_of(row, n).map_or_else(Value::default, |c| {
                Value::text(self.cell_verdict(c.verdict))
            }),
        }
    }

    fn cell_of(&self, row: Option<usize>, sample: usize) -> Option<&Cell> {
        self.model.rows.get(row?)?.cells.get(sample - 1)
    }

    fn global(&self, g: Global) -> Value {
        let (h, s) = (&self.model.header, &self.model.summary);
        let count = |text: &str| Value::decimal(text, self.language);
        match g {
            Global::PartNumber => Value::text(&h.part_number),
            Global::PartName => Value::text(&h.part_name),
            Global::Customer => Value::text(&h.customer),
            Global::OrderReference => Value::text(&h.order_reference),
            Global::DrawingFile => Value::text(&h.drawing_file),
            Global::Revision => Value::text(&h.revision),
            Global::DrawingSha256 => Value::text(&h.sha256),
            Global::ReportNumber => Value::text(&h.report_number),
            Global::ReportDate => Value::text(&h.report_date),
            Global::Company => Value::text(&h.company),
            Global::InspectedBy => Value::text(&self.model.signatures.inspected_by.name),
            Global::ApprovedBy => Value::text(&self.model.signatures.approved_by.name),
            Global::Remarks => Value::text(&self.model.remarks),
            Global::Verdict => Value::text(self.group(s.verdict)),
            Global::CharacteristicCount => count(&s.characteristics),
            Global::SampleCount => count(&s.samples),
            Global::PassCount => count(&s.counts.pass),
            Global::FailCount => count(&s.counts.fail),
            Global::NotEvaluatedCount => count(&s.counts.not_evaluated),
            Global::MissingCount => count(&s.counts.missing),
        }
    }

    fn sample(&self, s: &SampleColumn, field: SampleField) -> Value {
        match field {
            SampleField::Serial => Value::text(&s.serial),
            SampleField::Date => Value::text(&s.date),
            SampleField::Inspector => Value::text(&s.inspector),
            SampleField::Gauges => Value::text(&s.gauges),
            SampleField::Comment => Value::text(&s.comment),
            SampleField::Verdict => Value::text(self.group(s.verdict)),
        }
    }

    fn row(&self, index: usize, r: &Row, field: RowField) -> Value {
        let number = |text: &str| Value::decimal(text, self.language);
        match field {
            RowField::Index => number(&(index + 1).to_string()),
            RowField::Number => number(&r.number),
            RowField::Kind => Value::text(code(&r.kind)),
            RowField::Requirement => Value::text(&r.requirement),
            RowField::Quantity => number(&r.quantity),
            RowField::Nominal => number(&r.nominal),
            RowField::UpperDeviation => number(&r.upper_deviation),
            RowField::LowerDeviation => number(&r.lower_deviation),
            RowField::LowerLimit => number(&r.lower_limit),
            RowField::UpperLimit => number(&r.upper_limit),
            RowField::Unit => Value::text(&r.unit),
            RowField::Fit => Value::text(&r.fit),
            RowField::Rule => {
                let key = r.rule.map(dimo_report::model::RuleCode::code);
                Value::text(
                    key.and_then(|k| {
                        self.words()
                            .rules
                            .iter()
                            .find(|(code, _)| *code == k)
                            .map(|(_, word)| *word)
                    })
                    .unwrap_or_default(),
                )
            }
            RowField::RuleDetail => Value::text(&r.rule_detail),
            RowField::Method => Value::text(&r.method),
            RowField::Gauge => Value::text(&r.gauge),
            RowField::Classification => Value::text(code(&r.classification)),
            RowField::Verdict => Value::text(self.group(r.verdict)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of the placeholders are the words of the bundled report labels (D-32): a
    /// change of a label must change the table here, or this test fails.
    #[test]
    #[allow(clippy::expect_used, reason = "test")]
    fn words_are_the_words_of_the_bundled_labels() {
        let set = dimo_report::TemplateSet::bundled("dimo-default").expect("bundled template");
        let file = set.labels_file().expect("labels file");
        let labels = String::from_utf8(set.files().get(file).expect("labels content").clone())
            .expect("utf8");
        for (language, words) in [("en", &EN), ("de", &DE)] {
            // The text of one sub table such as `[en.verdicts]`, up to the next table.
            let section = |name: &str| {
                let from = labels
                    .find(&format!("[{language}.{name}]"))
                    .expect("sub table");
                let tail = &labels[from + 1..];
                &tail[..tail.find("\n[").unwrap_or(tail.len())]
            };
            let line = |section: &str, key: &str, word: &str| {
                assert!(
                    section.contains(&format!("{key} = \"{word}\"")),
                    "{language}: {key} = {word}"
                );
            };
            let verdicts = section("verdicts");
            line(verdicts, "pass", words.pass);
            line(verdicts, "fail", words.fail);
            line(verdicts, "open", words.open);
            line(verdicts, "not_evaluated", words.not_evaluated);
            line(verdicts, "missing", words.missing);
            let attributes = section("attributes");
            line(attributes, "ok", words.ok);
            line(attributes, "not_ok", words.not_ok);
            let rules = section("rules");
            for (key, word) in words.rules {
                line(rules, key, word);
            }
        }
    }

    #[test]
    fn numbers_keep_their_digits() {
        let cases = [
            ("12.10", Language::En, Some("12.10")),
            ("12,10", Language::De, Some("12.10")),
            ("+0,1", Language::De, Some("0.1")),
            ("-0.020", Language::En, Some("-0.020")),
            ("3a", Language::En, None),
            ("", Language::En, None),
            ("12,10", Language::En, None),
            ("ok", Language::En, None),
        ];
        for (text, language, expected) in cases {
            let value = Value::decimal(text, language);
            assert_eq!(value.text, text);
            assert_eq!(value.number.as_deref(), expected, "{text} {language:?}");
        }
    }
}
