//! First article inspection forms and the initial sample inspection report (FR-EXP-02,
//! FR-EXP-03, D-31).
//!
//! Both documents use DimoMark's own layouts (D-31). They carry the information the public
//! standards ask for (first article inspection: forms 1 to 3 for the part and its documents,
//! materials and processes, and the characteristics; initial sample report: cover sheet with
//! part data, reason for submission and decisions, then the results), but reproduce no form
//! graphics or text. Users
//! who need a customer's exact form use a spreadsheet template (FR-EXP-05).
//!
//! [`FormModel::build`] reads the project like the inspection report ([`ReportModel`]): the same
//! header, samples, rows, verdicts, signatures and flags, every value already text (rule 5).
//! It adds what the forms print on top: the drawing number, material and general tolerance read
//! from the title block of the current revision, and the reference location (sheet and zone) of
//! every characteristic. Fields the project has no data for (supplier code, reason for
//! submission, specifications, customer decisions) are left empty in the layout for the user
//! to fill in by hand. Same project, same data (FR-EXP-11).
//!
//! The data format is documented in `data/templates/README.md`; its JSON Schema is
//! `docs/schema/form-data.schema.json` ([`form_data_schema_json`]).

mod xlsx;

use dimo_core::{
    Characteristic, Language, Project, ReportKind, Sheet, TitleBlockKey, measured_characteristics,
};
use schemars::JsonSchema;
use serde::Serialize;

use crate::model::{
    ColumnBlock, Flags, Header, LanguageCode, Row, SampleColumn, Signatures, Summary, parse_date,
    sort_keys, table_name,
};
use crate::{ReportDate, ReportDocument, ReportError, ReportModel, ReportOptions, TemplateSet};

pub use xlsx::render_form_xlsx;

/// Version of the form data format. Increased when a field is removed or changes meaning.
pub const FORM_DATA_FORMAT_VERSION: u32 = 1;

/// Which form document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FormKind {
    /// First article inspection forms 1 to 3 (FR-EXP-02).
    FirstArticle,
    /// Initial sample inspection report (FR-EXP-03).
    InitialSample,
}

impl FormKind {
    /// The form of a report document; `None` for the check sheet and the inspection report.
    pub const fn of(document: ReportDocument) -> Option<Self> {
        match document {
            ReportDocument::FirstArticle => Some(Self::FirstArticle),
            ReportDocument::InitialSample => Some(Self::InitialSample),
            ReportDocument::CheckSheet | ReportDocument::InspectionReport => None,
        }
    }

    /// The report document of this form.
    pub const fn document(self) -> ReportDocument {
        match self {
            Self::FirstArticle => ReportDocument::FirstArticle,
            Self::InitialSample => ReportDocument::InitialSample,
        }
    }
}

/// What to build a form for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormOptions {
    /// Which form.
    pub kind: FormKind,
    /// Report language (D-32): decides the decimal separator.
    pub language: Language,
    /// Date used when the report info has no report date, as for [`ReportOptions`].
    pub fallback_date: Option<dimo_core::Timestamp>,
}

impl FormOptions {
    /// Options for `kind` in `language` without a fallback date.
    pub fn new(kind: FormKind, language: Language) -> Self {
        Self {
            kind,
            language,
            fallback_date: None,
        }
    }
}

/// What the drawing of the current revision says in its title block (FR-DOC-08). Each value is
/// the field of the first sheet that has it, as read or typed, or empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DrawingFields {
    /// Part or drawing number as printed in the title block.
    pub number: String,
    /// Material as printed.
    pub material: String,
    /// General tolerance as printed, such as `ISO 2768-mK`. Without it in the title block the
    /// general tolerance of the project settings, such as `ISO 2768-1 m, ISO 2768-2 K`.
    pub general_tolerance: String,
    /// Number of sheets of the current revision, as text.
    pub sheets: String,
}

/// One measured characteristic with its place on the drawing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct FormRow {
    /// The row as the inspection report prints it.
    #[serde(flatten)]
    pub row: Row,
    /// Sheet number from 1 of the first balloon on the current revision, else of the region the
    /// characteristic was read from; empty if neither is on a current sheet.
    pub sheet: String,
    /// Zone of that balloon (or of the center of that region) in the zone grid of its sheet,
    /// such as `B3`; empty without a grid or outside it.
    pub zone: String,
}

/// The data of one form, serialized as the template's `/data.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(
    title = "DimoMark form data",
    description = "Data of a first article inspection report or an initial sample inspection \
    report as passed to report templates (/data.json). Every printed value is text."
)]
pub struct FormModel {
    /// Data format version, [`FORM_DATA_FORMAT_VERSION`].
    pub format_version: u32,
    /// Which form.
    pub document: FormKind,
    /// Report language; also passed to the template as `sys.inputs.lang`.
    #[schemars(with = "LanguageCode")]
    pub language: Language,
    /// Page header, as in the inspection report.
    pub header: Header,
    /// Title block fields of the current drawing revision.
    pub drawing: DrawingFields,
    /// Overall result over all samples; the dimensional result of the initial sample report.
    pub summary: Summary,
    /// The samples (parts) in order. A first article report prints form 3 once per sample.
    pub samples: Vec<SampleColumn>,
    /// Column blocks of the samples, at least one.
    pub column_blocks: Vec<ColumnBlock>,
    /// Measured characteristics in number order.
    pub rows: Vec<FormRow>,
    /// Remarks from the report info, line breaks kept.
    pub remarks: String,
    /// Inspected by and approved by.
    pub signatures: Signatures,
    /// Notes to print.
    pub flags: Flags,
}

