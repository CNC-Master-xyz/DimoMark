//! Settings of the user, independent of any project (T1.9): theme (D-51), UI language
//! (FR-SET-04), audit user name (D-27) and the last used export options (D-32, D-33, M3
//! decision 12: blank check sheet columns and report formats).
//!
//! Stored as `settings.json` in the app config directory. Only Rust reads and writes the file;
//! the webview has no file system access (NFR-SEC-01). The file is a [`JsonStore`]: missing
//! fields take their defaults and unknown fields are ignored, so older and newer files still load;
//! a file that cannot be read is ignored with a warning in the log and replaced at the next
//! change.

use std::path::PathBuf;

use dimo_core::{Language, ReportFormat};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::env::os_user_name;
use crate::fsio::{JsonStore, Stored};
use crate::ipc::CommandError;
use crate::project::{MAIN_WINDOW, SessionState};

/// File name of the settings in the app config directory.
pub const SETTINGS_FILE: &str = "settings.json";

/// Color theme of the window (D-51).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Light or dark as the operating system says.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl Theme {
    /// The window theme for Tauri; `None` follows the operating system.
    pub fn window_theme(self) -> Option<tauri::Theme> {
        match self {
            Self::System => None,
            Self::Light => Some(tauri::Theme::Light),
            Self::Dark => Some(tauri::Theme::Dark),
        }
    }
}

/// How balloons are written into the ballooned PDF (D-33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PdfBalloons {
    /// Vector graphics in the page content (default).
    #[default]
    PageContent,
    /// One annotation per balloon, which PDF viewers can hide.
    Annotations,
}

/// The export options used last, offered again in the export view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct ExportPreferences {
    /// Language of the characteristic list headers and of the reports (D-32).
    pub language: Language,
    /// Balloons as page content or annotations.
    pub pdf_balloons: PdfBalloons,
    /// Blank result columns of a check sheet for a project without samples, 1 to 10
    /// (M3 decision 12).
    pub blank_columns: u8,
    /// File format of the check sheet.
    pub check_sheet_format: ReportFormat,
    /// File format of the inspection report.
    pub inspection_report_format: ReportFormat,
    /// Open the written file with the system default application after a successful export.
    pub open_after_export: bool,
    /// File format of the first article inspection forms.
    pub first_article_format: ReportFormat,
    /// File format of the initial sample inspection report.
    pub initial_sample_format: ReportFormat,
    /// Id of the report template set of the user that reports are made with (A.22, FR-EXP-07);
    /// `null` is the bundled set. An id that is not installed (any more) falls back to the
    /// bundled set, and the Report tab says so.
    pub report_template: Option<String>,
}

impl Default for ExportPreferences {
    fn default() -> Self {
        Self {
            language: Language::default(),
            pdf_balloons: PdfBalloons::default(),
            blank_columns: dimo_report::DEFAULT_BLANK_COLUMNS,
            check_sheet_format: ReportFormat::Pdf,
            inspection_report_format: ReportFormat::Pdf,
            open_after_export: false,
            first_article_format: ReportFormat::Pdf,
            initial_sample_format: ReportFormat::Pdf,
            report_template: None,
        }
    }
}

/// Settings of the user.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct AppSettings {
    /// Color theme.
    pub theme: Theme,
    /// UI language tag such as `en` or `de`; `null` follows the operating system.
    pub locale: Option<String>,
    /// Name recorded in the audit log (D-27); empty uses the operating system user name.
    pub user_name: String,
    /// Name of the issuing company. New projects start with it in their report info (M3
    /// decision 15). Empty means not set.
    pub company_name: String,
    /// Export options used last.
    pub export: ExportPreferences,
    /// Whether the first run dialog was answered or skipped (R.8). It is shown once per user;
    /// what it asks stays changeable in File > Options.
    pub first_run_done: bool,
    /// Whether the guided example is shown (R.8). The user closes it with Skip and opens it
    /// again from Help or the File page.
    pub guide_open: bool,
    /// Whether auto detect reads sheets without PDF text with OCR (A.30, experimental). Off
    /// by default; used only in a build with OCR and if the policy file allows it
    /// ([`crate::ocr`]).
    pub ocr: bool,
}

impl AppSettings {
    /// The settings with surrounding blanks removed from the user name and a malformed locale
    /// dropped. A locale is a language tag of letters, digits and `-`, at most 35 characters.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.user_name = self.user_name.trim().to_owned();
        self.company_name = self.company_name.trim().to_owned();
        self.export.blank_columns = self
            .export
            .blank_columns
            .clamp(1, dimo_report::MAX_BLANK_COLUMNS);
        self.locale = self.locale.and_then(|locale| {
            let locale = locale.trim().to_owned();
            let ok = !locale.is_empty()
                && locale.len() <= 35
                && locale
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-');
            ok.then_some(locale)
        });
        self
    }
}

