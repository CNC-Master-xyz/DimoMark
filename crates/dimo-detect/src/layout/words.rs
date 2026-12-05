//! The words of the layout analysis: field labels, unit and projection phrases, revision table
//! headers and view name words (FR-DOC-08, FR-REC-12 style).
//!
//! They live in a data file, `data/layout/title-block-labels.toml`, not in code. The shipped
//! file is embedded; a user file in the same format adds entries ([`LayoutWords::extend`]).
//! The format is described at the top of the shipped file.

use dimo_core::characteristic::Unit;
use serde::Deserialize;

use super::{Projection, TitleFieldKind};

const SHIPPED: &str = include_str!("../../../../data/layout/title-block-labels.toml");

/// The format version this code reads.
pub const LAYOUT_WORDS_FORMAT_VERSION: u32 = 1;

/// Why a words file was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LayoutWordsError {
    /// The file is not valid TOML or has unknown keys.
    #[error("layout words file: {0}")]
    Parse(String),
    /// The file has a format version this build cannot read.
    #[error("layout words file has format version {found}, this version reads {expected}")]
    Version {
        /// Version in the file.
        found: u32,
        /// Version this build reads.
        expected: u32,
    },
    /// A field entry names a kind that does not exist.
    #[error("layout words file: unknown field kind `{0}`")]
    Kind(String),
    /// A units entry names a unit other than `mm` or `in`.
    #[error("layout words file: unknown unit `{0}`")]
    Unit(String),
    /// A projection entry names a method other than `first_angle` or `third_angle`.
    #[error("layout words file: unknown projection method `{0}`")]
    Projection(String),
}

/// What a label names: a field that is read, or a field that is only known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LabelKind {
    Field(TitleFieldKind),
    Other,
}

/// A label found at the start of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LabelMatch {
    pub kind: LabelKind,
    /// The label as written in the words file (normalized).
    pub label: String,
    /// The rest of the text after the label, if any (`1:2` of `SCALE 1:2`).
    pub inline: Option<String>,
}

