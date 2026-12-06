//! Review queue and coverage view of the Review tab (A.10, FR-REV-01 to FR-REV-07, spec 08
//! stage 10, ADR 0006).
//!
//! The logic lives in the crates: the queue, the backlog and the batch steps in
//! `dimo_core::review`, the coverage of a sheet in `dimo_detect::coverage`. This module reads
//! the PDF text, keeps it per drawing page ([`TextCache`]), and wraps the queries as commands.
//!
//! Single review steps are document commands the frontend sends through `execute`
//! (`accept_pending`, `update_proposal`, `set_proposals_rejected`, `set_status`,
//! `ignore_regions`, `unignore_regions`), each one undo step. Batch steps whose proposals Rust
//! picks from the project go through [`review_batch`].
//!
//! [`fill_review`] fills the queue for development runs and tests (`DIMO_DEV_SCRIPT` step
//! `fill_review`) until automatic detection exists in the app: it reads the truth regions of
//! the demo drawing with box select and stores the results as pending proposals.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use dimo_core::review::{ReviewBatch, ReviewBatchSizes, batch_command, batch_sizes};
use dimo_core::truth::TruthFile;
use dimo_core::{
    Command, Confidence, ConfidenceField, FieldConfidence, Language, Origin, Permille, Project,
    Proposal, ReviewBacklog, ReviewFilter, ReviewItem, ReviewQueue, Sha256Hex, SheetId,
};
use dimo_detect::{SheetCoverage, SheetText, read_sheet_text, sheet_coverage};
use dimo_pdf::tiles::TileService;
use dimo_tolerance::ExplainValues;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::ipc::{CommandError, InternalReason, RejectReason, tile_service};
use crate::project::{emit_patched, with_session};
use crate::session::{AppSession, ProjectPatched};
use crate::tiles::TileState;

/// The text of drawing pages for the coverage view, read once per page: the text layer of a
/// drawing never changes, only what covers it does. Holds the pages of the last drawing asked
/// for.
#[derive(Debug, Default)]
pub struct TextCache {
    pages: Mutex<HashMap<(Sha256Hex, usize), Arc<SheetText>>>,
}

impl TextCache {
    /// The text of `page` of the drawing `drawing`, read on the first call. A drawing without
    /// a PDF text layer (photo, scan) has none.
    pub fn sheet_text(
        &self,
        tiles: &TileService,
        drawing: &Sha256Hex,
        page: usize,
    ) -> Result<Arc<SheetText>, CommandError> {
        let key = (*drawing, page);
        if let Some(text) = self
            .pages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
        {
            return Ok(Arc::clone(text));
        }
        let text = Arc::new(match tiles.document(drawing) {
            Some(doc) => read_sheet_text(&doc, page)?,
            None => SheetText::default(),
        });
        let mut pages = self.pages.lock().unwrap_or_else(PoisonError::into_inner);
        // Only the pages of one drawing are kept: the cache does not grow with every drawing
        // opened in a session.
        pages.retain(|(d, _), _| d == drawing);
        pages.insert(key, Arc::clone(&text));
        Ok(text)
    }
}

/// Uncovered text runs of one sheet, for the badge on its sheet tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct CoverageCount {
    /// The sheet.
    pub sheet: SheetId,
    /// Whether the sheet has a text layer.
    pub has_text: bool,
    /// Text runs that nothing covers.
    pub uncovered: u32,
}

/// The drawing and the pages of the current sheets, or of `sheet` alone.
fn pages_of(
    session: &AppSession,
    sheet: Option<SheetId>,
) -> Result<(Sha256Hex, Vec<(SheetId, usize)>), CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let drawing = session.drawing_key().ok_or(CommandError::NoProject)?;
    let sheets: Vec<(SheetId, usize)> = project
        .current_revision()
        .map(|r| r.sheets.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|s| sheet.is_none_or(|id| id == s.id))
        .map(|s| (s.id, usize::try_from(s.index).unwrap_or(usize::MAX)))
        .collect();
    if let Some(id) = sheet
        && sheets.is_empty()
    {
        return Err(CommandError::Rejected {
            reason: RejectReason::UnknownSheet,
            message: format!("sheet {id} is not a sheet of the current drawing"),
        });
    }
    Ok((drawing, sheets))
}

/// The coverage of `sheet` in `project` (FR-REV-05), reading the page text through `cache`.
pub fn coverage(
    tiles: &TileService,
    cache: &TextCache,
    project: &Project,
    drawing: &Sha256Hex,
    sheet: SheetId,
    page: usize,
) -> Result<SheetCoverage, CommandError> {
    let text = cache.sheet_text(tiles, drawing, page)?;
    Ok(sheet_coverage(project, sheet, &text))
}

