//! Re-interpretation of characteristics after the tolerance settings changed (T2.8, FR-TOL-01,
//! FR-TOL-08).
//!
//! Changing the project tolerance settings never changes stored limits by itself. The user
//! selects characteristics and asks for a re-interpretation: each requirement text is read again
//! with [`read_callout`] and the current settings, and the new limits and derivations are set
//! with one [`Command`], so the whole action is one undo step.
//!
//! Characteristics whose limits were edited by hand (rule `manual`) are never changed. Only the
//! tolerance fields are set (nominal, unit, deviations, limits, fit, derivation); kind, quantity
//! and the `inspect` flag stay as the user left them (FR-CHR-08: `inspect` is overridable),
//! except for a characteristic that was never interpreted (no derivation), which gets them from
//! the reading like typed text. The stored shorter leg of an angle is read with the text, so an
//! angular general tolerance keeps its row (T2.9a).
//!
//! [`general_tolerance_update`] picks the characteristics a new general tolerance applies to
//! (T3.13, M3 decision 22) and reads exactly those again by the same rules, also as one step.
//!
//! [`general_tolerance_update_proposals`] does the same for the pending proposals of a
//! detection run, when the general tolerance read from the title block is taken over (A.12).
//!
//! [`set_shorter_leg`] changes the shorter leg of one characteristic by the same rules: the
//! text is read again with the new leg, limits edited by hand stay, and the leg is stored in
//! the same command.

use dimo_core::characteristic::{Characteristic, FieldValue};
use dimo_core::derivation::{DerivationHint, DerivationRule, ToleranceDerivation};
use dimo_core::{CharId, Command, Length, Project, ProposalId, Unit};

use dimo_tolerance::Measures;

use crate::interpret::Interpreter;
use crate::read::read_callout;

/// What a re-interpretation would do (T2.8).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reinterpretation {
    /// One `update_fields` per characteristic in a batch, `None` if nothing is read again.
    pub command: Option<Command>,
    /// Characteristics read again (their values may come out unchanged).
    pub reinterpreted: Vec<CharId>,
    /// Characteristics with limits edited by hand, left unchanged.
    pub skipped_manual: Vec<CharId>,
    /// Characteristics whose requirement text is empty or does not parse, left unchanged.
    pub skipped_unreadable: Vec<CharId>,
}

/// The re-interpretation of the characteristics `ids` of `project` with `interpreter` (the
/// tolerance engine with the current project settings). IDs that are not in the project are
/// ignored. Changes nothing: execute the returned command.
pub fn reinterpret(
    project: &Project,
    ids: &[CharId],
    interpreter: &dyn Interpreter,
) -> Reinterpretation {
    let mut out = Reinterpretation::default();
    let mut commands = Vec::new();
    let mut seen = Vec::new();
    for &id in ids {
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let Some(c) = project.characteristic(id) else {
            continue;
        };
        if has_manual_limits(c) {
            out.skipped_manual.push(id);
            continue;
        }
        let Some(values) = tolerance_values(project, c, interpreter, c.shorter_leg) else {
            out.skipped_unreadable.push(id);
            continue;
        };
        out.reinterpreted.push(id);
        commands.push(Command::UpdateFields {
            ids: vec![id],
            values,
        });
    }
    if !commands.is_empty() {
        out.command = Some(Command::Batch { commands });
    }
    out
}

