//! Export registry of DimoMark (MF F2): the export formats, one [`render`] function used by the
//! desktop app and the command line tool, and the export [`run`] (what to store before the
//! snapshot, what the report prints, writing through a sink, what to record when it is
//! issued; MF D.4).
//!
//! Formats: ballooned PDF (FR-EXP-01, D-33), the characteristic list as CSV or XLSX
//! (FR-EXP-09, D-32) or as JSON for other systems (FR-AUT-02), the check sheet and inspection
//! report as PDF or XLSX (FR-EXP-04), and the first article inspection forms and the initial
//! sample inspection report as PDF or XLSX (FR-EXP-02, FR-EXP-03, D-31), and the plan, with or
//! without results, as a QIF document (FR-EXP-10, A.26).
//! The bytes depend only on the [`Source`] and the [`RenderOptions`]: dates written into the
//! files come from the project, never from a clock (FR-EXP-11, rule 11).
//!
//! A facade over `dimo-io` (list exporters), `dimo-report` (report model and templates) and
//! `dimo-pdf` (ballooned PDF). It does no file IO; writing the bytes is the job of the
//! caller's [`run::Sink`].

mod characteristics_json;
mod plan;
pub mod run;
pub mod template;

/// Fixture projects shared with the tests of `dimo-report`. Declared here, next to an existing
/// directory: a `#[path]` inside an inline test module starts from a directory that does not
/// exist, which only Windows tolerates.
#[cfg(test)]
#[path = "../../dimo-report/tests/common/fixture.rs"]
mod test_fixture;

use dimo_core::{DrawingSource, Language, Project, ReportFormat, TemplateRef, Timestamp};
use dimo_io::export::{CsvListExporter, ExportOptions, Exporter, XlsxListExporter};
use dimo_io::qif::QifExporter;
use dimo_pdf::{BalloonOutput, ImageSource, PdfDate, PdfEngine, PdfError, project_overlay};
use dimo_report::{
    FormKind, FormModel, FormOptions, ReportDocument, ReportError, ReportModel, ReportOptions,
    TemplateSet,
};
use serde::{Deserialize, Serialize};

pub use characteristics_json::{
    CharacteristicList, FORMAT as CHARACTERISTICS_FORMAT,
    FORMAT_VERSION as CHARACTERISTICS_FORMAT_VERSION, ListBalloon, ListCharacteristic, ListDrawing,
    ListProject, ListSheet, ListSource, ListZone, schema_json as characteristics_schema_json,
};
pub use run::{
    BeginError, Begun, Cancelled, MissingDrawing, PendingIssue, ProduceError, RecordError,
    Recorded, Sink, Snapshot, Step, Stored, begin, produce,
};

/// The bundled report template set (M3 decision 10).
pub const REPORT_TEMPLATE: &str = "dimo-default";

/// The documents of the bundled template set by the name a profile lists them under
/// (`[export] templates`, FR-SET-01), in menu order. The names are the `name` entries of
/// `data/templates/dimo-default/template.toml` ([`ReportDocument::name`]).
pub const REPORT_DOCUMENTS: [(&str, ReportDocument); 4] = [
    ("check-sheet", ReportDocument::CheckSheet),
    ("inspection-report", ReportDocument::InspectionReport),
    ("first-article", ReportDocument::FirstArticle),
    ("initial-sample", ReportDocument::InitialSample),
];

/// The report a template name of a profile stands for; `None` for a name this build does not
/// know (a template of another installation).
pub fn report_of_template(name: &str) -> Option<ReportDocument> {
    REPORT_DOCUMENTS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, kind)| *kind)
}

/// The template name of a report in a profile.
pub fn template_of_report(kind: ReportDocument) -> &'static str {
    REPORT_DOCUMENTS
        .iter()
        .find(|(_, known)| *known == kind)
        .map_or("", |(name, _)| name)
}

/// The report the Report tab starts with for a profile that lists `templates`: the first one
/// this build knows (FR-SET-01).
pub fn preselected_report(templates: &[String]) -> Option<ReportDocument> {
    templates.iter().find_map(|name| report_of_template(name))
}

/// The report template a profile asks for (FR-SET-01, FR-EXP-07), see [`profile_report`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileReport {
    /// The user template set to use; `None` for the bundled one.
    pub template: Option<String>,
    /// The document to select.
    pub document: ReportDocument,
    /// The user template set the profile names but that is not installed; the bundled set
    /// is used instead, with this as the reason for the notice.
    pub missing: Option<String>,
}

