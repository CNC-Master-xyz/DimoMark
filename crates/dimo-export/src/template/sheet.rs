//! One worksheet of the template: finding its placeholders and rewriting it.
//!
//! The sheet XML is parsed only to learn the positions of its parts. Every change is a
//! replacement of a byte range of the original text, so everything that is not changed (cell
//! styles, row heights, attributes of other namespaces, element order) stays as it was.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use dimo_core::decimal::{parse_decimal, spreadsheet_number};
use roxmltree::{Document, Node};

use super::formula::{Maps, RowCopy, cell_name, cell_ref, map_range, map_ranges, remap, translate};
use super::names::{Field, Piece, Scope, parse_name, pieces};
use super::rowmap::RowMap;
use super::values::Values;
use super::{Feature, Location, Problem, TemplateError};

/// Most nodes of one XML part.
const MAX_NODES: u32 = 8_000_000;

/// Parses an XML part. A document type declaration is refused.
pub(super) fn parse_xml(text: &str) -> Result<Document<'_>, TemplateError> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_NODES,
        ..roxmltree::ParsingOptions::default()
    };
    Document::parse_with_options(text, options).map_err(|e| TemplateError::Damaged(e.to_string()))
}

/// Text for an XML element: `&`, `<` and `>` escaped, characters XML cannot hold left out.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' => out.push(c),
            c if u32::from(c) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

/// A list of edits of one text, each a replaced byte range.
#[derive(Debug, Default)]
pub(super) struct Edits(Vec<(Range<usize>, String)>);

impl Edits {
    pub(super) fn replace(&mut self, range: Range<usize>, text: impl Into<String>) {
        self.0.push((range, text.into()));
    }

    pub(super) fn insert(&mut self, at: usize, text: impl Into<String>) {
        self.0.push((at..at, text.into()));
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The part `within` of `source` with the edits applied. The edits must lie inside it.
    pub(super) fn apply(mut self, source: &str, within: Range<usize>) -> String {
        self.0.sort_by_key(|(r, _)| (r.start, r.end));
        let mut out = String::with_capacity(within.len() + 64);
        let mut at = within.start;
        for (range, text) in self.0 {
            if range.start < at {
                continue;
            }
            out.push_str(&source[at..range.start]);
            out.push_str(&text);
            at = range.end;
        }
        out.push_str(&source[at..within.end]);
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Shared strings and the text of cells

/// A run of text with its own font, `props` being the `<rPr>` element as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Run {
    pub text: String,
    pub props: Option<String>,
}

/// The shared strings of a workbook.
#[derive(Debug, Clone, Default)]
pub(super) struct Shared {
    items: Vec<Vec<Run>>,
}

impl Shared {
    pub(super) fn parse(text: &str) -> Result<Self, TemplateError> {
        let doc = parse_xml(text)?;
        let items = doc
            .descendants()
            .filter(|n| n.has_tag_name("si"))
            .map(|si| runs_of(si, text))
            .collect();
        Ok(Self { items })
    }
}

/// The runs of an `<si>` or `<is>` element; phonetic hints are left out.
fn runs_of(node: Node<'_, '_>, text: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    for child in node.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "t" => runs.push(Run {
                text: child.text().unwrap_or("").to_owned(),
                props: None,
            }),
            "r" => {
                let props = child
                    .children()
                    .find(|n| n.has_tag_name("rPr"))
                    .map(|n| text[n.range()].to_owned());
                let body: String = child
                    .children()
                    .filter(|n| n.has_tag_name("t"))
                    .map(|n| n.text().unwrap_or(""))
                    .collect();
                runs.push(Run { text: body, props });
            }
            _ => {}
        }
    }
    runs
}

/// The runs of a cell that holds a shared or inline string.
fn cell_runs(cell: Node<'_, '_>, text: &str, shared: &Shared) -> Option<Vec<Run>> {
    match cell.attribute("t")? {
        "s" => {
            let index: usize = cell
                .children()
                .find(|n| n.has_tag_name("v"))?
                .text()?
                .trim()
                .parse()
                .ok()?;
            shared.items.get(index).cloned()
        }
        "inlineStr" => cell
            .children()
            .find(|n| n.has_tag_name("is"))
            .map(|is| runs_of(is, text)),
        _ => None,
    }
}

