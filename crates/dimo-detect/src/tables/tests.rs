use super::variables::split_use;
use super::*;
use crate::layout::TableRegion;
use dimo_core::geometry::Point;
use dimo_core::sheet::SheetKind;
use dimo_pdf::LineSegment;
use rust_decimal::Decimal;

fn run(text: &str, x: f64, y: f64) -> TextRun {
    #[allow(clippy::cast_precision_loss)]
    let width = text.chars().count() as f64 * 4.0;
    TextRun {
        text: text.to_owned(),
        bbox: Rect::new(x, y, width, 8.0),
        rotation: 0.0,
        font_name: "Helvetica".to_owned(),
        font_size: 8.0,
    }
}

fn segment(x0: f64, y0: f64, x1: f64, y1: f64) -> LineSegment {
    LineSegment {
        from: Point { x: x0, y: y0 },
        to: Point { x: x1, y: y1 },
    }
}

type Drawn = (Vec<LineSegment>, Vec<TextRun>, TableRegion);

/// A ruled table at `x`, `y` with 40 by 12 cells: its lines, its texts and its region.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn table(x: f64, y: f64, texts: &[&[&str]]) -> Drawn {
    let (rows, columns) = (texts.len(), texts[0].len());
    let (w, h) = (columns as f64 * 40.0, rows as f64 * 12.0);
    let mut segments = Vec::new();
    for r in 0..=rows {
        let yy = y + r as f64 * 12.0;
        segments.push(segment(x, yy, x + w, yy));
    }
    for c in 0..=columns {
        let xx = x + c as f64 * 40.0;
        segments.push(segment(xx, y, xx, y + h));
    }
    let mut runs = Vec::new();
    for (r, row) in texts.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            if !text.is_empty() {
                runs.push(run(
                    text,
                    x + c as f64 * 40.0 + 3.0,
                    y + r as f64 * 12.0 + 2.0,
                ));
            }
        }
    }
    let region = TableRegion {
        region: Rect::new(x, y, w, h),
        kind: TableKind::Other,
        rows: rows as u32,
        columns: columns as u32,
        confidence: 0.8,
    };
    (segments, runs, region)
}

fn layout(tables: Vec<TableRegion>) -> SheetLayout {
    SheetLayout {
        kind: SheetKind::VectorText,
        frame: None,
        zone_grid: None,
        title_block: None,
        loose_fields: Vec::new(),
        tables,
        views: Vec::new(),
    }
}

/// The sheet texts first (so their run indices are their positions), then the tables.
fn lookup(
    tables: &[Drawn],
    sheet: &[TextRun],
    skip: &[usize],
) -> (VariableLookup, Vec<TableContent>) {
    let mut runs: Vec<TextRun> = sheet.to_vec();
    let mut segments = Vec::new();
    for (s, r, _) in tables {
        segments.extend(s.iter().copied());
        runs.extend(r.iter().cloned());
    }
    let layout = layout(tables.iter().map(|t| t.2).collect());
    let paths = VectorPaths {
        segments,
        ..VectorPaths::default()
    };
    let content = read_tables(&runs, &paths, &layout);
    (find_variable_table(&content, &runs, &layout, skip), content)
}

const FAMILY: &[&[&str]] = &[
    &["TYPE", "A", "B", "L1"],
    &["DM-10", "12.5", "Ø8", "100"],
    &["DM-20", "16", "Ø10", ""],
];

fn dec(text: &str) -> Option<Decimal> {
    text.parse().ok()
}

// FR-CHR-04: the header letters that stand at dimension lines get the values of a row.
#[test]
fn a_variable_table_resolves_a_variant() {
    let sheet = [
        run("A", 100.0, 100.0),
        run("ØB", 200.0, 100.0),
        run("2X L1", 300.0, 100.0),
        run("45", 400.0, 100.0),
    ];
    let (found, content) = lookup(&[table(500.0, 300.0, FAMILY)], &sheet, &[]);
    assert_eq!(content[0].cells[1], ["DM-10", "12.5", "Ø8", "100"]);
    assert_eq!(content[0].cells[2][3], "");
    let VariableLookup::One(table) = &found else {
        panic!("{found:?}")
    };
    assert!(!table.transposed);
    assert_eq!(table.label_header.as_deref(), Some("TYPE"));
    let names: Vec<(&str, &[usize])> = table
        .variables
        .iter()
        .map(|v| (v.name.as_str(), v.uses.as_slice()))
        .collect();
    assert_eq!(names, [("A", &[0][..]), ("B", &[1][..]), ("L1", &[2][..])]);
    assert_eq!(table.variant_by_label("dm-20"), Some(1));
    assert_eq!(table.variant_by_label("DM-30"), None);

    let first = table.resolve(0).unwrap_or_default();
    let values: Vec<(&str, &str, Option<Decimal>)> = first
        .iter()
        .map(|(name, v)| (*name, v.text.as_str(), v.nominal))
        .collect();
    assert_eq!(
        values,
        [
            ("A", "12.5", dec("12.5")),
            ("B", "Ø8", dec("8")),
            ("L1", "100", dec("100")),
        ]
    );
    // An empty cell gives no value; a missing variant gives nothing.
    assert_eq!(table.resolve(1).map(|v| v.len()), Some(2));
    assert!(table.resolve(2).is_none());

    assert_eq!(table.substitute(0, "A").as_deref(), Some("12.5"));
    assert_eq!(table.substitute(1, "ØB").as_deref(), Some("Ø10"));
    assert_eq!(table.substitute(0, "2X L1").as_deref(), Some("2X 100"));
    assert_eq!(table.substitute(1, "2X L1"), None);
    assert_eq!(table.substitute(0, "45"), None);
    assert_eq!(table.substitute(0, "C"), None);
}