/// The report a profile's template list asks for. An entry is the name of a document of the
/// bundled set (`inspection-report`) or `<template id>/<document>` for a document of a user
/// template set (`acme-forms/first-article`). The first entry that names a document this build
/// knows decides. If it names a user set that is not in `installed`, the bundled set is used
/// for that document and the missing id is reported (never an error: a profile written on
/// another computer must still work). Entries that name no known document are skipped.
pub fn profile_report(templates: &[String], installed: &[String]) -> Option<ProfileReport> {
    templates.iter().find_map(|entry| {
        let (id, name) = match entry.split_once('/') {
            Some((id, name)) => (Some(id), name),
            None => (None, entry.as_str()),
        };
        let document = report_of_template(name)?;
        let present = id.is_none_or(|id| installed.iter().any(|known| known == id));
        Some(ProfileReport {
            template: id.filter(|_| present).map(str::to_owned),
            document,
            missing: id.filter(|_| !present).map(str::to_owned),
        })
    })
}

/// What to export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    /// A copy of the drawing with the balloons (FR-EXP-01).
    BalloonedPdf,
    /// The characteristic list as CSV (FR-EXP-09).
    Csv,
    /// The characteristic list as an Excel workbook.
    Xlsx,
    /// The characteristic list as JSON for other systems (FR-AUT-02).
    CharacteristicsJson,
    /// The check sheet as PDF (FR-EXP-04).
    CheckSheetPdf,
    /// The check sheet as an Excel workbook.
    CheckSheetXlsx,
    /// The inspection report as PDF (FR-EXP-04).
    InspectionReportPdf,
    /// The inspection report as an Excel workbook.
    InspectionReportXlsx,
    /// The first article inspection forms as PDF (FR-EXP-02).
    FirstArticlePdf,
    /// The first article inspection forms as an Excel workbook.
    FirstArticleXlsx,
    /// The initial sample inspection report as PDF (FR-EXP-03).
    InitialSamplePdf,
    /// The initial sample inspection report as an Excel workbook.
    InitialSampleXlsx,
    /// The inspection plan as a QIF document (FR-EXP-10).
    QifPlan,
    /// The inspection plan and the measurement results as a QIF document (FR-EXP-10).
    QifResults,
}

impl ExportFormat {
    /// Every format, in menu order.
    pub const ALL: [Self; 14] = [
        Self::BalloonedPdf,
        Self::Csv,
        Self::Xlsx,
        Self::CharacteristicsJson,
        Self::CheckSheetPdf,
        Self::CheckSheetXlsx,
        Self::InspectionReportPdf,
        Self::InspectionReportXlsx,
        Self::FirstArticlePdf,
        Self::FirstArticleXlsx,
        Self::InitialSamplePdf,
        Self::InitialSampleXlsx,
        Self::QifPlan,
        Self::QifResults,
    ];

    /// The export of report `document` in file `format`.
    pub const fn report_export(document: ReportDocument, format: ReportFormat) -> Self {
        use ReportDocument as D;
        match (document, format) {
            (D::CheckSheet, ReportFormat::Pdf) => Self::CheckSheetPdf,
            (D::CheckSheet, ReportFormat::Xlsx) => Self::CheckSheetXlsx,
            (D::InspectionReport, ReportFormat::Pdf) => Self::InspectionReportPdf,
            (D::InspectionReport, ReportFormat::Xlsx) => Self::InspectionReportXlsx,
            (D::FirstArticle, ReportFormat::Pdf) => Self::FirstArticlePdf,
            (D::FirstArticle, ReportFormat::Xlsx) => Self::FirstArticleXlsx,
            (D::InitialSample, ReportFormat::Pdf) => Self::InitialSamplePdf,
            (D::InitialSample, ReportFormat::Xlsx) => Self::InitialSampleXlsx,
        }
    }

