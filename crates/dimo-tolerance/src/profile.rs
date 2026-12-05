//! General tolerances of a customer profile (FR-SET-01): the text `default_general` of a profile,
//! such as `ISO 2768-mK`, and the table classes of the project settings, in both directions.
//!
//! `dimo-core` does not know tables, so the profile keeps the designation as it is written on
//! drawings. [`resolve_general`] maps it to the classes the command
//! [`ApplyProfile`](dimo_core::Command::ApplyProfile) takes and says which part the tables of
//! this build cannot give. [`designation_of`] writes the settings of a project back as a
//! designation, for "save current settings as profile". [`designation_options`] lists the
//! designations a profile editor can offer.

use dimo_core::derivation::TableRef;
use dimo_core::profile::{ProfileSetting, ProfileSkip, SkipReason};
use dimo_core::project::TableClass;

use crate::general::{
    ClassChoice, GeneralDesignation, ISO_2768_1, ISO_2768_2, ISO_9013, ISO_13920,
};
use crate::load::TableSet;

/// A designation resolved against the tables of this build.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GeneralResolution {
    /// Class for sizes and angles, if the designation names one and the table has it.
    pub general: Option<TableClass>,
    /// Class of the general geometric tolerances, if named and available.
    pub general_geometric: Option<TableClass>,
    /// Parts that could not be resolved. Empty for an empty designation.
    pub skipped: Vec<ProfileSkip>,
}

/// Resolves `designation` (the `default_general` text of a profile) against `tables`. Empty
/// text means no preference and gives an empty result. A part whose table or class is not in
/// `tables` (a draft table in a release build, a class the table lacks) is listed in
/// `skipped` as [`SkipReason::TableUnavailable`]; the other part still resolves. Text that is
/// no designation is one [`SkipReason::NotUnderstood`] entry for the general tolerance.
pub fn resolve_general(designation: &str, tables: &TableSet) -> GeneralResolution {
    let mut resolution = GeneralResolution::default();
    if designation.trim().is_empty() {
        return resolution;
    }
    let Some(parsed) = GeneralDesignation::parse(designation) else {
        resolution.skipped.push(ProfileSkip {
            setting: ProfileSetting::GeneralTolerance,
            reason: SkipReason::NotUnderstood,
        });
        return resolution;
    };
    let mut resolve = |choice: Option<&ClassChoice>, geometric: bool| {
        let choice = choice?;
        let table = tables.get(choice.table);
        let classes = table.map(|t| {
            if geometric {
                t.geometric_classes()
            } else {
                t.classes()
            }
        });
        match (table, classes) {
            (Some(table), Some(classes)) if classes.contains(&choice.class) => Some(TableClass {
                table: TableRef {
                    id: table.id().to_owned(),
                    version: table.header().version,
                },
                class: choice.class.clone(),
            }),
            _ => {
                resolution.skipped.push(ProfileSkip {
                    setting: if geometric {
                        ProfileSetting::GeneralGeometric
                    } else {
                        ProfileSetting::GeneralTolerance
                    },
                    reason: SkipReason::TableUnavailable,
                });
                None
            }
        }
    };
    let general = resolve(parsed.dimensional.as_ref(), false);
    let geometric = resolve(parsed.geometric.as_ref(), true);
    resolution.general = general;
    resolution.general_geometric = geometric;
    resolution
}

/// A designation written from project settings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WrittenDesignation {
    /// The text, empty if nothing can be written.
    pub text: String,
    /// Settings that the text does not carry: a class of a company table, or a combination of
    /// two standards that no designation names.
    pub lost: Vec<ProfileSetting>,
}

/// Writes the general tolerance settings of a project as one designation, such as
/// `ISO 2768-mK`. The text reads back to the same classes with [`resolve_general`]. What no
/// designation can say goes to `lost`: classes of other tables than the shipped general
/// tables, and a geometric class from another standard than the size class.
pub fn designation_of(
    general: Option<&TableClass>,
    geometric: Option<&TableClass>,
) -> WrittenDesignation {
    let mut out = WrittenDesignation::default();
    let known = |c: &TableClass| {
        matches!(
            c.table.id.as_str(),
            ISO_2768_1 | ISO_2768_2 | ISO_13920 | ISO_9013
        )
    };
    let general = general.filter(|c| {
        let ok = known(c) && c.table.id != ISO_2768_2;
        if !ok {
            out.lost.push(ProfileSetting::GeneralTolerance);
        }
        ok
    });
    let geometric = geometric.filter(|c| {
        let ok = c.table.id == ISO_2768_2 || c.table.id == ISO_13920;
        if !ok {
            out.lost.push(ProfileSetting::GeneralGeometric);
        }
        ok
    });
    // One standard per designation: the size class decides, a geometric class of another
    // standard stays out.
    let family = |id: &str| match id {
        ISO_2768_1 | ISO_2768_2 => Some(ISO_2768_1),
        ISO_13920 => Some(ISO_13920),
        ISO_9013 => Some(ISO_9013),
        _ => None,
    };
    let geometric = match (general, geometric) {
        (Some(g), Some(geo)) if family(&g.table.id) != family(&geo.table.id) => {
            out.lost.push(ProfileSetting::GeneralGeometric);
            None
        }
        _ => geometric,
    };
    let anchor = general.or(geometric).map(|c| c.table.id.as_str());
    let (prefix, dimensional, geo) = match anchor.and_then(family) {
        Some(ISO_2768_1) => ("ISO 2768-", general, geometric),
        Some(ISO_13920) => ("ISO 13920-", general, geometric),
        Some(ISO_9013) => ("ISO 9013-", general, None),
        _ => return out,
    };
    out.text = format!(
        "{prefix}{}{}",
        dimensional.map_or("", |c| c.class.as_str()),
        geo.map_or("", |c| c.class.as_str())
    );
    out
}

