//! What a detection run read from the title block, offered to the project (A.12, FR-DOC-08,
//! ADR 0006).
//!
//! Layout analysis reads the title block fields and the general tolerance statement of every
//! sheet ([`SheetLayout`]). Nothing of it changes the project by itself. After a run the app
//! offers it, and only an explicit take over turns it into one undoable [`Command`]
//! ([`take_over_command`]):
//!
//! - the title block of each sheet ([`detected_title_block`]: region and fields as read) is
//!   stored on the sheet with `SetTitleBlock`. That is what the drawing says, kept next to the
//!   sheet; the material, the revision and the scale as printed have their place only there;
//! - the settings the user ticks ([`TakeOver`]): the part number and the part name go to the
//!   part data (`UpdateProjectInfo`), the general tolerance to the tolerance settings
//!   (`UpdateToleranceSettings`), resolved against the tables of this build
//!   (`dimo_tolerance::resolve_general`);
//! - with a new general tolerance the pending proposals that follow it are read again
//!   ([`crate::general_tolerance_update_proposals`]), so the limits in the review queue fit
//!   the settings. Characteristics are not touched: the app offers their update afterwards
//!   (M3 decision 22).
//!
//! The printed unit is not offered: the proposals of the run were read in the unit of the
//! sheet, and a change of it would make them wrong (D-20).

use dimo_core::command::Command;
use dimo_core::confidence::Permille;
use dimo_core::id::SheetId;
use dimo_core::project::{Project, ProjectInfoField, ToleranceField};
use dimo_core::sheet::{TitleBlock, TitleBlockField, TitleBlockKey};
use dimo_tolerance::{TableSet, designation_of, resolve_general};
use serde::{Deserialize, Serialize};

use crate::interpret::ToleranceEngine;
use crate::layout::{SheetLayout, TitleFieldKind};
use crate::reinterpret::general_tolerance_update_proposals;

/// Longest text a title block field keeps, in bytes (`TitleBlock::validate`).
const MAX_FIELD_BYTES: usize = 1024;

/// The title block a detection run read on one sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct DetectedTitleBlock {
    /// The sheet.
    pub sheet: SheetId,
    /// Region and fields as read.
    pub title_block: TitleBlock,
}

/// A setting a detection run can take over from the title block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TakeOver {
    /// The part number into the part data.
    PartNumber,
    /// The title into the part name of the part data.
    PartName,
    /// The general tolerance statement into the tolerance settings.
    GeneralTolerance,
}

/// One setting the app offers to take over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct OfferedSetting {
    /// Which setting.
    pub setting: TakeOver,
    /// The text read on the drawing.
    pub text: String,
    /// What the project has now, as text; empty if nothing.
    pub current: String,
    /// False if the text cannot be used: a general tolerance that is no designation this
    /// build understands, or whose table this build does not ship. Shown, not taken over.
    pub available: bool,
}

fn key_of(kind: TitleFieldKind) -> TitleBlockKey {
    match kind {
        TitleFieldKind::PartNumber => TitleBlockKey::PartNumber,
        TitleFieldKind::Revision => TitleBlockKey::Revision,
        TitleFieldKind::Material => TitleBlockKey::Material,
        TitleFieldKind::GeneralTolerance => TitleBlockKey::GeneralTolerance,
        TitleFieldKind::Units => TitleBlockKey::Units,
        TitleFieldKind::Projection => TitleBlockKey::Projection,
        TitleFieldKind::Scale => TitleBlockKey::Scale,
        TitleFieldKind::Title => TitleBlockKey::PartName,
        TitleFieldKind::SurfaceFinish => TitleBlockKey::SurfaceTexture,
    }
}

/// `text` on one line, spaces collapsed, cut to [`MAX_FIELD_BYTES`] at a character boundary.
fn clean(text: &str) -> String {
    let mut out = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.len() > MAX_FIELD_BYTES {
        let mut end = MAX_FIELD_BYTES;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.truncate(out.trim_end().len());
    }
    out
}

/// The title block of `layout` as the project stores it: the region of the title block, its
/// fields and the statements found outside it, one field per key (the title block first),
/// sorted by key. `None` if nothing was read.
pub fn detected_title_block(layout: &SheetLayout) -> Option<TitleBlock> {
    let mut block = TitleBlock {
        region: layout
            .title_block
            .as_ref()
            .map(|b| b.region)
            .filter(dimo_core::Rect::is_valid),
        fields: Vec::new(),
    };
    for field in layout.fields() {
        let key = key_of(field.kind);
        let text = clean(&field.text);
        if text.is_empty() || block.field(key).is_some() {
            continue;
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to 0..=1000 first"
        )]
        let confidence =
            Permille::saturating((field.confidence * 1000.0).round().clamp(0.0, 1000.0) as u16);
        block.set(&TitleBlockField {
            key,
            text,
            region: Some(field.region).filter(dimo_core::Rect::is_valid),
            confidence: Some(confidence),
        });
    }
    (block.region.is_some() || !block.fields.is_empty()).then_some(block)
}

