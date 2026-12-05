//! Drawing revisions: add, make current, remove (FR-RVC-01).
//!
//! A project keeps all its revisions. Sheets belong to one revision, and balloons, source
//! regions and proposals name sheets, so nothing here has to move them: the revision import
//! (FR-RVC-03) sends [`Command::AddRevision`](super::Command::AddRevision) in a batch with the
//! commands that put the carried over characteristics on the new sheets.

use std::collections::BTreeSet;

use super::{CommandError, Tx, index_u32};
use crate::id::RevisionId;
use crate::patch::Change;
use crate::sheet::DrawingRevision;

/// Adds a revision at the end of the list and optionally makes it current.
pub(super) fn add(
    tx: &mut Tx<'_>,
    revision: &DrawingRevision,
    make_current: bool,
) -> Result<(), CommandError> {
    if tx.project.revision(revision.id).is_some() {
        return Err(CommandError::InvalidRevision("the revision ID is in use"));
    }
    if revision.sheets.is_empty() {
        return Err(CommandError::InvalidRevision(
            "a revision has at least one sheet",
        ));
    }
    let mut ids = BTreeSet::new();
    for (position, sheet) in revision.sheets.iter().enumerate() {
        if !ids.insert(sheet.id) || tx.project.sheet(sheet.id).is_some() {
            return Err(CommandError::InvalidRevision("a sheet ID is in use"));
        }
        if sheet.index != index_u32(position) {
            return Err(CommandError::InvalidRevision(
                "sheets are numbered from 0 in order",
            ));
        }
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !positive(sheet.size.width) || !positive(sheet.size.height) {
            return Err(CommandError::InvalidRevision(
                "sheet sizes must be finite and positive",
            ));
        }
    }
    if revision.label.trim() != revision.label {
        return Err(CommandError::InvalidRevision("the label must be trimmed"));
    }
    tx.push(Change::RevisionInserted {
        index: index_u32(tx.project.revisions.len()),
        revision: Box::new(revision.clone()),
    })?;
    if make_current {
        set_current(tx, revision.id)?;
    }
    Ok(())
}

/// Makes `revision` the current one. No change if it is already.
pub(super) fn set_current(tx: &mut Tx<'_>, revision: RevisionId) -> Result<(), CommandError> {
    if tx.project.revision(revision).is_none() {
        return Err(CommandError::UnknownRevision(revision));
    }
    if tx.project.current_revision != revision {
        tx.push(Change::CurrentRevisionChanged {
            before: tx.project.current_revision,
            after: revision,
        })?;
    }
    Ok(())
}

/// Removes a revision nothing refers to.
pub(super) fn remove(tx: &mut Tx<'_>, id: RevisionId) -> Result<(), CommandError> {
    let project = &*tx.project;
    let index = project
        .revisions
        .iter()
        .position(|r| r.id == id)
        .ok_or(CommandError::UnknownRevision(id))?;
    let revision = &project.revisions[index];
    let on_it = |sheet| revision.sheets.iter().any(|s| s.id == sheet);
    let in_use = project.current_revision == id
        || project.balloons.iter().any(|b| on_it(b.sheet))
        || project
            .characteristics
            .iter()
            .flat_map(|c| &c.sources)
            .any(|s| on_it(s.sheet))
        || project
            .proposals
            .iter()
            .any(|p| on_it(p.proposal.source.sheet))
        || project.issued_reports.iter().any(|r| r.revision == id);
    if in_use {
        return Err(CommandError::RevisionInUse(id));
    }
    let revision = Box::new(revision.clone());
    tx.push(Change::RevisionRemoved {
        index: index_u32(index),
        revision,
    })
}
