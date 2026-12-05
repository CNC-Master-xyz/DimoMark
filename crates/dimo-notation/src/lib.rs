//! Parser for dimension and tolerance callouts. Pure, parse errors are values with a position.
//!
//! [`parse_callout`] turns the text of one callout (`4X Ø6.6 THRU`, `Ø30 H7 +0.0203 -0`,
//! `M8x1.25-6H`, `(42)`) into a [`Callout`]; [`Callout::to_canonical`] prints it back
//! (spec 08 stage 6, FR-REC-08). Reference and basic markers are recognized so that the
//! caller can set `inspect = false` (D-25, FR-CHR-08). Inch notation is recognized and marked
//! (D-20). All numbers are `rust_decimal::Decimal` (rule 5).
//!
//! The callout describes what is written, not the limits. `dimo-tolerance` interprets it.
//!
//! [`parse_frame`] reads a feature control frame written as text (`⌖|Ø0.05 Ⓜ|A|B`, or typed as
//! `POS DIA 0.05 (M) A B`) into the stored [`GeometricFrame`](dimo_core::geometric::GeometricFrame),
//! [`parse_frame_cells`] the cell texts of a drawn frame, and [`frame_to_canonical`] prints a
//! frame back (FR-REC-06, FR-CHR-03). See [`frame`].

mod callout;
mod error;
pub mod frame;
mod parser;

pub use callout::{Callout, Fit, Kind, Number, NumberForm, Suffix, Tolerance, ToleranceClass};
pub use error::ParseError;
pub use frame::{
    frame_to_canonical, join_frame_cells, parse_datum_label, parse_frame, parse_frame_cells,
    symbol_char, symbol_of_char,
};
pub use parser::parse_callout;