/// The blocks of `blocks` on sheets of the current drawing revision of `project`. A block of
/// another project or of an older revision (an offer that went stale while the dialog was
/// open) offers nothing and is never taken over.
fn of_current_revision<'a>(
    project: &Project,
    blocks: &'a [DetectedTitleBlock],
) -> Vec<&'a DetectedTitleBlock> {
    let Some(revision) = project.current_revision() else {
        return Vec::new();
    };
    blocks
        .iter()
        .filter(|b| revision.sheets.iter().any(|s| s.id == b.sheet))
        .collect()
}

/// The text of field `key` on the first sheet of `blocks` that has it.
fn first_text<'a>(blocks: &[&'a DetectedTitleBlock], key: TitleBlockKey) -> Option<&'a str> {
    blocks
        .iter()
        .find_map(|b| b.title_block.field(key))
        .map(|f| f.text.as_str())
}

/// The settings `blocks` offer for `project`: each field read on the first sheet that has it,
/// if the project holds something else. The general tolerance is resolved against `tables`.
/// Blocks of sheets outside the current drawing revision are left out.
pub fn offered_settings(
    project: &Project,
    blocks: &[DetectedTitleBlock],
    tables: &TableSet,
) -> Vec<OfferedSetting> {
    let blocks = of_current_revision(project, blocks);
    let blocks = blocks.as_slice();
    let mut out = Vec::new();
    let info = &project.info;
    for (setting, key, current) in [
        (
            TakeOver::PartNumber,
            TitleBlockKey::PartNumber,
            &info.part_number,
        ),
        (TakeOver::PartName, TitleBlockKey::PartName, &info.part_name),
    ] {
        if let Some(text) = first_text(blocks, key)
            && text != current.trim()
        {
            out.push(OfferedSetting {
                setting,
                text: text.to_owned(),
                current: current.trim().to_owned(),
                available: true,
            });
        }
    }
    if let Some(text) = first_text(blocks, TitleBlockKey::GeneralTolerance) {
        let tolerance = &project.settings.tolerance;
        let resolved = resolve_general(text, tables);
        let available = resolved.general.is_some() || resolved.general_geometric.is_some();
        let general = resolved.general.as_ref().or(tolerance.general.as_ref());
        let geometric = resolved
            .general_geometric
            .as_ref()
            .or(tolerance.general_geometric.as_ref());
        let changes = general != tolerance.general.as_ref()
            || geometric != tolerance.general_geometric.as_ref();
        if changes || !available {
            out.push(OfferedSetting {
                setting: TakeOver::GeneralTolerance,
                text: text.to_owned(),
                current: designation_of(
                    tolerance.general.as_ref(),
                    tolerance.general_geometric.as_ref(),
                )
                .text,
                available,
            });
        }
    }
    out
}