/// The update of existing characteristics after the general tolerance changed (T3.13, M3
/// decision 22), read with `interpreter` (the tolerance engine with the new settings).
///
/// Only characteristics whose tolerance follows the general tolerance are considered: rule
/// "no tolerance defined", a general tolerance (shipped or custom table), or never interpreted
/// (no derivation and no limits) when the reading gives it a general tolerance. Limits entered
/// by hand (rule `manual`, or limits without a derivation), explicit tolerances, fits, drawing
/// and decimal place rules are never touched, and unreadable text is left as it is. Of these,
/// only the characteristics whose stored values the new reading changes are returned in
/// `reinterpreted`, so a thread or a reference dimension that stays without tolerance is not
/// counted. A characteristic is read with all current settings like any re-interpretation, so
/// a drawing or decimal place rule set earlier can apply to it too. `command` sets them through
/// the re-interpretation path as one batch, so the update is one undo step. Changes nothing.
pub fn general_tolerance_update(
    project: &Project,
    interpreter: &dyn Interpreter,
) -> Reinterpretation {
    let mut out = Reinterpretation::default();
    let mut commands = Vec::new();
    for c in project
        .characteristics
        .iter()
        .filter(|c| follows_general(c))
    {
        let Some(values) = tolerance_values(project, c, interpreter, c.shorter_leg) else {
            continue;
        };
        let mut updated = c.clone();
        if updated.set_values(&values).is_err() || updated == *c {
            continue;
        }
        // A characteristic never read is offered only if the reading gives it a general
        // tolerance; without one, reading it is not what the offer is about.
        if c.derivation.is_none() && !updated.derivation.as_ref().is_some_and(is_general) {
            continue;
        }
        out.reinterpreted.push(c.id);
        commands.push(Command::UpdateFields {
            ids: vec![c.id],
            values,
        });
    }
    if !commands.is_empty() {
        out.command = Some(Command::Batch { commands });
    }
    out
}

/// True if the tolerance of `c` comes from the general tolerance or there is none yet
/// (M3 decision 22).
fn follows_general(c: &Characteristic) -> bool {
    match &c.derivation {
        Some(d) => d.rule == DerivationRule::NoToleranceDefined || is_general(d),
        None => !has_manual_limits(c),
    }
}

/// True for a general tolerance from a shipped or a custom table.
fn is_general(d: &ToleranceDerivation) -> bool {
    matches!(
        d.rule,
        DerivationRule::General { .. } | DerivationRule::CustomTable { .. }
    )
}

/// True for limits edited by hand. Limits without any derivation come from a project older than
/// derivations; they were typed, so they count as manual too.
fn has_manual_limits(c: &Characteristic) -> bool {
    match &c.derivation {
        Some(d) => d.rule == DerivationRule::Manual,
        None => c.upper_limit.is_some() || c.lower_limit.is_some(),
    }
}

/// What [`set_shorter_leg`] did with the limits besides storing the leg (T2.9a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegOutcome {
    /// The text was read again with the leg; limits and rule follow it.
    Interpreted,
    /// Limits edited by hand were kept; only the leg is stored.
    ManualKept,
    /// The requirement text is empty or not a callout; only the leg is stored.
    Unreadable,
}

/// The change of the shorter leg of one characteristic (T2.9a).
#[derive(Debug, Clone, PartialEq)]
pub struct LegChange {
    /// One `update_fields` that stores the leg and, when read again, the tolerance fields.
    pub command: Command,
    /// What happened to the limits.
    pub outcome: LegOutcome,
}

/// Sets the shorter leg of characteristic `id` to `leg` (T2.9a), read with `interpreter` (the
/// tolerance engine with the current settings). Like [`reinterpret`]: limits edited by hand are
/// kept, a basic dimension frame found in the PDF stays, kind, quantity and inspect stay as the
/// user left them. `None` if `id` is not in the project. Changes nothing: execute the command.
pub fn set_shorter_leg(
    project: &Project,
    id: CharId,
    leg: Option<Length>,
    interpreter: &dyn Interpreter,
) -> Option<LegChange> {
    let c = project.characteristic(id)?;
    let (mut values, outcome) = if has_manual_limits(c) {
        (Vec::new(), LegOutcome::ManualKept)
    } else {
        match tolerance_values(project, c, interpreter, leg) {
            Some(values) => (values, LegOutcome::Interpreted),
            None => (Vec::new(), LegOutcome::Unreadable),
        }
    };
    values.push(FieldValue::ShorterLeg(leg));
    Some(LegChange {
        command: Command::UpdateFields {
            ids: vec![id],
            values,
        },
        outcome,
    })
}