/// How many placeholders and broken placeholders `text` holds.
fn placeholder_count(text: &str) -> usize {
    pieces(text)
        .iter()
        .filter(|p| !matches!(p, Piece::Text(_)))
        .count()
}

/// True if a placeholder of the whole text is cut by a change of font.
fn is_split(runs: &[Run]) -> bool {
    let whole: String = runs.iter().map(|r| r.text.as_str()).collect();
    placeholder_count(&whole)
        != runs
            .iter()
            .map(|r| placeholder_count(&r.text))
            .sum::<usize>()
}

/// The text of the children of an element, `None` if it has none.
fn children_range(node: Node<'_, '_>) -> Option<Range<usize>> {
    Some(node.first_child()?.range().start..node.last_child()?.range().end)
}

// ---------------------------------------------------------------------------------------------
// Scanning

/// A placeholder found in a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    /// The name in lower case.
    pub name: String,
    /// What it stands for, `None` if this version does not know it or it cannot be used there.
    pub field: Option<Field>,
    pub at: Location,
}

/// What a sheet holds that matters for filling it.
#[derive(Debug, Clone, Default)]
pub(super) struct SheetScan {
    pub found: Vec<Found>,
    pub problems: Vec<Problem>,
    /// The groups of characteristic rows: first row and height.
    pub blocks: Vec<(u32, u32)>,
    pub has_formulas: bool,
    /// True if there is something to fill: a placeholder, known or not.
    pub has_text: bool,
    /// The last row that exists.
    pub last_row: u32,
}

const HEADER_FOOTER: [&str; 6] = [
    "oddHeader",
    "oddFooter",
    "evenHeader",
    "evenFooter",
    "firstHeader",
    "firstFooter",
];

/// The number of a row element and of its cells' columns.
fn row_number(row: Node<'_, '_>, next: u32) -> u32 {
    row.attribute("r")
        .and_then(|r| r.parse::<u32>().ok())
        .filter(|r| *r > 0)
        .unwrap_or(next)
}

fn cell_column(cell: Node<'_, '_>, next: u32) -> u32 {
    cell.attribute("r")
        .and_then(cell_ref)
        .map_or(next, |(col, _)| col)
}

fn sheet_data<'a, 'input>(doc: &'a Document<'input>) -> Option<Node<'a, 'input>> {
    doc.root_element()
        .children()
        .find(|n| n.has_tag_name("sheetData"))
}

/// Looks through a sheet for placeholders, groups of characteristic rows and what cannot be
/// moved when rows are repeated.
pub(super) fn scan_sheet(
    sheet: &str,
    text: &str,
    shared: &Shared,
) -> Result<SheetScan, TemplateError> {
    if !text.contains("<worksheet") {
        return Err(TemplateError::Damaged(format!(
            "sheet {sheet} does not use the default namespace"
        )));
    }
    let doc = parse_xml(text)?;
    let mut scan = SheetScan::default();
    let mut rows_with_fields = BTreeSet::new();
    let mut array_rows = BTreeSet::new();
    let (mut next_row, mut last_row) = (1u32, 0u32);
    for row in sheet_data(&doc).into_iter().flat_map(|d| d.children()) {
        if !row.has_tag_name("row") {
            continue;
        }
        let row_no = row_number(row, next_row);
        if row_no <= last_row {
            return Err(TemplateError::Damaged(format!(
                "rows of sheet {sheet} are not in order"
            )));
        }
        (next_row, last_row) = (row_no + 1, row_no);
        let mut next_col = 1;
        for cell in row.children().filter(|n| n.has_tag_name("c")) {
            let col = cell_column(cell, next_col);
            next_col = col + 1;
            let at = || Location {
                sheet: sheet.to_owned(),
                cell: cell_name(col, row_no),
            };
            if let Some(f) = cell.children().find(|n| n.has_tag_name("f")) {
                scan.has_formulas = true;
                if f.attribute("t") == Some("array") {
                    array_rows.insert(row_no);
                }
                continue;
            }
            let Some(runs) = cell_runs(cell, text, shared) else {
                continue;
            };
            let whole: String = runs.iter().map(|r| r.text.as_str()).collect();
            if !whole.contains("{{") {
                continue;
            }
            scan.has_text = true;
            if is_split(&runs) {
                scan.problems.push(Problem::SplitPlaceholder { at: at() });
                continue;
            }
            for piece in pieces(&whole) {
                match piece {
                    Piece::Text(_) => {}
                    Piece::Bad(raw) => scan.problems.push(Problem::BadPlaceholder {
                        text: raw.to_owned(),
                        at: at(),
                    }),
                    Piece::Placeholder { name, .. } => {
                        let field = parse_name(name);
                        if field.is_some_and(|f| f.scope() == Scope::Row) {
                            rows_with_fields.insert(row_no);
                        }
                        scan.found.push(Found {
                            name: name.to_ascii_lowercase(),
                            field,
                            at: at(),
                        });
                    }
                }
            }
        }
    }
    scan.last_row = last_row;
    scan_headers(&doc, sheet, &mut scan);
    scan.blocks = groups(&rows_with_fields);
    if !scan.blocks.is_empty() {
        unsupported(&doc, sheet, &scan.blocks.clone(), &array_rows, &mut scan);
    }
    // A placeholder of unknown name is a problem; the unknown ones are reported once per use.
    let unknown: Vec<Problem> = scan
        .found
        .iter()
        .filter(|f| f.field.is_none())
        .map(|f| Problem::UnknownPlaceholder {
            name: f.name.clone(),
            at: f.at.clone(),
        })
        .collect();
    scan.problems.extend(unknown);
    Ok(scan)
}

