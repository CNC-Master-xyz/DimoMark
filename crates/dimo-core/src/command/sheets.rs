//! Sheets: view rotation, unit, scale, kind, zone grid, views, title block and ignored
//! regions (FR-DOC-03, FR-DOC-05, FR-DOC-08, FR-REV-05, M2 decision 1).

use super::{CommandError, Tx};
use crate::id::SheetId;
use crate::patch::Change;
use crate::sheet::{
    IgnoredRegion, Sheet, SheetField, SheetView, TitleBlock, TitleBlockField, ZoneGrid,
};

/// Sets or removes the detected title block (FR-DOC-08).
pub(super) fn set_title_block(
    tx: &mut Tx<'_>,
    sheet: SheetId,
    title_block: Option<&TitleBlock>,
) -> Result<(), CommandError> {
    if let Some(block) = title_block {
        block
            .validate()
            .map_err(CommandError::InvalidSheetSetting)?;
    }
    change_sheet(tx, sheet, |s| s.title_block = title_block.cloned())
}

/// Sets single title block fields; empty text removes a field (FR-DOC-08, MF F4).
pub(super) fn update_title_block(
    tx: &mut Tx<'_>,
    sheet: SheetId,
    values: &[TitleBlockField],
) -> Result<(), CommandError> {
    let current = tx
        .project
        .sheet(sheet)
        .ok_or(CommandError::UnknownSheet(sheet))?;
    let mut block = current.title_block.clone().unwrap_or(TitleBlock {
        region: None,
        fields: Vec::new(),
    });
    for value in values {
        block.set(value);
    }
    block
        .validate()
        .map_err(CommandError::InvalidSheetSetting)?;
    // A sheet without a title block stays without one if no field was set.
    let block = (current.title_block.is_some() || !block.fields.is_empty()).then_some(block);
    change_sheet(tx, sheet, |s| s.title_block = block)
}

/// Adds ignored regions, skipping those already there (FR-REV-05).
pub(super) fn ignore_regions(
    tx: &mut Tx<'_>,
    sheet: SheetId,
    regions: &[IgnoredRegion],
) -> Result<(), CommandError> {
    let current = tx
        .project
        .sheet(sheet)
        .ok_or(CommandError::UnknownSheet(sheet))?;
    let mut list = current.ignored_regions.clone();
    for region in regions {
        region
            .validate()
            .map_err(CommandError::InvalidSheetSetting)?;
        if !list.contains(region) {
            list.push(region.clone());
        }
    }
    if list.len() > Sheet::MAX_IGNORED_REGIONS {
        return Err(CommandError::InvalidSheetSetting(
            "a sheet has at most 10000 ignored regions",
        ));
    }
    change_sheet(tx, sheet, |s| s.ignored_regions = list)
}

/// Removes the ignored regions equal to one of `regions` (FR-REV-05).
pub(super) fn unignore_regions(
    tx: &mut Tx<'_>,
    sheet: SheetId,
    regions: &[IgnoredRegion],
) -> Result<(), CommandError> {
    change_sheet(tx, sheet, |s| {
        s.ignored_regions.retain(|r| !regions.contains(r));
    })
}

/// Sets or removes the zone grid.
pub(super) fn set_zone_grid(
    tx: &mut Tx<'_>,
    sheet: SheetId,
    grid: Option<&ZoneGrid>,
) -> Result<(), CommandError> {
    if let Some(grid) = grid {
        grid.validate().map_err(CommandError::InvalidSheetSetting)?;
    }
    change_sheet(tx, sheet, |s| s.zone_grid = grid.cloned())
}

/// Replaces the view rectangles.
pub(super) fn set_views(
    tx: &mut Tx<'_>,
    sheet: SheetId,
    views: &[SheetView],
) -> Result<(), CommandError> {
    if views.len() > MAX_VIEWS {
        return Err(CommandError::InvalidSheetSetting(
            "a sheet has at most 1000 views",
        ));
    }
    for view in views {
        view.validate().map_err(CommandError::InvalidSheetSetting)?;
    }
    change_sheet(tx, sheet, |s| s.views = views.to_vec())
}

/// Most view rectangles per sheet.
const MAX_VIEWS: usize = 1000;

/// Edits one sheet; records a change only if it differs.
fn change_sheet(
    tx: &mut Tx<'_>,
    id: SheetId,
    edit: impl FnOnce(&mut Sheet),
) -> Result<(), CommandError> {
    let current = tx.project.sheet(id).ok_or(CommandError::UnknownSheet(id))?;
    let before = Box::new(current.clone());
    let mut after = before.clone();
    edit(&mut after);
    if after != before {
        tx.push(Change::SheetChanged { before, after })?;
    }
    Ok(())
}

/// Sets view settings and the kind of a sheet (FR-DOC-03, FR-DOC-05, MF F4). The result is
/// checked: unit `mm` or `in`, both scale parts at least 1.
pub(super) fn update(
    tx: &mut Tx<'_>,
    id: SheetId,
    values: &[SheetField],
) -> Result<(), CommandError> {
    let current = tx.project.sheet(id).ok_or(CommandError::UnknownSheet(id))?;
    let mut next = current.clone();
    for v in values {
        next.set(*v);
    }
    if !next.unit.is_length() {
        return Err(CommandError::InvalidSheetSetting("unit must be mm or in"));
    }
    if !next.scale.is_valid() {
        return Err(CommandError::InvalidSheetSetting(
            "scale parts must be at least 1",
        ));
    }
    change_sheet(tx, id, |s| *s = next)
}
