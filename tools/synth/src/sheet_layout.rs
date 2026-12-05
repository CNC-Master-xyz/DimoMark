//! Drawing frame, zone labels and title block of a synthetic drawing, with their truth (A.1,
//! FR-DOC-06, FR-DOC-08).
//!
//! Only drawn when [`Options::layout`](super::Options) is set, so that the drawings of the box
//! select evaluation keep their bytes. All choices come from a second seeded generator: the
//! callouts of a seed are the same forms with and without the layout (their places differ,
//! because the title block takes the lower part of the sheet).
//!
//! What varies with the seed:
//!
//! - **Frame style.** Either a border and an inner frame with the zone labels between them and
//!   zones that divide the inner frame, or a single frame with the labels in the sheet margin
//!   and zones that divide the sheet.
//! - **Zones.** 4, 6 or 8 columns and 2 or 4 rows, numbers along the top and bottom, letters
//!   along the sides, each counted from either end.
//! - **Title block** in the lower right corner of the frame, with English or German labels:
//!   title, material, drawing number, revision, general tolerance and scale as labelled cells,
//!   the unit and the projection method as phrases. The revision and the general tolerance
//!   are sometimes left empty; the scale is sometimes written into its label text.
//!
//! The truth is what was drawn: the rectangle the zones divide, the labels as printed, the
//! title block rectangle and every field that has a value.

// Zone counts are at most 8, so the casts to f64 are exact.
#![allow(clippy::cast_precision_loss)]

use dimo_core::geometry::Rect;

use super::{Placed, Rng, SHEET_HEIGHT, SHEET_WIDTH, line, r2, text};

/// Distance of the border from the sheet edge.
const BORDER: f64 = 14.0;
/// Distance of the (inner) frame from the sheet edge.
const FRAME: f64 = 28.0;
/// Size of the title block.
const BLOCK_WIDTH: f64 = 300.0;
const BLOCK_HEIGHT: f64 = 72.0;
const ROW: f64 = 24.0;
/// The callouts stay above this y, clear of the title block.
pub(crate) const CALLOUT_BOTTOM: f64 = SHEET_HEIGHT - FRAME - BLOCK_HEIGHT - 8.0;

const ZONE_SIZE: f64 = 8.0;
const LABEL_SIZE: f64 = 4.0;
const VALUE_SIZE: f64 = 7.0;
const NOTE_SIZE: f64 = 5.0;

/// The layout drawn on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetLayoutTruth {
    /// The rectangle the zones divide evenly.
    pub zone_frame: Rect,
    /// Column labels as printed, left to right.
    pub column_labels: Vec<String>,
    /// Row labels as printed, top to bottom.
    pub row_labels: Vec<String>,
    /// The title block rectangle.
    pub title_block: Rect,
    /// Every title block field with a value: kind (`part_number`, `revision`, `material`,
    /// `general_tolerance`, `units`, `projection`, `scale`, `title`) and value. The values of
    /// units, projection, scale and general tolerance are in the normalized form of the layout
    /// truth format (`mm`, `third_angle`, `1:2`, `ISO 2768-mK`).
    pub fields: Vec<(String, String)>,
}

impl SheetLayoutTruth {
    /// The layout truth file of the drawing (format of `dimo-detect`'s layout evaluation).
    pub fn to_json(&self, seed: u64) -> serde_json::Value {
        let rect = |r: &Rect| {
            serde_json::json!({
                "origin": { "x": r.origin.x, "y": r.origin.y },
                "size": { "width": r.size.width, "height": r.size.height },
            })
        };
        let fields: Vec<serde_json::Value> = self
            .fields
            .iter()
            .map(|(kind, value)| serde_json::json!({ "kind": kind, "value": value }))
            .collect();
        serde_json::json!({
            "format_version": 1,
            "sheets": [{
                "index": 0,
                "kind": "vector_text",
                "zone_grid": {
                    "frame": rect(&self.zone_frame),
                    "column_labels": self.column_labels,
                    "row_labels": self.row_labels,
                },
                "title_block": rect(&self.title_block),
                "fields": fields,
            }],
            "notes": [
                format!(
                    "Layout of a synthetic drawing from dimo-synth {} (seed {seed}), written from what the generator drew.",
                    env!("CARGO_PKG_VERSION")
                ),
            ],
        })
    }
}

fn pick<'a>(rng: &mut Rng, items: &[&'a str]) -> &'a str {
    // The lists have a handful of entries.
    #[allow(clippy::cast_possible_truncation)]
    let last = items.len() as u32 - 1;
    items[rng.range(0, last) as usize]
}

/// Advance width in 1/1000 em from the Helvetica AFM for the characters of zone labels and
/// title block texts. Only the zone labels are centred with it.
fn width(c: char) -> f64 {
    match c {
        'A' | 'B' | 'E' | 'K' | 'P' | 'S' | 'V' | 'X' | 'Y' => 667.0,
        'C' | 'D' | 'H' | 'N' | 'R' | 'U' => 722.0,
        'F' | 'T' | 'Z' => 611.0,
        'G' | 'O' | 'Q' => 778.0,
        'I' | ' ' | '.' | ':' => 278.0,
        'J' => 500.0,
        'M' => 833.0,
        'W' => 944.0,
        '-' => 333.0,
        // Digits, L and everything else.
        _ => 556.0,
    }
}

