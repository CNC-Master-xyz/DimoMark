//! The plan of an export, private to [`crate::run`] (D-23, T3.9, M3 decisions 15 and 17, MF F2): what to execute before
//! the snapshot is taken, which report info a report prints, and what to record after a report
//! exported as issued was written. The rules themselves live in [`dimo_report::issue`].
//!
//! - Ballooned PDF and characteristic list exported as issued: the numbering is locked before
//!   the snapshot, so the issued numbers are exactly the exported ones. The lock stays when the
//!   export fails afterwards. A project whose profile says `lock_on_issue = false`
//!   ([`Project::lock_on_issue`]) is not locked; nothing else about the export changes.
//! - Report, not issued (Save copy, Print, the preview): prints the stored report date or today
//!   ([`dimo_report::issue::report_date`]). An export stores today's date first when none is
//!   stored, as one undo step, so later exports print the same date (FR-EXP-11). The preview
//!   prints the same info without storing anything.
//! - Report exported as issued: prints [`dimo_report::issue::issued_info`] (company, inspector
//!   and date filled) and changes nothing before the write. After the write,
//!   [`record_command`] locks, stores the printed info and records the file in one undo step.

use dimo_core::{Command, LockReason, Project, ReportInfo, Sha256Hex, TemplateRef};
use dimo_report::issue::{
    IssueDefaults, IssuedFile, date_to_store, issue_command, issued_info, printed_info,
};

use crate::{ExportError, ExportFormat, bundled_template_ref};

/// What an export does around its render (see the module docs).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExportPlan {
    /// A command to execute as its own undo step before the snapshot: the numbering lock of an
    /// issued drawing or list export, or the report date a normal report export stores.
    pub(crate) before: Option<Command>,
    /// For a report: the report info it prints, to put into the snapshot. `None` for drawing
    /// and list exports.
    pub(crate) report_info: Option<ReportInfo>,
    /// True for a report exported as issued: record it with [`record_command`] once the file is
    /// written.
    pub(crate) issued: bool,
}

impl ExportPlan {
    /// `project` as the export prints it: with the report info of the plan.
    pub(crate) fn apply(&self, project: &mut Project) {
        if let Some(info) = &self.report_info {
            project.report_info.clone_from(info);
        }
    }
}

/// The plan of exporting `project` as `format`, issued or not, with `defaults` from the app
/// settings and today's date.
pub(crate) fn plan(
    project: &Project,
    format: ExportFormat,
    issued: bool,
    defaults: &IssueDefaults,
) -> ExportPlan {
    let info = &project.report_info;
    match (format.report().is_some(), issued) {
        (false, issued) => ExportPlan {
            // D-23: issuing locks, unless the profile of the project says otherwise.
            before: (issued && project.lock_on_issue()).then_some(Command::LockNumbering {
                reason: LockReason::IssuedReport,
            }),
            report_info: None,
            issued: false,
        },
        (true, false) => ExportPlan {
            before: date_to_store(info, &defaults.today)
                .map(|date| Command::UpdateReportInfo { values: vec![date] }),
            report_info: Some(printed_info(info, &defaults.today)),
            issued: false,
        },
        (true, true) => ExportPlan {
            before: None,
            report_info: Some(issued_info(info, defaults)),
            issued: true,
        },
    }
}

/// The one undo step that records a report written as issued (M3 decision 17): `project` is
/// the project now, `printed` the report info the file shows, `output_sha256` the hash of the
/// written file. Refused for a format that is not a report.
pub(crate) fn record_command(
    project: &Project,
    printed: &ReportInfo,
    format: ExportFormat,
    template: Option<TemplateRef>,
    output_sha256: Sha256Hex,
) -> Result<Command, ExportError> {
    let (document, file_format) = format.report().ok_or(ExportError::NotAReport(format))?;
    let kind = document
        .issued_kind()
        .ok_or(ExportError::NotIssuable(format))?;
    let file = IssuedFile {
        kind,
        format: file_format,
        template: match template {
            Some(template) => template,
            None => bundled_template_ref()?,
        },
        output_sha256,
    };
    Ok(issue_command(project, printed, file))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]
mod tests {
    #[path = "../../../../dimo-report/tests/common/fixture.rs"]
    mod fixture;

    use dimo_core::ReportInfoField;

    use super::*;