/// Placeholders of page headers and footers: only the ones that mean the same everywhere.
fn scan_headers(doc: &Document<'_>, sheet: &str, scan: &mut SheetScan) {
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && HEADER_FOOTER.contains(&n.tag_name().name()))
    {
        let text = node.text().unwrap_or("");
        if !text.contains("{{") {
            continue;
        }
        scan.has_text = true;
        let at = Location {
            sheet: sheet.to_owned(),
            cell: "header/footer".to_owned(),
        };
        for piece in pieces(text) {
            match piece {
                Piece::Text(_) => {}
                Piece::Bad(raw) => scan.problems.push(Problem::BadPlaceholder {
                    text: raw.to_owned(),
                    at: at.clone(),
                }),
                Piece::Placeholder { name, .. } => scan.found.push(Found {
                    name: name.to_ascii_lowercase(),
                    field: parse_name(name).filter(|f| f.scope() == Scope::Anywhere),
                    at: at.clone(),
                }),
            }
        }
    }
}

/// Runs of consecutive rows as (first row, height).
fn groups(rows: &BTreeSet<u32>) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for &row in rows {
        match out.last_mut() {
            Some((start, height)) if *start + *height == row => *height += 1,
            _ => out.push((row, 1)),
        }
    }
    out
}

/// What a sheet with repeated rows holds that is not moved with them.
fn unsupported(
    doc: &Document<'_>,
    sheet: &str,
    blocks: &[(u32, u32)],
    array_rows: &BTreeSet<u32>,
    scan: &mut SheetScan,
) {
    let root = doc.root_element();
    let mut features = BTreeSet::new();
    let in_block = |row: u32| blocks.iter().any(|(s, h)| (*s..*s + *h).contains(&row));
    for child in root.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "tableParts" => {
                features.insert(Feature::Table);
            }
            "legacyDrawing" => {
                features.insert(Feature::Comments);
            }
            "oleObjects" | "controls" => {
                features.insert(Feature::Objects);
            }
            "extLst" => {
                let inner = &doc.input_text()[child.range()];
                if inner.contains("sqref") || inner.contains("<xm:f") {
                    features.insert(Feature::ExtendedRules);
                }
            }
            "mergeCells" => {
                for merge in child.children().filter(|n| n.has_tag_name("mergeCell")) {
                    let Some((top, bottom)) = merge.attribute("ref").and_then(range_rows) else {
                        continue;
                    };
                    let touches = (top..=bottom).any(in_block);
                    let inside = blocks.iter().any(|(s, h)| top >= *s && bottom < *s + *h);
                    if touches && !inside {
                        features.insert(Feature::MergedRows);
                    }
                }
            }
            "hyperlinks" => {
                let hit = child
                    .children()
                    .filter_map(|n| n.attribute("ref").and_then(range_rows))
                    .any(|(top, bottom)| (top..=bottom).any(in_block));
                if hit {
                    features.insert(Feature::Hyperlinks);
                }
            }
            _ => {}
        }
    }
    if array_rows.iter().any(|r| in_block(*r)) {
        features.insert(Feature::ArrayFormula);
    }
    scan.problems
        .extend(features.into_iter().map(|feature| Problem::Unsupported {
            sheet: sheet.to_owned(),
            feature,
        }));
}