fn text_width(s: &str, size: f64) -> f64 {
    s.chars().map(|c| width(c) * size / 1000.0).sum()
}

fn put(out: &mut String, s: &str, x: f64, baseline: f64, size: f64) {
    text(
        out,
        &Placed {
            text: s.to_owned(),
            x: r2(x),
            baseline: r2(baseline),
            size,
            rotated: false,
        },
    );
}

fn rect_lines(out: &mut String, r: &Rect) {
    let (x0, y0) = (r.origin.x, r.origin.y);
    let (x1, y1) = (x0 + r.size.width, y0 + r.size.height);
    line(out, x0, y0, x1, y0);
    line(out, x1, y0, x1, y1);
    line(out, x1, y1, x0, y1);
    line(out, x0, y1, x0, y0);
}

/// Draws frame, zone labels and title block into `out` and returns what was drawn.
pub(crate) fn draw(out: &mut String, seed: u64) -> SheetLayoutTruth {
    let mut rng = Rng(seed ^ 0x1A70_07F2_A3E0_0001);
    let frame = Rect::new(
        FRAME,
        FRAME,
        SHEET_WIDTH - 2.0 * FRAME,
        SHEET_HEIGHT - 2.0 * FRAME,
    );
    let double = rng.range(0, 1) == 0;
    let columns = [4_usize, 6, 8][rng.range(0, 2) as usize];
    let rows = [2_usize, 4][rng.range(0, 1) as usize];
    let columns_reversed = rng.range(0, 1) == 1;
    let rows_reversed = rng.range(0, 1) == 1;

    rect_lines(out, &frame);
    let (zone_frame, label_offset) = if double {
        let border = Rect::new(
            BORDER,
            BORDER,
            SHEET_WIDTH - 2.0 * BORDER,
            SHEET_HEIGHT - 2.0 * BORDER,
        );
        rect_lines(out, &border);
        (frame, f64::midpoint(BORDER, FRAME))
    } else {
        (Rect::new(0.0, 0.0, SHEET_WIDTH, SHEET_HEIGHT), BORDER)
    };

    let mut column_labels: Vec<String> = (1..=columns).map(|n| n.to_string()).collect();
    if columns_reversed {
        column_labels.reverse();
    }
    let mut row_labels: Vec<String> = "ABCD".chars().take(rows).map(String::from).collect();
    if rows_reversed {
        row_labels.reverse();
    }
    // The label is centred on the middle of its zone. Vertically the middle of the capital
    // height (0.72 em for Helvetica) sits on the centre.
    let rise = 0.36 * ZONE_SIZE;
    for (i, label) in column_labels.iter().enumerate() {
        let cx = zone_frame.origin.x + (i as f64 + 0.5) * zone_frame.size.width / columns as f64;
        let x = cx - text_width(label, ZONE_SIZE) / 2.0;
        put(out, label, x, label_offset + rise, ZONE_SIZE);
        put(out, label, x, SHEET_HEIGHT - label_offset + rise, ZONE_SIZE);
    }
    for (i, label) in row_labels.iter().enumerate() {
        let cy = zone_frame.origin.y + (i as f64 + 0.5) * zone_frame.size.height / rows as f64;
        let half = text_width(label, ZONE_SIZE) / 2.0;
        put(out, label, label_offset - half, cy + rise, ZONE_SIZE);
        put(
            out,
            label,
            SHEET_WIDTH - label_offset - half,
            cy + rise,
            ZONE_SIZE,
        );
    }

    let (title_block, fields) = title_block(out, &mut rng, &frame);
    SheetLayoutTruth {
        zone_frame,
        column_labels,
        row_labels,
        title_block,
        fields,
    }
}