    /// Report document and file format, `None` for the drawing and list exports.
    pub const fn report(self) -> Option<(ReportDocument, ReportFormat)> {
        use ReportDocument as D;
        match self {
            Self::BalloonedPdf
            | Self::Csv
            | Self::Xlsx
            | Self::CharacteristicsJson
            | Self::QifPlan
            | Self::QifResults => None,
            Self::CheckSheetPdf => Some((D::CheckSheet, ReportFormat::Pdf)),
            Self::CheckSheetXlsx => Some((D::CheckSheet, ReportFormat::Xlsx)),
            Self::InspectionReportPdf => Some((D::InspectionReport, ReportFormat::Pdf)),
            Self::InspectionReportXlsx => Some((D::InspectionReport, ReportFormat::Xlsx)),
            Self::FirstArticlePdf => Some((D::FirstArticle, ReportFormat::Pdf)),
            Self::FirstArticleXlsx => Some((D::FirstArticle, ReportFormat::Xlsx)),
            Self::InitialSamplePdf => Some((D::InitialSample, ReportFormat::Pdf)),
            Self::InitialSampleXlsx => Some((D::InitialSample, ReportFormat::Xlsx)),
        }
    }

    /// True if the export can be exported as issued: every drawing and list export, and a
    /// report whose document the project can record ([`ReportDocument::issued_kind`]). The
    /// forms cannot be recorded in schema 5.
    pub const fn issuable(self) -> bool {
        match self.report() {
            Some((document, _)) => document.issued_kind().is_some(),
            None => true,
        }
    }

    /// True if the export needs the drawing file (the ballooned PDF).
    pub const fn needs_drawing(self) -> bool {
        matches!(self, Self::BalloonedPdf)
    }

    /// File name extension without the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::BalloonedPdf
            | Self::CheckSheetPdf
            | Self::InspectionReportPdf
            | Self::FirstArticlePdf
            | Self::InitialSamplePdf => "pdf",
            Self::Csv => "csv",
            Self::CharacteristicsJson => "json",
            Self::QifPlan | Self::QifResults => "qif",
            Self::Xlsx
            | Self::CheckSheetXlsx
            | Self::InspectionReportXlsx
            | Self::FirstArticleXlsx
            | Self::InitialSampleXlsx => "xlsx",
        }
    }

    /// Name of the file type for a save dialog filter.
    pub const fn filter_name(self) -> &'static str {
        match self {
            Self::BalloonedPdf
            | Self::CheckSheetPdf
            | Self::InspectionReportPdf
            | Self::FirstArticlePdf
            | Self::InitialSamplePdf => "PDF",
            Self::Csv => "CSV",
            Self::CharacteristicsJson => "JSON",
            Self::QifPlan | Self::QifResults => "QIF",
            Self::Xlsx
            | Self::CheckSheetXlsx
            | Self::InspectionReportXlsx
            | Self::FirstArticleXlsx
            | Self::InitialSampleXlsx => "Excel",
        }
    }

    /// Suggested file name for a project whose files are named `stem`.
    pub fn file_name(self, stem: &str) -> String {
        let suffix = match self {
            Self::BalloonedPdf => "ballooned",
            Self::Csv | Self::Xlsx | Self::CharacteristicsJson => "characteristics",
            Self::CheckSheetPdf | Self::CheckSheetXlsx => "check-sheet",
            Self::InspectionReportPdf | Self::InspectionReportXlsx => "inspection-report",
            Self::FirstArticlePdf | Self::FirstArticleXlsx => "first-article",
            Self::InitialSamplePdf | Self::InitialSampleXlsx => "initial-sample",
            Self::QifPlan => "qif-plan",
            Self::QifResults => "qif-results",
        };
        format!("{stem}_{suffix}.{}", self.extension())
    }
}

/// How the ballooned PDF carries the balloons (D-33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BalloonMode {
    /// Vector graphics in the page content.
    #[default]
    PageContent,
    /// One annotation per balloon, dated with the project's last change.
    Annotations,
}

/// How to render an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderOptions {
    /// What to export.
    pub format: ExportFormat,
    /// Language of the list headers and of the reports (D-32); ignored for the ballooned PDF.
    pub language: Language,
    /// Balloons as page content or annotations; only for the ballooned PDF.
    pub balloons: BalloonMode,
    /// Blank result columns of a check sheet for a project without samples, 1 to 10 (M3
    /// decision 12); ignored otherwise.
    pub blank_columns: u8,
}

/// What an export reads: the project as it prints, its last change time and, for the
/// ballooned PDF, the drawing file of the current revision.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// The project. For reports, its report info is the one the export prints
    /// ([`run::begin`], [`run::Snapshot::printed`]).
    pub project: &'a Project,
    /// Time of the last change of the project, for dates written into exports (FR-EXP-11).
    pub modified: &'a Timestamp,
    /// The drawing file of the current revision; needed for the ballooned PDF only.
    pub drawing: Option<&'a [u8]>,
}

