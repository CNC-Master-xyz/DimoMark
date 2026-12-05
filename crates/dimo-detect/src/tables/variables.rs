//! Variable dimension tables (FR-CHR-04). See the docs of the parent module for the rules.

use dimo_core::geometry::Rect;
use dimo_notation::parse_callout;
use dimo_pdf::TextRun;
use rust_decimal::Decimal;

use super::TableContent;
use crate::layout::SheetLayout;

/// A value of a variable for one variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableValue {
    /// The cell text.
    pub text: String,
    /// The nominal value, if the cell text parses as a dimension (`12.5`, `12,5`, `Ø10`).
    pub nominal: Option<Decimal>,
}

/// A variable of a variable table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    /// The name as printed in the header, such as `A` or `L1`.
    pub name: String,
    /// Indices of the text runs on the sheet that use the variable as a dimension text.
    pub uses: Vec<usize>,
}

/// One variant (row) of a variable table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    /// The name of the variant from the label column; empty if the table has none.
    pub label: String,
    /// The value per variable, in the order of [`VariableTable::variables`]; `None` for an
    /// empty cell.
    pub values: Vec<Option<VariableValue>>,
}

/// A table that gives values to letter dimensions (FR-CHR-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableTable {
    /// Index of the table in the list given to [`find_variable_table`].
    pub table: usize,
    /// True if the variable names stand in the first column and the variants are columns.
    pub transposed: bool,
    /// The header of the variant names, if the table has such a column.
    pub label_header: Option<String>,
    /// The variables in header order.
    pub variables: Vec<Variable>,
    /// The variants in table order.
    pub variants: Vec<Variant>,
}

impl VariableTable {
    /// Variable name and value for the variant at `variant`, for every variable that has a
    /// value there. `None` if there is no such variant.
    pub fn resolve(&self, variant: usize) -> Option<Vec<(&str, &VariableValue)>> {
        let row = self.variants.get(variant)?;
        Some(
            self.variables
                .iter()
                .zip(&row.values)
                .filter_map(|(variable, value)| Some((variable.name.as_str(), value.as_ref()?)))
                .collect(),
        )
    }

    /// The position of the variant with this label, if exactly one has it.
    pub fn variant_by_label(&self, label: &str) -> Option<usize> {
        let mut hits = self
            .variants
            .iter()
            .enumerate()
            .filter(|(_, v)| v.label.eq_ignore_ascii_case(label.trim()));
        match (hits.next(), hits.next()) {
            (Some((index, _)), None) => Some(index),
            _ => None,
        }
    }

    /// The dimension text `text` with its variable replaced by the value of the variant:
    /// `ØA` becomes `Ø12.5`, `2X B` becomes `2X 40`. `None` if the text uses no variable of
    /// this table or the variant has no value for it. The result is read like any callout.
    pub fn substitute(&self, variant: usize, text: &str) -> Option<String> {
        let (prefix, name) = split_use(text)?;
        let position = self.variables.iter().position(|v| v.name == name)?;
        let value = self.variants.get(variant)?.values.get(position)?.as_ref()?;
        // A value that carries its own sign (`Ø10`) does not double the sign of the text.
        let value_text = value.text.trim();
        let bare = value_text.trim_start_matches(['Ø', '⌀', 'ø', 'R']);
        Some(if prefix.ends_with(['Ø', '⌀', 'ø', 'R']) {
            format!("{prefix}{bare}")
        } else {
            format!("{prefix}{value_text}")
        })
    }
}

/// What [`find_variable_table`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariableLookup {
    /// No table gives values to dimension letters of the sheet.
    None,
    /// One table does.
    One(VariableTable),
    /// Several tables do. Nothing is chosen (FR-CHR-04: resolved only when it is clear).
    Ambiguous(Vec<VariableTable>),
}

impl VariableLookup {
    /// The table, if exactly one was found.
    pub fn table(&self) -> Option<&VariableTable> {
        match self {
            Self::One(table) => Some(table),
            Self::None | Self::Ambiguous(_) => None,
        }
    }
}