impl Stored for AppSettings {
    fn repaired(self) -> Self {
        self.normalized()
    }
}

/// The settings and what File > Options shows next to them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub struct SettingsView {
    /// The stored settings.
    pub settings: AppSettings,
    /// The operating system user name, used when `user_name` is empty (D-27).
    pub os_user_name: String,
    /// Whether to show the first run dialog now (R.8): it was not answered or skipped yet.
    /// Rust decides, the frontend only shows the dialog.
    pub first_run_pending: bool,
    /// Whether OCR can be offered and what its folder lacks (A.30).
    pub ocr: crate::ocr::OcrAvailability,
}

/// Whether the first run dialog is due for `settings` (R.8). `suppressed` is true in scripted
/// development runs, which must not be stopped by it ([`crate::dev::first_run_suppressed`]).
pub fn first_run_pending(settings: &AppSettings, suppressed: bool) -> bool {
    !settings.first_run_done && !suppressed
}

/// The settings of the running app and where they are stored.
#[derive(Debug)]
pub struct SettingsState {
    store: JsonStore<AppSettings>,
}

impl SettingsState {
    /// Loads the settings from `path`; without a path (no config directory) the defaults are
    /// used and changes are kept for this run only.
    pub fn load(path: Option<PathBuf>) -> Self {
        Self {
            store: JsonStore::load(path),
        }
    }

    /// The current settings.
    pub fn get(&self) -> AppSettings {
        self.store.get()
    }

    /// Stores new settings and writes the file. On a write error the settings still apply to
    /// this run and the error is returned.
    pub fn set(&self, settings: AppSettings) -> Result<AppSettings, CommandError> {
        let settings = settings.normalized();
        let ((), written) = self.store.update(|current| *current = settings.clone());
        if let (Err(error), Some(path)) = (written, self.store.path()) {
            tracing::warn!("cannot write {}: {error}", path.display());
            return Err(CommandError::io(path, &error));
        }
        Ok(settings)
    }

    /// The folder of the settings file, the app config directory.
    pub fn config_dir(&self) -> Option<PathBuf> {
        self.store
            .path()
            .and_then(|p| p.parent())
            .map(std::path::Path::to_path_buf)
    }

    fn view(&self) -> SettingsView {
        let settings = self.get();
        SettingsView {
            first_run_pending: first_run_pending(&settings, crate::dev::first_run_suppressed()),
            settings,
            os_user_name: os_user_name(),
            ocr: crate::ocr::availability(self.config_dir().as_deref()),
        }
    }
}

/// Applies the settings that Rust acts on: the audit user name and the company name of the
/// session (new projects start with them, M3 decision 15) and the theme
/// of the native window. Call it off the main thread: it waits for the session.
pub fn apply(app: &AppHandle, settings: &AppSettings) {
    {
        let state = app.state::<SessionState>();
        let mut session = state.lock();
        session.set_user_name(&settings.user_name);
        session.set_company_name(&settings.company_name);
    }
    apply_theme(app.get_webview_window(MAIN_WINDOW).as_ref(), settings.theme);
}

/// Sets the theme of the native window (title bar and the webview's color scheme).
pub fn apply_theme(window: Option<&WebviewWindow>, theme: Theme) {
    if let Some(window) = window
        && let Err(error) = window.set_theme(theme.window_theme())
    {
        tracing::warn!("cannot set the window theme: {error}");
    }
}

/// The settings of the user and the operating system user name. Async so that the policy file
/// and the OCR folder (A.30) are read off the main thread.
#[tauri::command]
#[specta::specta]
pub async fn app_settings(app: AppHandle) -> SettingsView {
    app.state::<SettingsState>().view()
}

