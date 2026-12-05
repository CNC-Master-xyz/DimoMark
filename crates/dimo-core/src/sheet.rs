//! Drawing revisions and their sheets (data model 07, FR-DOC-03, FR-DOC-05, FR-DOC-07,
//! FR-DOC-08, FR-REV-05).

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::characteristic::Unit;
use crate::confidence::Permille;
use crate::env::Timestamp;
use crate::geometry::{OrientedBox, Rect, Size};
pub use crate::hash::{Sha256Error, Sha256Hex};
use crate::id::{RevisionId, SheetId};
use crate::source::DrawingSource;

/// How the text of a sheet is stored, which decides the recognition path (FR-DOC-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SheetKind {
    /// PDF text objects cover the dimension text.
    VectorText,
    /// Text was exported as curves.
    VectorOutlined,
    /// Scanned or image only.
    Raster,
}

/// Clockwise rotation used to view a sheet, in 90 degree steps (FR-DOC-05).
///
/// Only the view rotates. Stored geometry stays in unrotated sheet space (rule 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Rotation {
    /// Not rotated.
    #[default]
    Deg0,
    /// 90 degrees clockwise.
    Deg90,
    /// 180 degrees.
    Deg180,
    /// 270 degrees clockwise (90 counterclockwise).
    Deg270,
}

impl Rotation {
    /// The angle in degrees, clockwise.
    pub fn degrees(self) -> u32 {
        match self {
            Self::Deg0 => 0,
            Self::Deg90 => 90,
            Self::Deg180 => 180,
            Self::Deg270 => 270,
        }
    }

    /// The rotation after `steps` more quarter turns clockwise; negative steps turn
    /// counterclockwise. Any number of steps wraps around.
    #[must_use]
    pub fn turned(self, steps: i32) -> Self {
        let quarter = i64::from(self.degrees() / 90) + i64::from(steps);
        match quarter.rem_euclid(4) {
            0 => Self::Deg0,
            1 => Self::Deg90,
            2 => Self::Deg180,
            _ => Self::Deg270,
        }
    }
}

/// Drawing scale as printed in the title block, e.g. `1:2` (FR-DOC-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Scale {
    /// Length on the drawing. At least 1.
    pub drawing: u32,
    /// Corresponding length on the part. At least 1.
    pub actual: u32,
}

impl Scale {
    /// Full size, `1:1`.
    pub const FULL: Self = Self {
        drawing: 1,
        actual: 1,
    };

    /// True if both parts are at least 1.
    pub fn is_valid(self) -> bool {
        self.drawing > 0 && self.actual > 0
    }
}

impl Default for Scale {
    fn default() -> Self {
        Self::FULL
    }
}

impl fmt::Display for Scale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.drawing, self.actual)
    }
}

/// A field of the title block (FR-DOC-08, spec 08 stage 3).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TitleBlockKey {
    /// Part or drawing number.
    PartNumber,
    /// Part name or title.
    PartName,
    /// Revision label.
    Revision,
    /// Material.
    Material,
    /// General tolerance as printed, such as `ISO 2768-mK`.
    GeneralTolerance,
    /// Units as printed, such as `mm`.
    Units,
    /// Projection method. From the projection symbol the text is `first_angle` or
    /// `third_angle`; from printed words it is those words.
    Projection,
    /// Drawing scale as printed, such as `1:2`.
    Scale,
    /// Default surface texture as printed.
    SurfaceTexture,
}

/// One field read from the title block (FR-DOC-08).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct TitleBlockField {
    /// Which field.
    pub key: TitleBlockKey,
    /// The value as read, trimmed, not empty.
    pub text: String,
    /// Where on the sheet the value was read; `null` if typed by the user.
    pub region: Option<Rect>,
    /// Confidence of the reading (FR-REC-10); `null` if typed by the user.
    pub confidence: Option<Permille>,
}

/// The title block of a sheet as detected by layout analysis: its region and the fields read
/// from it (FR-DOC-08, spec 08 stage 3).
///
/// This is what the drawing says, kept next to the sheet. It never changes project settings by
/// itself: the app offers the values (general tolerance, unit, part number, revision) and the
/// user applies them with the commands for those settings (FR-REV-06).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct TitleBlock {
    /// The region of the title block in sheet space; `null` if only fields are known. Dimension
    /// detection leaves this region out.
    pub region: Option<Rect>,
    /// The fields, sorted by key, at most one per key.
    pub fields: Vec<TitleBlockField>,
}

impl TitleBlock {
    /// The field with this key.
    pub fn field(&self, key: TitleBlockKey) -> Option<&TitleBlockField> {
        self.fields.iter().find(|f| f.key == key)
    }

