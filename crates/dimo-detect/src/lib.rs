//! Layout analysis, token grouping, characteristic proposals with confidence, and balloon
//! placement (spec 08).
//!
//! T2.6 adds box select: [`box_select`] turns the text inside a box drawn by the user into
//! [`Proposal`](dimo_core::Proposal)s (FR-REC-01, FR-REC-02), and [`read_callout`] reads one
//! callout text the same way for text typed into the value field (M2 decision 5). Both parse
//! with `dimo-notation` and interpret through the [`Interpreter`] seam: [`ToleranceEngine`]
//! (the `dimo-tolerance` engine) in the app, [`CalloutOnly`] as fallback. Nothing here changes a
//! project: proposals become characteristics only through an accept command (ADR 0006).
//!
//! T2.9 adds [`evaluation`]: box select on the truth regions of corpus and synthetic drawings,
//! compared with the truth and counted per callout category (M2 exit criterion).
//!
//! A.1 adds [`layout`]: sheet layout analysis from text runs and vector paths (drawing frame,
//! zone grid, title block fields, ruled tables, view clusters; spec 08 stage 3, FR-DOC-06,
//! FR-DOC-08), with [`layout::evaluation`] to compare it with a layout truth file.
//!
//! A.2 adds auto detect: [`grouping`] joins the text runs of a sheet into callouts (spec 08
//! stage 5, FR-REC-09), [`pipeline`] turns them into proposals with a confidence per field
//! ([`detect_sheet`], FR-REC-03, FR-REC-10) and reports the text no proposal covers, and
//! [`pipeline::evaluation`] measures recall, precision, field accuracy and calibration against
//! truth files. [`pipeline::special`] is the extension point for callouts that are not plain
//! dimensions (task A.3).
//!
//! A.3 adds what is not a plain dimension (FR-REC-06, FR-REC-12, FR-CHR-03 to FR-CHR-08), all
//! from PDF text and line work, as pure functions:
//!
//! - [`annotations`]: the entry points for a detection job. [`detect_annotations`] per sheet
//!   and [`link_annotations`] per document give proposals for feature control frames, basic
//!   dimensions, notes, title block statements and flag notes, the links between them and the
//!   text runs they are made of.
//! - [`frames`], [`flags`], [`notes`], [`tables`]: the detectors behind it, usable alone.
//! - [`symbols`]: user symbol sets and token dictionaries from `data/symbols`.
//! - [`read_frame`]: a typed or box selected frame text; [`read_callout`] falls back to it.
//!
//! A.20 adds [`revision`]: the comparison of a new drawing revision with the current one, the
//! carry over plan and the one batch command that imports it (FR-RVC-01 to FR-RVC-03).
//!
//! A.11 adds balloon placement (FR-BAL-08, spec 08 stage 9): [`pipeline::placement`] puts the
//! balloon of every auto detect proposal into free space next to its callout, clear of text,
//! line work and other balloons ([`place_balloons`]), and [`replace_balloons`] computes new
//! positions for the balloons of existing characteristics, to be applied as one
//! `Command::MoveBalloons`.
//!
//! A.3w joins both: [`pipeline::annotation::AnnotationStage`] is the special stage of auto
//! detect, and [`detect_document`] is the one entry point of a detection job over a drawing:
//! layout, annotations, dimensions and the links between them across sheets, ready for one
//! `Command::AddProposals`.

pub mod annotations;
pub mod box_select;
pub mod coverage;
pub mod evaluation;
pub mod flags;
pub mod frames;
pub mod grouping;
pub mod interpret;
pub mod layout;
pub mod notes;
pub mod pipeline;
pub mod read;
pub mod reinterpret;
pub mod replace;
pub mod revision;
mod spatial;
pub mod symbols;
pub mod tables;
pub mod takeover;

pub use annotations::{
    ANNOTATION_ENGINE, AnnotationContext, DimensionLink, DocumentAnnotations, FlagUse,
    NumberedNote, RunAttachment, SheetAnnotations, SheetInput as AnnotationInput, SheetRun,
    UnmatchedFlag, detect_annotations, link_annotations,
};
pub use box_select::{BoxSelectContext, Proposed, box_select, box_select_with_notes};
pub use coverage::{SheetCoverage, SheetText, read_sheet_text, sheet_coverage};
pub use grouping::{
    GroupQuality, Grouping, TokenCluster, TokenGroup, cluster_tokens, group_tokens,
};
pub use interpret::{
    CALLOUT_ONLY_ENGINE, CalloutOnly, Interpretation, Interpreter, TOLERANCE_ENGINE,
    ToleranceEngine,
};
pub use layout::{
    LayoutInput, LayoutOptions, LayoutWords, SheetLayout, analyze_layout, detect_layout,
};
pub use notes::NoteWords;
pub use pipeline::annotation::AnnotationStage;
pub use pipeline::document::{
    DetectProgress, DetectStep, DocumentContext, DocumentDetection, DocumentError, DocumentSheet,
    PreparedSheet, SheetOutcome, balloon_size, detect_document, detect_prepared, document_sheets,
    existing_regions, placed_balloons, prepare_sheet, read_sheet,
};
pub use pipeline::ocr::{
    OCR_DPI, OcrSettings, OcrText, apply_ocr, ocr_runs, ocr_sheet, prepare_ocr_sheet,
};
pub use pipeline::placement::{
    BalloonRequest, PlacedBalloon, PlacementContext, Placer, Scene, default_balloon_size,
    place_balloons,
};
pub use pipeline::{
    DETECT_ENGINE, DetectContext, DetectScope, DetectionResult, SheetDetection, SheetInput,
    UncoveredReason, UncoveredText, detect_sheet, detect_sheet_with, detect_tokens,
};
pub use read::{
    PARSER_ENGINE, Reading, is_marker_text, read_callout, read_callout_marked, read_frame,
    strip_markers,
};
pub use reinterpret::{
    LegChange, LegOutcome, ProposalUpdate, Reinterpretation, general_tolerance_update,
    general_tolerance_update_proposals, reinterpret, set_shorter_leg, sheet_of, sheet_unit,
};
pub use replace::{SheetContent, replace_balloons};
pub use symbols::SymbolSets;
pub use tables::{TableContent, VariableLookup, VariableTable, find_variable_table, read_tables};
pub use takeover::{
    DetectedTitleBlock, OfferedSetting, TakeOver, detected_title_block, offered_settings,
    take_over_command,
};
