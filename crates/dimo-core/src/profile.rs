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
    DecimalPlaceRule, InsertPolicy, MultiInstance, NumberingSettings, NumberingStrategy,
    ProjectSettings, UnitRounding,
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