    /// Sets one field, keeping the order by key. Empty or blank text removes the field.
    pub fn set(&mut self, field: &TitleBlockField) {
        let text = field.text.trim();
        let slot = self.fields.binary_search_by_key(&field.key, |f| f.key);
        match (slot, text.is_empty()) {
            (Ok(index), true) => {
                self.fields.remove(index);
            }
            (Err(_), true) => {}
            (slot, false) => {
                let field = TitleBlockField {
                    text: text.to_owned(),
                    ..field.clone()
                };
                match slot {
                    Ok(index) => self.fields[index] = field,
                    Err(index) => self.fields.insert(index, field),
                }
            }
        }
    }

    /// Checks the region, the field order and the texts. Returns what is wrong.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.region.is_some_and(|r| !r.is_valid()) {
            return Err("the title block region needs a finite position and a positive size");
        }
        if !self.fields.windows(2).all(|w| w[0].key < w[1].key) {
            return Err("title block fields must be sorted by key, one per key");
        }
        for field in &self.fields {
            if field.text.is_empty() || field.text.trim() != field.text || field.text.len() > 1024 {
                return Err("title block texts must be trimmed, not empty, at most 1024 bytes");
            }
            if field.region.is_some_and(|r| !r.is_valid()) {
                return Err(
                    "a title block field region needs a finite position and a positive size",
                );
            }
        }
        Ok(())
    }
}

/// A piece of drawing text the user marked as "not a requirement" in the coverage view
/// (FR-REV-05, spec 08 stage 10). The coverage view no longer highlights text inside the region.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct IgnoredRegion {
    /// The region in sheet space.
    pub region: OrientedBox,
    /// The text that was in the region when the user ignored it, for the audit log and for
    /// showing what was ignored. May be empty. At most 4096 bytes.
    pub text: String,
}

impl IgnoredRegion {
    /// Checks the region and the text length.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.region.is_valid() {
            return Err("an ignored region needs a finite position and a positive size");
        }
        if self.text.len() > 4096 {
            return Err("the text of an ignored region is at most 4096 bytes");
        }
        Ok(())
    }
}

/// One view setting of a sheet, used by
/// [`Command::UpdateSheet`](crate::command::Command::UpdateSheet) (FR-DOC-05, MF F4). The two
/// scale parts are separate fields, so typing both fast keeps both.
///
/// Serialized as `{ "field": "unit", "value": "in" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "field", content = "value", rename_all = "snake_case")]
pub enum SheetField {
    /// View rotation.
    Rotation(Rotation),
    /// Quarter turns added to the view rotation, clockwise when positive. Applied to the sheet
    /// as it is then, so quick turns add up (MF D.6).
    RotateBy(i32),
    /// Length unit, `mm` or `in`.
    Unit(Unit),
    /// Length on the drawing of the scale, at least 1.
    ScaleDrawing(u32),
    /// Corresponding length on the part of the scale, at least 1.
    ScaleActual(u32),
    /// How the text is stored, as found by sheet classification (FR-DOC-03).
    Kind(SheetKind),
}

/// One sheet (PDF page) of a drawing revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Sheet {
    /// Stable ID.
    pub id: SheetId,
    /// Zero based page index in the PDF.
    pub index: u32,
    /// Size in PDF user units, unrotated.
    pub size: Size,
    /// View rotation.
    pub rotation: Rotation,
    /// How the text is stored.
    pub kind: SheetKind,
    /// Resolution of raster sheets in pixels per inch at the sheet size. For an image drawing
    /// (R.19) it is the resolution DimoMark keeps after reducing the image to at most 300 dpi,
    /// set when the drawing is imported and by every image edit (R.20); not the resolution the
    /// file states.
    pub raster_dpi: Option<u32>,
    /// Length unit of the dimensions on this sheet, `mm` or `in`. Default `mm` (D-20: never
    /// inferred from the sheet size).
    pub unit: Unit,
    /// Drawing scale.
    pub scale: Scale,
    /// Zone grid of the drawing frame, defined by hand in M2 (M2 decision 1, D-21).
    pub zone_grid: Option<ZoneGrid>,
    /// Views drawn by hand, in the order the user drew them (M2 decision 1).
    pub views: Vec<SheetView>,
    /// The title block as detected, with the fields read from it (FR-DOC-08); `null` before
    /// layout analysis ran or if it found none.
    pub title_block: Option<TitleBlock>,
    /// Drawing text the user marked as ignored in the coverage view (FR-REV-05), in the order
    /// it was ignored. No two entries are equal.
    pub ignored_regions: Vec<IgnoredRegion>,
}

impl Sheet {
    /// Most ignored regions per sheet.
    pub const MAX_IGNORED_REGIONS: usize = 10_000;