/// The tolerance fields for the requirement text of `c` read with the shorter leg `leg`, `None`
/// if it does not parse.
fn tolerance_values(
    project: &Project,
    c: &Characteristic,
    interpreter: &dyn Interpreter,
    leg: Option<Length>,
) -> Option<Vec<FieldValue>> {
    reading_values(
        project,
        &c.requirement_text,
        c.derivation.as_ref(),
        sheet_unit(project, c),
        interpreter,
        leg,
    )
}

/// The tolerance fields for `text` read in `unit` with the shorter leg `leg`, `None` if it does
/// not parse. `derivation` is the one stored with the text: a basic dimension frame found in
/// the PDF is remembered there, and without one (never interpreted) kind, quantity and inspect
/// come from the reading too.
fn reading_values(
    project: &Project,
    text: &str,
    derivation: Option<&ToleranceDerivation>,
    unit: Unit,
    interpreter: &dyn Interpreter,
    leg: Option<Length>,
) -> Option<Vec<FieldValue>> {
    if text.trim().is_empty() {
        return None;
    }
    // A basic dimension frame found in the PDF is not in the text; the derivation remembers it.
    let basic = derivation.is_some_and(|d| d.hints.contains(&DerivationHint::BasicDimension));
    let reading = read_callout(
        text,
        basic,
        unit,
        interpreter,
        &Measures::with_shorter_leg(leg).with_thickness(project.settings.tolerance.thickness),
    );
    if reading.parse_error.is_some() {
        return None;
    }
    // A characteristic never interpreted (no derivation, e.g. text typed before T2.6) gets
    // kind, quantity and inspect from the reading too, as typed text would; once read, they are
    // the user's.
    let mut values = Vec::new();
    if derivation.is_none() {
        values.extend([
            FieldValue::Kind(reading.kind),
            FieldValue::Quantity(reading.quantity),
            FieldValue::Inspect(reading.inspect),
        ]);
    }
    values.extend([
        FieldValue::Nominal(reading.nominal.into()),
        FieldValue::Unit(reading.unit),
        FieldValue::UpperDev(reading.upper_dev.into()),
        FieldValue::LowerDev(reading.lower_dev.into()),
        FieldValue::UpperLimit(reading.upper_limit.into()),
        FieldValue::LowerLimit(reading.lower_limit.into()),
        FieldValue::Fit(reading.fit),
        FieldValue::Derivation(reading.derivation),
    ]);
    Some(values)
}

/// The proposals a new general tolerance changes (A.12, ADR 0006).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProposalUpdate {
    /// One `update_proposal` per proposal in a batch, `None` if nothing changes.
    pub command: Option<Command>,
    /// The proposals whose values change.
    pub proposals: Vec<ProposalId>,
}

/// The update of the pending proposals after the general tolerance changed (A.12), read with
/// `interpreter` (the tolerance engine with the new settings), by the rules of
/// [`general_tolerance_update`]: only proposals whose tolerance follows the general tolerance
/// (rule "no tolerance defined" or a general tolerance), never limits a proposal got from its
/// callout, and only where the values change. Rejected proposals stay as the user left them.
/// Kind and the other fields stay. Changes nothing: execute the command.
pub fn general_tolerance_update_proposals(
    project: &Project,
    interpreter: &dyn Interpreter,
) -> ProposalUpdate {
    let mut out = ProposalUpdate::default();
    let mut commands = Vec::new();
    for pending in project.proposals.iter().filter(|p| !p.rejected) {
        let p = &pending.proposal;
        let follows = p
            .derivation
            .as_ref()
            .is_some_and(|d| d.rule == DerivationRule::NoToleranceDefined || is_general(d));
        if !follows {
            continue;
        }
        let unit = project.sheet(p.source.sheet).map_or(Unit::Mm, |s| s.unit);
        let Some(values) = reading_values(
            project,
            &p.requirement_text,
            p.derivation.as_ref(),
            unit,
            interpreter,
            p.shorter_leg,
        ) else {
            continue;
        };
        let mut updated = p.clone();
        if updated.set_values(&values).is_err() || updated == *p {
            continue;
        }
        out.proposals.push(pending.id);
        commands.push(Command::UpdateProposal {
            id: pending.id,
            values,
            source: None,
            placement: None,
        });
    }
    if !commands.is_empty() {
        out.command = Some(Command::Batch { commands });
    }
    out
}