/// Draws the title block into the lower right corner of `frame`. Its right and bottom edges
/// are the frame lines.
fn title_block(out: &mut String, rng: &mut Rng, frame: &Rect) -> (Rect, Vec<(String, String)>) {
    let german = rng.range(0, 1) == 1;
    let x0 = frame.origin.x + frame.size.width - BLOCK_WIDTH;
    let y0 = frame.origin.y + frame.size.height - BLOCK_HEIGHT;
    let (x1, y1) = (x0 + BLOCK_WIDTH, y0 + BLOCK_HEIGHT);
    let mid = x0 + 150.0;
    line(out, x0, y0, x1, y0);
    line(out, x0, y0, x0, y1);
    line(out, x0, y0 + ROW, x1, y0 + ROW);
    line(out, x0, y0 + 2.0 * ROW, x1, y0 + 2.0 * ROW);
    line(out, mid, y0, mid, y1);
    line(out, x0 + 100.0, y0 + ROW, x0 + 100.0, y0 + 2.0 * ROW);
    line(out, x0 + 250.0, y0 + ROW, x0 + 250.0, y0 + 2.0 * ROW);

    let mut fields: Vec<(String, String)> = Vec::new();
    // A cell with a small label in its upper left corner and the value below it.
    let cell = |out: &mut String, x: f64, y: f64, label: &str, value: Option<&str>| {
        put(out, label, x + 2.0, y + 5.5, LABEL_SIZE);
        if let Some(value) = value {
            put(out, value, x + 4.0, y + 18.0, VALUE_SIZE);
        }
    };

    let title = if german {
        pick(rng, &["HALTER", "WELLE", "DECKEL", "GRUNDPLATTE"])
    } else {
        pick(rng, &["BRACKET", "SHAFT", "COVER PLATE", "BASE PLATE"])
    };
    cell(
        out,
        x0,
        y0,
        if german { "BENENNUNG" } else { "TITLE" },
        Some(title),
    );
    fields.push(("title".to_owned(), title.to_owned()));

    let material = pick(rng, &["S235JR", "1.4301", "EN AW-6082", "C45E"]);
    cell(
        out,
        mid,
        y0,
        if german { "WERKSTOFF" } else { "MATERIAL" },
        Some(material),
    );
    fields.push(("material".to_owned(), material.to_owned()));

    let number = format!("DM-{}-{:02}", rng.range(1000, 9999), rng.range(1, 99));
    cell(
        out,
        x0,
        y0 + ROW,
        if german { "ZEICHNUNGS-NR." } else { "DWG NO." },
        Some(&number),
    );
    fields.push(("part_number".to_owned(), number));

    // One revision in five is left empty.
    let revision = pick(rng, &["A", "B", "C", "D", ""]);
    cell(
        out,
        x0 + 100.0,
        y0 + ROW,
        if german { "INDEX" } else { "REV." },
        (!revision.is_empty()).then_some(revision),
    );
    if !revision.is_empty() {
        fields.push(("revision".to_owned(), revision.to_owned()));
    }

    // Printed text and its normalized form; one in five is left empty.
    let tolerances = [
        ("ISO 2768-mK", "ISO 2768-mK"),
        ("ISO 2768-fH", "ISO 2768-fH"),
        ("ISO 2768-m", "ISO 2768-m"),
        ("DIN ISO 2768-1 c", "ISO 2768-c"),
        ("", ""),
    ];
    let (printed, normalized) = tolerances[rng.range(0, 4) as usize];
    cell(
        out,
        mid,
        y0 + ROW,
        if german {
            "ALLGEMEINTOLERANZ"
        } else {
            "GENERAL TOLERANCE"
        },
        (!printed.is_empty()).then_some(printed),
    );
    if !printed.is_empty() {
        fields.push(("general_tolerance".to_owned(), normalized.to_owned()));
    }

    let scale = pick(rng, &["1:1", "1:2", "2:1", "1:5"]);
    let scale_label = if german { "MASSSTAB" } else { "SCALE" };
    if rng.range(0, 2) == 0 {
        // The value in the label text itself.
        put(
            out,
            &format!("{scale_label} {scale}"),
            x0 + 252.0,
            y0 + ROW + 14.0,
            NOTE_SIZE,
        );
    } else {
        cell(out, x0 + 250.0, y0 + ROW, scale_label, Some(scale));
    }
    fields.push(("scale".to_owned(), scale.to_owned()));

    statements(out, rng, german, (x0, mid, y0), &mut fields);
    (Rect::new(x0, y0, BLOCK_WIDTH, BLOCK_HEIGHT), fields)
}

/// Draws the last row of the title block: the unit note left of `mid` and the projection
/// method right of it. `at` is the left edge, the middle rule and the top of the block.
fn statements(
    out: &mut String,
    rng: &mut Rng,
    german: bool,
    at: (f64, f64, f64),
    fields: &mut Vec<(String, String)>,
) {
    let (x0, mid, y0) = at;
    let units = if german {
        pick(rng, &["ALLE MASSE IN MM", "MASSE IN MM"])
    } else {
        pick(
            rng,
            &["ALL DIMENSIONS IN MM", "DIMENSIONS ARE IN MILLIMETERS"],
        )
    };
    put(out, units, x0 + 4.0, y0 + 2.0 * ROW + 14.0, NOTE_SIZE);
    fields.push(("units".to_owned(), "mm".to_owned()));

    let first_angle = rng.range(0, 1) == 0;
    let projection = match (german, first_angle) {
        (false, true) => "FIRST ANGLE PROJECTION",
        (false, false) => "THIRD ANGLE PROJECTION",
        (true, true) => "PROJEKTIONSMETHODE 1",
        (true, false) => "PROJEKTIONSMETHODE 3",
    };
    put(out, projection, mid + 4.0, y0 + 2.0 * ROW + 14.0, NOTE_SIZE);
    fields.push((
        "projection".to_owned(),
        if first_angle {
            "first_angle"
        } else {
            "third_angle"
        }
        .to_owned(),
    ));
}