/// First and last row of a range `A1:B2` or cell `A1`.
fn range_rows(range: &str) -> Option<(u32, u32)> {
    let (a, b) = range.split_once(':').unwrap_or((range, range));
    let (_, r1) = cell_ref(a)?;
    let (_, r2) = cell_ref(b)?;
    Some((r1.min(r2), r1.max(r2)))
}

// ---------------------------------------------------------------------------------------------
// Filling

/// What a rewrite of a sheet needs.
pub(super) struct FillContext<'a> {
    pub sheet: &'a str,
    pub text: &'a str,
    pub values: &'a Values,
    pub shared: &'a Shared,
    pub maps: &'a Maps,
}

/// What a text cell becomes.
enum Content {
    Empty,
    Number(String),
    Text(Vec<Run>),
}

/// The text with the placeholders replaced. `row` is the characteristic of the row, `header`
/// limits the names to those that mean the same everywhere.
fn substitute(text: &str, values: &Values, row: Option<usize>, header: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for piece in pieces(text) {
        match piece {
            Piece::Text(t) => out.push_str(t),
            Piece::Bad(raw) => out.push_str(raw),
            Piece::Placeholder { name, raw } => {
                match parse_name(name).filter(|f| !header || f.scope() == Scope::Anywhere) {
                    Some(field) => {
                        let value = values.get(field, row).text;
                        if header {
                            out.push_str(&value.replace('&', "&&"));
                        } else {
                            out.push_str(&value);
                        }
                    }
                    None => out.push_str(raw),
                }
            }
        }
    }
    out
}

/// What the text cell with `runs` becomes, `None` if it stays as it is.
fn content(runs: &[Run], values: &Values, row: Option<usize>) -> Option<Content> {
    let whole: String = runs.iter().map(|r| r.text.as_str()).collect();
    if !whole.contains("{{") || is_split(runs) {
        return None;
    }
    let parts = pieces(&whole);
    if let [Piece::Placeholder { name, .. }] = parts.as_slice()
        && let Some(field) = parse_name(name)
    {
        let value = values.get(field, row);
        if value.text.is_empty() {
            return Some(Content::Empty);
        }
        // A number goes in as the exact digits, when a spreadsheet number shows them as they
        // are (at most 15 digits); otherwise the cell keeps the text.
        let exact = value
            .number
            .as_deref()
            .filter(|d| field.numeric() && parse_decimal(d).and_then(spreadsheet_number).is_some());
        if let Some(digits) = exact {
            return Some(Content::Number(digits.to_owned()));
        }
    }
    if parts.iter().all(|p| matches!(p, Piece::Text(_))) {
        return None;
    }
    let filled: Vec<Run> = runs
        .iter()
        .map(|r| Run {
            text: substitute(&r.text, values, row, false),
            props: r.props.clone(),
        })
        .collect();
    // Only unknown placeholders: the cell stays as it is.
    (filled != runs).then_some(Content::Text(filled))
}

/// The `<is>` element of runs.
fn inline_string(runs: &[Run]) -> String {
    // Several runs, or a run with a font, are all written as runs: a plain text element
    // cannot follow a run.
    let rich = runs.len() > 1 || runs.iter().any(|r| r.props.is_some());
    let mut out = String::from("<is>");
    for run in runs {
        let t = format!("<t xml:space=\"preserve\">{}</t>", escape(&run.text));
        if rich {
            out.push_str("<r>");
            out.push_str(run.props.as_deref().unwrap_or(""));
            out.push_str(&t);
            out.push_str("</r>");
        } else {
            out.push_str(&t);
        }
    }
    out.push_str("</is>");
    out
}

/// A shared formula: its text and where it is.
struct Master {
    text: String,
    row: u32,
    col: u32,
}

