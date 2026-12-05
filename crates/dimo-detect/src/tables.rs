//! Ruled tables read as tables, and variable dimension tables (spec 08 stage 3, FR-CHR-04).
//!
//! The layout analysis finds the regions of ruled tables ([`SheetLayout::tables`]).
//! [`read_tables`] reads their cells. [`find_variable_table`] then looks for the table that
//! gives values to letter dimensions: a drawing of a part family writes `A`, `B`, `L1` at its
//! dimension lines and lists the values per variant in a table.
//!
//! # Rules
//!
//! - The cells of a table lie between the ruled lines that span it. Text runs in one cell are
//!   joined top to bottom and left to right.
//! - A table is a variable table if its first row (or, failing that, its first column) holds
//!   names of variables: one or two capital letters with up to two digits. At least one name
//!   must also stand on the sheet as a dimension text (`A`, `ØA`, `RA`, `2X A`) outside the
//!   title block, the tables, the zone labels and the texts given as `skip`.
//! - A first header cell that is no variable name heads the column of variant names.
//! - Every other row is a variant. [`VariableTable::resolve`] gives the values of one variant;
//!   which variant applies is the user's choice.
//! - With more than one such table on a sheet the result is [`VariableLookup::Ambiguous`];
//!   nothing is resolved by guessing.
//!
//! Single letters also name section cuts, views and datums. A table whose header letters meet
//! such a letter is reported as a variable table although it is none; the caller shows it to
//! the user and never substitutes without a chosen variant.

mod variables;

use dimo_core::geometry::Rect;
use dimo_pdf::{TextRun, VectorPaths};

use crate::layout::{SheetLayout, TableKind};

pub use variables::{
    Variable, VariableLookup, VariableTable, VariableValue, Variant, find_variable_table,
};

/// A ruled line spans the table if it covers this share of its width or height.
const SPAN_SHARE: f64 = 0.9;
/// Ruled lines closer than this are one line.
const SAME_LINE: f64 = 1.0;
/// A segment counts as parallel to an axis if it leaves it by at most this.
const AXIS_TOLERANCE: f64 = 0.3;
/// Most rows and columns read of one table.
const MAX_LINES: usize = 200;

/// The cells of a ruled table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableContent {
    /// The region of the table in sheet space.
    pub region: Rect,
    /// The cell texts, rows top to bottom, cells left to right. Every row has the same length.
    pub cells: Vec<Vec<String>>,
    /// Indices of the text runs per cell, in the order they were joined.
    pub cell_runs: Vec<Vec<Vec<usize>>>,
}

/// Reads the cells of every ruled table of `layout` that is not a revision table.
pub fn read_tables(
    runs: &[TextRun],
    paths: &VectorPaths,
    layout: &SheetLayout,
) -> Vec<TableContent> {
    layout
        .tables
        .iter()
        .filter(|table| table.kind == TableKind::Other)
        .filter_map(|table| read_table(runs, paths, &table.region))
        .collect()
}

fn read_table(runs: &[TextRun], paths: &VectorPaths, region: &Rect) -> Option<TableContent> {
    let (x0, y0) = (region.origin.x, region.origin.y);
    let (x1, y1) = (x0 + region.size.width, y0 + region.size.height);
    let within = |v: f64, lo: f64, hi: f64| v >= lo - SAME_LINE && v <= hi + SAME_LINE;
    let (mut ys, mut xs) = (vec![y0, y1], vec![x0, x1]);
    for s in &paths.segments {
        let (a, b) = (s.from, s.to);
        if !(within(a.x, x0, x1)
            && within(b.x, x0, x1)
            && within(a.y, y0, y1)
            && within(b.y, y0, y1))
        {
            continue;
        }
        if (a.y - b.y).abs() <= AXIS_TOLERANCE
            && (a.x - b.x).abs() >= SPAN_SHARE * region.size.width
        {
            ys.push(f64::midpoint(a.y, b.y));
        } else if (a.x - b.x).abs() <= AXIS_TOLERANCE
            && (a.y - b.y).abs() >= SPAN_SHARE * region.size.height
        {
            xs.push(f64::midpoint(a.x, b.x));
        }
    }
    let distinct = |mut values: Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values.dedup_by(|later, first| (*later - *first).abs() <= SAME_LINE);
        values
    };
    let (ys, xs) = (distinct(ys), distinct(xs));
    let (rows, columns) = (ys.len() - 1, xs.len() - 1);
    if rows == 0 || columns == 0 || rows > MAX_LINES || columns > MAX_LINES {
        return None;
    }
    let mut cell_runs = vec![vec![Vec::<usize>::new(); columns]; rows];
    for (index, run) in runs.iter().enumerate() {
        let c = run.bbox.center();
        if c.x < x0 || c.x > x1 || c.y < y0 || c.y > y1 || run.text.trim().is_empty() {
            continue;
        }
        let row = ys.partition_point(|&y| y <= c.y).clamp(1, rows) - 1;
        let column = xs.partition_point(|&x| x <= c.x).clamp(1, columns) - 1;
        cell_runs[row][column].push(index);
    }
    let mut cells = vec![vec![String::new(); columns]; rows];
    for (row, row_runs) in cell_runs.iter_mut().enumerate() {
        for (column, list) in row_runs.iter_mut().enumerate() {
            reading_order(runs, list);
            cells[row][column] = list
                .iter()
                .map(|&i| runs[i].text.trim())
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    Some(TableContent {
        region: *region,
        cells,
        cell_runs,
    })
}

/// Sorts run indices top to bottom by line and left to right within a line. Runs whose
/// middles are less than half a font size apart are on one line.
fn reading_order(runs: &[TextRun], list: &mut [usize]) {
    list.sort_by(|&a, &b| {
        let (a, b) = (runs[a].bbox.center().y, runs[b].bbox.center().y);
        a.total_cmp(&b)
    });
    let mut keyed: Vec<(usize, f64, usize)> = Vec::with_capacity(list.len());
    let (mut line, mut line_y) = (0, f64::NEG_INFINITY);
    for &index in list.iter() {
        let c = runs[index].bbox.center();
        if c.y - line_y >= 0.5 * runs[index].font_size.max(1.0) {
            line += 1;
            line_y = c.y;
        }
        keyed.push((line, c.x, index));
    }
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for (slot, (_, _, index)) in list.iter_mut().zip(keyed) {
        *slot = index;
    }
}

#[cfg(test)]
mod tests;
