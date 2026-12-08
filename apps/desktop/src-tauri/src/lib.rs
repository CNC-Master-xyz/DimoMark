//! Tauri shell of the Dimo desktop app. Business logic lives in the `dimo-*` crates (ADR 0001).
//!
//! Commands and events are registered once in [`specta_builder`]. The same builder drives the Tauri
//! invoke handler and the generated TypeScript bindings, so both always agree (NFR-MNT-03).

pub mod demo;
pub mod detection;
pub mod dev;
pub mod diagnostics;
pub mod dialogs;
pub mod env;
pub mod error;
pub mod export;
pub mod fsio;
pub mod image_edit;
pub mod ipc;
pub mod job;
pub mod logging;
pub mod measurement;
pub mod numbering;
pub mod ocr;
pub mod opener;
pub mod placement;
pub mod profiles;
pub mod project;
pub mod recent;
pub mod recognition;
pub mod report;
pub mod report_templates;
pub mod result_import;
pub mod review;
pub mod revision;
pub mod session;
pub mod settings;
pub mod spreadsheet_template;
pub mod tiles;
pub mod tolerance;
pub mod update;
pub mod webview2;

use std::path::{Path, PathBuf};

use dimo_pdf::tiles::{MAX_ZOOM, MIN_ZOOM, TILE_SIZE};
use tauri::Manager;
use tauri_specta::{collect_commands, collect_events};

/// Header written above the generated bindings. The file is excluded from eslint and prettier.
const BINDINGS_HEADER: &str = "// Source: apps/desktop/src-tauri/src. \
Regenerate with `cargo test -p dimo-desktop --test bindings` (run twice) or `tauri dev`.";

/// Location of the committed TypeScript bindings, `apps/desktop/src/lib/ipc/bindings.ts`.
pub fn bindings_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/ipc/bindings.ts")
}

/// Collects every command, event, type and constant the frontend may use.
#[allow(
    clippy::too_many_lines,
    reason = "one flat list of every command, event and type"
)]
pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        // One TypeScript type per Rust type. The domain types serialize and deserialize alike
        // (checked by `dimo-core/tests/ipc_types.rs`), so phase split aliases only add noise.
        .disable_serde_phases()
        .commands(collect_commands![
            ipc::app_info,
            ipc::set_tile_interest,
            project::project_state,
            project::new_project,
            project::open_project,
            project::save_project,
            project::save_project_as,
            project::confirm_close,
            project::close_project,
            recent::recent_projects,
            recent::remove_recent_project,
            recent::open_recent_project,
            demo::open_demo_drawing,
            demo::open_sample_project,
            demo::guide_progress,
            project::execute,
            project::undo,
            project::redo,
            export::export_project,
            job::cancel_job,
            export::report_export_warnings,
            report::report_preview,
            image_edit::preview_image_edit,
            image_edit::close_image_preview,
            image_edit::image_corner_start,
            image_edit::apply_image_edit,
            report::report_checks,
            report::print_report,
            recognition::propose_from_region,
            recognition::read_callout_text,
            recognition::set_typed_callout_text,
            review::review_queue,
            review::review_backlog,
            review::review_batch_sizes,
            review::review_explanation,
            review::review_batch,
            review::sheet_coverage_of,
            review::coverage_counts,
            numbering::preview_numbering,
            numbering::zone_grid_form,
            tolerance::tolerance_tables,
            tolerance::explain_characteristic,
            tolerance::characteristic_history,
            tolerance::reinterpret_characteristics,
            tolerance::update_tolerance_settings,
            tolerance::apply_general_tolerance,
            tolerance::set_shorter_leg,
            tolerance::shorter_leg_unit,
            tolerance::import_tolerance_table,
            revision::start_revision_import,
            revision::pair_revision_sheets,
            revision::apply_revision_import,
            revision::discard_revision_import,
            revision::revision_comparison,
            revision::close_revision_comparison,
            revision::resolve_revision_change,
            measurement::measurement_state,
            measurement::changed_since_issued_report,
            measurement::delete_check,
            result_import::open_result_file,
            result_import::preview_result_import,
            result_import::apply_result_import,
            result_import::close_result_import,
            result_import::result_import_profiles,
            result_import::save_result_import_profile,
            result_import::delete_result_import_profile,
            settings::app_settings,
            settings::set_app_settings,
            profiles::profile_library,
            profiles::profile_choices,
            profiles::save_profile,
            profiles::rename_profile,
            profiles::delete_profile,
            profiles::import_profile,
            profiles::export_profile,
            profiles::save_project_as_profile,
            profiles::preview_profile,
            profiles::apply_profile,
            profiles::profile_report,
            spreadsheet_template::open_spreadsheet_template,
            spreadsheet_template::export_spreadsheet_template,
            spreadsheet_template::close_spreadsheet_template,
            diagnostics::diagnostics,
            update::update_check_allowed,
            update::check_for_update,
            update::open_release_page,
            dev::dev_startup,
            dev::dev_report_frame_times,
            dev::dev_log,
            placement::replace_balloons,
            detection::start_detection,
            detection::take_over_title_block,
            report_templates::report_templates,
            report_templates::import_report_templates,
            report_templates::export_report_template,
            report_templates::remove_report_template,
            report_templates::profile_report_template
        ])
        .events(collect_events![
            ipc::JobProgress,
            export::JobFinished,
            revision::RevisionImportFinished,
            session::ProjectLoaded,
            session::ProjectPatched,
            session::ProjectStatusChanged,
            session::CloseRequested,
            detection::DetectionFinished
        ])
        .typ::<ipc::TileAddress>()
        .constant("TILE_SIZE", TILE_SIZE)
        .constant("MIN_TILE_ZOOM", MIN_ZOOM)
        .constant("MAX_TILE_ZOOM", MAX_ZOOM)
        // The balloon layout rule shared by the viewport and the ballooned PDF (D-24).
        .constant("BALLOON_METRICS", dimo_core::BALLOON_METRICS)
        // Largest number of blank result columns of a check sheet (M3 decision 12).
        .constant("MAX_BLANK_COLUMNS", dimo_report::MAX_BLANK_COLUMNS)
        // The threshold the batch accept of the review queue offers first (A.10).
        .constant(
            "DEFAULT_ACCEPT_THRESHOLD",
            dimo_core::review::DEFAULT_ACCEPT_THRESHOLD.get(),
        )
        // The report documents the project can record as issued; the forms cannot (A.23).
        .constant("ISSUABLE_REPORTS", report::issuable_reports())
}