    fn defaults() -> IssueDefaults {
        IssueDefaults {
            company_name: "Muster GmbH".into(),
            inspector: "Anna".into(),
            today: "2026-10-13".into(),
        }
    }

    fn undated() -> dimo_core::Project {
        let mut project = fixture::project();
        project.report_info = ReportInfo {
            report_number: "IR-7".into(),
            ..ReportInfo::default()
        };
        project
    }

    #[test]
    fn drawing_and_list_exports_lock_only_when_issued() {
        let project = undated();
        for format in [
            ExportFormat::BalloonedPdf,
            ExportFormat::Csv,
            ExportFormat::Xlsx,
        ] {
            let plain = plan(&project, format, false, &defaults());
            assert_eq!(plain.before, None);
            assert_eq!(plain.report_info, None);
            let issued = plan(&project, format, true, &defaults());
            assert!(matches!(issued.before, Some(Command::LockNumbering { .. })));
            assert!(!issued.issued && issued.report_info.is_none());
        }
    }

    #[test]
    fn a_profile_can_switch_the_lock_off() {
        let mut project = undated();
        let mut profile = dimo_core::Profile::named("No lock");
        profile.numbering.lock_on_issue = false;
        project.profile = Some(profile);
        for format in [ExportFormat::BalloonedPdf, ExportFormat::Csv] {
            let issued = plan(&project, format, true, &defaults());
            assert_eq!(issued.before, None, "{format:?}");
        }
    }

    #[test]
    fn reports_print_one_date_and_store_it_only_when_not_issued() {
        let project = undated();
        for kind in [
            ExportFormat::CheckSheetPdf,
            ExportFormat::InspectionReportXlsx,
        ] {
            let plain = plan(&project, kind, false, &defaults());
            assert_eq!(
                plain.before,
                Some(Command::UpdateReportInfo {
                    values: vec![ReportInfoField::ReportDate("2026-10-13".into())]
                })
            );
            let printed = plain.report_info.unwrap();
            assert_eq!(printed.report_date, "2026-10-13");
            assert_eq!(printed.company_name, "", "only issuing fills the company");
            assert!(!plain.issued);

            let issued = plan(&project, kind, true, &defaults());
            assert_eq!(issued.before, None, "nothing changes before the write");
            assert!(issued.issued);
            let info = issued.report_info.unwrap();
            assert_eq!(info.report_date, printed.report_date, "the same date rule");
            assert_eq!(
                (info.company_name.as_str(), info.inspected_by.as_str()),
                ("Muster GmbH", "Anna")
            );
            assert_eq!(info.report_number, "IR-7");
        }
        // A stored date is printed and nothing is stored.
        let mut dated = project;
        dated.report_info.report_date = "2026-01-05".into();
        let plain = plan(&dated, ExportFormat::CheckSheetPdf, false, &defaults());
        assert_eq!(plain.before, None);
        assert_eq!(plain.report_info.unwrap().report_date, "2026-01-05");
        let mut applied = dated.clone();
        plan(&dated, ExportFormat::CheckSheetPdf, true, &defaults()).apply(&mut applied);
        assert_eq!(applied.report_info.report_date, "2026-01-05");
        assert_eq!(applied.report_info.company_name, "Muster GmbH");
    }

    #[test]
    fn records_are_for_reports_only() {
        let project = undated();
        let sha = Sha256Hex::of(b"file");
        assert!(matches!(
            record_command(&project, &project.report_info, ExportFormat::Csv, None, sha),
            Err(ExportError::NotAReport(ExportFormat::Csv))
        ));
        // Schema 5 has no issued record for the forms (FR-EXP-02, FR-EXP-03).
        for form in [
            ExportFormat::FirstArticlePdf,
            ExportFormat::InitialSampleXlsx,
        ] {
            assert!(matches!(
                record_command(&project, &project.report_info, form, None, sha),
                Err(ExportError::NotIssuable(f)) if f == form
            ));
        }
        let command = record_command(
            &project,
            &project.report_info,
            ExportFormat::InspectionReportPdf,
            None,
            sha,
        )
        .unwrap();
        let Command::Batch { commands } = command else {
            panic!("not a batch");
        };
        assert!(matches!(
            commands.last(),
            Some(Command::RecordIssuedReport { template, .. })
                if template.id == crate::REPORT_TEMPLATE
        ));
    }
}
