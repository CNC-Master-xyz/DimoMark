//! Layout analysis of a sheet (spec 08 stages 1 and 3, FR-DOC-03, FR-DOC-06, FR-DOC-08).
//!
//! From the text runs and the vector paths of a sheet this module finds the drawing frame, the
//! zone grid printed on it, the title block with its fields, other ruled tables and the
//! clusters of geometry that are views. Everything is a plain result ([`SheetLayout`]):
//! nothing here changes a project. A later step offers the zone grid and the title block
//! fields to the user as proposals (ADR 0006); the title block never sets tolerance settings
//! directly.
//!
//! The analysis prefers to return nothing over returning something wrong: a zone grid needs
//! label sequences that fit an even grid on both axes, a title block needs ruled lines in the
//! expected corner, a table needs cells with text, and views are dropped when the geometry
//! does not separate. Every result carries a confidence from 0 to 1. The confidences are
//! rule based first guesses, not calibrated (NFR-REC-04 is measured later).
//!
//! # Use
//!
//! [`detect_layout`] reads a sheet of an open PDF and analyzes it. [`analyze_layout`] is the
//! pure part for callers that already hold the text runs and paths. [`SheetLayout`] says what
//! was found; [`SheetLayout::excluded_regions`] are the regions the dimension detection must
//! skip (title block, tables, zone labels).
//!
//! All geometry is in sheet space (rule 4).

mod lines;
mod tables;
mod title_block;
mod views;
mod words;
mod zones;

pub mod evaluation;

use dimo_core::characteristic::Unit;
use dimo_core::sheet::{Scale, SheetKind, ZoneGrid};
use dimo_core::{Rect, Size};
use dimo_pdf::{Document, PdfError, TextRun, VectorPaths};
use serde::{Deserialize, Serialize};

pub use title_block::parse_general_tolerance;
pub use words::{LAYOUT_WORDS_FORMAT_VERSION, LayoutWords, LayoutWordsError};

/// The corner of the sheet that holds the title block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    /// Lower right, the place ISO 7200 and most company formats use.
    #[default]
    LowerRight,
    /// Lower left.
    LowerLeft,
    /// Upper right.
    UpperRight,
    /// Upper left.
    UpperLeft,
}

impl Corner {
    /// Whether the corner is on the right side of the sheet.
    pub(crate) fn is_right(self) -> bool {
        matches!(self, Self::LowerRight | Self::UpperRight)
    }

    /// Whether the corner is at the bottom of the sheet.
    pub(crate) fn is_bottom(self) -> bool {
        matches!(self, Self::LowerRight | Self::LowerLeft)
    }
}

/// Settings of the layout analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutOptions {
    /// Where the title block is looked for.
    pub title_block_corner: Corner,
    /// Field labels and phrases, see [`LayoutWords`].
    pub words: LayoutWords,
}

impl Default for LayoutOptions {
    /// Title block in the lower right corner, the shipped words.
    fn default() -> Self {
        Self {
            title_block_corner: Corner::default(),
            words: LayoutWords::shipped(),
        }
    }
}

/// What the analysis reads of a sheet.
#[derive(Debug, Clone, Copy)]
pub struct LayoutInput<'a> {
    /// Sheet size in sheet units.
    pub size: Size,
    /// The classified kind of the sheet (FR-DOC-03).
    pub kind: SheetKind,
    /// Text runs of the sheet. Empty for raster and outlined sheets until OCR reads them.
    pub runs: &'a [TextRun],
    /// Line work of the sheet.
    pub paths: &'a VectorPaths,
}

/// The layout of one sheet. Every part is `null` or empty when it was not found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct SheetLayout {
    /// How the text of the sheet is stored (FR-DOC-03).
    pub kind: SheetKind,
    /// The drawing frame.
    pub frame: Option<DetectedFrame>,
    /// The zone grid printed on the frame (FR-DOC-06).
    pub zone_grid: Option<DetectedZoneGrid>,
    /// The title block and its fields (FR-DOC-08).
    pub title_block: Option<TitleBlock>,
    /// Statements found outside a title block: a general tolerance note, a unit or projection
    /// phrase. Only kinds the title block does not give. Lower confidence.
    pub loose_fields: Vec<TitleBlockField>,
    /// Other ruled tables, such as a revision table.
    pub tables: Vec<TableRegion>,
    /// Clusters of geometry, one per view, top to bottom and left to right. Empty when the
    /// geometry does not separate into views.
    pub views: Vec<ViewCluster>,
}

