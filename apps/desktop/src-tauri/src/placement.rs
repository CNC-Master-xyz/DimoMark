//! Place balloons again (FR-BAL-08, spec 08 stage 9).
//!
//! [`replace_balloons`] puts the balloons of the given characteristics at new positions that
//! keep clear of the text and line work of their sheet and of the other balloons. The rules
//! live in [`dimo_detect::replace_balloons`]; this module reads the sheets and applies the
//! result with one `Command::MoveBalloons`, which is one undo step. Leader anchors stay.
//!
//! Only balloons on sheets of the current drawing revision move. A sheet without PDF text (a
//! photo or scan) is read with the source regions of its characteristics as the text.

use dimo_core::{BalloonMove, CharId, Command, Project, SheetId};
use dimo_detect::{SheetContent, replace_balloons as compute_moves};
use dimo_pdf::tiles::TileService;
use tauri::{AppHandle, Manager};

use crate::ipc::{CommandError, blocking, tile_service};
use crate::project::{emit_patched, with_session};
use crate::session::{AppSession, ProjectPatched, RecognitionTarget};
use crate::tiles::TileState;

/// What the placement reads from the open project: a copy of it, and the drawing page of each
/// sheet that has a balloon of `ids`, in the order of the project's sheets.
pub fn plan(
    session: &AppSession,
    ids: &[CharId],
) -> Result<(Project, Vec<(SheetId, RecognitionTarget)>), CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let mut targets = Vec::new();
    let sheets = project
        .current_revision()
        .map(|r| r.sheets.as_slice())
        .unwrap_or_default();
    for sheet in sheets {
        let selected = project
            .balloons
            .iter()
            .any(|b| b.sheet == sheet.id && ids.contains(&b.characteristic));
        if selected {
            targets.push((sheet.id, session.recognition_target(sheet.id)?));
        }
    }
    Ok((project.clone(), targets))
}

/// The moves for the balloons of `ids` on the sheets of `targets`, in the placement order of
/// the project. Reads the text and line work of each sheet; empty if nothing needs to move.
pub fn moves(
    tiles: &TileService,
    project: &Project,
    targets: &[(SheetId, RecognitionTarget)],
    ids: &[CharId],
) -> Result<Vec<BalloonMove>, CommandError> {
    let mut all = Vec::new();
    for (sheet, target) in targets {
        let source = tiles.source(&target.drawing).ok_or_else(|| {
            CommandError::internal(
                crate::ipc::InternalReason::Bug,
                "the drawing of the project is not open",
            )
        })?;
        let size = source.sheet_size(target.page)?;
        let text = source.region_text(target.page, dimo_detect::pipeline::whole_sheet(size))?;
        let paths = source.vector_paths(target.page)?;
        let content = SheetContent::new(size, &text, &paths);
        all.extend(compute_moves(project, *sheet, ids, &content));
    }
    Ok(all)
}

/// Applies `moves` as one undo step. No moves change nothing and add no undo step.
pub fn apply(
    session: &mut AppSession,
    moves: Vec<BalloonMove>,
) -> Result<ProjectPatched, CommandError> {
    let command = if moves.is_empty() {
        Command::Batch {
            commands: Vec::new(),
        }
    } else {
        Command::MoveBalloons { moves }
    };
    session.execute(command)
}

/// Places the balloons of the characteristics `ids` again, clear of text, line work and other
/// balloons, as one undo step (FR-BAL-08). Leaders keep their anchors. Also sent as
/// `project-patched`; the patch is empty if every balloon is where it should be.
#[tauri::command]
#[specta::specta]
pub async fn replace_balloons(
    app: AppHandle,
    ids: Vec<CharId>,
) -> Result<ProjectPatched, CommandError> {
    let tiles = tile_service(&app.state::<TileState>())?;
    let selected = ids.clone();
    let (project, targets) =
        with_session(app.clone(), move |_, session| plan(session, &selected)).await?;
    let found = blocking(move || moves(&tiles, &project, &targets, &ids)).await?;
    with_session(app, move |app, session| {
        Ok(emit_patched(app, apply(session, found)?))
    })
    .await
}
