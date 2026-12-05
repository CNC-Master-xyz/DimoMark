//! `dimo list`: the characteristic list of a saved project on standard output, as a text
//! table, CSV or JSON (FR-AUT-01, FR-AUT-02).
//!
//! CSV and JSON are the bytes of the exports of the app (`dimo export`), so a script can read
//! them without a file. The table is for people: the same rows, a few columns.

use std::path::Path;

use dimo_core::Language;
use dimo_export::{
    BalloonMode, CharacteristicList, ExportFormat, ListCharacteristic, RenderOptions, Snapshot,
};
use dimo_io::project::ProjectFile;

use crate::error::{CliError, Output};

/// How the list is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListFormat {
    /// A table of the main columns.
    #[default]
    Table,
    /// The CSV of the app.
    Csv,
    /// The JSON list of `docs/schema/characteristics.schema.json`.
    Json,
}

/// The list of the project file at `path`.
pub fn list_project(
    path: &Path,
    format: ListFormat,
    language: Language,
) -> Result<Output, CliError> {
    let file = ProjectFile::load(path)
        .map_err(|e| CliError::usage(format!("cannot open the project: {e}")))?
        .file;
    list_file(&file, format, language)
}

/// The list of a loaded project file.
pub fn list_file(
    file: &ProjectFile,
    format: ListFormat,
    language: Language,
) -> Result<Output, CliError> {
    let export = match format {
        ListFormat::Table => {
            let list = CharacteristicList::of(&file.project);
            let note = if list.characteristics.is_empty() {
                "no characteristics\n"
            } else {
                ""
            };
            return Ok(Output::text(table(&list.characteristics)).with_stderr(note));
        }
        ListFormat::Csv => ExportFormat::Csv,
        ListFormat::Json => ExportFormat::CharacteristicsJson,
    };
    let snapshot = Snapshot::of_file(file, false)
        .map_err(|e| CliError::Failed(format!("cannot read the project: {e}")))?;
    let options = RenderOptions {
        format: export,
        language,
        balloons: BalloonMode::PageContent,
        blank_columns: dimo_report::DEFAULT_BLANK_COLUMNS,
    };
    let bytes = dimo_export::render(&snapshot.source(), options, None)
        .map_err(|e| CliError::Failed(format!("cannot write the list: {e}")))?;
    Ok(Output {
        stdout: bytes,
        ..Output::default()
    })
}

/// The table: number, kind, requirement, nominal, lower and upper limit, unit, rule, status
/// and sheet. Columns are as wide as their longest cell, capped for the requirement text.
fn table(rows: &[ListCharacteristic]) -> String {
    const HEAD: [&str; 10] = [
        "No",
        "Kind",
        "Requirement",
        "Nominal",
        "Lower",
        "Upper",
        "Unit",
        "Rule",
        "Status",
        "Sheet",
    ];
    let cells: Vec<[String; 10]> = rows
        .iter()
        .map(|c| {
            [
                c.number.to_string(),
                name(&c.kind),
                shorten(&c.requirement_text, 40),
                c.nominal.map(|d| d.to_string()).unwrap_or_default(),
                c.lower_limit.map(|d| d.to_string()).unwrap_or_default(),
                c.upper_limit.map(|d| d.to_string()).unwrap_or_default(),
                c.unit.map(|u| name(&u)).unwrap_or_default(),
                c.tolerance_rule.clone().unwrap_or_default(),
                name(&c.status),
                c.sheet.map(|s| s.to_string()).unwrap_or_default(),
            ]
        })
        .collect();
    let widths: Vec<usize> = (0..HEAD.len())
        .map(|i| {
            cells
                .iter()
                .map(|row| row[i].chars().count())
                .chain([HEAD[i].chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |row: &[&str]| {
        let mut text = String::new();
        for (cell, width) in row.iter().zip(&widths) {
            text.push_str(cell);
            text.push_str(&" ".repeat(width - cell.chars().count() + 2));
        }
        text.truncate(text.trim_end().len());
        text.push('\n');
        text
    };
    let mut out = line(&HEAD);
    for row in &cells {
        let refs: Vec<&str> = row.iter().map(String::as_str).collect();
        out.push_str(&line(&refs));
    }
    out
}

/// The serde name of an enum value, such as `diameter`.
fn name<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// `text` on one line, at most `max` characters, with `...` where it was cut.
fn shorten(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max.saturating_sub(3)).collect();
    format!("{cut}...")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_on_one_line() {
        assert_eq!(shorten("a  b\nc", 10), "a b c");
        assert_eq!(shorten("abcdefghij", 8), "abcde...");
    }
}