fn shared_masters(doc: &Document<'_>) -> HashMap<String, Master> {
    let mut masters = HashMap::new();
    let (mut next_row, mut next_col) = (1u32, 1u32);
    for row in sheet_data(doc).into_iter().flat_map(|d| d.children()) {
        if !row.has_tag_name("row") {
            continue;
        }
        let row_no = row_number(row, next_row);
        next_row = row_no + 1;
        next_col = 1;
        for cell in row.children().filter(|n| n.has_tag_name("c")) {
            let col = cell_column(cell, next_col);
            next_col = col + 1;
            let Some(f) = cell.children().find(|n| n.has_tag_name("f")) else {
                continue;
            };
            if let (Some("shared"), Some(si), Some(text)) =
                (f.attribute("t"), f.attribute("si"), f.text())
                && !text.is_empty()
            {
                masters.insert(
                    si.to_owned(),
                    Master {
                        text: text.to_owned(),
                        row: row_no,
                        col,
                    },
                );
            }
        }
    }
    let _ = next_col;
    masters
}

/// The sheet with its placeholders filled and its rows moved. `None` if nothing changes.
pub(super) fn fill_sheet(ctx: &FillContext<'_>) -> Result<Option<String>, TemplateError> {
    let doc = parse_xml(ctx.text)?;
    let map = ctx.maps.get(ctx.sheet).cloned().unwrap_or_default();
    let moves = !ctx.maps.is_identity();
    let masters = if moves {
        shared_masters(&doc)
    } else {
        HashMap::new()
    };
    let mut edits = Edits::default();

    let rows: Vec<Node<'_, '_>> = sheet_data(&doc)
        .into_iter()
        .flat_map(|d| d.children())
        .filter(|n| n.has_tag_name("row"))
        .collect();
    if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
        let numbers: Vec<u32> = {
            let mut next = 1;
            rows.iter()
                .map(|r| {
                    let n = row_number(*r, next);
                    next = n + 1;
                    n
                })
                .collect()
        };
        let emitter = Emitter {
            ctx,
            masters: &masters,
            moves,
            data_rows: ctx.values.row_count(),
        };
        let mut out = String::new();
        let mut i = 0;
        while i < rows.len() {
            if let Some(b) = map.block_at(numbers[i]) {
                let block = map.blocks()[b];
                let height = block.height as usize;
                for copy in 0..block.copies {
                    for (k, row) in rows[i..i + height].iter().enumerate() {
                        let row_no = numbers[i + k];
                        let new_no =
                            block.new_start + copy * block.height + u32::try_from(k).unwrap_or(0);
                        out.push_str(&emitter.row(
                            *row,
                            row_no,
                            new_no,
                            Some(RowCopy { block: b, copy }),
                            Some(copy as usize),
                        ));
                    }
                }
                i += height;
            } else {
                let new_no = map.start(numbers[i]);
                out.push_str(&emitter.row(rows[i], numbers[i], new_no, None, None));
                i += 1;
            }
        }
        edits.replace(first.range().start..last.range().end, out);
    }

    other_elements(&doc, ctx, &map, &mut edits);
    if edits.is_empty() {
        return Ok(None);
    }
    let result = edits.apply(ctx.text, 0..ctx.text.len());
    Ok((result != ctx.text).then_some(result))
}

struct Emitter<'a> {
    ctx: &'a FillContext<'a>,
    masters: &'a HashMap<String, Master>,
    moves: bool,
    /// Number of characteristics, 0 for none.
    data_rows: usize,
}