/// One or two capital letters with up to two digits: `A`, `L1`, `DB`, `D12`.
fn is_variable_name(text: &str) -> bool {
    let letters = text.bytes().take_while(u8::is_ascii_uppercase).count();
    let digits = &text[letters..];
    (1..=2).contains(&letters) && digits.len() <= 2 && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Splits a dimension text that is a variable into what stands before the name (a quantity
/// and a diameter or radius sign) and the name: `2X ØA` gives `("2X Ø", "A")`.
pub(super) fn split_use(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    let mut start = 0;
    // A quantity: digits, `X`, a space.
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        let after_x = text[digits..].strip_prefix(['X', 'x', '×'])?;
        let name_part = after_x.trim_start();
        if name_part.len() == after_x.len() {
            return None;
        }
        start = text.len() - name_part.len();
    }
    let rest = &text[start..];
    let sign = rest
        .chars()
        .next()
        .filter(|c| matches!(c, 'Ø' | '⌀' | 'ø'))
        .map_or(0, char::len_utf8);
    // `R` is a radius sign only in front of a name (`RA`), not alone.
    let radius = usize::from(sign == 0 && rest.starts_with('R') && is_variable_name(&rest[1..]));
    let name = &rest[sign + radius..];
    is_variable_name(name).then(|| (&text[..text.len() - name.len()], name))
}

/// Finds the variable table among `tables` (from [`read_tables`](super::read_tables)). `skip`
/// are indices of text runs that are known to be something else (datum letters of frames,
/// flag numbers) and never count as a use of a variable. Pure; see the module docs for the
/// rules.
pub fn find_variable_table(
    tables: &[TableContent],
    runs: &[TextRun],
    layout: &SheetLayout,
    skip: &[usize],
) -> VariableLookup {
    let mut excluded: Vec<Rect> = layout.excluded_regions();
    excluded.extend(tables.iter().map(|t| t.region));
    let area = layout.drawing_area();
    let inside = |outer: &Rect, run: &TextRun| {
        let c = run.bbox.center();
        c.x >= outer.origin.x
            && c.x <= outer.origin.x + outer.size.width
            && c.y >= outer.origin.y
            && c.y <= outer.origin.y + outer.size.height
    };
    // Dimension texts on the sheet that could use a variable: name and run index.
    let uses: Vec<(&str, usize)> = runs
        .iter()
        .enumerate()
        .filter(|(index, run)| {
            !skip.contains(index)
                && area.is_none_or(|a| inside(&a, run))
                && !excluded.iter().any(|r| inside(r, run))
        })
        .filter_map(|(index, run)| split_use(&run.text).map(|(_, name)| (name, index)))
        .collect();

    let mut found: Vec<VariableTable> = tables
        .iter()
        .enumerate()
        .filter_map(|(index, table)| {
            variable_table(index, &table.cells, false, &uses).or_else(|| {
                let columns = table.cells.first().map_or(0, Vec::len);
                let turned: Vec<Vec<String>> = (0..columns)
                    .map(|c| table.cells.iter().map(|row| row[c].clone()).collect())
                    .collect();
                variable_table(index, &turned, true, &uses)
            })
        })
        .collect();
    match found.len() {
        0 => VariableLookup::None,
        1 => VariableLookup::One(found.remove(0)),
        _ => VariableLookup::Ambiguous(found),
    }
}

/// Reads `cells` as a variable table with the names in the first row.
fn variable_table(
    table: usize,
    cells: &[Vec<String>],
    transposed: bool,
    uses: &[(&str, usize)],
) -> Option<VariableTable> {
    let (header, rows) = cells.split_first()?;
    let first = header.first()?.trim();
    if rows.is_empty() {
        return None;
    }
    // The first header cell may head the variant names; every other must be a variable. A
    // header such as `NO` or `ID` looks like a variable name: it heads the variant names if
    // no dimension text uses it and its column holds something that is no dimension.
    let unused_label = !uses.iter().any(|(used, _)| *used == first)
        && rows.iter().any(|row| {
            let cell = row[0].trim();
            !cell.is_empty() && parse_callout(cell).is_err()
        });
    let label_column = !is_variable_name(first) || unused_label;
    let names: Vec<&str> = header[usize::from(label_column)..]
        .iter()
        .map(|h| h.trim())
        .collect();
    let distinct: std::collections::BTreeSet<&str> = names.iter().copied().collect();
    if names.is_empty()
        || distinct.len() != names.len()
        || !names.iter().all(|name| is_variable_name(name))
    {
        return None;
    }
    let variables: Vec<Variable> = names
        .iter()
        .map(|name| Variable {
            name: (*name).to_owned(),
            uses: uses
                .iter()
                .filter(|(used, _)| used == name)
                .map(|(_, index)| *index)
                .collect(),
        })
        .collect();
    if variables.iter().all(|v| v.uses.is_empty()) {
        return None;
    }
    let variants: Vec<Variant> = rows
        .iter()
        .filter(|row| row.iter().any(|cell| !cell.trim().is_empty()))
        .map(|row| Variant {
            label: if label_column {
                row[0].trim().to_owned()
            } else {
                String::new()
            },
            values: row[usize::from(label_column)..]
                .iter()
                .map(|cell| {
                    let text = cell.trim();
                    (!text.is_empty()).then(|| VariableValue {
                        text: text.to_owned(),
                        nominal: parse_callout(text).ok().map(|c| c.nominal.value),
                    })
                })
                .collect(),
        })
        .collect();
    if variants.is_empty() {
        return None;
    }
    Some(VariableTable {
        table,
        transposed,
        label_header: label_column.then(|| first.to_owned()),
        variables,
        variants,
    })
}