    /// Sets one view setting. Unit and scale are not checked here.
    pub fn set(&mut self, value: SheetField) {
        match value {
            SheetField::Rotation(v) => self.rotation = v,
            SheetField::RotateBy(steps) => self.rotation = self.rotation.turned(steps),
            SheetField::Unit(v) => self.unit = v,
            SheetField::ScaleDrawing(v) => self.scale.drawing = v,
            SheetField::ScaleActual(v) => self.scale.actual = v,
            SheetField::Kind(v) => self.kind = v,
        }
    }

    /// A sheet with default view settings: not rotated, unit mm, scale 1:1, no zones, no views.
    pub fn new(id: SheetId, index: u32, size: Size, kind: SheetKind) -> Self {
        Self {
            id,
            index,
            size,
            rotation: Rotation::Deg0,
            kind,
            raster_dpi: None,
            unit: Unit::Mm,
            scale: Scale::FULL,
            zone_grid: None,
            views: Vec::new(),
            title_block: None,
            ignored_regions: Vec::new(),
        }
    }
}

/// The zone grid of a drawing frame: equal columns and rows inside the frame rectangle, with
/// the labels printed on the frame (D-21 "sheet, then zone").
///
/// Labels are listed left to right and top to bottom as they appear on the sheet, so grids
/// numbered from the right or lettered from the bottom are stored as printed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ZoneGrid {
    /// Inner frame rectangle the zones divide, in sheet space.
    pub frame: Rect,
    /// Column labels, left to right, e.g. `1` to `8`. One per column, at least one.
    pub column_labels: Vec<String>,
    /// Row labels, top to bottom, e.g. `A` to `F`. One per row, at least one.
    pub row_labels: Vec<String>,
}

impl ZoneGrid {
    /// Most columns or rows a grid may have.
    pub const MAX_DIVISIONS: usize = 100;

    /// Number of columns.
    pub fn columns(&self) -> usize {
        self.column_labels.len()
    }

    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.row_labels.len()
    }

    /// Checks the frame and the labels: 1 to 100 columns and rows, labels not empty and unique
    /// per axis.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.frame.is_valid() {
            return Err("zone frame needs a finite position and a positive size");
        }
        for labels in [&self.column_labels, &self.row_labels] {
            if labels.is_empty() || labels.len() > Self::MAX_DIVISIONS {
                return Err("a zone grid has 1 to 100 columns and rows");
            }
            if labels.iter().any(|l| l.trim().is_empty() || l.len() > 16) {
                return Err("zone labels must not be empty or longer than 16 bytes");
            }
            let mut sorted: Vec<&String> = labels.iter().collect();
            sorted.sort();
            sorted.dedup();
            if sorted.len() != labels.len() {
                return Err("zone labels must be unique per axis");
            }
        }
        Ok(())
    }
}

/// A view of the drawing, drawn by hand as a rectangle (M2 decision 1, FR-BAL-04 "per view").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct SheetView {
    /// Name as printed, e.g. `A-A` or `Detail B`. Empty if none.
    pub label: String,
    /// Rectangle around the view, in sheet space.
    pub rect: Rect,
}

impl SheetView {
    /// Checks the rectangle.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.rect.is_valid() {
            return Err("view rectangle needs a finite position and a positive size");
        }
        if self.label.len() > 256 {
            return Err("view labels are at most 256 bytes");
        }
        Ok(())
    }
}

/// One imported drawing file (data model `DrawingRevision`, FR-DOC-07, FR-RVC-01).
///
/// A project keeps every revision it ever had, oldest first; one of them is the current
/// revision ([`Project::current_revision`](crate::project::Project::current_revision)). Sheets
/// belong to exactly one revision and sheet IDs are unique in the project, so a balloon or a
/// source region names its revision through its sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct DrawingRevision {
    /// Stable ID.
    pub id: RevisionId,
    /// Revision label from the title block or the user, e.g. `B`. Empty if unknown.
    pub label: String,
    /// File name at import, without directories.
    pub file_name: String,
    /// SHA-256 of the imported file, which is stored unchanged as
    /// `drawings/<sha256>.<extension>` ([`DrawingRevision::stored_name`]).
    pub sha256: Sha256Hex,
    /// What kind of file it is and, for images, how it becomes a sheet (MF F1, ADR 0010).
    pub source: DrawingSource,
    /// When the file was imported.
    pub imported_at: Timestamp,
    /// Sheets in page order.
    pub sheets: Vec<Sheet>,
}

impl DrawingRevision {
    /// File name of the stored drawing inside the `drawings` folder of the project:
    /// `<sha256>.<extension>`, the extension from the source (`pdf`, `jpg`, `png`, `tiff`).
    pub fn stored_name(&self) -> String {
        format!("{}.{}", self.sha256, self.source.extension())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_and_scale_serialize_readably() {
        assert_eq!(
            serde_json::to_string(&Rotation::Deg90).unwrap(),
            "\"deg90\""
        );
        assert_eq!(
            Scale {
                drawing: 1,
                actual: 2
            }
            .to_string(),
            "1:2"
        );
    }
}