impl Emitter<'_> {
    /// The text of one row element as it appears in the result: `row_no` is its number in the
    /// template, `new_no` in the result, `copy` is set inside repeated rows and `data` is the
    /// characteristic of that copy.
    fn row(
        &self,
        row: Node<'_, '_>,
        row_no: u32,
        new_no: u32,
        copy: Option<RowCopy>,
        data: Option<usize>,
    ) -> String {
        let ctx = self.ctx;
        let data = data.filter(|d| *d < self.data_rows);
        let mut edits = Edits::default();
        let r_attr = row
            .attributes()
            .find(|a| a.name() == "r" && a.namespace().is_none());
        match r_attr {
            Some(a) if row_no != new_no => edits.replace(a.range_value(), new_no.to_string()),
            None if row_no != new_no => {
                edits.insert(row.range().start + "<row".len(), format!(" r=\"{new_no}\""));
            }
            _ => {}
        }
        let mut next_col = 1;
        for cell in row.children().filter(|n| n.has_tag_name("c")) {
            let col = cell_column(cell, next_col);
            next_col = col + 1;
            if row_no != new_no
                && let Some(a) = cell
                    .attributes()
                    .find(|a| a.name() == "r" && a.namespace().is_none())
            {
                edits.replace(a.range_value(), cell_name(col, new_no));
            }
            if let Some(f) = cell.children().find(|n| n.has_tag_name("f")) {
                if self.moves {
                    self.formula(cell, f, (row_no, col), copy, &mut edits);
                }
                continue;
            }
            let Some(runs) = cell_runs(cell, ctx.text, ctx.shared) else {
                continue;
            };
            let Some(content) = content(&runs, ctx.values, data) else {
                continue;
            };
            let t_attr = cell
                .attributes()
                .find(|a| a.name() == "t" && a.namespace().is_none());
            let (children, t) = match &content {
                Content::Empty => (String::new(), None),
                Content::Number(digits) => (format!("<v>{digits}</v>"), None),
                Content::Text(runs) => (inline_string(runs), Some("inlineStr")),
            };
            match (t_attr, t) {
                (Some(a), None) => edits.replace(with_space(ctx.text, a.range()), ""),
                (Some(a), Some(t)) if a.value() != t => {
                    edits.replace(a.range(), format!("t=\"{t}\""));
                }
                _ => {}
            }
            if let Some(range) = children_range(cell) {
                edits.replace(range, children);
            }
        }
        edits.apply(ctx.text, row.range())
    }

    /// The formula of a cell after the rows moved. A shared formula is written out, so that
    /// every cell that holds a copy of it has its own text.
    fn formula(
        &self,
        cell: Node<'_, '_>,
        f: Node<'_, '_>,
        (row_no, col): (u32, u32),
        copy: Option<RowCopy>,
        edits: &mut Edits,
    ) {
        let ctx = self.ctx;
        let own = f.text().unwrap_or("");
        let source = match (f.attribute("t"), f.attribute("si")) {
            (Some("shared"), Some(si)) if own.is_empty() => match self.masters.get(si) {
                Some(m) => translate(
                    &m.text,
                    i64::from(row_no) - i64::from(m.row),
                    i64::from(col) - i64::from(m.col),
                ),
                None => return,
            },
            _ => own.to_owned(),
        };
        let text = escape(&remap(&source, Some(ctx.sheet), ctx.maps, copy));
        let calc = if f.attribute("ca").is_some() {
            " ca=\"1\""
        } else {
            ""
        };
        let element = if f.attribute("t") == Some("array") {
            let map = ctx.maps.get(ctx.sheet).cloned().unwrap_or_default();
            let range = f
                .attribute("ref")
                .and_then(|r| map_range(r, &map))
                .unwrap_or_default();
            format!("<f t=\"array\" ref=\"{range}\"{calc}>{text}</f>")
        } else {
            format!("<f{calc}>{text}</f>")
        };
        edits.replace(f.range(), element);
        if copy.is_some() {
            // The saved result of a copied formula is the one of the template row.
            for v in cell.children().filter(|n| n.has_tag_name("v")) {
                edits.replace(v.range(), "");
            }
        }
    }
}

/// `range` widened to the white space before it, so a removed attribute leaves no gap.
fn with_space(text: &str, range: Range<usize>) -> Range<usize> {
    text[..range.start].trim_end().len()..range.end
}

/// Sets attribute `name` of `node` to `change(old)`.
fn change_attr(node: Node<'_, '_>, name: &str, edits: &mut Edits, change: impl Fn(&str) -> String) {
    if let Some(a) = node
        .attributes()
        .find(|a| a.name() == name && a.namespace().is_none())
    {
        edits.replace(a.range_value(), escape(&change(a.value())));
    }
}

/// Replaces the text of a formula element.
fn change_text(node: Node<'_, '_>, edits: &mut Edits, change: impl Fn(&str) -> String) {
    if let (Some(range), Some(text)) = (children_range(node), node.text()) {
        edits.replace(range, escape(&change(text)));
    }
}