/// The command that takes over what `blocks` hold, as one undo step: the title block of each
/// sheet of the project whose stored one differs, and the settings of `chosen` that
/// [`offered_settings`] offers as available. With a new general tolerance the pending
/// proposals that follow it are read again with the settings after the change and the
/// project's custom tables `custom`. Blocks of sheets outside the current drawing revision are
/// left out. `None` if nothing would change.
pub fn take_over_command<'a>(
    project: &Project,
    blocks: &[DetectedTitleBlock],
    chosen: &[TakeOver],
    tables: &TableSet,
    custom: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<Command> {
    let mut commands = Vec::new();
    for block in of_current_revision(project, blocks) {
        let Some(sheet) = project.sheet(block.sheet) else {
            continue;
        };
        if sheet.title_block.as_ref() != Some(&block.title_block) {
            commands.push(Command::SetTitleBlock {
                sheet: block.sheet,
                title_block: Some(Box::new(block.title_block.clone())),
            });
        }
    }
    let offered = offered_settings(project, blocks, tables);
    let take = |setting: TakeOver| {
        chosen
            .contains(&setting)
            .then(|| offered.iter().find(|o| o.setting == setting && o.available))
            .flatten()
    };
    let mut info = Vec::new();
    if let Some(o) = take(TakeOver::PartNumber) {
        info.push(ProjectInfoField::PartNumber(o.text.clone()));
    }
    if let Some(o) = take(TakeOver::PartName) {
        info.push(ProjectInfoField::PartName(o.text.clone()));
    }
    if !info.is_empty() {
        commands.push(Command::UpdateProjectInfo { values: info });
    }
    if let Some(o) = take(TakeOver::GeneralTolerance) {
        let resolved = resolve_general(&o.text, tables);
        let mut values = Vec::new();
        if resolved.general.is_some() {
            values.push(ToleranceField::General(resolved.general));
        }
        if resolved.general_geometric.is_some() {
            values.push(ToleranceField::GeneralGeometric(resolved.general_geometric));
        }
        let mut after = project.clone();
        for value in &values {
            after.settings.tolerance.set(value);
        }
        commands.push(Command::UpdateToleranceSettings { values });
        match ToleranceEngine::of_project(&after.settings.tolerance, custom) {
            Ok(engine) => {
                if let Some(update) = general_tolerance_update_proposals(&after, &engine).command {
                    commands.push(update);
                }
            }
            // The settings stay; the proposals keep what they were read with.
            Err(error) => tracing::warn!("proposals not read again: {error}"),
        }
    }
    (!commands.is_empty()).then_some(Command::Batch { commands })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{
        TitleBlock as LayoutBlock, TitleBlockField as LayoutField, TitleFieldValue,
    };
    use dimo_core::characteristic::{Origin, SourceRegion, TextSource, Unit};
    use dimo_core::command::execute;
    use dimo_core::geometry::{OrientedBox, Point, Rect, Size};
    use dimo_core::proposal::{BalloonPlacement, PendingProposal, Proposal};
    use dimo_core::sheet::{Sheet, SheetKind};
    use dimo_core::{
        DrawingRevision, Environment, FixedEnvironment, ProjectInfo, ProposalId, RevisionId,
        Sha256Hex, Timestamp,
    };
    use dimo_tolerance::Measures;

    fn field(kind: TitleFieldKind, text: &str, y: f64) -> LayoutField {
        LayoutField {
            kind,
            text: text.to_owned(),
            value: TitleFieldValue::Text,
            region: Rect::new(600.0, y, 100.0, 10.0),
            confidence: 0.8,
        }
    }

    fn layout() -> SheetLayout {
        SheetLayout {
            kind: SheetKind::VectorText,
            frame: None,
            zone_grid: None,
            title_block: Some(LayoutBlock {
                region: Rect::new(580.0, 480.0, 250.0, 100.0),
                confidence: 0.9,
                fields: vec![
                    field(TitleFieldKind::Material, "EN AW-6082\n T6", 490.0),
                    field(TitleFieldKind::PartNumber, "P-100", 500.0),
                    field(TitleFieldKind::Title, "Bracket", 510.0),
                ],
            }),
            loose_fields: vec![
                field(TitleFieldKind::GeneralTolerance, "ISO 2768-m", 300.0),
                field(TitleFieldKind::PartNumber, "OTHER", 320.0),
            ],
            tables: Vec::new(),
            views: Vec::new(),
        }
    }

    fn project() -> (Project, FixedEnvironment) {
        let mut env = FixedEnvironment::new();
        let sheet = Sheet::new(
            dimo_core::SheetId::from_uuid(env.new_uuid()),
            0,
            Size {
                width: 842.0,
                height: 595.0,
            },
            SheetKind::VectorText,
        );
        let revision = DrawingRevision {
            id: RevisionId::from_uuid(env.new_uuid()),
            label: "A".into(),
            file_name: "part.pdf".into(),
            sha256: Sha256Hex::parse(&"0".repeat(64)).unwrap(),
            source: dimo_core::DrawingSource::Pdf,
            imported_at: Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
            sheets: vec![sheet],
        };
        (Project::new(ProjectInfo::default(), revision), env)
    }

    fn pending(project: &mut Project, env: &mut FixedEnvironment, text: &str) -> ProposalId {
        let sheet = project.revisions[0].sheets[0].id;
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
        let none = ToleranceEngine::of_project(&project.settings.tolerance, []).unwrap();
        let reading = crate::read::read_callout(text, false, Unit::Mm, &none, &Measures::default());
        proposal.set_values(&reading.field_values()).unwrap();
        let id = ProposalId::from_uuid(env.new_uuid());
        project.proposals.push(PendingProposal {
            id,
            rejected: false,
            proposal,
        });
        id
    }

    #[test]
    fn the_title_block_keeps_one_field_per_key_on_one_line() {
        let block = detected_title_block(&layout()).unwrap();
        assert!(block.validate().is_ok());
        let keys: Vec<TitleBlockKey> = block.fields.iter().map(|f| f.key).collect();
        assert_eq!(
            keys,
            [
                TitleBlockKey::PartNumber,
                TitleBlockKey::PartName,
                TitleBlockKey::Material,
                TitleBlockKey::GeneralTolerance
            ]
        );
        assert_eq!(
            block.field(TitleBlockKey::PartNumber).unwrap().text,
            "P-100"
        );
        assert_eq!(
            block.field(TitleBlockKey::Material).unwrap().text,
            "EN AW-6082 T6"
        );
        assert_eq!(
            block.field(TitleBlockKey::Material).unwrap().confidence,
            Permille::new(800)
        );
        let empty = SheetLayout {
            title_block: None,
            loose_fields: Vec::new(),
            ..layout()
        };
        assert_eq!(detected_title_block(&empty), None);
    }

    // ADR 0006: the offer lists what differs; taking it over is one undo step that stores the
    // title block, the chosen part data and the general tolerance, and reads the proposals
    // again so they get the general limits.
    #[test]
    fn take_over_is_one_undoable_step() {
        let (mut project, mut env) = project();
        let proposal = pending(&mut project, &mut env, "50");
        let tables = TableSet::shipped().unwrap();
        let blocks = vec![DetectedTitleBlock {
            sheet: project.revisions[0].sheets[0].id,
            title_block: detected_title_block(&layout()).unwrap(),
        }];
        let offered = offered_settings(&project, &blocks, &tables);
        let settings: Vec<TakeOver> = offered.iter().map(|o| o.setting).collect();
        assert_eq!(
            settings,
            [
                TakeOver::PartNumber,
                TakeOver::PartName,
                TakeOver::GeneralTolerance
            ]
        );
        assert!(offered.iter().all(|o| o.available && o.current.is_empty()));

        let before = project.clone();
        let command = take_over_command(
            &project,
            &blocks,
            &[TakeOver::PartNumber, TakeOver::GeneralTolerance],
            &tables,
            [],
        )
        .unwrap();
        let changes = execute(&mut project, &command, &mut env).unwrap();
        assert_eq!(project.info.part_number, "P-100");
        assert_eq!(project.info.part_name, "", "not chosen");
        assert_eq!(
            project
                .settings
                .tolerance
                .general
                .as_ref()
                .map(|c| c.class.as_str()),
            Some("m")
        );
        assert_eq!(
            project.revisions[0].sheets[0].title_block,
            Some(blocks[0].title_block.clone())
        );
        let p = &project.proposal(proposal).unwrap().proposal;
        assert_eq!(
            (p.upper_limit, p.lower_limit),
            ("50.3".parse().ok(), "49.7".parse().ok())
        );
        // Offered again: only the part name is left.
        let left: Vec<TakeOver> = offered_settings(&project, &blocks, &tables)
            .iter()
            .map(|o| o.setting)
            .collect();
        assert_eq!(left, [TakeOver::PartName]);
        assert_eq!(take_over_command(&project, &blocks, &[], &tables, []), None);

        for change in dimo_core::patch::invert(&changes) {
            project.apply_change(&change).unwrap();
        }
        assert_eq!(project, before);
    }

    // A statement this build cannot resolve is shown, never taken over.
    #[test]
    fn an_unknown_general_tolerance_is_not_taken_over() {
        let (project, _) = project();
        let mut l = layout();
        l.loose_fields[0].text = "SEE NOTE 4".into();
        let blocks = vec![DetectedTitleBlock {
            sheet: project.revisions[0].sheets[0].id,
            title_block: detected_title_block(&l).unwrap(),
        }];
        let tables = TableSet::shipped().unwrap();
        let offered = offered_settings(&project, &blocks, &tables);
        let general = offered
            .iter()
            .find(|o| o.setting == TakeOver::GeneralTolerance)
            .unwrap();
        assert!(!general.available);
        let Some(Command::Batch { commands }) = take_over_command(
            &project,
            &blocks,
            &[TakeOver::GeneralTolerance],
            &tables,
            [],
        ) else {
            panic!("the title block is still stored");
        };
        assert!(matches!(
            commands.as_slice(),
            [Command::SetTitleBlock { .. }]
        ));
    }

    // A stale offer: a block of a sheet the current revision does not have (another project,
    // an older revision) offers nothing and changes nothing.
    #[test]
    fn a_block_of_another_sheet_is_never_taken_over() {
        let (project, mut env) = project();
        let blocks = vec![DetectedTitleBlock {
            sheet: SheetId::from_uuid(env.new_uuid()),
            title_block: detected_title_block(&layout()).unwrap(),
        }];
        let tables = TableSet::shipped().unwrap();
        assert_eq!(offered_settings(&project, &blocks, &tables), []);
        let all = [
            TakeOver::PartNumber,
            TakeOver::PartName,
            TakeOver::GeneralTolerance,
        ];
        assert_eq!(
            take_over_command(&project, &blocks, &all, &tables, []),
            None
        );
    }
}