impl SheetLayout {
    /// All fields: those of the title block, then the loose ones.
    pub fn fields(&self) -> impl Iterator<Item = &TitleBlockField> {
        self.title_block
            .iter()
            .flat_map(|block| block.fields.iter())
            .chain(self.loose_fields.iter())
    }

    /// The field of `kind`, from the title block if it has one.
    pub fn field(&self, kind: TitleFieldKind) -> Option<&TitleBlockField> {
        self.fields().find(|field| field.kind == kind)
    }

    /// The area inside the drawing frame, if a frame was found.
    pub fn drawing_area(&self) -> Option<Rect> {
        self.frame.as_ref().map(|frame| frame.inner)
    }

    /// Regions the dimension detection must skip: the title block, tables and the zone labels
    /// (spec 08 stage 3).
    pub fn excluded_regions(&self) -> Vec<Rect> {
        let mut out: Vec<Rect> = self.title_block.iter().map(|block| block.region).collect();
        out.extend(self.tables.iter().map(|table| table.region));
        if let Some(zones) = &self.zone_grid {
            out.extend(zones.label_regions.iter().copied());
        }
        out
    }
}

/// The border of the drawing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct DetectedFrame {
    /// The outermost border rectangle.
    pub outer: Rect,
    /// The innermost border rectangle, which encloses the drawing area. Equal to `outer` for a
    /// single border.
    pub inner: Rect,
    /// Confidence, 0 to 1.
    pub confidence: f64,
}

/// A zone grid read from the labels on the frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct DetectedZoneGrid {
    /// The grid in the form the project stores (`set_zone_grid`): the rectangle the zones
    /// divide evenly and the labels as printed, left to right and top to bottom.
    pub grid: ZoneGrid,
    /// Confidence, 0 to 1.
    pub confidence: f64,
    /// The boxes of the zone label texts, to exclude them from dimension detection.
    pub label_regions: Vec<Rect>,
}

/// The title block of a sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct TitleBlock {
    /// The region of the title block, including tolerance and note cells ruled together with
    /// it. Excluded from dimension detection.
    pub region: Rect,
    /// Confidence that this region is the title block, 0 to 1.
    pub confidence: f64,
    /// The fields that were read, at most one per kind.
    pub fields: Vec<TitleBlockField>,
}

/// Which field of the title block (FR-DOC-08).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TitleFieldKind {
    /// Part or drawing number.
    PartNumber,
    /// Revision.
    Revision,
    /// Material.
    Material,
    /// General tolerance, for example `ISO 2768-mK`.
    GeneralTolerance,
    /// Length unit of the dimensions.
    Units,
    /// Projection method.
    Projection,
    /// Drawing scale.
    Scale,
    /// Title or part name.
    Title,
    /// Default surface finish or treatment.
    SurfaceFinish,
}

impl TitleFieldKind {
    /// Every kind, in the order of FR-DOC-08.
    pub const ALL: [Self; 9] = [
        Self::PartNumber,
        Self::Revision,
        Self::Material,
        Self::GeneralTolerance,
        Self::Units,
        Self::Projection,
        Self::Scale,
        Self::Title,
        Self::SurfaceFinish,
    ];

    /// The snake case name, as in JSON and in the words file.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PartNumber => "part_number",
            Self::Revision => "revision",
            Self::Material => "material",
            Self::GeneralTolerance => "general_tolerance",
            Self::Units => "units",
            Self::Projection => "projection",
            Self::Scale => "scale",
            Self::Title => "title",
            Self::SurfaceFinish => "surface_finish",
        }
    }
}

/// Projection method (ISO 128).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    /// First angle projection.
    FirstAngle,
    /// Third angle projection.
    ThirdAngle,
}

/// A general tolerance statement such as `ISO 2768-mK`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct GeneralTolerance {
    /// The standard, `ISO 2768`.
    pub standard: String,
    /// Tolerance class for linear and angular dimensions (ISO 2768-1): `f`, `m`, `c` or `v`.
    pub linear_class: Option<String>,
    /// Tolerance class for geometrical tolerances (ISO 2768-2): `H`, `K` or `L`.
    pub geometric_class: Option<String>,
}

/// The meaning of a field value, where the text has one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum TitleFieldValue {
    /// Free text: part number, revision, material, title, surface finish. The text is in
    /// [`TitleBlockField::text`].
    Text,
    /// A general tolerance standard with its classes.
    GeneralTolerance(GeneralTolerance),
    /// The length unit, `mm` or `in`.
    Unit(Unit),
    /// The projection method.
    Projection(Projection),
    /// The drawing scale.
    Scale(Scale),
}

