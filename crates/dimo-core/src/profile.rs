//! Customer profiles (data model 07 "Profiles and data files", FR-SET-01, FR-SET-02).
//!
//! A profile bundles customer specific behavior: numbering, balloon style, tolerance defaults,
//! classification markers and report templates. It is exchanged as a TOML file with one table
//! per section; `dimo_io::profile` reads and writes that file. This module holds the type, its
//! rules, and how a profile changes project settings
//! ([`Command::ApplyProfile`](crate::command::Command::ApplyProfile)).
//!
//! The project keeps the profile it was last given as a snapshot
//! ([`Project::profile`](crate::project::Project::profile)), so it opens the same on a machine
//! that does not have the profile file.

use rust_decimal::Decimal;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::balloon::{BalloonShape, BalloonStyle, Color};
use crate::decimal::decimal_schema;
use crate::project::{
    DecimalPlaceRule, InsertPolicy, MultiInstance, NumberingSettings, NumberingStrategy, Project,
    ProjectSettings, TableClass, UnitRounding,
};

/// Section `[profile]`: what the profile is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfileHeader {
    /// Name shown in the app, such as `Customer A, aerospace`. Trimmed, not empty, at most 200
    /// bytes.
    pub name: String,
}

/// Section `[numbering]` (FR-BAL-04, FR-BAL-07, FR-BAL-10, FR-BAL-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfileNumbering {
    /// Numbering strategy (D-21).
    pub strategy: NumberingStrategy,
    /// Numbering of multi-instance callouts (D-22).
    pub multi_instance: MultiInstance,
    /// Whether exporting a report as issued locks the numbering (D-23, data model
    /// `IssuedReport` "configurable"). Read with
    /// [`Project::lock_on_issue`](crate::project::Project::lock_on_issue).
    pub lock_on_issue: bool,
    /// How characteristics added while numbering is locked are numbered (D-23).
    pub insert_when_locked: InsertPolicy,
}

impl Default for ProfileNumbering {
    /// The defaults of a new project; issuing a report locks.
    fn default() -> Self {
        let settings = NumberingSettings::default();
        Self {
            strategy: settings.strategy,
            multi_instance: settings.multi_instance,
            lock_on_issue: true,
            insert_when_locked: settings.insert_when_locked,
        }
    }
}

/// Section `[balloon]` (D-24). The parts of the balloon style a profile sets; outline width,
/// fill and number color keep the project's values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfileBalloon {
    /// Outline shape.
    pub shape: BalloonShape,
    /// Diameter of a circle, height of a flag or rectangle, in mm. Finite and positive.
    pub size_mm: f64,
    /// Outline and leader color, `#RRGGBB`.
    pub color: Color,
    /// Whether a leader line is drawn.
    pub leader: bool,
}

impl Default for ProfileBalloon {
    /// The default balloon style (D-24).
    fn default() -> Self {
        let style = BalloonStyle::default();
        Self {
            shape: style.shape,
            size_mm: style.size_mm,
            color: style.outline_color,
            leader: style.leader,
        }
    }
}

/// One decimal place rule of a profile: a nominal written with `places` decimals gets `±tol`
/// (FR-TOL-06). In TOML: `{ places = 2, tol = "0.05" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfileDecimalRule {
    /// Decimal places of the nominal, 0 to 10.
    pub places: u32,
    /// Symmetric tolerance, positive, as a decimal string.
    #[serde(with = "crate::decimal::serde_str")]
    #[schemars(schema_with = "decimal_schema")]
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub tol: Decimal,
}

/// Section `[tolerance]` (FR-TOL-02, FR-TOL-06).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfileTolerance {
    /// General tolerance as written on drawings, such as `ISO 2768-mK`; empty for none. The
    /// tolerance engine resolves it to table and class when the profile is applied
    /// ([`Command::ApplyProfile`](crate::command::Command::ApplyProfile)); `dimo-core` does
    /// not know the tables.
    pub default_general: String,
    /// Decimal place rules, sorted by places, at most one per number of places.
    pub decimal_rules: Vec<ProfileDecimalRule>,
}

/// Section `[classification]` (D-26).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfileClassification {
    /// Texts or symbols next to a callout that mark it as critical, such as `CC` or `▼`.
    /// Each trimmed, not empty, at most 32 bytes, no duplicates. Recognition proposes the
    /// classification `critical` where it finds one.
    pub critical_markers: Vec<String>,
}

/// Section `[export]` (FR-SET-01 "templates").
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfileExport {
    /// IDs of the report templates the customer wants, in menu order. Each trimmed, not empty,
    /// at most 128 bytes, no duplicates. Empty means no preference.
    pub templates: Vec<String>,
}

