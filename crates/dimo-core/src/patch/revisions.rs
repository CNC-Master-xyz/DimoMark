//! Appliers for drawing revisions: sheets, revision sources and labels, issued reports,
//! inserting and removing revisions and the current revision (FR-RVC-01).

use super::{ChangeError, ensure};
use crate::id::RevisionId;
use crate::project::Project;
use crate::report::IssuedReport;
use crate::sheet::{DrawingRevision, Sheet};
use crate::source::DrawingSource;

impl Project {
    pub(super) fn insert_revision(
        &mut self,
        index: usize,
        revision: &DrawingRevision,
    ) -> Result<(), ChangeError> {
        ensure(index <= self.revisions.len(), "insert index out of range")?;
        ensure(self.revision(revision.id).is_none(), "revision ID exists")?;
        let mut ids: Vec<_> = revision.sheets.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        ensure(
            ids.len() == revision.sheets.len() && ids.iter().all(|id| self.sheet(*id).is_none()),
            "sheet ID exists",
        )?;
        self.revisions.insert(index, revision.clone());
        Ok(())
    }

    pub(super) fn remove_revision(
        &mut self,
        index: usize,
        revision: &DrawingRevision,
    ) -> Result<(), ChangeError> {
        ensure(
            self.revisions.get(index) == Some(revision),
            "removed revision differs",
        )?;
        ensure(
            revision.id != self.current_revision,
            "the current revision cannot be removed",
        )?;
        let on_it = |sheet| revision.sheets.iter().any(|s| s.id == sheet);
        ensure(
            !self.balloons.iter().any(|b| on_it(b.sheet)),
            "revision still has balloons",
        )?;
        ensure(
            !self
                .proposals
                .iter()
                .any(|p| on_it(p.proposal.source.sheet)),
            "revision still has proposals",
        )?;
        self.revisions.remove(index);
        Ok(())
    }

    pub(super) fn change_current_revision(
        &mut self,
        before: RevisionId,
        after: RevisionId,
    ) -> Result<(), ChangeError> {
        ensure(
            self.current_revision == before,
            "current revision differs from before",
        )?;
        ensure(self.revision(after).is_some(), "unknown revision")?;
        self.current_revision = after;
        Ok(())
    }

    pub(super) fn change_sheet(
        &mut self,
        before: &Sheet,
        after: &Sheet,
    ) -> Result<(), ChangeError> {
        ensure(before.id == after.id, "sheet ID changed")?;
        let slot = self
            .revisions
            .iter_mut()
            .flat_map(|r| &mut r.sheets)
            .find(|s| s.id == before.id)
            .ok_or(ChangeError("unknown sheet"))?;
        ensure(*slot == *before, "sheet differs from before")?;
        *slot = after.clone();
        Ok(())
    }

    pub(super) fn change_revision_label(
        &mut self,
        revision: RevisionId,
        before: &str,
        after: &str,
    ) -> Result<(), ChangeError> {
        let slot = self
            .revisions
            .iter_mut()
            .find(|r| r.id == revision)
            .ok_or(ChangeError("unknown revision"))?;
        ensure(slot.label == before, "revision label differs from before")?;
        after.clone_into(&mut slot.label);
        Ok(())
    }

    pub(super) fn change_revision_source(
        &mut self,
        revision: RevisionId,
        before: &DrawingSource,
        after: &DrawingSource,
    ) -> Result<(), ChangeError> {
        let slot = self
            .revisions
            .iter_mut()
            .find(|r| r.id == revision)
            .ok_or(ChangeError("unknown revision"))?;
        ensure(
            slot.source == *before,
            "revision source differs from before",
        )?;
        slot.source.clone_from(after);
        Ok(())
    }

    pub(super) fn insert_issued_report(
        &mut self,
        index: usize,
        report: &IssuedReport,
    ) -> Result<(), ChangeError> {
        ensure(
            index <= self.issued_reports.len(),
            "insert index out of range",
        )?;
        self.issued_reports.insert(index, report.clone());
        Ok(())
    }

    pub(super) fn remove_issued_report(
        &mut self,
        index: usize,
        report: &IssuedReport,
    ) -> Result<(), ChangeError> {
        ensure(
            self.issued_reports.get(index) == Some(report),
            "removed issued report differs",
        )?;
        self.issued_reports.remove(index);
        Ok(())
    }
}