/// Stores the settings, writes them to the settings file and applies the audit user name and
/// the window theme at once. Returns the stored settings (blanks trimmed).
#[tauri::command]
#[specta::specta]
pub async fn set_app_settings(
    app: AppHandle,
    settings: AppSettings,
) -> Result<SettingsView, CommandError> {
    crate::ipc::blocking(move || {
        let state = app.state::<SettingsState>();
        let stored = state.set(settings);
        apply(&app, &state.get());
        stored.map(|_| state.view())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsio::{load_json, save_json};

    fn load(path: &std::path::Path) -> AppSettings {
        load_json(path)
    }

    #[test]
    fn missing_and_broken_files_give_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        assert_eq!(load(&path), AppSettings::default());
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load(&path), AppSettings::default());
    }

    #[test]
    fn settings_round_trip_and_tolerate_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config").join(SETTINGS_FILE);
        let settings = AppSettings {
            theme: Theme::Dark,
            locale: Some("de".into()),
            user_name: "Anna Muster".into(),
            company_name: "Muster GmbH".into(),
            export: ExportPreferences {
                language: Language::De,
                pdf_balloons: PdfBalloons::Annotations,
                blank_columns: 5,
                check_sheet_format: ReportFormat::Xlsx,
                inspection_report_format: ReportFormat::Pdf,
                open_after_export: true,
                first_article_format: ReportFormat::Xlsx,
                initial_sample_format: ReportFormat::Pdf,
                report_template: Some("acme-forms".into()),
            },
            first_run_done: true,
            guide_open: true,
            ocr: true,
        };
        save_json(&path, &settings).unwrap();
        assert_eq!(load(&path), settings);
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"theme\": \"dark\""), "{text}");
        std::fs::write(&path, r#"{"theme": "light", "future": 1}"#).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.theme, Theme::Light);
        assert!(!loaded.first_run_done, "older files have not seen it");
        assert!(!loaded.guide_open);
        assert!(!loaded.ocr, "OCR is off unless the user turns it on");
        assert_eq!(loaded.locale, None);
        assert_eq!(loaded.export, ExportPreferences::default());
        std::fs::write(&path, r#"{"export": {"language": "de"}}"#).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.export.language, Language::De);
        assert_eq!(loaded.export.pdf_balloons, PdfBalloons::PageContent);
        assert_eq!(
            loaded.export.blank_columns, 3,
            "older files get the default"
        );
        assert_eq!(loaded.export.check_sheet_format, ReportFormat::Pdf);
        assert!(
            !loaded.export.open_after_export,
            "off unless the file says so"
        );
        assert_eq!(loaded.theme, Theme::System);
        std::fs::write(&path, r#"{"export": {"blank_columns": 40}}"#).unwrap();
        assert_eq!(load(&path).export.blank_columns, 10);
        std::fs::write(&path, r#"{"export": {"blank_columns": 0}}"#).unwrap();
        assert_eq!(load(&path).export.blank_columns, 1);
    }

    #[test]
    fn normalizing_trims_names_and_drops_bad_locales() {
        let settings = AppSettings {
            locale: Some(" de-CH ".into()),
            user_name: "  Anna ".into(),
            company_name: " Muster ".into(),
            ..AppSettings::default()
        }
        .normalized();
        assert_eq!(settings.company_name, "Muster");
        assert_eq!(settings.locale.as_deref(), Some("de-CH"));
        assert_eq!(settings.user_name, "Anna");
        for bad in ["", "../x", "de_CH", &"x".repeat(36)] {
            let s = AppSettings {
                locale: Some(bad.to_owned()),
                ..AppSettings::default()
            };
            assert_eq!(s.normalized().locale, None, "{bad:?}");
        }
    }

    /// R.8: the first run dialog is due once per user, until it is answered or skipped, and
    /// the answer is in the settings file for the next start.
    #[test]
    fn first_run_is_pending_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let state = SettingsState::load(Some(path.clone()));
        assert!(first_run_pending(&state.get(), false));
        assert!(!first_run_pending(&state.get(), true), "scripted runs");
        let stored = state
            .set(AppSettings {
                first_run_done: true,
                user_name: " Anna ".into(),
                company_name: "Muster GmbH".into(),
                locale: Some("de".into()),
                ..state.get()
            })
            .unwrap();
        assert_eq!(stored.user_name, "Anna");
        assert!(!first_run_pending(&state.get(), false));
        // The next start.
        let again = SettingsState::load(Some(path));
        assert!(!first_run_pending(&again.get(), false));
        assert_eq!(again.get().company_name, "Muster GmbH");
        assert_eq!(again.get().locale.as_deref(), Some("de"));
        // Every choice stays changeable (File > Options), the dialog does not come back.
        again
            .set(AppSettings {
                user_name: "Berta".into(),
                guide_open: true,
                ..again.get()
            })
            .unwrap();
        assert!(again.get().first_run_done);
        assert!(again.get().guide_open);
    }

    #[test]
    fn state_without_path_keeps_settings_in_memory() {
        let state = SettingsState::load(None);
        let stored = state
            .set(AppSettings {
                theme: Theme::Light,
                ..AppSettings::default()
            })
            .unwrap();
        assert_eq!(stored.theme, Theme::Light);
        assert_eq!(state.get().theme, Theme::Light);
        assert_eq!(Theme::System.window_theme(), None);
    }
}