/// Why an export could not be rendered.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// The report could not be built or rendered.
    #[error(transparent)]
    Report(#[from] ReportError),
    /// The bundled report template set does not load.
    #[error("report template {REPORT_TEMPLATE}: {0}")]
    Template(ReportError),
    /// The characteristic list could not be written.
    #[error(transparent)]
    List(#[from] dimo_io::export::ExportError),
    /// The PDF component could not write the ballooned PDF.
    #[error(transparent)]
    Pdf(#[from] PdfError),
    /// The ballooned PDF needs a PDF engine and none was given.
    #[error("no PDF engine")]
    NoPdfEngine,
    /// The ballooned PDF needs the drawing and the source has none.
    #[error("the export source has no drawing")]
    NoDrawing,
    /// A report record was asked for a format that is not a report; a bug.
    #[error("{0:?} is not a report")]
    NotAReport(ExportFormat),
    /// A report was asked to be issued whose document the project cannot record (the forms,
    /// [`ExportFormat::issuable`]).
    #[error("{0:?} cannot be exported as issued")]
    NotIssuable(ExportFormat),
    /// A report was rendered from a [`Prepared`] of another format; a bug.
    #[error("the report model was not built")]
    NotPrepared,
    /// The project time cannot be written as a PDF date.
    #[error("invalid project time {0}")]
    InvalidTime(String),
}

/// The bundled report template set.
pub fn report_template() -> Result<TemplateSet, ExportError> {
    TemplateSet::bundled(REPORT_TEMPLATE).map_err(ExportError::Template)
}

/// The reference of the bundled template set, as an issued report records it. Loaded once per
/// process, so callers can fetch it before they take a lock.
pub fn bundled_template_ref() -> Result<TemplateRef, ExportError> {
    static BUNDLED: std::sync::OnceLock<TemplateRef> = std::sync::OnceLock::new();
    if let Some(found) = BUNDLED.get() {
        return Ok(found.clone());
    }
    let found = template_ref(&report_template()?);
    Ok(BUNDLED.get_or_init(|| found).clone())
}

/// The reference of a template set, as an issued report records it.
pub fn template_ref(template: &TemplateSet) -> TemplateRef {
    TemplateRef {
        id: template.id().to_owned(),
        version: template.version(),
    }
}

/// What [`prepare`] built for [`Prepared::render`]: the slow first step of a report export,
/// split off so a job can report progress and stop between the steps (NFR-PERF-06).
#[derive(Debug)]
pub struct Prepared(Inner);

#[derive(Debug)]
enum Inner {
    /// Nothing to prepare: drawing and list exports.
    Direct,
    /// A report model and the template set to render it with.
    Report(Box<ReportModel>, TemplateSet),
    /// A form model (first article, initial sample) and the template set to render it with.
    Form(Box<FormModel>, TemplateSet),
}

/// Report options of `options` for `source`: the date falls back to the project's last change
/// (M3 decision 14), which [`plan`] never leaves to happen for app exports.
fn report_options(
    source: &Source<'_>,
    options: RenderOptions,
    kind: dimo_core::ReportKind,
) -> ReportOptions {
    ReportOptions {
        blank_columns: options.blank_columns,
        fallback_date: Some(source.modified.clone()),
        ..ReportOptions::new(kind, options.language)
    }
}

/// Step 1: builds the report or form model of a report export; nothing for other exports.
/// Reports render with the bundled template set.
pub fn prepare(source: &Source<'_>, options: RenderOptions) -> Result<Prepared, ExportError> {
    prepare_with(source, options, None)
}

/// [`prepare`] with the template set of the user in place of the bundled one (FR-EXP-07); `None`
/// is the bundled set. Ignored by the drawing and list exports.
pub fn prepare_with(
    source: &Source<'_>,
    options: RenderOptions,
    template: Option<&TemplateSet>,
) -> Result<Prepared, ExportError> {
    let Some((document, _)) = options.format.report() else {
        return Ok(Prepared(Inner::Direct));
    };
    let template = match template {
        Some(set) => set.clone(),
        None => report_template()?,
    };
    if let Some(form) = FormKind::of(document) {
        let model = FormModel::build(
            source.project,
            &FormOptions {
                fallback_date: Some(source.modified.clone()),
                ..FormOptions::new(form, options.language)
            },
        )?;
        return Ok(Prepared(Inner::Form(Box::new(model), template)));
    }
    let kind = document.results_kind();
    let model = ReportModel::build(source.project, &report_options(source, options, kind))?;
    Ok(Prepared(Inner::Report(Box::new(model), template)))
}

impl Prepared {
    /// Step 2: the bytes of the file. `pdf` is needed for the ballooned PDF only.
    pub fn render(
        &self,
        source: &Source<'_>,
        options: RenderOptions,
        pdf: Option<&PdfEngine>,
    ) -> Result<Vec<u8>, ExportError> {
        let xlsx = matches!(options.format.report(), Some((_, ReportFormat::Xlsx)));
        match &self.0 {
            Inner::Report(model, template) => {
                return Ok(if xlsx {
                    dimo_report::render_xlsx(template, model)
                } else {
                    dimo_report::render_report(template, model)
                }?);
            }
            Inner::Form(model, template) => {
                return Ok(if xlsx {
                    dimo_report::render_form_xlsx(template, model)
                } else {
                    dimo_report::render_form(template, model)
                }?);
            }
            Inner::Direct => {}
        }
        let list = ExportOptions {
            language: options.language,
        };
        let mut bytes = Vec::new();
        match options.format {
            ExportFormat::Csv => CsvListExporter.export(source.project, &list, &mut bytes)?,
            ExportFormat::Xlsx => XlsxListExporter.export(source.project, &list, &mut bytes)?,
            ExportFormat::CharacteristicsJson => {
                bytes = CharacteristicList::of(source.project)
                    .to_json()
                    .into_bytes();
            }
            ExportFormat::QifPlan => {
                QifExporter { results: false }.export(source.project, &list, &mut bytes)?;
            }
            ExportFormat::QifResults => {
                QifExporter { results: true }.export(source.project, &list, &mut bytes)?;
            }
            ExportFormat::BalloonedPdf => bytes = ballooned(source, options.balloons, pdf)?,
            ExportFormat::CheckSheetPdf
            | ExportFormat::CheckSheetXlsx
            | ExportFormat::InspectionReportPdf
            | ExportFormat::InspectionReportXlsx
            | ExportFormat::FirstArticlePdf
            | ExportFormat::FirstArticleXlsx
            | ExportFormat::InitialSamplePdf
            | ExportFormat::InitialSampleXlsx => {
                // `prepare` builds the model of every report format.
                return Err(ExportError::NotPrepared);
            }
        }
        Ok(bytes)
    }
}

fn ballooned(
    source: &Source<'_>,
    mode: BalloonMode,
    pdf: Option<&PdfEngine>,
) -> Result<Vec<u8>, ExportError> {
    let engine = pdf.ok_or(ExportError::NoPdfEngine)?;
    let drawing = source.drawing.ok_or(ExportError::NoDrawing)?;
    let output = match mode {
        BalloonMode::PageContent => BalloonOutput::PageContent,
        BalloonMode::Annotations => BalloonOutput::Annotations {
            date: PdfDate::from_timestamp(source.modified)
                .ok_or_else(|| ExportError::InvalidTime(source.modified.as_str().to_owned()))?,
        },
    };
    let overlay = project_overlay(source.project, output);
    // A photo or scan becomes a PDF of its edited sheets first (R.21); the balloons are then
    // added by the same writer as for a PDF drawing.
    let base = match source.project.current_revision().map(|r| &r.source) {
        Some(DrawingSource::Image { format, pages }) => {
            ImageSource::open(drawing.to_vec(), *format, Some(pages))?.to_pdf()?
        }
        _ => drawing.to_vec(),
    };
    Ok(engine.write_ballooned(base, overlay)?)
}

/// The bytes of an export of `source`: [`prepare`] then [`Prepared::render`]. Pure apart from
/// PDFium: same source and options, same bytes (FR-EXP-11). The desktop app and the command
/// line tool both render through here.
pub fn render(
    source: &Source<'_>,
    options: RenderOptions,
    pdf: Option<&PdfEngine>,
) -> Result<Vec<u8>, ExportError> {
    render_with(source, options, None, pdf)
}

/// [`render`] with the template set of the user (FR-EXP-07); `None` is the bundled set. The
/// bytes depend on the source, the options and the files of the set (FR-EXP-11).
pub fn render_with(
    source: &Source<'_>,
    options: RenderOptions,
    template: Option<&TemplateSet>,
    pdf: Option<&PdfEngine>,
) -> Result<Vec<u8>, ExportError> {
    prepare_with(source, options, template)?.render(source, options, pdf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_follow_the_project() {
        let names: Vec<String> = ExportFormat::ALL
            .iter()
            .map(|f| f.file_name("part"))
            .collect();
        assert_eq!(
            names,
            [
                "part_ballooned.pdf",
                "part_characteristics.csv",
                "part_characteristics.xlsx",
                "part_characteristics.json",
                "part_check-sheet.pdf",
                "part_check-sheet.xlsx",
                "part_inspection-report.pdf",
                "part_inspection-report.xlsx",
                "part_first-article.pdf",
                "part_first-article.xlsx",
                "part_initial-sample.pdf",
                "part_initial-sample.xlsx",
                "part_qif-plan.qif",
                "part_qif-results.qif",
            ]
        );
    }

    #[test]
    fn report_formats_map_both_ways() {
        for document in ReportDocument::ALL {
            for format in [ReportFormat::Pdf, ReportFormat::Xlsx] {
                let export = ExportFormat::report_export(document, format);
                assert_eq!(export.report(), Some((document, format)));
                assert_eq!(export.issuable(), !document.is_form());
            }
        }
        assert!(ExportFormat::Csv.issuable());
        assert_eq!(ExportFormat::FirstArticleXlsx.filter_name(), "Excel");
        assert_eq!(ExportFormat::InitialSamplePdf.extension(), "pdf");
        assert_eq!(ExportFormat::Csv.report(), None);
        assert_eq!(ExportFormat::InspectionReportXlsx.filter_name(), "Excel");
        assert_eq!(ExportFormat::CheckSheetPdf.filter_name(), "PDF");
        assert_eq!(ExportFormat::Csv.filter_name(), "CSV");
        assert!(ExportFormat::BalloonedPdf.needs_drawing());
        assert!(!ExportFormat::CheckSheetPdf.needs_drawing());
    }

    #[test]
    fn profile_template_names_map_to_reports() {
        for (name, document) in REPORT_DOCUMENTS {
            assert_eq!(report_of_template(name), Some(document));
            assert_eq!(template_of_report(document), name);
            assert_eq!(document.name(), name);
        }
        // Every document of the bundled template set has a profile name, in manifest order.
        let template = report_template().unwrap();
        let names: Vec<&str> = template
            .documents()
            .iter()
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(names, REPORT_DOCUMENTS.map(|(name, _)| name));
        let list = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        assert_eq!(preselected_report(&[]), None);
        assert_eq!(
            preselected_report(&list(&["acme/special", "check-sheet", "inspection-report"])),
            Some(ReportDocument::CheckSheet)
        );
        assert_eq!(
            preselected_report(&list(&["acme/special", "initial-sample", "check-sheet"])),
            Some(ReportDocument::InitialSample)
        );
        assert_eq!(preselected_report(&list(&["acme/special"])), None);
    }

    /// FR-SET-01, FR-EXP-07: table driven fallback of a profile's template list.
    #[test]
    fn profiles_ask_for_user_templates_and_fall_back_to_the_bundled_one() {
        let list = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let installed = list(&["acme-forms"]);
        let report = |template: Option<&str>, document, missing: Option<&str>| {
            Some(ProfileReport {
                template: template.map(str::to_owned),
                document,
                missing: missing.map(str::to_owned),
            })
        };
        let cases: Vec<(&str, Vec<String>, Option<ProfileReport>)> = vec![
            ("empty list", list(&[]), None),
            (
                "bundled document",
                list(&["check-sheet"]),
                report(None, ReportDocument::CheckSheet, None),
            ),
            (
                "installed user template",
                list(&["acme-forms/first-article", "check-sheet"]),
                report(Some("acme-forms"), ReportDocument::FirstArticle, None),
            ),
            (
                "missing user template falls back to the bundled one",
                list(&["gone/first-article", "check-sheet"]),
                report(None, ReportDocument::FirstArticle, Some("gone")),
            ),
            (
                "entries of unknown documents are skipped",
                list(&["acme-forms/invoice", "acme/special", "initial-sample"]),
                report(None, ReportDocument::InitialSample, None),
            ),
            ("only unknown entries", list(&["acme/special", "x"]), None),
        ];
        for (name, templates, expected) in cases {
            assert_eq!(profile_report(&templates, &installed), expected, "{name}");
        }
    }

    #[test]
    fn the_bundled_template_loads() {
        let template = report_template().unwrap();
        assert_eq!(template_ref(&template).id, REPORT_TEMPLATE);
    }
}