#[test]
fn names_in_the_first_column_work_too() {
    // As a header row, `A | 10 | 20` would need `10` and `20` to be variable names.
    let turned: &[&[&str]] = &[&["A", "10", "20"], &["B", "5", "8"]];
    let sheet = [run("A", 100.0, 100.0), run("RB", 200.0, 100.0)];
    let (found, _) = lookup(&[table(500.0, 300.0, turned)], &sheet, &[]);
    let Some(table) = found.table() else {
        panic!("{found:?}")
    };
    assert!(table.transposed);
    assert_eq!(table.label_header, None);
    assert_eq!(table.variants.len(), 2);
    assert_eq!(table.substitute(1, "RB").as_deref(), Some("R8"));
}

// When it is not clear, nothing is resolved.
#[test]
fn no_use_no_table_and_two_tables_are_ambiguous() {
    // No dimension text uses a header letter.
    let (found, _) = lookup(
        &[table(500.0, 300.0, FAMILY)],
        &[run("45", 100.0, 100.0)],
        &[],
    );
    assert_eq!(found, VariableLookup::None);
    // The only letter is known to be something else (a datum letter of a frame).
    let (found, _) = lookup(
        &[table(500.0, 300.0, FAMILY)],
        &[run("A", 100.0, 100.0)],
        &[0],
    );
    assert_eq!(found, VariableLookup::None);
    // A parts list is no variable table.
    let parts: &[&[&str]] = &[&["POS", "QTY", "NAME"], &["1", "2", "PIN"]];
    let (found, _) = lookup(
        &[table(500.0, 300.0, parts)],
        &[run("A", 100.0, 100.0)],
        &[],
    );
    assert_eq!(found, VariableLookup::None);
    // Two tables that both fit.
    let (found, _) = lookup(
        &[table(500.0, 300.0, FAMILY), table(500.0, 400.0, FAMILY)],
        &[run("A", 100.0, 100.0)],
        &[],
    );
    assert!(matches!(&found, VariableLookup::Ambiguous(tables) if tables.len() == 2));
    assert!(found.table().is_none());
}

#[test]
fn uses_of_variables() {
    assert_eq!(split_use("A"), Some(("", "A")));
    assert_eq!(split_use(" ØA "), Some(("Ø", "A")));
    assert_eq!(split_use("RA"), Some(("R", "A")));
    assert_eq!(split_use("R"), Some(("", "R")));
    assert_eq!(split_use("4X ØD1"), Some(("4X Ø", "D1")));
    for text in ["12", "Ø12", "4X", "4XA", "ABC", "A123", "a", "A-A", ""] {
        assert_eq!(split_use(text), None, "{text:?}");
    }
}

// Two lines in one cell are joined top to bottom.
#[test]
fn cell_texts_are_joined_in_reading_order() {
    let (segments, mut runs, region) = table(100.0, 100.0, &[&["X", "Y"], &["1", "2"]]);
    // Given in the wrong order: `b` right of `a` on one line, both right of `Y`.
    runs.insert(0, run("b", 168.0, 102.5));
    runs.insert(0, run("a", 158.0, 101.5));
    let paths = VectorPaths {
        segments,
        ..VectorPaths::default()
    };
    let content = read_tables(&runs, &paths, &layout(vec![region]));
    assert_eq!(content.len(), 1);
    assert_eq!(content[0].cells.len(), 2);
    assert_eq!(content[0].cells[0][1], "Y a b");
    assert_eq!(content[0].cell_runs[0][1], [3, 0, 1]);
    // A revision table is not read.
    let revision = TableRegion {
        kind: TableKind::Revision,
        ..region
    };
    assert_eq!(read_tables(&runs, &paths, &layout(vec![revision])).len(), 0);
}