/// A designation a profile can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignationOption {
    /// The text as it is stored in the profile.
    pub text: String,
    /// True if a table it uses is a draft (D-43).
    pub draft: bool,
}

/// Every designation `tables` can resolve completely: the ISO 2768 classes alone and with a
/// geometric class (`ISO 2768-m`, `ISO 2768-K`, `ISO 2768-mK`), the same for ISO 13920, and the
/// ISO 9013 classes. Standards whose table is not in `tables` are left out. In the order of
/// the tables.
pub fn designation_options(tables: &TableSet) -> Vec<DesignationOption> {
    let family = |dimensional: &str, geometric: &str| -> Vec<DesignationOption> {
        let dim_table = tables.get(dimensional);
        let geo_table = tables.get(geometric);
        let dims: Vec<Option<TableClass>> = std::iter::once(None)
            .chain(dim_table.iter().flat_map(|t| {
                t.classes()
                    .into_iter()
                    .map(|class| Some(class_of(t.id(), t.header().version, class)))
            }))
            .collect();
        let geos: Vec<Option<TableClass>> = std::iter::once(None)
            .chain(geo_table.iter().flat_map(|t| {
                t.geometric_classes()
                    .into_iter()
                    .map(|class| Some(class_of(t.id(), t.header().version, class)))
            }))
            .collect();
        let mut options = Vec::new();
        for dim in &dims {
            for geo in &geos {
                if dim.is_none() && geo.is_none() {
                    continue;
                }
                let text = designation_of(dim.as_ref(), geo.as_ref()).text;
                let is_draft = [dim, geo]
                    .into_iter()
                    .flatten()
                    .any(|c| tables.get(&c.table.id).is_some_and(|t| t.is_draft()));
                options.push(DesignationOption {
                    text,
                    draft: is_draft,
                });
            }
        }
        options
    };
    let mut options = family(ISO_2768_1, ISO_2768_2);
    options.extend(family(ISO_13920, ISO_13920));
    options.extend(family(ISO_9013, ""));
    options
}

fn class_of(id: &str, version: u32, class: String) -> TableClass {
    TableClass {
        table: TableRef {
            id: id.to_owned(),
            version,
        },
        class,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;

    fn tables() -> TableSet {
        TableSet::new(
            crate::load::load_dir(
                &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/tolerances"),
            )
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn designations_resolve_to_classes_and_back() {
        let tables = tables();
        for text in [
            "ISO 2768-mK",
            "ISO 2768-f",
            "ISO 2768-L",
            "ISO 13920-BF",
            "ISO 13920-C",
            "ISO 9013-2",
        ] {
            let r = resolve_general(text, &tables);
            assert!(r.skipped.is_empty(), "{text}: {:?}", r.skipped);
            let written = designation_of(r.general.as_ref(), r.general_geometric.as_ref());
            assert_eq!(written.text, text);
            assert!(written.lost.is_empty());
        }
        let r = resolve_general("ISO 2768-mK", &tables);
        assert_eq!(r.general.unwrap().class, "m");
        assert_eq!(r.general_geometric.unwrap().table.id, ISO_2768_2);
    }

    #[test]
    fn what_the_tables_lack_is_reported_per_part() {
        // Only the size table: the geometric part of the designation is unavailable.
        let all = tables();
        let mut only_sizes = Vec::new();
        for id in [ISO_2768_1] {
            only_sizes.push(all.get(id).unwrap().clone());
        }
        let only_sizes = TableSet::new(only_sizes).unwrap();
        let r = resolve_general("ISO 2768-mK", &only_sizes);
        assert_eq!(r.general.unwrap().class, "m");
        assert_eq!(r.general_geometric, None);
        assert_eq!(
            r.skipped,
            [ProfileSkip {
                setting: ProfileSetting::GeneralGeometric,
                reason: SkipReason::TableUnavailable
            }]
        );
        let r = resolve_general("ISO 13920-BF", &only_sizes);
        assert!(r.general.is_none() && r.general_geometric.is_none());
        assert_eq!(r.skipped.len(), 2);
        let r = resolve_general("ISO banana", &all);
        assert_eq!(r.skipped[0].reason, SkipReason::NotUnderstood);
        assert_eq!(resolve_general("", &all), GeneralResolution::default());
    }

    #[test]
    fn settings_that_no_designation_names_are_reported() {
        let sizes = class_of(ISO_2768_1, 1, "m".into());
        let welded = class_of(ISO_13920, 1, "F".into());
        let company = class_of("company", 1, "x".into());
        let mixed = designation_of(Some(&sizes), Some(&welded));
        assert_eq!(mixed.text, "ISO 2768-m");
        assert_eq!(mixed.lost, [ProfileSetting::GeneralGeometric]);
        let custom = designation_of(Some(&company), None);
        assert_eq!(custom.text, "");
        assert_eq!(custom.lost, [ProfileSetting::GeneralTolerance]);
        assert_eq!(designation_of(None, None), WrittenDesignation::default());
    }

    #[test]
    fn every_option_resolves() {
        let tables = tables();
        let options = designation_options(&tables);
        assert!(options.len() > 40, "{}", options.len());
        for option in &options {
            let r = resolve_general(&option.text, &tables);
            assert!(r.skipped.is_empty(), "{}", option.text);
            assert!(r.general.is_some() || r.general_geometric.is_some());
        }
        let texts: Vec<_> = options.iter().map(|o| o.text.as_str()).collect();
        assert!(texts.contains(&"ISO 2768-mK") && texts.contains(&"ISO 2768-m"));
        let unique: std::collections::BTreeSet<_> = texts.iter().collect();
        assert_eq!(unique.len(), texts.len());
    }
}