/// A customer profile (data model "Profiles and data files", FR-SET-01).
///
/// The fields are the tables of the TOML file, in file order.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Profile {
    /// `[profile]`.
    pub profile: ProfileHeader,
    /// `[numbering]`.
    pub numbering: ProfileNumbering,
    /// `[balloon]`.
    pub balloon: ProfileBalloon,
    /// `[tolerance]`.
    pub tolerance: ProfileTolerance,
    /// `[classification]`.
    pub classification: ProfileClassification,
    /// `[export]`.
    pub export: ProfileExport,
}

impl Profile {
    /// A profile with default settings and the given name.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            profile: ProfileHeader { name: name.into() },
            ..Self::default()
        }
    }

    /// Checks the rules listed on the fields. Returns what is wrong.
    pub fn validate(&self) -> Result<(), &'static str> {
        let name = &self.profile.name;
        if name.is_empty() || name.trim() != name || name.len() > 200 {
            return Err("a profile needs a trimmed name of at most 200 bytes");
        }
        if !(self.balloon.size_mm.is_finite() && self.balloon.size_mm > 0.0) {
            return Err("the balloon size must be finite and positive");
        }
        let general = &self.tolerance.default_general;
        if general.trim() != general || general.len() > 64 {
            return Err("the general tolerance must be trimmed and at most 64 bytes");
        }
        let rules = &self.tolerance.decimal_rules;
        if !rules
            .iter()
            .all(|r| r.places <= UnitRounding::MAX_PLACES && r.tol > Decimal::ZERO)
        {
            return Err("decimal rules need 0 to 10 places and a positive tolerance");
        }
        if !rules.windows(2).all(|w| w[0].places < w[1].places) {
            return Err("decimal rules must be sorted by places, one per number of places");
        }
        list_ok(&self.classification.critical_markers, 32).map_err(
            |()| "critical markers must be trimmed, not empty, unique, at most 32 bytes",
        )?;
        list_ok(&self.export.templates, 128)
            .map_err(|()| "template ids must be trimmed, not empty, unique, at most 128 bytes")?;
        Ok(())
    }

    /// The profile that holds what `project` uses now (FR-SET-01 "save current settings as a
    /// profile"): numbering strategy, multi-instance numbering, insert policy and whether
    /// issuing locks; balloon shape, size, outline color and leader; the decimal place rules.
    /// `default_general` is the general tolerance as a designation, which the tolerance engine
    /// writes (`dimo-core` does not know tables). Critical markers and report templates are not
    /// project settings: they come from the profile snapshot of the project, if it has one.
    pub fn from_project(project: &Project, name: &str, default_general: &str) -> Self {
        let settings = &project.settings;
        let held = project.profile.clone().unwrap_or_default();
        Self {
            profile: ProfileHeader {
                name: name.trim().to_owned(),
            },
            numbering: ProfileNumbering {
                strategy: settings.numbering.strategy,
                multi_instance: settings.numbering.multi_instance,
                lock_on_issue: project.lock_on_issue(),
                insert_when_locked: settings.numbering.insert_when_locked,
            },
            balloon: ProfileBalloon {
                shape: settings.balloon_style.shape,
                size_mm: settings.balloon_style.size_mm,
                color: settings.balloon_style.outline_color.clone(),
                leader: settings.balloon_style.leader,
            },
            tolerance: ProfileTolerance {
                default_general: default_general.trim().to_owned(),
                decimal_rules: settings
                    .tolerance
                    .decimal_rules
                    .iter()
                    .map(|r| ProfileDecimalRule {
                        places: r.places,
                        tol: r.tolerance,
                    })
                    .collect(),
            },
            classification: held.classification,
            export: held.export,
        }
    }

    /// Writes what the profile says into project settings (FR-SET-01): numbering strategy,
    /// multi-instance numbering and insert policy; balloon shape, size, outline color and
    /// leader; the decimal place rules. Everything else stays: outline width, fill and number
    /// color, unit rounding, custom tables, and the general tolerances, which
    /// [`Command::ApplyProfile`](crate::command::Command::ApplyProfile) sets from its own
    /// arguments.
    pub fn apply_to(&self, settings: &mut ProjectSettings) {
        settings.numbering = NumberingSettings {
            strategy: self.numbering.strategy,
            multi_instance: self.numbering.multi_instance,
            insert_when_locked: self.numbering.insert_when_locked,
        };
        settings.balloon_style.shape = self.balloon.shape;
        settings.balloon_style.size_mm = self.balloon.size_mm;
        settings.balloon_style.outline_color = self.balloon.color.clone();
        settings.balloon_style.leader = self.balloon.leader;
        settings.tolerance.decimal_rules = self
            .tolerance
            .decimal_rules
            .iter()
            .map(|r| DecimalPlaceRule {
                places: r.places,
                tolerance: r.tol,
            })
            .collect();
    }
}

