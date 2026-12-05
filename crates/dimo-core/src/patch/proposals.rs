//! Appliers for pending proposals (data model `PROJECT ||--o{ PROPOSAL`, ADR 0006).

use super::{ChangeError, ensure};
use crate::project::Project;
use crate::proposal::PendingProposal;

impl Project {
    pub(super) fn insert_proposal(
        &mut self,
        index: usize,
        proposal: &PendingProposal,
    ) -> Result<(), ChangeError> {
        ensure(index <= self.proposals.len(), "insert index out of range")?;
        ensure(self.proposal(proposal.id).is_none(), "proposal ID exists")?;
        ensure(
            self.sheet(proposal.proposal.source.sheet).is_some(),
            "proposal on an unknown sheet",
        )?;
        self.proposals.insert(index, proposal.clone());
        Ok(())
    }

    pub(super) fn remove_proposal(
        &mut self,
        index: usize,
        proposal: &PendingProposal,
    ) -> Result<(), ChangeError> {
        ensure(
            self.proposals.get(index) == Some(proposal),
            "removed proposal differs",
        )?;
        self.proposals.remove(index);
        Ok(())
    }

    pub(super) fn change_proposal(
        &mut self,
        before: &PendingProposal,
        after: &PendingProposal,
    ) -> Result<(), ChangeError> {
        ensure(before.id == after.id, "proposal ID changed")?;
        ensure(
            self.sheet(after.proposal.source.sheet).is_some(),
            "proposal on an unknown sheet",
        )?;
        let slot = self
            .proposals
            .iter_mut()
            .find(|p| p.id == before.id)
            .ok_or(ChangeError("unknown proposal"))?;
        ensure(*slot == *before, "proposal differs from before")?;
        *slot = after.clone();
        Ok(())
    }
}
