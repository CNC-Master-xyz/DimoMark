//! Extras for the auto detect evaluation (A.2): what a sheet holds besides one tidy callout
//! per cell.
//!
//! Only drawn when [`Options::clutter`](super::Options) is set, so the drawings of the other
//! evaluations stay byte for byte what they were. All choices come from a generator of its own
//! seeded from the drawing seed, so the callouts of a seed are the same with and without the
//! extras.
//!
//! With truth (appended to the characteristics after the callouts, ids continue):
//!
//! - **Neighbour dimension.** In every third cell with a horizontal callout a plain linear
//!   size stands on the same baseline right of the callout, 0.4 to 1.2 em away, over a short
//!   dimension line of its own: the next dimension of a chain. Limits from ISO 2768-1 class m.
//! - **Hole callout in three runs.** `4X`, `Ø6.6` and `THRU` on one baseline, a word space
//!   apart, at the end of a leader. The diameter is set in a second font (Courier), as CAD
//!   exports do with symbol fonts, so text extraction returns three runs (it joins text of
//!   one font on one baseline by itself). One characteristic, a diameter with limits from
//!   ISO 2768-1 class m.
//!
//! Without truth ([`Distractor`]s, text that is no dimension):
//!
//! - **Free number.** A bare whole number with no line near it, like an item number in a list.
//! - **Roughness value.** A surface roughness value above a check mark symbol, once as the
//!   bare value (ISO 1302:1992 style) and once with `Ra` before it, the value in the second
//!   font (two runs).
//! - **View label.** `SECTION A-A`, `DETAIL B` and the like in larger text.
//!
//! Each cell holds at most one of the hole callout and the distractors, in the free space
//! above its callout.

use dimo_core::characteristic::{CharacteristicKind, ToleranceRule, Unit};
use dimo_core::geometry::{OrientedBox, Point, Size};
use dimo_core::truth::TruthCharacteristic;
use rust_decimal::Decimal;

use super::callout::{OSLASH, general_note, linear_m};
use std::fmt::Write as _;

use super::{MAIN_SIZE, Placed, Rng, code, line, pdf_y, r2, text, text_width};

/// What a [`Distractor`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DistractorKind {
    /// A bare number with no line near it.
    FreeNumber,
    /// A roughness value alone above its symbol.
    RoughnessValue,
    /// A roughness value with `Ra` as a separate text object before it.
    RoughnessWithParameter,
    /// A view label.
    ViewLabel,
}

impl DistractorKind {
    /// Short English label for reports.
    pub fn label(self) -> &'static str {
        match self {
            Self::FreeNumber => "free number, no line near it",
            Self::RoughnessValue => "roughness value at its symbol",
            Self::RoughnessWithParameter => "roughness value after Ra",
            Self::ViewLabel => "view label",
        }
    }
}

/// Text on the sheet that is no characteristic of the truth. A proposal there is a false
/// positive.
#[derive(Debug, Clone, PartialEq)]
pub struct Distractor {
    /// What it is.
    pub kind: DistractorKind,
    /// The text as drawn (all text objects joined with a space).
    pub text: String,
    /// Start of the text on its baseline, in sheet space.
    pub origin: Point,
}

/// Where the extras of one cell go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CellPlace {
    /// Left edge of the cell.
    pub x: f64,
    /// Top edge of the cell.
    pub y: f64,
    /// Right edge and baseline of the cell's callout, if it is horizontal.
    pub callout: Option<(f64, f64)>,
}

/// Gap between the text objects of the hole callout: a word space of 10 pt text.
const WORD_GAP: f64 = 3.5;
/// The extras of a cell start this far right of its left edge ...
const SLOT_X: f64 = 130.0;
/// ... on a baseline this far below its top edge.
const SLOT_BASELINE: f64 = 22.0;

const HOLE_COUNTS: &[u32] = &[2, 3, 4, 6, 8];
/// Clearance hole diameters as (mantissa, scale).
const HOLE_SIZES: &[(i64, u32)] = &[
    (34, 1),
    (45, 1),
    (55, 1),
    (66, 1),
    (9, 0),
    (11, 0),
    (135, 1),
];
const ROUGHNESS: &[&str] = &["0.8", "1.6", "3.2", "6.3"];
const VIEW_LABELS: &[&str] = &["SECTION A-A", "DETAIL B", "VIEW C", "SECTION B-B"];

fn pick<T: Copy>(rng: &mut Rng, items: &[T]) -> T {
    let last = u32::try_from(items.len() - 1).unwrap_or(0);
    items[rng.range(0, last) as usize]
}

/// Width of `text` in Courier: every glyph is 0.6 em wide.
fn courier_width(text: &str, size: f64) -> f64 {
    // A handful of characters.
    #[allow(clippy::cast_precision_loss)]
    let count = text.chars().count() as f64;
    0.6 * size * count
}

/// Writes horizontal text in the second font (`/F2`, Courier).
fn text_courier(out: &mut String, text: &str, x: f64, baseline: f64, size: f64) {
    let hex: String = text.chars().fold(String::new(), |mut s, c| {
        let _ = write!(s, "{:02X}", code(c));
        s
    });
    let _ = writeln!(
        out,
        "BT /F2 {size:.1} Tf {:.2} {:.2} Td <{hex}> Tj ET",
        r2(x),
        pdf_y(r2(baseline))
    );
}

fn placed(text: &str, x: f64, baseline: f64, size: f64) -> Placed {
    Placed {
        text: text.to_owned(),
        x: r2(x),
        baseline: r2(baseline),
        size,
        rotated: false,
    }
}