/// Everything outside the rows that refers to rows or holds text: page headers and footers,
/// merged cells, rules, validations, the used range.
fn other_elements(doc: &Document<'_>, ctx: &FillContext<'_>, map: &RowMap, edits: &mut Edits) {
    let root = doc.root_element();
    let moves = !map.is_identity();
    let formula_text = |text: &str| remap(text, Some(ctx.sheet), ctx.maps, None);
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && HEADER_FOOTER.contains(&n.tag_name().name()))
    {
        let text = node.text().unwrap_or("");
        if text.contains("{{")
            && let Some(range) = children_range(node)
        {
            edits.replace(range, escape(&substitute(text, ctx.values, None, true)));
        }
    }
    if ctx.maps.is_identity() {
        return;
    }
    for child in root.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "dimension" | "autoFilter" if moves => {
                change_attr(child, "ref", edits, |v| {
                    map_range(v, map).unwrap_or_else(|| v.to_owned())
                });
            }
            "mergeCells" if moves => merge_cells(child, map, edits),
            "conditionalFormatting" => {
                if moves {
                    change_attr(child, "sqref", edits, |v| map_ranges(v, map));
                }
                for formula in child.descendants().filter(|n| n.has_tag_name("formula")) {
                    change_text(formula, edits, formula_text);
                }
            }
            "dataValidations" => {
                for validation in child.children().filter(Node::is_element) {
                    if moves {
                        change_attr(validation, "sqref", edits, |v| map_ranges(v, map));
                    }
                    for f in validation
                        .children()
                        .filter(|n| n.has_tag_name("formula1") || n.has_tag_name("formula2"))
                    {
                        change_text(f, edits, formula_text);
                    }
                }
            }
            "hyperlinks" if moves => {
                for link in child.children().filter(Node::is_element) {
                    change_attr(link, "ref", edits, |v| map_ranges(v, map));
                }
            }
            "protectedRanges" | "ignoredErrors" if moves => {
                for item in child.children().filter(Node::is_element) {
                    change_attr(item, "sqref", edits, |v| map_ranges(v, map));
                }
            }
            "rowBreaks" if moves => {
                for brk in child.children().filter(Node::is_element) {
                    change_attr(brk, "id", edits, |v| {
                        v.parse::<u32>()
                            .map_or_else(|_| v.to_owned(), |id| map.end(id).to_string())
                    });
                }
            }
            _ => {}
        }
    }
}

/// Merged cells: the ones inside repeated rows are repeated, the others move.
fn merge_cells(node: Node<'_, '_>, map: &RowMap, edits: &mut Edits) {
    let mut refs = Vec::new();
    for merge in node.children().filter(|n| n.has_tag_name("mergeCell")) {
        let Some(range) = merge.attribute("ref") else {
            continue;
        };
        let rows = range_rows(range);
        let block = rows.and_then(|(top, bottom)| {
            let b = map.block_at(top)?;
            (map.block_at(bottom) == Some(b)).then_some(b)
        });
        match (block, range.split_once(':')) {
            (Some(b), Some((a, z))) => {
                let (Some((c1, r1)), Some((c2, r2))) = (cell_ref(a), cell_ref(z)) else {
                    continue;
                };
                for copy in 0..map.blocks()[b].copies {
                    refs.push(format!(
                        "{}:{}",
                        cell_name(c1, map.follow(b, copy, r1)),
                        cell_name(c2, map.follow(b, copy, r2))
                    ));
                }
            }
            _ => refs.push(map_range(range, map).unwrap_or_else(|| range.to_owned())),
        }
    }
    let mut out = format!("<mergeCells count=\"{}\">", refs.len());
    for r in &refs {
        out.push_str("<mergeCell ref=\"");
        out.push_str(r);
        out.push_str("\"/>");
    }
    out.push_str("</mergeCells>");
    edits.replace(node.range(), out);
}

/// A drawing part with its anchors moved with the rows of its sheet; `None` if none moves.
pub(super) fn shift_drawing(text: &str, map: &RowMap) -> Result<Option<String>, TemplateError> {
    let doc = parse_xml(text)?;
    let mut edits = Edits::default();
    for anchor in doc
        .descendants()
        .filter(|n| n.has_tag_name("from") || n.has_tag_name("to"))
    {
        let last = anchor.has_tag_name("to");
        for row in anchor.children().filter(|n| n.has_tag_name("row")) {
            let Some(zero) = row.text().and_then(|t| t.trim().parse::<u32>().ok()) else {
                continue;
            };
            let moved = if last {
                map.end(zero + 1)
            } else {
                map.start(zero + 1)
            } - 1;
            if let Some(range) = children_range(row) {
                edits.replace(range, moved.to_string());
            }
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    let result = edits.apply(text, 0..text.len());
    Ok((result != text).then_some(result))
}

/// True if a drawing part holds charts or other objects that refer to cells.
pub(super) fn drawing_has_objects(text: &str) -> bool {
    text.contains("graphicFrame")
}