/// The explanation of the limits of a queue entry in `language` (FR-TOL-08); `null` without a
/// derivation.
pub fn explanation(
    project: &Project,
    item: ReviewItem,
    language: Language,
) -> Result<Option<String>, CommandError> {
    let (derivation, values) = match item {
        ReviewItem::Characteristic { id } => {
            let c = project
                .characteristic(id)
                .ok_or(dimo_core::CommandError::UnknownCharacteristic(id))?;
            (c.derivation.clone(), ExplainValues::from(c))
        }
        ReviewItem::Proposal { id } => {
            let p = &project
                .proposal(id)
                .ok_or(dimo_core::CommandError::UnknownProposal(id))?
                .proposal;
            (
                p.derivation.clone(),
                ExplainValues {
                    nominal: p.nominal,
                    unit: p.unit,
                    upper_dev: p.upper_dev,
                    lower_dev: p.lower_dev,
                    upper_limit: p.upper_limit,
                    lower_limit: p.lower_limit,
                    shorter_leg: p.shorter_leg,
                },
            )
        }
    };
    Ok(derivation.map(|d| dimo_tolerance::explain(&d, &values, language)))
}

/// Runs a batch step of the queue as one undo step; a step that changes nothing runs as an
/// empty batch, which the project ignores.
pub fn run_batch(
    session: &mut AppSession,
    batch: ReviewBatch,
) -> Result<ProjectPatched, CommandError> {
    let project = session.project().ok_or(CommandError::NoProject)?;
    let command = batch_command(project, batch).unwrap_or(Command::Batch {
        commands: Vec::new(),
    });
    session.execute(command)
}

/// The review queue of the open project for `filter`: pending proposals and characteristics
/// not verified yet, lowest confidence first (FR-REV-01, FR-REV-02).
#[tauri::command]
#[specta::specta]
pub async fn review_queue(
    app: AppHandle,
    filter: ReviewFilter,
) -> Result<ReviewQueue, CommandError> {
    with_session(app, move |_, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        Ok(dimo_core::review_queue(project, &filter))
    })
    .await
}

/// What is left to review before export (FR-REV-07): unverified characteristics and pending
/// proposals.
#[tauri::command]
#[specta::specta]
pub async fn review_backlog(app: AppHandle) -> Result<ReviewBacklog, CommandError> {
    with_session(app, move |_, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        Ok(dimo_core::review_backlog(project))
    })
    .await
}

/// How many proposals each batch step would act on, for the buttons of the Review tab: accept
/// at or above `threshold` and discard rejected on `sheet` (`null` for all), reject on
/// `reject_sheet`.
#[tauri::command]
#[specta::specta]
pub async fn review_batch_sizes(
    app: AppHandle,
    threshold: Permille,
    sheet: Option<SheetId>,
    reject_sheet: Option<SheetId>,
) -> Result<ReviewBatchSizes, CommandError> {
    with_session(app, move |_, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        Ok(batch_sizes(project, threshold, sheet, reject_sheet))
    })
    .await
}

/// The explanation of the limits of queue entry `item` in `language` (FR-TOL-08), for the
/// review card; `null` without a derivation.
#[tauri::command]
#[specta::specta]
pub async fn review_explanation(
    app: AppHandle,
    item: ReviewItem,
    language: Language,
) -> Result<Option<String>, CommandError> {
    with_session(app, move |_, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        explanation(project, item, language)
    })
    .await
}

/// Runs a batch step of the review queue (accept above a threshold, reject a sheet, discard
/// rejected) as one undo step. Also sent as `project-patched`.
#[tauri::command]
#[specta::specta]
pub async fn review_batch(
    app: AppHandle,
    batch: ReviewBatch,
) -> Result<ProjectPatched, CommandError> {
    with_session(app, move |app, session| {
        Ok(emit_patched(app, run_batch(session, batch)?))
    })
    .await
}

/// The coverage of `sheet` (FR-REV-05): drawing text that no characteristic, pending proposal
/// or ignored region covers. The page text is read once per drawing and kept.
#[tauri::command]
#[specta::specta]
pub async fn sheet_coverage_of(
    app: AppHandle,
    sheet: SheetId,
) -> Result<SheetCoverage, CommandError> {
    let tiles = tile_service(&app.state::<TileState>())?;
    let (drawing, pages) = with_session(app.clone(), move |_, session| {
        pages_of(session, Some(sheet))
    })
    .await?;
    let page = pages.first().map_or(0, |(_, page)| *page);
    let reader = app.clone();
    crate::ipc::blocking(move || {
        reader
            .state::<TextCache>()
            .sheet_text(&tiles, &drawing, page)
    })
    .await?;
    with_session(app, move |app, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        let tiles = tile_service(&app.state::<TileState>())?;
        coverage(
            &tiles,
            &app.state::<TextCache>(),
            project,
            &drawing,
            sheet,
            page,
        )
    })
    .await
}

