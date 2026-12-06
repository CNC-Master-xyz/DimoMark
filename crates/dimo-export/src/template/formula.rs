//! Cell references inside formulas and range lists: finding them, moving them with the rows of
//! a sheet and translating them for a shared formula.
//!
//! Only A1 style references are handled: `B7`, `$B$7`, `B7:C9`, `Sheet1!B7`, `'My sheet'!B7:C9`
//! and row ranges such as `$1:$3`. Text in double quotes is never touched. Column only ranges
//! (`A:C`) do not depend on rows and stay as they are.

use std::collections::HashMap;

use super::rowmap::RowMap;

/// Last row of a sheet.
pub(super) const MAX_ROW: u32 = 1_048_576;
/// Last column of a sheet (`XFD`).
const MAX_COLUMN: u32 = 16_384;

/// A cell position with its `$` marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cell {
    pub col: u32,
    pub col_abs: bool,
    pub row: u32,
    pub row_abs: bool,
}

/// What a reference points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Body {
    Cell(Cell),
    Range(Cell, Cell),
    /// Whole rows: `3:5`, with the `$` marks.
    Rows((u32, bool), (u32, bool)),
}

/// A reference found in a formula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reference {
    /// The sheet name without quotes, if the reference names one.
    pub sheet: Option<String>,
    /// The prefix as written, with the quotes and the `!`, or empty.
    prefix: String,
    pub body: Body,
}

impl Reference {
    fn render(&self, out: &mut String) {
        out.push_str(&self.prefix);
        match self.body {
            Body::Cell(c) => push_cell(out, c),
            Body::Range(a, b) => {
                push_cell(out, a);
                out.push(':');
                push_cell(out, b);
            }
            Body::Rows((a, a_abs), (b, b_abs)) => {
                push_row(out, a, a_abs);
                out.push(':');
                push_row(out, b, b_abs);
            }
        }
    }
}

fn push_row(out: &mut String, row: u32, abs: bool) {
    if abs {
        out.push('$');
    }
    out.push_str(&row.to_string());
}

fn push_cell(out: &mut String, c: Cell) {
    if c.col_abs {
        out.push('$');
    }
    out.push_str(&column_letters(c.col));
    push_row(out, c.row, c.row_abs);
}

/// The letters of a 1 based column: 1 is `A`, 27 is `AA`.
pub(super) fn column_letters(mut col: u32) -> String {
    let mut letters = Vec::new();
    while col > 0 {
        let rest = (col - 1) % 26;
        letters.push(b'A' + u8::try_from(rest).unwrap_or(0));
        col = (col - 1) / 26;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap_or_default()
}

/// The 1 based column of letters, `None` if they are not 1 to 3 letters up to `XFD`.
fn column_number(letters: &[u8]) -> Option<u32> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let n = letters.iter().fold(0u32, |n, b| {
        n * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1)
    });
    (n <= MAX_COLUMN).then_some(n)
}

/// A cell reference such as `B7` or `$B$7` read from the start of `text`; returns the cell and
/// the number of bytes used.
fn parse_cell(text: &[u8]) -> Option<(Cell, usize)> {
    let mut i = 0;
    let col_abs = text.first() == Some(&b'$');
    i += usize::from(col_abs);
    let letters = text[i..]
        .iter()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    let col = column_number(&text[i..i + letters])?;
    i += letters;
    let row_abs = text.get(i) == Some(&b'$');
    i += usize::from(row_abs);
    let digits = text[i..].iter().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 7 {
        return None;
    }
    let row: u32 = std::str::from_utf8(&text[i..i + digits])
        .ok()?
        .parse()
        .ok()?;
    i += digits;
    (1..=MAX_ROW).contains(&row).then_some((
        Cell {
            col,
            col_abs,
            row,
            row_abs,
        },
        i,
    ))
}

/// A whole row reference `3` or `$3`.
fn parse_row(text: &[u8]) -> Option<((u32, bool), usize)> {
    let abs = text.first() == Some(&b'$');
    let start = usize::from(abs);
    let digits = text[start..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits == 0 || digits > 7 {
        return None;
    }
    let row: u32 = std::str::from_utf8(&text[start..start + digits])
        .ok()?
        .parse()
        .ok()?;
    (1..=MAX_ROW)
        .contains(&row)
        .then_some(((row, abs), start + digits))
}

/// The cell or range at the start of `text` and its length.
fn parse_body(text: &[u8]) -> Option<(Body, usize)> {
    if let Some((first, used)) = parse_cell(text) {
        if text.get(used) == Some(&b':')
            && let Some((second, more)) = parse_cell(&text[used + 1..])
        {
            return Some((Body::Range(first, second), used + 1 + more));
        }
        return Some((Body::Cell(first), used));
    }
    let (first, used) = parse_row(text)?;
    if text.get(used) != Some(&b':') {
        return None;
    }
    let (second, more) = parse_row(&text[used + 1..])?;
    Some((Body::Rows(first, second), used + 1 + more))
}

/// True for a byte that continues a name (so a reference cannot start or end next to it).
const fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'\\' || b >= 0x80
}