/// One field read from the title block or from a note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct TitleBlockField {
    /// Which field.
    pub kind: TitleFieldKind,
    /// The value as printed, without its label.
    pub text: String,
    /// The meaning of the value.
    pub value: TitleFieldValue,
    /// Where the value is printed, in sheet space.
    pub region: Rect,
    /// Confidence, 0 to 1.
    pub confidence: f64,
}

/// What a ruled table holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TableKind {
    /// A revision table.
    Revision,
    /// Any other table (variable dimensions, holes, parts). Its content is not read here.
    Other,
}

/// A ruled table outside the title block.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct TableRegion {
    /// The region of the table.
    pub region: Rect,
    /// What it holds.
    pub kind: TableKind,
    /// Number of rows between the ruled lines that span the table.
    pub rows: u32,
    /// Number of columns between the ruled lines that span the table.
    pub columns: u32,
    /// Confidence, 0 to 1.
    pub confidence: f64,
}

/// A cluster of geometry that is one view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ViewCluster {
    /// The rectangle around the geometry of the view. Dimension lines that touch the view
    /// belong to it.
    pub rect: Rect,
    /// The name printed at the view, such as `SECTION A-A`. Empty if none was found.
    pub label: String,
    /// Confidence, 0 to 1.
    pub confidence: f64,
}

/// Analyzes the layout of a sheet from its text runs and line work. Pure.
pub fn analyze_layout(input: &LayoutInput<'_>, options: &LayoutOptions) -> SheetLayout {
    let sheet = Rect::full(input.size);
    let lines = lines::AxisLines::of(&input.paths.segments);
    let frame = zones::detect_frame(&lines, sheet);
    let zone_grid = zones::detect_zone_grid(input.runs, sheet, frame.as_ref());
    let ruled = lines.without_frame(frame.as_ref());
    let components = lines::components(&ruled);
    let reference = frame.as_ref().map_or(sheet, |f| f.inner);
    let found = title_block::detect(
        input.runs,
        &ruled,
        &components,
        reference,
        frame.is_some(),
        options,
    );
    let block_region = found.as_ref().map(|(block, _)| block.region);
    let block_component = found.as_ref().map(|(_, component)| *component);
    let title_block = found.map(|(block, _)| block);
    let loose_fields = title_block::loose_fields(
        input.runs,
        block_region,
        title_block.as_ref(),
        &options.words,
    );
    let tables = tables::detect(
        input,
        &ruled,
        &components,
        block_component,
        reference,
        &options.words,
    );
    let mut excluded: Vec<Rect> = block_region.into_iter().collect();
    excluded.extend(tables.iter().map(|table| table.region));
    let views = views::detect(input, frame.as_ref(), reference, &excluded, &options.words);
    SheetLayout {
        kind: input.kind,
        frame,
        zone_grid,
        title_block,
        loose_fields,
        tables,
        views,
    }
}

/// Reads a sheet of an open PDF (classification, text runs, vector paths) and analyzes its
/// layout.
pub fn detect_layout(
    doc: &Document,
    sheet: usize,
    options: &LayoutOptions,
) -> Result<SheetLayout, PdfError> {
    let size = doc.sheet_size(sheet)?;
    let kind = doc.analyze_sheet(sheet)?.kind;
    let runs = doc.text_runs(sheet)?;
    let paths = doc.vector_paths(sheet)?;
    Ok(analyze_layout(
        &LayoutInput {
            size,
            kind,
            runs: &runs,
            paths: &paths,
        },
        options,
    ))
}

// ---------------------------------------------------------------------------------------------
// Rectangle helpers shared by the sub modules.

pub(crate) fn right(r: &Rect) -> f64 {
    r.origin.x + r.size.width
}

pub(crate) fn bottom(r: &Rect) -> f64 {
    r.origin.y + r.size.height
}

/// Whether the point lies in `r` grown by `margin` on every side.
pub(crate) fn contains(r: &Rect, x: f64, y: f64, margin: f64) -> bool {
    x >= r.origin.x - margin
        && x <= right(r) + margin
        && y >= r.origin.y - margin
        && y <= bottom(r) + margin
}

/// Whether the centre of `inner` lies in `outer`.
pub(crate) fn holds_center(outer: &Rect, inner: &Rect) -> bool {
    let c = inner.center();
    contains(outer, c.x, c.y, 0.0)
}

pub(crate) fn union(a: &Rect, b: &Rect) -> Rect {
    let x0 = a.origin.x.min(b.origin.x);
    let y0 = a.origin.y.min(b.origin.y);
    Rect::new(
        x0,
        y0,
        right(a).max(right(b)) - x0,
        bottom(a).max(bottom(b)) - y0,
    )
}