impl FormModel {
    /// Builds the form data of `project` with its current evaluation.
    pub fn build(project: &Project, options: &FormOptions) -> Result<Self, ReportError> {
        let report = ReportModel::build(
            project,
            &ReportOptions {
                fallback_date: options.fallback_date.clone(),
                ..ReportOptions::new(ReportKind::InspectionReport, options.language)
            },
        )?;
        // `ReportModel` lists exactly the measured characteristics in this order.
        let rows = measured_characteristics(project)
            .into_iter()
            .zip(report.rows)
            .map(|(c, row)| {
                let (sheet, zone) = location(project, c);
                FormRow { row, sheet, zone }
            })
            .collect();
        Ok(Self {
            format_version: FORM_DATA_FORMAT_VERSION,
            document: options.kind,
            language: options.language,
            header: report.header,
            drawing: drawing_fields(project),
            summary: report.summary,
            samples: report.samples,
            column_blocks: report.column_blocks,
            rows,
            remarks: report.remarks,
            signatures: report.signatures,
            flags: report.flags,
        })
    }

    /// The model as the JSON value passed to the template.
    pub fn to_json(&self) -> Result<serde_json::Value, ReportError> {
        Ok(serde_json::to_value(self)?)
    }

    /// The report date as a calendar date for the PDF metadata, if it is a valid date.
    pub fn date(&self) -> Option<ReportDate> {
        parse_date(&self.header.report_date)
    }
}

/// Renders `model` with the matching document of `template` (`first-article`,
/// `initial-sample`), in the model's language, with the report date as PDF creation date.
pub fn render_form(template: &TemplateSet, model: &FormModel) -> Result<Vec<u8>, ReportError> {
    let data = model.to_json()?;
    crate::render_pdf(
        template,
        &crate::RenderRequest {
            document: model.document.document().name(),
            data: &data,
            language: model.language,
            date: model.date(),
        },
    )
}

/// The JSON Schema of the form data ([`FormModel`]), keys sorted, pretty printed with a final
/// newline, as published in `docs/schema/form-data.schema.json`.
pub fn form_data_schema_json() -> String {
    let schema = sort_keys(schemars::schema_for!(FormModel).to_value());
    // Serializing a `Value` cannot fail: all keys are strings.
    let mut text = serde_json::to_string_pretty(&schema).unwrap_or_default();
    text.push('\n');
    text
}

/// The sheets of the current revision.
fn current_sheets(project: &Project) -> &[Sheet] {
    project
        .current_revision()
        .map_or(&[], |revision| revision.sheets.as_slice())
}

fn drawing_fields(project: &Project) -> DrawingFields {
    let sheets = current_sheets(project);
    let field = |key: TitleBlockKey| {
        sheets
            .iter()
            .find_map(|s| s.title_block.as_ref()?.field(key))
            .map_or_else(String::new, |f| f.text.clone())
    };
    let mut general_tolerance = field(TitleBlockKey::GeneralTolerance);
    if general_tolerance.is_empty() {
        general_tolerance = settings_tolerance(project);
    }
    DrawingFields {
        number: field(TitleBlockKey::PartNumber),
        material: field(TitleBlockKey::Material),
        general_tolerance,
        sheets: sheets.len().to_string(),
    }
}

/// The general tolerances of the project settings as text: size and angle, then geometric.
fn settings_tolerance(project: &Project) -> String {
    let settings = &project.settings.tolerance;
    [&settings.general, &settings.general_geometric]
        .into_iter()
        .flatten()
        .map(|t| format!("{} {}", table_name(&t.table), t.class))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Sheet number and zone of `c` on the current revision: its first balloon there, else the
/// first region it was read from there.
fn location(project: &Project, c: &Characteristic) -> (String, String) {
    let current = |id| project.sheet(id).filter(|_| project.is_current_sheet(id));
    let at = project
        .balloons_of(c.id)
        .find_map(|b| Some((current(b.sheet)?, b.position)))
        .or_else(|| {
            c.sources
                .iter()
                .find_map(|s| Some((current(s.sheet)?, s.region.center)))
        });
    let Some((sheet, point)) = at else {
        return (String::new(), String::new());
    };
    let zone = sheet
        .zone_grid
        .as_ref()
        .and_then(|grid| grid.zone_at(point))
        .map_or_else(String::new, |(row, column)| format!("{row}{column}"));
    ((sheet.index + 1).to_string(), zone)
}