/// A sheet prefix at the start of `text`: its name, the prefix as written and its length.
fn parse_prefix(text: &[u8]) -> Option<(String, usize)> {
    if text.first() == Some(&b'\'') {
        let mut name = Vec::new();
        let mut i = 1;
        loop {
            match text.get(i)? {
                b'\'' if text.get(i + 1) == Some(&b'\'') => {
                    name.push(b'\'');
                    i += 2;
                }
                b'\'' => break,
                other => {
                    name.push(*other);
                    i += 1;
                }
            }
        }
        return (text.get(i + 1) == Some(&b'!'))
            .then(|| (String::from_utf8_lossy(&name).into_owned(), i + 2));
    }
    let len = text.iter().take_while(|b| name_byte(**b)).count();
    (len > 0 && text.get(len) == Some(&b'!'))
        .then(|| (String::from_utf8_lossy(&text[..len]).into_owned(), len + 1))
}

/// Calls `change` for every reference of `formula` and returns the formula with the changed
/// references written back. Text between references is copied as it is.
pub(super) fn rewrite(formula: &str, mut change: impl FnMut(&mut Reference)) -> String {
    let bytes = formula.as_bytes();
    let mut out = String::with_capacity(formula.len() + 8);
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            // A text constant: `""` inside is a quote.
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'"' {
                    if bytes.get(i + 1) == Some(&b'"') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        let at_start = i == 0 || !name_byte(bytes[i - 1]) && bytes[i - 1] != b'!';
        if !at_start || !(b == b'$' || b == b'\'' || name_byte(b)) {
            i += 1;
            continue;
        }
        let (sheet, prefix_len) = parse_prefix(&bytes[i..]).unwrap_or((String::new(), 0));
        let has_prefix = prefix_len > 0;
        let body_at = i + prefix_len;
        let Some((body, body_len)) = parse_body(&bytes[body_at..]) else {
            i += 1;
            continue;
        };
        let end = body_at + body_len;
        let after = bytes.get(end).copied();
        if after.is_some_and(|a| name_byte(a) || a == b'(' || a == b'!' || a == b'[') {
            i += 1;
            continue;
        }
        let mut reference = Reference {
            sheet: has_prefix.then_some(sheet),
            prefix: formula[i..body_at].to_owned(),
            body,
        };
        let before = reference.clone();
        change(&mut reference);
        if reference != before {
            out.push_str(&formula[copied..i]);
            reference.render(&mut out);
            copied = end;
        }
        i = end;
    }
    out.push_str(&formula[copied..]);
    out
}

/// The formula as if copied by `rows` down and `cols` right: relative references move, the
/// ones with `$` stay (what a shared formula means for the cell that does not hold its text).
pub(super) fn translate(formula: &str, rows: i64, cols: i64) -> String {
    let shift = |value: u32, delta: i64, max: u32| {
        u32::try_from((i64::from(value) + delta).clamp(1, i64::from(max))).unwrap_or(value)
    };
    let cell = |c: &mut Cell| {
        if !c.col_abs {
            c.col = shift(c.col, cols, MAX_COLUMN);
        }
        if !c.row_abs {
            c.row = shift(c.row, rows, MAX_ROW);
        }
    };
    rewrite(formula, |r| match &mut r.body {
        Body::Cell(c) => cell(c),
        Body::Range(a, b) => {
            cell(a);
            cell(b);
        }
        Body::Rows(a, b) => {
            for (row, abs) in [a, b] {
                if !*abs {
                    *row = shift(*row, rows, MAX_ROW);
                }
            }
        }
    })
}

/// The row maps of the sheets of a workbook, by lower case sheet name.
#[derive(Debug, Default)]
pub(super) struct Maps {
    by_sheet: HashMap<String, RowMap>,
}

impl Maps {
    pub(super) fn insert(&mut self, sheet: &str, map: RowMap) {
        self.by_sheet.insert(sheet.to_lowercase(), map);
    }

    pub(super) fn get(&self, sheet: &str) -> Option<&RowMap> {
        self.by_sheet.get(&sheet.to_lowercase())
    }

    /// True if no sheet moves rows.
    pub(super) fn is_identity(&self) -> bool {
        self.by_sheet.values().all(RowMap::is_identity)
    }
}

/// Where a formula sits in the repeated rows of its own sheet: a reference to a row of the same
/// group of rows follows the copy the formula is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RowCopy {
    pub block: usize,
    pub copy: u32,
}