/// The truth region of horizontal 10 pt text from `x` to `right` on `baseline`.
fn region(x: f64, right: f64, baseline: f64) -> OrientedBox {
    OrientedBox {
        center: Point {
            x: r2(f64::midpoint(x, right)),
            y: r2(baseline - 0.3 * MAIN_SIZE),
        },
        size: Size {
            width: r2(right - x),
            height: MAIN_SIZE,
        },
        angle: 0.0,
    }
}

/// A truth entry for an untoleranced size under ISO 2768-1 class m.
fn general(
    id: usize,
    kind: CharacteristicKind,
    requirement_text: String,
    region: OrientedBox,
    nominal: Decimal,
) -> TruthCharacteristic {
    let t = linear_m(nominal);
    TruthCharacteristic {
        id: format!("c{id:02}"),
        sheet: 0,
        kind,
        requirement_text,
        region,
        nominal: Some(nominal),
        unit: Some(Unit::Mm),
        fit: None,
        tolerance_rule: Some(ToleranceRule::General),
        upper_limit: Some(nominal + t),
        lower_limit: Some(nominal - t),
        inspect: true,
        review_note: Some(general_note()),
        shorter_leg: None,
    }
}

/// Draws the extras into `content`, appends their truth to `characteristics` and returns the
/// distractors.
#[allow(clippy::too_many_lines, reason = "one arm per kind of extra")]
pub(crate) fn draw(
    content: &mut String,
    seed: u64,
    cells: &[CellPlace],
    characteristics: &mut Vec<TruthCharacteristic>,
) -> Vec<Distractor> {
    let mut rng = Rng(seed ^ 0xC1A7_7E25_0000_A2A2);
    let mut distractors = Vec::new();
    // The slot kinds rotate through the cells, starting at a place the seed picks.
    let offset = rng.range(0, 4) as usize;
    for (index, cell) in cells.iter().enumerate() {
        // Neighbour dimension on the baseline of the callout.
        if let Some((right, baseline)) = cell.callout
            && index % 3 == 1
        {
            let tenths = rng.range(50, 1800);
            let nominal = Decimal::new(i64::from(tenths), 1).normalize();
            let value = nominal.to_string();
            let x = r2(right + f64::from(rng.range(4, 12)));
            let end = x + text_width(&value, MAIN_SIZE);
            text(content, &placed(&value, x, baseline, MAIN_SIZE));
            line(content, x - 2.0, baseline + 6.0, end + 2.0, baseline + 6.0);
            let id = characteristics.len() + 1;
            characteristics.push(general(
                id,
                CharacteristicKind::Linear,
                value,
                region(x, end, baseline),
                nominal,
            ));
        }

        let (x, baseline) = (r2(cell.x + SLOT_X), r2(cell.y + SLOT_BASELINE));
        match (index + offset) % 5 {
            0 => {
                let (mantissa, scale) = pick(&mut rng, HOLE_SIZES);
                let nominal = Decimal::new(mantissa, scale);
                let parts = [
                    format!("{}X", pick(&mut rng, HOLE_COUNTS)),
                    format!("{OSLASH}{nominal}"),
                    "THRU".to_owned(),
                ];
                // The diameter in the second font: three runs on one baseline.
                let mut pen = x;
                for (i, part) in parts.iter().enumerate() {
                    let width = if i == 1 {
                        text_courier(content, part, pen, baseline, MAIN_SIZE);
                        courier_width(part, MAIN_SIZE)
                    } else {
                        text(content, &placed(part, pen, baseline, MAIN_SIZE));
                        text_width(part, MAIN_SIZE)
                    };
                    pen = r2(pen + width + WORD_GAP);
                }
                let end = pen - WORD_GAP;
                // Leader from below left to the start of the text.
                line(content, x - 24.0, baseline + 20.0, x - 3.0, baseline - 3.0);
                let id = characteristics.len() + 1;
                characteristics.push(general(
                    id,
                    CharacteristicKind::Diameter,
                    parts.join(" "),
                    region(x, end, baseline),
                    nominal,
                ));
            }
            1 => {
                let value = rng.range(1, 24).to_string();
                text(content, &placed(&value, x + 40.0, baseline, MAIN_SIZE));
                distractors.push(Distractor {
                    kind: DistractorKind::FreeNumber,
                    text: value,
                    origin: Point {
                        x: x + 40.0,
                        y: baseline,
                    },
                });
            }
            2 => {
                let label = pick(&mut rng, VIEW_LABELS);
                text(content, &placed(label, x, baseline, 12.0));
                distractors.push(Distractor {
                    kind: DistractorKind::ViewLabel,
                    text: label.to_owned(),
                    origin: Point { x, y: baseline },
                });
            }
            3 => {
                let value = pick(&mut rng, ROUGHNESS);
                let with_parameter = rng.range(0, 1) == 1;
                let value_x = if with_parameter {
                    // `Ra` and the value in different fonts: two runs.
                    text(content, &placed("Ra", x, baseline, 7.0));
                    text_courier(content, value, x + 12.0, baseline, 7.0);
                    x + 12.0
                } else {
                    text(content, &placed(value, x, baseline, 7.0));
                    x
                };
                // The check mark of the roughness symbol under the value.
                line(content, x - 2.0, baseline + 4.0, x + 2.0, baseline + 10.0);
                line(content, x + 2.0, baseline + 10.0, x + 12.0, baseline + 2.0);
                distractors.push(Distractor {
                    kind: if with_parameter {
                        DistractorKind::RoughnessWithParameter
                    } else {
                        DistractorKind::RoughnessValue
                    },
                    text: if with_parameter {
                        format!("Ra {value}")
                    } else {
                        value.to_owned()
                    },
                    origin: Point {
                        x: value_x,
                        y: baseline,
                    },
                });
            }
            _ => {}
        }
    }
    distractors
}