/// Writes the TypeScript bindings of `builder` to `path`.
pub fn export_bindings(
    builder: &tauri_specta::Builder<tauri::Wry>,
    path: &Path,
) -> Result<(), specta_typescript::Error> {
    builder.export(
        specta_typescript::Typescript::default().header(BINDINGS_HEADER),
        path,
    )
}

/// Debug builds: regenerates the bindings, but writes the committed file only if its content
/// changes. Writing an identical file would still make the Vite dev server reload the page
/// right after every start, which cancels scripted runs (`scripts/e2e-smoke.sh`).
#[cfg(debug_assertions)]
fn refresh_bindings(
    builder: &tauri_specta::Builder<tauri::Wry>,
    path: &Path,
) -> Result<(), String> {
    let generated_path =
        std::env::temp_dir().join(format!("dimo-bindings-start-{}.ts", std::process::id()));
    export_bindings(builder, &generated_path).map_err(|e| e.to_string())?;
    let generated = std::fs::read(&generated_path).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&generated_path);
    if std::fs::read(path).ok().as_deref() != Some(generated.as_slice()) {
        std::fs::write(path, generated).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Starts the desktop app. Quits after a message if Windows has no WebView2 runtime. In debug
/// builds the bindings are regenerated first.
#[allow(
    clippy::print_stderr,
    reason = "binding export warning in debug builds, before the log file is opened"
)]
pub fn run() -> tauri::Result<()> {
    // Windows without WebView2 (portable zip, D-11): a message instead of a silent end.
    if !webview2::ensure_runtime() {
        return Ok(());
    }
    let builder = specta_builder();

    #[cfg(debug_assertions)]
    if let Err(err) = refresh_bindings(&builder, &bindings_path()) {
        // Not fatal: the app still works, and the bindings test fails until they are regenerated.
        eprintln!("failed to export TypeScript bindings: {err}");
    }

    #[cfg_attr(
        not(debug_assertions),
        allow(unused_mut, reason = "only debug builds change the context")
    )]
    let mut context = tauri::generate_context!();
    #[cfg(debug_assertions)]
    dev::keep_scripted_window_running(&mut context);

    let app = tauri::Builder::default()
        .invoke_handler(builder.invoke_handler())
        .register_asynchronous_uri_scheme_protocol(tiles::SCHEME, tiles::handle)
        .setup(move |app| {
            // The log file first, so everything after it is logged (D-06).
            let log_file = dev::dev_folder("logs", app.path().app_log_dir().ok())
                .and_then(|dir| logging::init(&dir));
            app.manage(diagnostics::LogFile(log_file));
            builder.mount_events(app);
            // Tile cache in the user cache directory, never in the project (07 Data model).
            let cache_dir = dev::dev_folder("cache", app.path().app_cache_dir().ok())
                .map(|dir| dir.join("tiles"));
            let pdfium = tiles::bundled_pdfium(
                std::env::current_exe().ok().as_deref(),
                app.path().resource_dir().ok().as_deref(),
            );
            app.manage(tiles::TileState::start(cache_dir, pdfium));
            // Autosave of never saved projects in the app data directory (NFR-REL-01).
            let autosave_dir = dev::dev_folder("data", app.path().app_data_dir().ok())
                .map(|dir| dir.join(AUTOSAVE_FOLDER));
            app.manage(project::SessionState::new(autosave_dir));
            app.manage(job::JobRegistry::default());
            app.manage(report::PreviewState::default());
            app.manage(spreadsheet_template::TemplateState::default());
            app.manage(image_edit::ImagePreviewState::default());
            app.manage(revision::RevisionState::default());
            app.manage(review::TextCache::default());
            app.manage(ocr::OcrState::default());
            // Settings of the user in the app config directory (T1.9).
            let settings_path = dev::dev_folder("config", app.path().app_config_dir().ok())
                .map(|dir| dir.join(settings::SETTINGS_FILE));
            let user_settings = settings::SettingsState::load(settings_path);
            settings::apply(app.handle(), &user_settings.get());
            app.manage(user_settings);
            // Recent projects next to the settings (T3.16).
            let recent_path = dev::dev_folder("config", app.path().app_config_dir().ok())
                .map(|dir| dir.join(recent::RECENT_FILE));
            app.manage(recent::RecentState::load(recent_path));
            // Saved mappings of the result import, also per user (A.4).
            let profiles_path = dev::dev_folder("config", app.path().app_config_dir().ok())
                .map(|dir| dir.join(result_import::PROFILES_FILE));
            app.manage(result_import::ResultImportState::load(profiles_path));
            // The profile library of the user in the app data directory (FR-SET-01).
            let profiles_dir = dev::dev_folder("data", app.path().app_data_dir().ok()).map_or_else(
                || std::env::temp_dir().join("dimomark-profiles"),
                |dir| dir.join(profiles::PROFILES_FOLDER),
            );
            app.manage(profiles::ProfileState::new(profiles_dir));
            // The report templates of the user next to the settings (A.22, FR-EXP-08).
            let templates_dir = dev::dev_folder("config", app.path().app_config_dir().ok())
                .map_or_else(
                    || std::env::temp_dir().join("dimomark-report-templates"),
                    |dir| dir.join(report_templates::TEMPLATES_FOLDER),
                );
            app.manage(report_templates::TemplateState::new(templates_dir));
            recover_unsaved(app.handle());
            project::start_autosave_timer(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                project::on_close_requested(window, api);
            }
        })
        .build(context)?;
    app.run(|handle, event| match event {
        tauri::RunEvent::ExitRequested { api, code, .. } => {
            project::on_exit_requested(handle, &api, code);
        }
        tauri::RunEvent::Exit => project::on_exit(handle),
        _ => {}
    });
    Ok(())
}

/// Folder in the app data directory for projects that were never saved.
pub const AUTOSAVE_FOLDER: &str = "autosave";

/// Restores an unsaved project left by a crash (NFR-REL-01). The frontend gets it, with the
/// recovery notice, from `project_state`.
fn recover_unsaved(app: &tauri::AppHandle) {
    if dev::dev_open_requested() {
        return;
    }
    let tiles = app.state::<tiles::TileState>();
    let Ok(service) = tiles.service() else {
        return;
    };
    let state = app.state::<project::SessionState>();
    if let Err(error) = state.lock().recover_unsaved(service) {
        tracing::warn!("cannot restore an unsaved project: {error}");
    }
}
