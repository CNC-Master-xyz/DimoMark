//! Progress of the guided example (NFR-UX-02, R.8).
//!
//! The guided example is a short list of steps on the demo drawing. A step counts as done when
//! the project holds what the step produces, so the list never needs a state of its own and is
//! right again after undo, after closing and after opening the project another day. The frontend
//! shows the list and never decides a step itself (rule 2).

use serde::{Deserialize, Serialize};

use crate::characteristic::Origin;
use crate::project::Project;
use crate::sheet::Sha256Hex;

/// One step of the guided example, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GuideStep {
    /// Open the demo drawing as a new project.
    OpenDemo,
    /// Place a balloon by hand.
    PlaceBalloon,
    /// Draw a box around a dimension and accept the proposal.
    BoxSelect,
    /// See where limits come from: a characteristic has limits and their rule.
    Tolerance,
    /// Enter a measured value for a part.
    Measure,
    /// Export a report.
    Report,
}

impl GuideStep {
    /// All steps in order.
    pub const ALL: [Self; 6] = [
        Self::OpenDemo,
        Self::PlaceBalloon,
        Self::BoxSelect,
        Self::Tolerance,
        Self::Measure,
        Self::Report,
    ];
}

/// A step and whether the project shows it as done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct GuideStepState {
    /// The step.
    pub step: GuideStep,
    /// Whether it is done.
    pub done: bool,
}

/// The steps of the guided example with their state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct GuideProgress {
    /// Whether the open project is on the demo drawing. The other steps count only then.
    pub on_demo: bool,
    /// Every step in order.
    pub steps: Vec<GuideStepState>,
    /// Whether every step is done.
    pub complete: bool,
}

/// The progress of the guided example for `project` (`None`: no project is open). `demo` is the
/// SHA-256 of the demo drawing; on any other drawing no step is done.
pub fn guide_progress(project: Option<&Project>, demo: &Sha256Hex) -> GuideProgress {
    let project = project.filter(|p| p.current_revision().is_some_and(|r| r.sha256 == *demo));
    let done = |step: GuideStep| {
        let Some(p) = project else {
            return false;
        };
        match step {
            GuideStep::OpenDemo => true,
            GuideStep::PlaceBalloon => p.characteristics.iter().any(|c| c.origin == Origin::Manual),
            GuideStep::BoxSelect => p
                .characteristics
                .iter()
                .any(|c| c.origin == Origin::BoxSelect),
            GuideStep::Tolerance => p.characteristics.iter().any(|c| {
                c.derivation.is_some() && (c.upper_limit.is_some() || c.lower_limit.is_some())
            }),
            GuideStep::Measure => !p.results.is_empty(),
            // A report export stores the report date first (T3.9); an issued one is recorded.
            GuideStep::Report => {
                !p.report_info.report_date.trim().is_empty() || !p.issued_reports.is_empty()
            }
        }
    };
    let steps: Vec<GuideStepState> = GuideStep::ALL
        .into_iter()
        .map(|step| GuideStepState {
            step,
            done: done(step),
        })
        .collect();
    GuideProgress {
        on_demo: project.is_some(),
        complete: steps.iter().all(|s| s.done),
        steps,
    }
}