/// Unit of the sheet the characteristic sits on (D-20): its first balloon, else its first
/// source region; mm if neither is known. A shorter leg typed for it is in this unit.
pub fn sheet_unit(project: &Project, c: &Characteristic) -> Unit {
    sheet_of(project, c)
        .and_then(|id| project.sheet(id))
        .map_or(Unit::Mm, |s| s.unit)
}

/// The sheet a characteristic is read on: the sheet of its first balloon, else of its first
/// source region, `None` without either.
pub fn sheet_of(project: &Project, c: &Characteristic) -> Option<dimo_core::SheetId> {
    project
        .balloons_of(c.id)
        .map(|b| b.sheet)
        .next()
        .or_else(|| c.sources.first().map(|s| s.sheet))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpret::ToleranceEngine;
    use dimo_core::Language;
    use dimo_core::command::execute;
    use dimo_core::derivation::ToleranceDerivation;
    use dimo_core::project::{TableClass, ToleranceSettings};
    use dimo_core::{
        Characteristic, CharacteristicKind, DisplayNumber, DrawingRevision, Environment,
        FixedEnvironment, RevisionId, Sha256Hex, Sheet, SheetId, SheetKind, Size, TableRef,
        Timestamp,
    };
    use dimo_tolerance::{TableSet, ToleranceContext, explain};
    use rust_decimal::Decimal;

    fn d(text: &str) -> Option<Decimal> {
        text.parse().ok()
    }

    fn engine(class: Option<&str>) -> ToleranceEngine {
        let settings = ToleranceSettings {
            general: class.map(|class| TableClass {
                table: TableRef {
                    id: "iso-2768-1".into(),
                    version: 1,
                },
                class: class.into(),
            }),
            ..ToleranceSettings::default()
        };
        let tables = TableSet::shipped().unwrap();
        ToleranceEngine::new(ToleranceContext::new(&settings, tables).unwrap())
    }

    /// A project with characteristics read from `texts` with ISO 2768-m.
    fn project(texts: &[&str]) -> (Project, Vec<CharId>, FixedEnvironment) {
        let mut env = FixedEnvironment::new();
        let sheet = SheetId::from_uuid(env.new_uuid());
        let revision = DrawingRevision {
            id: RevisionId::from_uuid(env.new_uuid()),
            label: "A".into(),
            file_name: "part.pdf".into(),
            sha256: Sha256Hex::parse(&"0".repeat(64)).unwrap(),
            source: dimo_core::DrawingSource::Pdf,
            imported_at: Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
            sheets: vec![Sheet::new(
                sheet,
                0,
                Size {
                    width: 842.0,
                    height: 595.0,
                },
                SheetKind::VectorText,
            )],
        };
        let mut project = Project::new(dimo_core::ProjectInfo::default(), revision);
        let m = engine(Some("m"));
        let mut ids = Vec::new();
        for (i, text) in texts.iter().enumerate() {
            let id = CharId::from_uuid(env.new_uuid());
            let mut c =
                Characteristic::manual(id, DisplayNumber::plain(u32::try_from(i + 1).unwrap()));
            let reading = read_callout(text, false, Unit::Mm, &m, &Measures::default());
            c.set_values(&reading.field_values()).unwrap();
            project.characteristics.push(c);
            ids.push(id);
        }
        (project, ids, env)
    }

    fn limits(project: &Project, id: CharId) -> (Option<Decimal>, Option<Decimal>) {
        let c = project.characteristic(id).unwrap();
        (c.upper_limit, c.lower_limit)
    }

    // T2.8 acceptance: changing the general tolerance and re-interpreting updates limits and
    // explanations, as one undo step.
    #[test]
    fn a_new_general_class_changes_limits_and_explanation() {
        let (mut project, ids, mut env) = project(&["50", "Ø20 +0.1 -0", "BREAK EDGES"]);
        assert_eq!(limits(&project, ids[0]), (d("50.3"), d("49.7")));
        let before = project.clone();
        let explained = |p: &Project| {
            let c = p.characteristic(ids[0]).unwrap();
            explain(c.derivation.as_ref().unwrap(), &c.into(), Language::En)
        };
        assert!(
            explained(&project).contains("class m"),
            "{}",
            explained(&project)
        );

        let result = reinterpret(&project, &ids, &engine(Some("f")));
        assert_eq!(result.reinterpreted, [ids[0], ids[1]]);
        assert_eq!(result.skipped_unreadable, [ids[2]]);
        let command = result.command.unwrap();
        let changes = execute(&mut project, &command, &mut env).unwrap();
        assert_eq!(limits(&project, ids[0]), (d("50.15"), d("49.85")));
        assert!(
            explained(&project).contains("class f"),
            "{}",
            explained(&project)
        );
        // The explicit tolerance does not depend on the general class.
        assert_eq!(limits(&project, ids[1]), (d("20.1"), d("20")));
        // One command: undoing its changes restores the project.
        for change in dimo_core::patch::invert(&changes) {
            project.apply_change(&change).unwrap();
        }
        assert_eq!(project, before);
    }

    // Never automatic for characteristics edited by hand.
    #[test]
    fn manual_limits_are_kept() {
        let (mut project, ids, _) = project(&["50", "60"]);
        let c = &mut project.characteristics[0];
        c.upper_limit = d("50.5");
        c.derivation = Some(ToleranceDerivation::manual());
        let result = reinterpret(&project, &[ids[0], ids[1], ids[0]], &engine(None));
        assert_eq!(result.skipped_manual, [ids[0]]);
        assert_eq!(result.reinterpreted, [ids[1]]);
        let Some(Command::Batch { commands }) = result.command else {
            panic!("expected a batch");
        };
        assert_eq!(commands.len(), 1);
    }

    // Without a general tolerance a plain size gets no limits; a later class gives them.
    #[test]
    fn no_tolerance_defined_becomes_general() {
        let (mut project, ids, mut env) = project(&["50"]);
        let none = reinterpret(&project, &ids, &engine(None));
        execute(&mut project, &none.command.unwrap(), &mut env).unwrap();
        let c = project.characteristic(ids[0]).unwrap();
        assert_eq!(limits(&project, ids[0]), (None, None));
        assert_eq!(
            c.derivation.as_ref().map(|d| d.rule.clone()),
            Some(DerivationRule::NoToleranceDefined)
        );
        assert_eq!(c.kind, CharacteristicKind::Linear);
        let again = reinterpret(&project, &ids, &engine(Some("c")));
        execute(&mut project, &again.command.unwrap(), &mut env).unwrap();
        assert_eq!(limits(&project, ids[0]), (d("50.8"), d("49.2")));
    }

    // A.12: a general tolerance taken over after a detection run gives the pending proposals
    // without tolerance their limits; explicit tolerances and rejected proposals stay.
    #[test]
    fn pending_proposals_follow_a_new_general_tolerance() {
        use dimo_core::characteristic::{Origin, SourceRegion, TextSource};
        use dimo_core::geometry::{OrientedBox, Point};
        use dimo_core::proposal::{BalloonPlacement, PendingProposal, Proposal};
        let (mut project, _, mut env) = project(&[]);
        let sheet = project.revisions[0].sheets[0].id;
        let none = engine(None);
        let mut pending = |text: &str, rejected: bool| {
            let at = Point { x: 100.0, y: 100.0 };
            let mut proposal = Proposal::new(
                SourceRegion {
                    sheet,
                    region: OrientedBox {
                        center: at,
                        size: Size {
                            width: 20.0,
                            height: 10.0,
                        },
                        angle: 0.0,
                    },
                    text_source: TextSource::PdfText,
                    raw_text: Some(text.to_owned()),
                },
                Origin::AutoDetect,
                BalloonPlacement {
                    position: at,
                    anchor: at,
                },
            );
            let reading = read_callout(text, false, Unit::Mm, &none, &Measures::default());
            proposal.set_values(&reading.field_values()).unwrap();
            PendingProposal {
                id: ProposalId::from_uuid(env.new_uuid()),
                rejected,
                proposal,
            }
        };
        let plain = pending("50", false);
        let explicit = pending("20 +0.1 -0", false);
        let rejected = pending("60", true);
        project.proposals = vec![plain.clone(), explicit, rejected];
        assert_eq!(plain.proposal.upper_limit, None);

        assert_eq!(
            general_tolerance_update_proposals(&project, &none),
            ProposalUpdate::default(),
            "nothing changes without a general tolerance"
        );
        let update = general_tolerance_update_proposals(&project, &engine(Some("m")));
        assert_eq!(update.proposals, [plain.id]);
        execute(&mut project, &update.command.unwrap(), &mut env).unwrap();
        let p = &project.proposal(plain.id).unwrap().proposal;
        assert_eq!((p.upper_limit, p.lower_limit), (d("50.3"), d("49.7")));
        assert_eq!(project.proposals[2].proposal.upper_limit, None);
    }

    // A characteristic with text but no derivation was never read: it gets kind and inspect.
    #[test]
    fn never_read_characteristics_get_kind_and_inspect() {
        let (mut project, ids, mut env) = project(&["(42)"]);
        let c = &mut project.characteristics[0];
        c.derivation = None;
        c.kind = CharacteristicKind::Other;
        c.inspect = true;
        let result = reinterpret(&project, &ids, &engine(Some("m")));
        execute(&mut project, &result.command.unwrap(), &mut env).unwrap();
        let c = &project.characteristics[0];
        assert_eq!(c.kind, CharacteristicKind::Linear);
        assert!(!c.inspect);
    }

    // Limits stored without a derivation (older projects) were typed: kept.
    #[test]
    fn limits_without_derivation_are_kept() {
        let (mut project, ids, _) = project(&["50"]);
        project.characteristics[0].derivation = None;
        let result = reinterpret(&project, &ids, &engine(Some("f")));
        assert_eq!(result.skipped_manual, [ids[0]]);
        assert_eq!(result.command, None);
    }

    // T2.9a regression: re-interpretation reads the stored shorter leg, so an angle keeps its
    // angular general tolerance and the leg stays stored.
    #[test]
    fn reinterpret_keeps_the_shorter_leg() {
        use dimo_core::Length;
        let (mut project, ids, mut env) = project(&["30°", "45°"]);
        let leg = Length {
            value: "40".parse().unwrap(),
            unit: Unit::Mm,
        };
        let m = engine(Some("m"));
        let reading = read_callout(
            "30°",
            false,
            Unit::Mm,
            &m,
            &Measures::with_shorter_leg(Some(leg)),
        );
        project.characteristics[0]
            .set_values(&reading.field_values())
            .unwrap();
        assert_eq!(limits(&project, ids[0]), (d("30.5"), d("29.5")));
        assert_eq!(limits(&project, ids[1]), (None, None));

        // Class c gives ±1° for a leg over 10 up to 50 mm.
        let result = reinterpret(&project, &ids, &engine(Some("c")));
        assert_eq!(result.reinterpreted, ids);
        execute(&mut project, &result.command.unwrap(), &mut env).unwrap();
        let c = project.characteristic(ids[0]).unwrap();
        assert_eq!(limits(&project, ids[0]), (d("31"), d("29")));
        assert_eq!(c.shorter_leg, Some(leg));
        assert!(matches!(
            c.derivation.as_ref().map(|d| &d.rule),
            Some(DerivationRule::General { .. })
        ));
        // Without a leg the angle still gets no limits.
        assert_eq!(limits(&project, ids[1]), (None, None));
        assert_eq!(project.characteristic(ids[1]).unwrap().shorter_leg, None);
    }

    // FR-TOL-05: re-interpretation reads the workpiece thickness of the project, which
    // selects the part of a table by thickness (thermal cutting).
    #[test]
    fn reinterpret_uses_the_workpiece_thickness() {
        use dimo_core::Length;
        let (mut project, ids, mut env) = project(&["500"]);
        let settings = ToleranceSettings {
            general: Some(TableClass {
                table: TableRef {
                    id: "iso-9013".into(),
                    version: 1,
                },
                class: "1".into(),
            }),
            ..ToleranceSettings::default()
        };
        let tables = TableSet::shipped().unwrap();
        if tables.get("iso-9013").is_none() {
            // A draft table is not part of a release build (D-43).
            return;
        }
        let cutting = ToleranceEngine::new(ToleranceContext::new(&settings, tables).unwrap());

        // Unknown thickness: no limits.
        let result = reinterpret(&project, &ids, &cutting);
        execute(&mut project, &result.command.unwrap(), &mut env).unwrap();
        assert_eq!(limits(&project, ids[0]), (None, None));

        project.settings.tolerance.thickness = Some(Length {
            value: "12".parse().unwrap(),
            unit: Unit::Mm,
        });
        let result = general_tolerance_update(&project, &cutting);
        assert_eq!(result.reinterpreted, ids);
        execute(&mut project, &result.command.unwrap(), &mut env).unwrap();
        assert_eq!(limits(&project, ids[0]), (d("501"), d("499")));
    }

    // T2.9a: setting the leg reads the text again with it, in one command with the leg.
    #[test]
    fn set_shorter_leg_reads_again_and_stores_the_leg() {
        let (mut project, ids, mut env) = project(&["30°"]);
        project.characteristics[0].inspect = false;
        let leg = Length {
            value: "8".parse().unwrap(),
            unit: Unit::Mm,
        };
        let change = set_shorter_leg(&project, ids[0], Some(leg), &engine(Some("m"))).unwrap();
        assert_eq!(change.outcome, LegOutcome::Interpreted);
        execute(&mut project, &change.command, &mut env).unwrap();
        let c = project.characteristic(ids[0]).unwrap();
        assert_eq!(limits(&project, ids[0]), (d("31"), d("29")));
        assert_eq!(c.shorter_leg, Some(leg));
        // Inspect stays as the user left it.
        assert!(!c.inspect);
        // Removing the leg removes the limits again.
        let change = set_shorter_leg(&project, ids[0], None, &engine(Some("m"))).unwrap();
        execute(&mut project, &change.command, &mut env).unwrap();
        assert_eq!(limits(&project, ids[0]), (None, None));
        assert_eq!(project.characteristic(ids[0]).unwrap().shorter_leg, None);
        let unknown = CharId::from_uuid(env.new_uuid());
        assert_eq!(
            set_shorter_leg(&project, unknown, None, &engine(None)),
            None
        );
    }

    // T2.9a: hand entered limits and unreadable text keep their values; only the leg is stored.
    #[test]
    fn set_shorter_leg_keeps_manual_limits_and_unreadable_text() {
        let (mut project, ids, mut env) = project(&["30°", "SEE NOTE"]);
        let c = &mut project.characteristics[0];
        c.upper_limit = d("30.2");
        c.lower_limit = d("29.9");
        c.derivation = Some(ToleranceDerivation::manual());
        let leg = Some(Length {
            value: "40".parse().unwrap(),
            unit: Unit::Mm,
        });
        for (id, outcome) in [
            (ids[0], LegOutcome::ManualKept),
            (ids[1], LegOutcome::Unreadable),
        ] {
            let before = project.characteristic(id).unwrap().clone();
            let change = set_shorter_leg(&project, id, leg, &engine(Some("m"))).unwrap();
            assert_eq!(change.outcome, outcome);
            execute(&mut project, &change.command, &mut env).unwrap();
            let after = project.characteristic(id).unwrap();
            assert_eq!(after.shorter_leg, leg);
            assert_eq!(
                (after.upper_limit, after.lower_limit, &after.derivation),
                (before.upper_limit, before.lower_limit, &before.derivation)
            );
        }
    }

    // T2.9a: a basic dimension frame found in the PDF survives a new leg.
    #[test]
    fn set_shorter_leg_keeps_the_basic_frame() {
        let (mut project, ids, mut env) = project(&["30°"]);
        let mut derivation = ToleranceDerivation::new(DerivationRule::NoToleranceDefined);
        derivation.hints.push(DerivationHint::BasicDimension);
        project.characteristics[0].derivation = Some(derivation);
        let leg = Some(Length {
            value: "40".parse().unwrap(),
            unit: Unit::Mm,
        });
        let change = set_shorter_leg(&project, ids[0], leg, &engine(Some("m"))).unwrap();
        execute(&mut project, &change.command, &mut env).unwrap();
        let c = project.characteristic(ids[0]).unwrap();
        assert_eq!(limits(&project, ids[0]), (None, None));
        assert!(
            c.derivation
                .as_ref()
                .is_some_and(|d| d.hints.contains(&DerivationHint::BasicDimension))
        );
    }

    // T3.13, M3 decision 22: a new general tolerance updates characteristics without tolerance
    // or with a general tolerance; explicit, fit, manual, unreadable and unchanged ones stay.
    #[test]
    fn general_tolerance_update_selects_by_rule() {
        let none = engine(None);
        let texts = [
            "50",
            "Ø20 +0.1 -0",
            "Ø8 H7",
            "SEE NOTE",
            "M8",
            "(42)",
            "60",
            "70",
        ];
        let (mut project, ids, mut env) = project(&texts);
        // "50" without general tolerance: rule no_tolerance_defined, no limits.
        let reading = read_callout("50", false, Unit::Mm, &none, &Measures::default());
        project.characteristics[0]
            .set_values(&reading.field_values())
            .unwrap();
        // "60" has limits entered by hand.
        let c = &mut project.characteristics[6];
        c.upper_limit = d("60.5");
        c.derivation = Some(ToleranceDerivation::manual());
        // "70" was typed before T2.6: no derivation, no limits.
        let c = &mut project.characteristics[7];
        c.derivation = None;
        c.upper_limit = None;
        c.lower_limit = None;
        c.nominal = None;
        let before = project.clone();

        // ISO 2768-m read them; class f changes the plain size only.
        let update = general_tolerance_update(&project, &engine(Some("f")));
        assert_eq!(update.reinterpreted, [ids[0], ids[7]]);
        assert_eq!(update.skipped_manual, []);
        assert_eq!(update.skipped_unreadable, []);
        let changes = execute(&mut project, &update.command.unwrap(), &mut env).unwrap();
        assert_eq!(limits(&project, ids[0]), (d("50.15"), d("49.85")));
        assert_eq!(limits(&project, ids[7]), (d("70.15"), d("69.85")));
        for (i, id) in ids.iter().enumerate().skip(1).take(6) {
            assert_eq!(
                project.characteristic(*id),
                before.characteristic(*id),
                "{}",
                texts[i]
            );
        }
        // One command: undoing its changes restores the project.
        for change in dimo_core::patch::invert(&changes) {
            project.apply_change(&change).unwrap();
        }
        assert_eq!(project, before);
    }

    // T3.13: a general tolerance that no longer applies is updated too; afterwards nothing is
    // left to change.
    #[test]
    fn general_tolerance_update_removes_a_general_tolerance() {
        let none = engine(None);
        let (mut project, ids, mut env) = project(&["50", "M8"]);
        let update = general_tolerance_update(&project, &none);
        assert_eq!(update.reinterpreted, [ids[0]]);
        execute(&mut project, &update.command.unwrap(), &mut env).unwrap();
        assert_eq!(limits(&project, ids[0]), (None, None));
        // Nothing left to change: no command.
        // A characteristic never read gets no tolerance without a general one: not offered.
        let c = &mut project.characteristics[1];
        c.derivation = None;
        let skipped = general_tolerance_update(&project, &none);
        assert_eq!(skipped.reinterpreted, []);
        let again = general_tolerance_update(&project, &none);
        assert_eq!(again, Reinterpretation::default());
    }

    // FR-CHR-08: the inspect flag the user set on a reference dimension stays.
    #[test]
    fn inspect_stays_as_the_user_left_it() {
        let (mut project, ids, mut env) = project(&["(42)"]);
        project.characteristics[0].inspect = true;
        let result = reinterpret(&project, &ids, &engine(Some("m")));
        execute(&mut project, &result.command.unwrap(), &mut env).unwrap();
        assert!(project.characteristics[0].inspect);
    }
}