/// `formula` of a cell on sheet `home` (`None` for a defined name) after the rows moved.
/// References into the group of rows of the formula's own copy follow that copy (unless they
/// have a `$` row); all others move like references after inserting rows.
pub(super) fn remap(
    formula: &str,
    home: Option<&str>,
    maps: &Maps,
    copy: Option<RowCopy>,
) -> String {
    rewrite(formula, |r| {
        let (map, own) = match (&r.sheet, home) {
            (Some(name), _) => (
                maps.get(name),
                home.is_some_and(|h| h.eq_ignore_ascii_case(name)),
            ),
            (None, Some(h)) => (maps.get(h), true),
            (None, None) => (None, false),
        };
        let Some(map) = map else {
            return;
        };
        let row = |row: &mut u32, abs: bool, last: bool| {
            let inside = copy.filter(|c| own && !abs && map.block_at(*row) == Some(c.block));
            *row = match inside {
                Some(c) => map.follow(c.block, c.copy, *row),
                None if last => map.end(*row),
                None => map.start(*row),
            };
        };
        match &mut r.body {
            Body::Cell(c) => row(&mut c.row, c.row_abs, false),
            Body::Range(a, b) => {
                row(&mut a.row, a.row_abs, false);
                row(&mut b.row, b.row_abs, true);
            }
            Body::Rows(a, b) => {
                row(&mut a.0, a.1, false);
                row(&mut b.0, b.1, true);
            }
        }
    })
}

/// A cell reference `B7` as column and row, `None` if it is not one.
pub(super) fn cell_ref(text: &str) -> Option<(u32, u32)> {
    let (cell, used) = parse_cell(text.as_bytes())?;
    (used == text.len()).then_some((cell.col, cell.row))
}

/// `B7` for column 2, row 7.
pub(super) fn cell_name(col: u32, row: u32) -> String {
    format!("{}{row}", column_letters(col))
}

/// A list of ranges (`A1:B2 D4`, as in `sqref`) after the rows moved: a range grows over the
/// copies of rows it touches.
pub(super) fn map_ranges(list: &str, map: &RowMap) -> String {
    let mapped: Vec<String> = list
        .split_whitespace()
        .map(|part| match map_range(part, map) {
            Some(range) => range,
            None => part.to_owned(),
        })
        .collect();
    mapped.join(" ")
}

/// One range `A1:B2` or cell `A1` after the rows moved.
pub(super) fn map_range(range: &str, map: &RowMap) -> Option<String> {
    let (from, to) = range.split_once(':').unwrap_or((range, range));
    let (c1, r1) = cell_ref(from)?;
    let (c2, r2) = cell_ref(to)?;
    let (top, bottom) = (map.start(r1.min(r2)), map.end(r1.max(r2)));
    let (left, right) = (c1.min(c2), c1.max(c2));
    Some(if (left, top) == (right, bottom) {
        cell_name(left, top)
    } else {
        format!("{}:{}", cell_name(left, top), cell_name(right, bottom))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(formula: &str, f: impl Fn(u32) -> u32) -> String {
        rewrite(formula, |r| match &mut r.body {
            Body::Cell(c) => c.row = f(c.row),
            Body::Range(a, b) => {
                a.row = f(a.row);
                b.row = f(b.row);
            }
            Body::Rows(a, b) => {
                a.0 = f(a.0);
                b.0 = f(b.0);
            }
        })
    }

    #[test]
    fn references_are_found_and_text_is_kept() {
        let plus = |n| move |r| r + n;
        let cases = [
            ("B7", "B8"),
            ("$B$7+C7", "$B$8+C8"),
            ("SUM(B7:B9)", "SUM(B8:B10)"),
            ("Sheet1!B7*2", "Sheet1!B8*2"),
            ("'My sheet'!B7:C9", "'My sheet'!B8:C10"),
            ("\"B7\"&B7", "\"B7\"&B8"),
            ("\"say \"\"B7\"\"\"&B7", "\"say \"\"B7\"\"\"&B8"),
            ("LOG10(B7)", "LOG10(B8)"),
            ("$1:$3", "$2:$4"),
            ("A:C", "A:C"),
            ("IF(B7>0,\"x\",C$7)", "IF(B8>0,\"x\",C$8)"),
            ("XYZ99999999", "XYZ99999999"),
            ("Table1[Col]", "Table1[Col]"),
            ("1.5+2", "1.5+2"),
        ];
        for (formula, expected) in cases {
            assert_eq!(rows(formula, plus(1)), expected, "{formula}");
        }
        // Nothing changes: the text is returned as it was.
        assert_eq!(rows("SUM( B7 : B9 )", |r| r), "SUM( B7 : B9 )");
    }

    #[test]
    fn translation_moves_relative_parts_only() {
        let cases = [
            ("B7+$C$7", 2, 1, "C9+$C$7"),
            ("$B7+C$7", 3, 3, "$B10+F$7"),
            ("SUM(B7:B9)", 1, 0, "SUM(B8:B10)"),
            ("Other!B7", 1, 0, "Other!B8"),
        ];
        for (formula, r, c, expected) in cases {
            assert_eq!(translate(formula, r, c), expected, "{formula}");
        }
    }

    #[test]
    fn column_letters_round_trip() {
        for (n, letters) in [
            (1, "A"),
            (26, "Z"),
            (27, "AA"),
            (703, "AAA"),
            (16384, "XFD"),
        ] {
            assert_eq!(column_letters(n), letters);
            assert_eq!(column_number(letters.as_bytes()), Some(n));
        }
        assert_eq!(column_number(b"XFE"), None);
        assert_eq!(cell_ref("B7"), Some((2, 7)));
        assert_eq!(cell_ref("B7x"), None);
        assert_eq!(cell_ref("B0"), None);
        assert_eq!(cell_name(28, 3), "AB3");
    }
}