/// One thing a profile sets, as the summary of an application names it (FR-SET-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ProfileSetting {
    /// `[numbering] strategy`.
    NumberingStrategy,
    /// `[numbering] multi_instance`.
    MultiInstance,
    /// `[numbering] insert_when_locked`.
    InsertWhenLocked,
    /// `[numbering] lock_on_issue`.
    LockOnIssue,
    /// `[balloon] shape`.
    BalloonShape,
    /// `[balloon] size_mm`.
    BalloonSize,
    /// `[balloon] color`.
    BalloonColor,
    /// `[balloon] leader`.
    BalloonLeader,
    /// The size and angle part of `[tolerance] default_general`.
    GeneralTolerance,
    /// The geometric part of `[tolerance] default_general`.
    GeneralGeometric,
    /// `[tolerance] decimal_rules`.
    DecimalRules,
    /// `[classification] critical_markers`.
    CriticalMarkers,
    /// `[export] templates`.
    ReportTemplates,
}

/// Why a part of a profile is not applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// The numbering of the project is locked, so strategy and multi-instance numbering stay
    /// (D-23: numbers of a locked project are never given again or reordered).
    NumberingLocked,
    /// The general tolerance names a table or class that this build does not have.
    TableUnavailable,
    /// The general tolerance text is not a designation the tolerance engine knows.
    NotUnderstood,
    /// The settings of the project cannot be written as a profile entry (saving only).
    NotExpressible,
}

/// A part of a profile that is not applied, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfileSkip {
    /// The part.
    pub setting: ProfileSetting,
    /// Why it is left out.
    pub reason: SkipReason,
}

/// What applying a profile to a project would do (FR-SET-01), computed before the command runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct ProfilePreview {
    /// Settings whose value differs from the project's now, in the order of the profile file.
    pub changes: Vec<ProfileSetting>,
    /// Parts that are left out, with the reason.
    pub skipped: Vec<ProfileSkip>,
    /// Number of characteristics in the project. Applying changes no limit of them.
    pub characteristics: u32,
}

impl Profile {
    /// The project settings after [`Command::ApplyProfile`](crate::command::Command::ApplyProfile)
    /// with this profile: [`Profile::apply_to`], the resolved general tolerances where given,
    /// and, while the numbering of the project is locked, the numbering strategy and
    /// multi-instance numbering of the project unchanged (D-23). The policy for inserts while
    /// locked is applied, it only governs numbers given from now on.
    pub fn settings_after(
        &self,
        project: &Project,
        general: Option<&TableClass>,
        general_geometric: Option<&TableClass>,
    ) -> ProjectSettings {
        let mut settings = project.settings.clone();
        self.apply_to(&mut settings);
        if project.is_numbering_locked() {
            settings.numbering.strategy = project.settings.numbering.strategy;
            settings.numbering.multi_instance = project.settings.numbering.multi_instance;
        }
        if let Some(general) = general {
            settings.tolerance.general = Some(general.clone());
        }
        if let Some(geometric) = general_geometric {
            settings.tolerance.general_geometric = Some(geometric.clone());
        }
        settings
    }

    /// What applying this profile to `project` changes and leaves out. `general` and
    /// `general_geometric` are the resolved classes as for the command; `unresolved` lists the
    /// parts of `default_general` the caller could not resolve.
    pub fn preview(
        &self,
        project: &Project,
        general: Option<&TableClass>,
        general_geometric: Option<&TableClass>,
        unresolved: &[ProfileSkip],
    ) -> ProfilePreview {
        use ProfileSetting as S;
        let after = self.settings_after(project, general, general_geometric);
        let (now, then) = (&project.settings, &after);
        // What the project would hold as profile snapshot today.
        let held = project.profile.clone().unwrap_or_default();
        let candidates = [
            (
                S::NumberingStrategy,
                now.numbering.strategy != then.numbering.strategy,
            ),
            (
                S::MultiInstance,
                now.numbering.multi_instance != then.numbering.multi_instance,
            ),
            (
                S::InsertWhenLocked,
                now.numbering.insert_when_locked != then.numbering.insert_when_locked,
            ),
            (
                S::LockOnIssue,
                project.lock_on_issue() != self.numbering.lock_on_issue,
            ),
            (
                S::BalloonShape,
                now.balloon_style.shape != then.balloon_style.shape,
            ),
            (
                S::BalloonSize,
                now.balloon_style.size_mm.to_bits() != then.balloon_style.size_mm.to_bits(),
            ),
            (
                S::BalloonColor,
                now.balloon_style.outline_color != then.balloon_style.outline_color,
            ),
            (
                S::BalloonLeader,
                now.balloon_style.leader != then.balloon_style.leader,
            ),
            (
                S::GeneralTolerance,
                now.tolerance.general != then.tolerance.general,
            ),
            (
                S::GeneralGeometric,
                now.tolerance.general_geometric != then.tolerance.general_geometric,
            ),
            (
                S::DecimalRules,
                now.tolerance.decimal_rules != then.tolerance.decimal_rules,
            ),
            (
                S::CriticalMarkers,
                held.classification != self.classification,
            ),
            (S::ReportTemplates, held.export != self.export),
        ];
        let mut skipped: Vec<ProfileSkip> = unresolved.to_vec();
        if project.is_numbering_locked() {
            let wanted = &self.numbering;
            let kept = &project.settings.numbering;
            for (setting, differs) in [
                (S::NumberingStrategy, wanted.strategy != kept.strategy),
                (
                    S::MultiInstance,
                    wanted.multi_instance != kept.multi_instance,
                ),
            ] {
                if differs {
                    skipped.push(ProfileSkip {
                        setting,
                        reason: SkipReason::NumberingLocked,
                    });
                }
            }
        }
        ProfilePreview {
            changes: candidates
                .into_iter()
                .filter_map(|(setting, differs)| differs.then_some(setting))
                .collect(),
            skipped,
            characteristics: u32::try_from(project.characteristics.len()).unwrap_or(u32::MAX),
        }
    }
}

