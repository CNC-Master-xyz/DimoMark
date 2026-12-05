//! Pending proposals: store, edit, accept, reject and discard (ADR 0006, FR-REV-01, FR-REV-04,
//! FR-REV-06, data model `PROJECT ||--o{ PROPOSAL`).
//!
//! These handlers change `Project::proposals` only. Accepting hands the proposals to
//! `characteristics::accept`, which adds new characteristics; no handler here changes an
//! existing characteristic.

use std::collections::{BTreeMap, BTreeSet};

use super::{CommandError, Tx, finite, index_u32};
use crate::characteristic::{FieldValue, SourceRegion};
use crate::env::Environment;
use crate::id::{CharId, ProposalId};
use crate::patch::Change;
use crate::project::Project;
use crate::proposal::{
    BalloonPlacement, LinkKind, LinkTarget, PendingProposal, Proposal, ProposalLink,
};

/// Distinct IDs in first seen order, all checked to exist.
fn known(project: &Project, ids: &[ProposalId]) -> Result<Vec<ProposalId>, CommandError> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for &id in ids {
        if project.proposal(id).is_none() {
            return Err(CommandError::UnknownProposal(id));
        }
        if seen.insert(id) {
            out.push(id);
        }
    }
    Ok(out)
}

/// Checks a proposal against the project: its own rules, an existing sheet, and links that
/// name an existing characteristic or one of `proposals` (the pending IDs, including those the
/// same command adds) other than `own`.
fn check(
    project: &Project,
    proposal: &Proposal,
    own: ProposalId,
    proposals: &BTreeSet<ProposalId>,
) -> Result<(), CommandError> {
    proposal.validate().map_err(CommandError::InvalidProposal)?;
    let sheet = proposal.source.sheet;
    if project.sheet(sheet).is_none() {
        return Err(CommandError::UnknownSheet(sheet));
    }
    for link in [proposal.parent, proposal.flag_note].into_iter().flatten() {
        match link {
            LinkTarget::Characteristic { id } => {
                if project.characteristic(id).is_none() {
                    return Err(CommandError::UnknownCharacteristic(id));
                }
            }
            LinkTarget::Proposal { id } => {
                if id == own || !proposals.contains(&id) {
                    return Err(CommandError::InvalidLink(
                        "a proposal link names another pending proposal",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Stores proposals as pending, with new IDs, at the end of the list.
pub(super) fn add(
    tx: &mut Tx<'_>,
    proposals: &[Proposal],
    links: &[ProposalLink],
    env: &mut dyn Environment,
) -> Result<(), CommandError> {
    let mut pending: Vec<PendingProposal> = proposals
        .iter()
        .map(|proposal| PendingProposal {
            id: ProposalId::from_uuid(env.new_uuid()),
            rejected: false,
            proposal: proposal.clone(),
        })
        .collect();
    for link in links {
        let position = |index: u32| usize::try_from(index).ok().filter(|i| *i < pending.len());
        let (Some(from), Some(to)) = (position(link.from), position(link.to)) else {
            return Err(CommandError::InvalidLink(
                "a link names a position outside the command",
            ));
        };
        if from == to {
            return Err(CommandError::InvalidLink(
                "a proposal cannot link to itself",
            ));
        }
        let target = Some(LinkTarget::Proposal { id: pending[to].id });
        match link.kind {
            LinkKind::Parent => pending[from].proposal.parent = target,
            LinkKind::FlagNote => pending[from].proposal.flag_note = target,
        }
    }
    let mut ids: BTreeSet<ProposalId> = tx.project.proposals.iter().map(|p| p.id).collect();
    ids.extend(pending.iter().map(|p| p.id));
    for item in &pending {
        check(tx.project, &item.proposal, item.id, &ids)?;
    }
    for item in pending {
        tx.push(Change::ProposalInserted {
            index: index_u32(tx.project.proposals.len()),
            proposal: Box::new(item),
        })?;
    }
    Ok(())
}

/// True if a decimal field is equal in value but written with other digits (`8` and `8.0`),
/// which `==` does not see. The typed digits are kept, so such an edit is a change.
fn digits_differ(a: &Proposal, b: &Proposal) -> bool {
    let digits = |p: &Proposal| {
        [
            p.nominal,
            p.upper_dev,
            p.lower_dev,
            p.upper_limit,
            p.lower_limit,
        ]
        .map(|d| d.map(|d| d.scale()))
    };
    digits(a) != digits(b)
}

/// Edits one pending proposal: field values, source region, balloon placement.
pub(super) fn update(
    tx: &mut Tx<'_>,
    id: ProposalId,
    values: &[FieldValue],
    source: Option<&SourceRegion>,
    placement: Option<BalloonPlacement>,
) -> Result<(), CommandError> {
    let current = tx
        .project
        .proposal(id)
        .ok_or(CommandError::UnknownProposal(id))?;
    let before = Box::new(current.clone());
    let mut after = before.clone();
    after.proposal.set_values(values)?;
    if let Some(source) = source {
        after.proposal.source = source.clone();
    }
    if let Some(placement) = placement {
        if !finite(placement.position) || !finite(placement.anchor) {
            return Err(CommandError::InvalidGeometry("balloon position or anchor"));
        }
        after.proposal.placement = placement;
    }
    let ids: BTreeSet<ProposalId> = tx.project.proposals.iter().map(|p| p.id).collect();
    check(tx.project, &after.proposal, id, &ids)?;
    if after != before || digits_differ(&before.proposal, &after.proposal) {
        tx.push(Change::ProposalChanged { before, after })?;
    }
    Ok(())
}

/// Removes the pending proposal `id` from the list and returns it.
fn take(tx: &mut Tx<'_>, id: ProposalId) -> Result<PendingProposal, CommandError> {
    let index = tx
        .project
        .proposals
        .iter()
        .position(|p| p.id == id)
        .ok_or(CommandError::UnknownProposal(id))?;
    let proposal = tx.project.proposals[index].clone();
    tx.push(Change::ProposalRemoved {
        index: index_u32(index),
        proposal: Box::new(proposal.clone()),
    })?;
    Ok(proposal)
}

/// Accepts pending proposals: removes them from the list and adds their characteristics.
pub(super) fn accept_pending(
    tx: &mut Tx<'_>,
    ids: &[ProposalId],
    insert_after: Option<CharId>,
    env: &mut dyn Environment,
) -> Result<(), CommandError> {
    let mut taken = Vec::new();
    for id in known(tx.project, ids)? {
        taken.push(take(tx, id)?);
    }
    let items: Vec<(Option<ProposalId>, &Proposal)> =
        taken.iter().map(|p| (Some(p.id), &p.proposal)).collect();
    super::characteristics::accept(tx, &items, insert_after, env)
}

/// Sets or clears the rejected mark.
pub(super) fn set_rejected(
    tx: &mut Tx<'_>,
    ids: &[ProposalId],
    rejected: bool,
) -> Result<(), CommandError> {
    for id in known(tx.project, ids)? {
        edit(tx, id, |p| p.rejected = rejected)?;
    }
    Ok(())
}

/// Removes pending proposals; links of other pending proposals to them are cleared first.
pub(super) fn discard(tx: &mut Tx<'_>, ids: &[ProposalId]) -> Result<(), CommandError> {
    for id in known(tx.project, ids)? {
        clear_links(tx, LinkTarget::Proposal { id })?;
        take(tx, id)?;
    }
    Ok(())
}

/// Edits one pending proposal; records a change only if it differs.
fn edit(
    tx: &mut Tx<'_>,
    id: ProposalId,
    edit: impl FnOnce(&mut PendingProposal),
) -> Result<(), CommandError> {
    let Some(current) = tx.project.proposal(id) else {
        return Ok(());
    };
    let before = Box::new(current.clone());
    let mut after = before.clone();
    edit(&mut after);
    if after != before {
        tx.push(Change::ProposalChanged { before, after })?;
    }
    Ok(())
}

/// IDs of the pending proposals with a link to `target`.
fn linked_to(project: &Project, matches: impl Fn(LinkTarget) -> bool) -> Vec<ProposalId> {
    project
        .proposals
        .iter()
        .filter(|p| {
            [p.proposal.parent, p.proposal.flag_note]
                .into_iter()
                .flatten()
                .any(&matches)
        })
        .map(|p| p.id)
        .collect()
}

/// Clears every link of a pending proposal to `target`, which is about to go away.
pub(super) fn clear_links(tx: &mut Tx<'_>, target: LinkTarget) -> Result<(), CommandError> {
    for id in linked_to(tx.project, |link| link == target) {
        edit(tx, id, |p| {
            p.proposal.parent = p.proposal.parent.filter(|l| *l != target);
            p.proposal.flag_note = p.proposal.flag_note.filter(|l| *l != target);
        })?;
    }
    Ok(())
}

/// Pending proposals that point at an accepted proposal now point at its characteristic.
pub(super) fn retarget(
    tx: &mut Tx<'_>,
    accepted: &BTreeMap<ProposalId, CharId>,
) -> Result<(), CommandError> {
    let map = |link: Option<LinkTarget>| match link {
        Some(LinkTarget::Proposal { id }) => match accepted.get(&id) {
            Some(char_id) => Some(LinkTarget::Characteristic { id: *char_id }),
            None => link,
        },
        other => other,
    };
    let stale = linked_to(
        tx.project,
        |link| matches!(link, LinkTarget::Proposal { id } if accepted.contains_key(&id)),
    );
    for id in stale {
        edit(tx, id, |p| {
            p.proposal.parent = map(p.proposal.parent);
            p.proposal.flag_note = map(p.proposal.flag_note);
        })?;
    }
    Ok(())
}
