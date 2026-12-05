//! Tolerance engine: fit tables, general tolerance tables and limit derivation with exact decimal numbers. Data driven and pure.
//!
//! Tolerance values live in data files (`data/tolerances/`), never in code (D-43). This crate
//! holds the file format ([`format`]), validation and range lookup ([`table`]), loading of
//! shipped and user tables ([`load`]), the ISO 286 tolerance class designations
//! ([`designation`]) and their expansion to deviations ([`fit`]). All values are `rust_decimal::Decimal` (AGENTS.md rule 5).
//!
//! [`interpret`] turns a parsed callout into nominal, deviations, limits and a structured
//! derivation with the precedence of FR-TOL-01, using a [`ToleranceContext`] built from the
//! project tolerance settings and a [`TableSet`]. [`explain`] renders a derivation as English
//! or German text (FR-TOL-08). [`general`] reads general tolerance designations such as
//! `ISO 2768-mK` and answers general geometric tolerances (FR-TOL-03, FR-TOL-05). [`profile`]
//! maps the designation of a customer profile to table classes and back (FR-SET-01).

pub mod context;
pub mod designation;
pub mod error;
pub mod explain;
pub mod fit;
pub mod format;
pub mod general;
pub mod interpret;
pub mod load;
pub mod profile;
pub mod table;

pub use context::{
    ContextError, DEFAULT_FIT_TABLE, MAX_TABLE_BYTES, ProjectContextError, TableImportError,
    TableImportPlan, ToleranceContext, import_custom_table, plan_table_import,
};
pub use designation::{Fit, Grade};
pub use error::TableError;
pub use explain::{ExplainValues, explain, explain_geometric};
pub use fit::{FitError, FitLimits};
pub use format::{
    AppliesTo, Feature, GeometricCharacteristic, RangeOf, Status, TableKind, ValueUnit,
};
pub use general::{ClassChoice, GeneralDesignation, general_geometric};
pub use interpret::{Interpretation, Measures, Note, interpret, interpret_with};
pub use load::{
    DRAFT_TABLES_INCLUDED, SHIPPED, TableSet, load_custom_table, load_dir, shipped_tables,
};
pub use profile::{
    DesignationOption, GeneralResolution, WrittenDesignation, designation_of, designation_options,
    resolve_general,
};
pub use table::{Bound, GeneralTolerance, GeometricTolerance, LookupError, Range, Table};