/// The words used by the layout analysis. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LayoutWords {
    /// Normalized labels, longest first.
    labels: Vec<(String, LabelKind)>,
    unit_phrases: Vec<(String, Unit)>,
    unit_values: Vec<(String, Unit)>,
    projection_phrases: Vec<(String, Projection)>,
    revision_headers: Vec<String>,
    view_words: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format_version: u32,
    #[serde(default)]
    field: Vec<FieldEntry>,
    #[serde(default)]
    units: Vec<UnitsEntry>,
    #[serde(default)]
    unit_value: Vec<UnitValueEntry>,
    #[serde(default)]
    projection: Vec<ProjectionEntry>,
    tables: Option<Tables>,
    views: Option<Views>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldEntry {
    kind: String,
    labels: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnitsEntry {
    unit: String,
    phrases: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnitValueEntry {
    unit: String,
    values: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectionEntry {
    method: String,
    phrases: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tables {
    #[serde(default)]
    revision_headers: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Views {
    #[serde(default)]
    name_words: Vec<String>,
}

impl LayoutWords {
    /// The shipped words. The shipped file is checked by a test; if it were broken, the result
    /// is empty and an error is logged.
    pub fn shipped() -> Self {
        Self::from_toml(SHIPPED).unwrap_or_else(|e| {
            tracing::error!("shipped layout words are invalid: {e}");
            Self::default()
        })
    }

    /// Reads a words file.
    pub fn from_toml(text: &str) -> Result<Self, LayoutWordsError> {
        let file: File =
            toml::from_str(text).map_err(|e| LayoutWordsError::Parse(e.to_string()))?;
        if file.format_version != LAYOUT_WORDS_FORMAT_VERSION {
            return Err(LayoutWordsError::Version {
                found: file.format_version,
                expected: LAYOUT_WORDS_FORMAT_VERSION,
            });
        }
        let mut words = Self::default();
        for entry in file.field {
            let kind = label_kind(&entry.kind)?;
            words.labels.extend(
                entry
                    .labels
                    .iter()
                    .map(|label| (normalize(label), kind))
                    .filter(|(label, _)| !label.is_empty()),
            );
        }
        for entry in file.units {
            let unit = unit(&entry.unit)?;
            words
                .unit_phrases
                .extend(entry.phrases.iter().map(|p| (normalize(p), unit)));
        }
        for entry in file.unit_value {
            let unit = unit(&entry.unit)?;
            words
                .unit_values
                .extend(entry.values.iter().map(|p| (normalize(p), unit)));
        }
        for entry in file.projection {
            let method = match entry.method.as_str() {
                "first_angle" => Projection::FirstAngle,
                "third_angle" => Projection::ThirdAngle,
                other => return Err(LayoutWordsError::Projection(other.to_owned())),
            };
            words
                .projection_phrases
                .extend(entry.phrases.iter().map(|p| (normalize(p), method)));
        }
        if let Some(tables) = file.tables {
            words
                .revision_headers
                .extend(tables.revision_headers.iter().map(|p| normalize(p)));
        }
        if let Some(views) = file.views {
            words
                .view_words
                .extend(views.name_words.iter().map(|p| normalize(p)));
        }
        words.sort();
        Ok(words)
    }

    /// Adds the entries of `other` (a user file). On equal labels the entry of `other` wins.
    pub fn extend(&mut self, other: Self) {
        let mut labels = other.labels;
        labels.extend(std::mem::take(&mut self.labels));
        self.labels = labels;
        self.unit_phrases.extend(other.unit_phrases);
        self.unit_values.extend(other.unit_values);
        self.projection_phrases.extend(other.projection_phrases);
        self.revision_headers.extend(other.revision_headers);
        self.view_words.extend(other.view_words);
        self.sort();
    }

    /// Longest first, so that `DRAWING NUMBER` is tried before `DRAWING`. The sort is stable:
    /// among equal labels the first one stays first.
    fn sort(&mut self) {
        self.labels
            .sort_by_key(|(label, _)| (std::cmp::Reverse(label.chars().count()), label.clone()));
        self.labels.dedup_by(|later, first| later.0 == first.0);
        for phrases in [&mut self.unit_phrases, &mut self.unit_values] {
            phrases.sort_by_key(|(p, _)| std::cmp::Reverse(p.chars().count()));
        }
        self.projection_phrases
            .sort_by_key(|(p, _)| std::cmp::Reverse(p.chars().count()));
    }

    /// Number of field labels.
    pub fn label_count(&self) -> usize {
        self.labels.len()
    }

    /// The label a text starts with, if any, and the rest of the text as its inline value.
    pub(crate) fn match_label(&self, text: &str) -> Option<LabelMatch> {
        let chars = normalized_chars(text);
        for (label, kind) in &self.labels {
            let mut matched = 0;
            let mut ok = true;
            for expected in label.chars() {
                if chars.get(matched).map(|c| c.0) == Some(expected) {
                    matched += 1;
                } else {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            let rest_start = if matched == 0 {
                0
            } else {
                chars[matched - 1].1
            };
            let inline = match chars.get(matched).map(|c| c.0) {
                None => None,
                Some(' ' | ':' | '=') => {
                    let rest = text
                        .get(rest_start..)
                        .unwrap_or_default()
                        .trim_start_matches([' ', ':', '=', '.', '\u{a0}'])
                        .trim();
                    (!rest.is_empty()).then(|| rest.to_owned())
                }
                Some(_) => continue,
            };
            return Some(LabelMatch {
                kind: *kind,
                label: label.clone(),
                inline,
            });
        }
        None
    }

    /// The unit a text states with one of the unit phrases.
    pub(crate) fn unit_phrase(&self, text: &str) -> Option<Unit> {
        let text = normalize(text);
        self.unit_phrases
            .iter()
            .find(|(phrase, _)| contains_words(&text, phrase))
            .map(|(_, unit)| *unit)
    }

    /// The unit named by the value of a units field (`mm`, `INCH`).
    pub(crate) fn unit_value(&self, text: &str) -> Option<Unit> {
        let text = normalize(text);
        self.unit_values
            .iter()
            .find(|(value, _)| *value == text)
            .map(|(_, unit)| *unit)
    }

    /// The projection method a text states.
    pub(crate) fn projection_phrase(&self, text: &str) -> Option<Projection> {
        let text = normalize(text);
        self.projection_phrases
            .iter()
            .find(|(phrase, _)| contains_words(&text, phrase))
            .map(|(_, method)| *method)
    }

    /// Whether a text is the header of a revision table.
    pub(crate) fn is_revision_header(&self, text: &str) -> bool {
        let text = normalize(text);
        self.revision_headers.contains(&text)
    }

    /// The view name in a text such as `SECTION A-A`: the whole text, if it starts with a view
    /// word followed by a short name.
    pub(crate) fn view_name(&self, text: &str) -> Option<String> {
        let normalized = normalize(text);
        self.view_words.iter().find_map(|word| {
            let rest = normalized.strip_prefix(word.as_str())?;
            let name = rest.strip_prefix(' ')?.trim();
            (!name.is_empty() && name.chars().count() <= 8 && !name.contains(' '))
                .then(|| text.trim().to_owned())
        })
    }
}

fn label_kind(kind: &str) -> Result<LabelKind, LayoutWordsError> {
    Ok(LabelKind::Field(match kind {
        "part_number" => TitleFieldKind::PartNumber,
        "revision" => TitleFieldKind::Revision,
        "material" => TitleFieldKind::Material,
        "general_tolerance" => TitleFieldKind::GeneralTolerance,
        "units" => TitleFieldKind::Units,
        "projection" => TitleFieldKind::Projection,
        "scale" => TitleFieldKind::Scale,
        "title" => TitleFieldKind::Title,
        "surface_finish" => TitleFieldKind::SurfaceFinish,
        "other" => return Ok(LabelKind::Other),
        other => return Err(LayoutWordsError::Kind(other.to_owned())),
    }))
}

fn unit(name: &str) -> Result<Unit, LayoutWordsError> {
    match name {
        "mm" => Ok(Unit::Mm),
        "in" => Ok(Unit::In),
        other => Err(LayoutWordsError::Unit(other.to_owned())),
    }
}

/// The characters of `text` for matching: upper case (`ß` becomes `SS`), without full stops,
/// whitespace collapsed to single spaces and trimmed. Each character carries the byte offset
/// in `text` just after the character it came from.
fn normalized_chars(text: &str) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = Vec::with_capacity(text.len());
    for (start, c) in text.char_indices() {
        let end = start + c.len_utf8();
        if c == '.' {
            continue;
        }
        if c.is_whitespace() {
            if out.last().is_some_and(|last| last.0 != ' ') {
                out.push((' ', end));
            }
            continue;
        }
        out.extend(c.to_uppercase().map(|u| (u, end)));
    }
    while out.last().is_some_and(|last| last.0 == ' ') {
        out.pop();
    }
    out
}

/// See [`normalized_chars`].
pub(crate) fn normalize(text: &str) -> String {
    normalized_chars(text).into_iter().map(|c| c.0).collect()
}

/// Whether `text` holds `phrase` as whole words. Both are normalized.
fn contains_words(text: &str, phrase: &str) -> bool {
    if phrase.is_empty() {
        return false;
    }
    text.match_indices(phrase).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + phrase.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: TitleFieldKind) -> LabelKind {
        LabelKind::Field(kind)
    }

    #[test]
    fn shipped_words_load() {
        let words = LayoutWords::from_toml(SHIPPED).unwrap_or_else(|e| panic!("{e}"));
        assert!(words.label_count() > 100);
        assert_eq!(words, LayoutWords::shipped());
    }

    #[test]
    fn labels_match_whole_text_or_a_prefix_with_a_value() {
        let words = LayoutWords::shipped();
        let m = |text: &str| words.match_label(text).map(|m| (m.kind, m.inline));
        assert_eq!(
            m("DWG NO."),
            Some((field(TitleFieldKind::PartNumber), None))
        );
        assert_eq!(
            m("Dwg. No.:"),
            Some((field(TitleFieldKind::PartNumber), None))
        );
        assert_eq!(
            m("SCALE 1:2"),
            Some((field(TitleFieldKind::Scale), Some("1:2".to_owned())))
        );
        assert_eq!(
            m("Werkstoff: 1.4301"),
            Some((field(TitleFieldKind::Material), Some("1.4301".to_owned())))
        );
        assert_eq!(
            m("Maßstab 1:5"),
            Some((field(TitleFieldKind::Scale), Some("1:5".to_owned())))
        );
        assert_eq!(m("REV."), Some((field(TitleFieldKind::Revision), None)));
        assert_eq!(
            m("REV = C"),
            Some((field(TitleFieldKind::Revision), Some("C".to_owned())))
        );
        assert_eq!(m("CHECKED"), Some((LabelKind::Other, None)));
        // The longest label wins, and a label is never matched inside a longer word.
        assert_eq!(
            m("SURFACE FINISH"),
            Some((field(TitleFieldKind::SurfaceFinish), None))
        );
        assert_eq!(m("REVIEWED"), None);
        assert_eq!(m("M8"), None);
        assert_eq!(m("DO NOT SCALE DRAWING"), None);
        assert_eq!(m("S235JR"), None);
    }

    #[test]
    fn phrases_match_as_whole_words() {
        let words = LayoutWords::shipped();
        assert_eq!(
            words.unit_phrase("DIMENSIONS ARE IN MILLIMETERS"),
            Some(Unit::Mm)
        );
        assert_eq!(words.unit_phrase("Alle Maße in mm"), Some(Unit::Mm));
        assert_eq!(
            words.unit_phrase("UNLESS NOTED DIMENSIONS ARE IN INCHES."),
            Some(Unit::In)
        );
        assert_eq!(words.unit_phrase("DIMENSIONS ARE IN MMX"), None);
        assert_eq!(words.unit_value("mm"), Some(Unit::Mm));
        assert_eq!(words.unit_value("Zoll"), Some(Unit::In));
        assert_eq!(words.unit_value("5 mm"), None);
        assert_eq!(
            words.projection_phrase("THIRD ANGLE PROJECTION"),
            Some(Projection::ThirdAngle)
        );
        assert_eq!(
            words.projection_phrase("Projektionsmethode 1"),
            Some(Projection::FirstAngle)
        );
        assert_eq!(words.projection_phrase("PROJECTION"), None);
        assert!(words.is_revision_header("Änderungen"));
        assert!(!words.is_revision_header("REVISED BY"));
    }

    #[test]
    fn view_names_need_a_word_and_a_short_name() {
        let words = LayoutWords::shipped();
        assert_eq!(
            words.view_name("SECTION A-A"),
            Some("SECTION A-A".to_owned())
        );
        assert_eq!(
            words.view_name("Schnitt B-B"),
            Some("Schnitt B-B".to_owned())
        );
        assert_eq!(words.view_name("DETAIL"), None);
        assert_eq!(words.view_name("VIEW FROM THE LEFT SIDE"), None);
    }

    #[test]
    fn user_words_extend_and_override() {
        let mut words = LayoutWords::shipped();
        let user = LayoutWords::from_toml(
            "format_version = 1\n[[field]]\nkind = \"part_number\"\nlabels = [\"TEIL\", \"INDEX\"]\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        words.extend(user);
        let kind = |text: &str| words.match_label(text).map(|m| m.kind);
        assert_eq!(kind("Teil"), Some(field(TitleFieldKind::PartNumber)));
        // `INDEX` is a revision label in the shipped file; the user file wins.
        assert_eq!(kind("INDEX"), Some(field(TitleFieldKind::PartNumber)));
        assert_eq!(kind("MATERIAL"), Some(field(TitleFieldKind::Material)));
    }

    #[test]
    fn bad_files_are_refused() {
        assert!(matches!(
            LayoutWords::from_toml("format_version = 2"),
            Err(LayoutWordsError::Version { found: 2, .. })
        ));
        assert!(matches!(
            LayoutWords::from_toml("format_version = 1\nfoo = 1"),
            Err(LayoutWordsError::Parse(_))
        ));
        assert_eq!(
            LayoutWords::from_toml("format_version = 1\n[[field]]\nkind = \"colour\"\nlabels = []"),
            Err(LayoutWordsError::Kind("colour".to_owned()))
        );
    }
}