/// Entries trimmed, not empty, unique and at most `max` bytes; at most 100 entries.
fn list_ok(list: &[String], max: usize) -> Result<(), ()> {
    let entries_ok = list
        .iter()
        .all(|e| !e.is_empty() && e.trim() == e && e.len() <= max);
    let mut sorted: Vec<&String> = list.iter().collect();
    sorted.sort();
    sorted.dedup();
    if entries_ok && sorted.len() == list.len() && list.len() <= 100 {
        Ok(())
    } else {
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Profile {
        Profile {
            numbering: ProfileNumbering {
                strategy: NumberingStrategy::View,
                multi_instance: MultiInstance::SubNumber,
                lock_on_issue: false,
                insert_when_locked: InsertPolicy::SubNumber,
            },
            balloon: ProfileBalloon {
                shape: BalloonShape::Flag,
                size_mm: 6.0,
                color: Color::parse("#0050ff").unwrap(),
                leader: false,
            },
            tolerance: ProfileTolerance {
                default_general: "ISO 2768-mK".into(),
                decimal_rules: vec![
                    ProfileDecimalRule {
                        places: 1,
                        tol: Decimal::new(1, 1),
                    },
                    ProfileDecimalRule {
                        places: 2,
                        tol: Decimal::new(5, 2),
                    },
                ],
            },
            classification: ProfileClassification {
                critical_markers: vec!["CC".into(), "▼".into()],
            },
            export: ProfileExport {
                templates: vec!["check-sheet".into()],
            },
            ..Profile::named("Customer A, aerospace")
        }
    }

    #[test]
    fn profiles_are_checked() {
        assert_eq!(sample().validate(), Ok(()));
        assert!(Profile::default().validate().is_err(), "no name");
        let broken: [fn(&mut Profile); 7] = [
            |p| p.profile.name = " x".into(),
            |p| p.balloon.size_mm = 0.0,
            |p| p.balloon.size_mm = f64::NAN,
            |p| p.tolerance.decimal_rules.reverse(),
            |p| p.tolerance.decimal_rules[0].tol = Decimal::ZERO,
            |p| p.classification.critical_markers.push("CC".into()),
            |p| p.export.templates.push(String::new()),
        ];
        for (i, edit) in broken.iter().enumerate() {
            let mut profile = sample();
            edit(&mut profile);
            assert!(profile.validate().is_err(), "case {i}");
        }
    }

    #[test]
    fn applying_sets_what_the_profile_names_and_keeps_the_rest() {
        let mut settings = ProjectSettings::default();
        settings.balloon_style.outline_mm = 0.5;
        settings.tolerance.unit_rounding.mm_places = 2;
        let before = settings.clone();
        sample().apply_to(&mut settings);
        assert_eq!(settings.numbering.strategy, NumberingStrategy::View);
        assert_eq!(settings.numbering.multi_instance, MultiInstance::SubNumber);
        assert_eq!(settings.balloon_style.shape, BalloonShape::Flag);
        assert_eq!(settings.balloon_style.outline_color.as_str(), "#0050FF");
        assert!(!settings.balloon_style.leader);
        assert_eq!(settings.tolerance.decimal_rules.len(), 2);
        assert_eq!(
            settings.balloon_style.outline_mm,
            before.balloon_style.outline_mm
        );
        assert_eq!(
            settings.balloon_style.fill_color,
            before.balloon_style.fill_color
        );
        assert_eq!(
            settings.tolerance.unit_rounding,
            before.tolerance.unit_rounding
        );
        assert_eq!(settings.tolerance.general, None);
    }
}