/// Uncovered text per sheet of the current drawing (FR-REV-05), for the sheet tabs.
#[tauri::command]
#[specta::specta]
pub async fn coverage_counts(app: AppHandle) -> Result<Vec<CoverageCount>, CommandError> {
    let tiles = tile_service(&app.state::<TileState>())?;
    let (drawing, pages) = with_session(app.clone(), |_, session| pages_of(session, None)).await?;
    let reader = app.clone();
    let reading = pages.clone();
    crate::ipc::blocking(move || {
        for (_, page) in reading {
            reader
                .state::<TextCache>()
                .sheet_text(&tiles, &drawing, page)?;
        }
        Ok(())
    })
    .await?;
    with_session(app, move |app, session| {
        let project = session.project().ok_or(CommandError::NoProject)?;
        let tiles = tile_service(&app.state::<TileState>())?;
        let cache = app.state::<TextCache>();
        pages
            .into_iter()
            .map(|(sheet, page)| {
                let c = coverage(&tiles, &cache, project, &drawing, sheet, page)?;
                Ok(CoverageCount {
                    sheet,
                    has_text: c.has_text,
                    uncovered: u32::try_from(c.uncovered.len()).unwrap_or(u32::MAX),
                })
            })
            .collect()
    })
    .await
}

/// Confidence of the `index`th proposal of [`fill_review`]: overall values spread over 250 to
/// 999 permille, a weak tolerance on every third proposal. Deterministic, so runs repeat.
fn dev_confidence(index: usize) -> Confidence {
    let spread = u16::try_from((index * 167) % 750).unwrap_or(0);
    let overall = Permille::saturating(250 + spread);
    let field = |field, value: u16| FieldConfidence {
        field,
        value: Permille::saturating(value),
    };
    Confidence::new(
        overall,
        [
            field(ConfidenceField::Kind, 950),
            field(ConfidenceField::Nominal, overall.get().saturating_add(40)),
            field(
                ConfidenceField::Tolerance,
                if index.is_multiple_of(3) { 600 } else { 900 },
            ),
        ],
    )
}

/// Development and tests: `count` pending proposals for the open demo drawing, read by box
/// select over the regions of its truth file, cycling through them, with varied confidences
/// and the origin `auto_detect`. Added as one undo step. Refused for another drawing.
pub fn fill_review(
    session: &mut AppSession,
    tiles: &TileService,
    count: usize,
) -> Result<ProjectPatched, CommandError> {
    let truth = TruthFile::from_json_str(crate::demo::DEMO_TRUTH)
        .map_err(|e| CommandError::internal(InternalReason::Bug, e))?;
    let project = session.project().ok_or(CommandError::NoProject)?;
    let revision = project.current_revision().ok_or(CommandError::NoProject)?;
    if revision.sha256 != crate::demo::demo_hash() {
        return Err(CommandError::Rejected {
            reason: RejectReason::UnknownSheet,
            message: "fill_review needs the demo drawing".to_owned(),
        });
    }
    let sheets = revision.sheets.clone();
    let mut proposals: Vec<Proposal> = Vec::with_capacity(count);
    let mut index = 0;
    'fill: while proposals.len() < count {
        let before = proposals.len();
        for c in &truth.characteristics {
            let Some(sheet) = usize::try_from(c.sheet).ok().and_then(|i| sheets.get(i)) else {
                continue;
            };
            let target = session.recognition_target(sheet.id)?;
            let placement = crate::demo::placement(c, sheet.size);
            let views = crate::recognition::propose(
                tiles,
                &target,
                sheet.id,
                c.region,
                placement,
                Language::En,
            )?;
            for view in views {
                proposals.push(Proposal {
                    origin: Origin::AutoDetect,
                    confidence: Some(dev_confidence(index)),
                    ..view.proposal
                });
                index += 1;
                if proposals.len() >= count {
                    break 'fill;
                }
            }
        }
        if proposals.len() == before {
            break;
        }
    }
    session.execute(Command::AddProposals {
        proposals,
        links: Vec::new(),
    })
}
