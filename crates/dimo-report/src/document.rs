//! The report documents the export can write (FR-EXP-02, FR-EXP-03, FR-EXP-04, D-30, D-31).
//!
//! [`ReportDocument`] is what the Report tab chooses and what a profile names. It is not stored
//! in the project: an issued report records a [`ReportKind`], which schema 5 has for the check
//! sheet and the inspection report only. The first article forms and the initial sample report
//! therefore have no [`ReportDocument::issued_kind`] and cannot be exported as issued yet.

use dimo_core::ReportKind;
use serde::{Deserialize, Serialize};

/// A document of the bundled report template set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ReportDocument {
    /// Characteristic list with empty result columns for printing (D-30).
    CheckSheet,
    /// Results, verdicts and approval (D-30).
    InspectionReport,
    /// First article inspection forms 1 to 3 (FR-EXP-02, D-31).
    FirstArticle,
    /// Initial sample inspection report with cover sheet and results (FR-EXP-03, D-31).
    InitialSample,
}

impl ReportDocument {
    /// Every document, in menu order.
    pub const ALL: [Self; 4] = [
        Self::CheckSheet,
        Self::InspectionReport,
        Self::FirstArticle,
        Self::InitialSample,
    ];

    /// The kind an issued report of this document records; `None` for the forms, which the
    /// project format cannot record yet.
    pub const fn issued_kind(self) -> Option<ReportKind> {
        match self {
            Self::CheckSheet => Some(ReportKind::CheckSheet),
            Self::InspectionReport => Some(ReportKind::InspectionReport),
            Self::FirstArticle | Self::InitialSample => None,
        }
    }

    /// The report whose data the document prints: the forms print results like the inspection
    /// report, so its checks and warnings apply to them.
    pub const fn results_kind(self) -> ReportKind {
        match self {
            Self::CheckSheet => ReportKind::CheckSheet,
            Self::InspectionReport | Self::FirstArticle | Self::InitialSample => {
                ReportKind::InspectionReport
            }
        }
    }

    /// True for the first article forms and the initial sample report.
    pub const fn is_form(self) -> bool {
        matches!(self, Self::FirstArticle | Self::InitialSample)
    }

    /// Name of the document in the template manifest (`template.toml`), which is also the name a
    /// profile lists it under.
    pub const fn name(self) -> &'static str {
        match self {
            Self::CheckSheet => "check-sheet",
            Self::InspectionReport => "inspection-report",
            Self::FirstArticle => "first-article",
            Self::InitialSample => "initial-sample",
        }
    }
}

impl From<ReportKind> for ReportDocument {
    fn from(kind: ReportKind) -> Self {
        match kind {
            ReportKind::CheckSheet => Self::CheckSheet,
            ReportKind::InspectionReport => Self::InspectionReport,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_of_issued_kinds_map_back() {
        for kind in [ReportKind::CheckSheet, ReportKind::InspectionReport] {
            let document = ReportDocument::from(kind);
            assert_eq!(document.issued_kind(), Some(kind));
            assert_eq!(document.results_kind(), kind);
            assert_eq!(document.name(), crate::document_name(kind));
            assert!(!document.is_form());
        }
        for form in [ReportDocument::FirstArticle, ReportDocument::InitialSample] {
            assert_eq!(form.issued_kind(), None);
            assert_eq!(form.results_kind(), ReportKind::InspectionReport);
            assert!(form.is_form());
        }
    }

    #[test]
    fn wire_names_match_the_report_kinds() {
        let names: Vec<String> = ReportDocument::ALL
            .iter()
            .map(|d| serde_json::to_string(d).unwrap_or_default())
            .collect();
        assert_eq!(
            names,
            [
                "\"check_sheet\"",
                "\"inspection_report\"",
                "\"first_article\"",
                "\"initial_sample\""
            ]
        );
        for kind in [ReportKind::CheckSheet, ReportKind::InspectionReport] {
            assert_eq!(
                serde_json::to_string(&kind).ok(),
                serde_json::to_string(&ReportDocument::from(kind)).ok()
            );
        }
    }
}
