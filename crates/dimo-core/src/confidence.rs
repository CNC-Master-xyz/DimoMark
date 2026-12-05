//! Confidence of recognized values (FR-REC-10, spec 08 stage 8, data model `confidence`).
//!
//! Confidence is stored as whole permille, `0` to `1000`, never as a float (rule 5 keeps
//! floats out of the stored model except for sheet geometry). `1000` means certain. The review
//! queue sorts by [`Confidence::overall`], lowest first (FR-REV-02).

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

/// A share in permille, `0` to `1000`. Serialized as a JSON integer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(try_from = "u16", into = "u16")]
#[cfg_attr(feature = "specta", specta(transparent))]
pub struct Permille(u16);

/// Error for a number above 1000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0} is not a permille value, expected 0 to 1000")]
pub struct PermilleError(pub u16);

impl Permille {
    /// Certain: 1000.
    pub const MAX: Self = Self(1000);
    /// No confidence at all: 0.
    pub const MIN: Self = Self(0);

    /// A permille value; `None` above 1000.
    pub const fn new(value: u16) -> Option<Self> {
        if value <= 1000 {
            Some(Self(value))
        } else {
            None
        }
    }

    /// A permille value, with anything above 1000 read as 1000.
    pub const fn saturating(value: u16) -> Self {
        if value <= 1000 {
            Self(value)
        } else {
            Self::MAX
        }
    }

    /// The value, 0 to 1000.
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl TryFrom<u16> for Permille {
    type Error = PermilleError;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(PermilleError(value))
    }
}

impl From<Permille> for u16 {
    fn from(value: Permille) -> Self {
        value.0
    }
}

impl JsonSchema for Permille {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Permille".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "integer", "minimum": 0, "maximum": 1000 })
    }
}

/// The part of a characteristic or proposal a confidence value is about (FR-REC-10 "per
/// field"). Several stored fields that are read together share one entry.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceField {
    /// The kind, such as diameter or thread.
    Kind,
    /// The text as read (`requirement_text`): token recognition.
    RequirementText,
    /// The nominal value.
    Nominal,
    /// The unit.
    Unit,
    /// Deviations and limits, together.
    Tolerance,
    /// The fit designation.
    Fit,
    /// The quantity from `4X` or `2 PL`.
    Quantity,
    /// The feature control frame (`geometric`).
    Geometric,
    /// Basic or reference marking (`role`).
    Role,
    /// The classification from a marker symbol.
    Classification,
    /// The source region: which text belongs to the callout (token grouping).
    Region,
}

/// Confidence of one field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct FieldConfidence {
    /// Which field.
    pub field: ConfidenceField,
    /// Its confidence.
    pub value: Permille,
}

/// Confidence of a characteristic or proposal from automation: overall and per field
/// (FR-REC-10). Characteristics and proposals made by hand have none (`null`).
///
/// The values are what recognition said when it made the proposal. Later edits by the user do
/// not change them; a task that wants "edited by hand" to count as certain sets the confidence
/// to `null` with [`FieldValue::Confidence`](crate::characteristic::FieldValue::Confidence).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct Confidence {
    /// Confidence of the whole characteristic. The review queue sorts by it (FR-REV-02).
    pub overall: Permille,
    /// Confidence per field, sorted by field (the order of [`ConfidenceField`]), at most one
    /// entry per field. Fields without an entry have no value of their own.
    pub fields: Vec<FieldConfidence>,
}

impl Confidence {
    /// A confidence from its parts. `fields` are sorted; of two entries for one field the
    /// later one wins.
    pub fn new(overall: Permille, fields: impl IntoIterator<Item = FieldConfidence>) -> Self {
        let mut sorted: Vec<FieldConfidence> = Vec::new();
        for entry in fields {
            match sorted.binary_search_by_key(&entry.field, |e| e.field) {
                Ok(index) => sorted[index] = entry,
                Err(index) => sorted.insert(index, entry),
            }
        }
        Self {
            overall,
            fields: sorted,
        }
    }

    /// The confidence of one field, if it has an entry.
    pub fn field(&self, field: ConfidenceField) -> Option<Permille> {
        self.fields
            .iter()
            .find(|e| e.field == field)
            .map(|e| e.value)
    }

    /// True if the fields are sorted with at most one entry per field.
    pub fn is_valid(&self) -> bool {
        self.fields.windows(2).all(|w| w[0].field < w[1].field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permille_is_an_integer_from_0_to_1000() {
        assert_eq!(Permille::new(1000), Some(Permille::MAX));
        assert_eq!(Permille::new(1001), None);
        assert_eq!(Permille::saturating(4000), Permille::MAX);
        assert_eq!(
            serde_json::to_string(&Permille::saturating(875)).unwrap(),
            "875"
        );
        assert_eq!(
            serde_json::from_str::<Permille>("0").unwrap(),
            Permille::MIN
        );
        for bad in ["1001", "-1", "0.5", "\"900\""] {
            assert!(serde_json::from_str::<Permille>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn fields_are_sorted_and_unique() {
        let entry = |field, value| FieldConfidence {
            field,
            value: Permille::saturating(value),
        };
        let confidence = Confidence::new(
            Permille::saturating(700),
            [
                entry(ConfidenceField::Tolerance, 600),
                entry(ConfidenceField::Kind, 900),
                entry(ConfidenceField::Tolerance, 650),
            ],
        );
        assert!(confidence.is_valid());
        assert_eq!(confidence.fields.len(), 2);
        assert_eq!(
            confidence.field(ConfidenceField::Tolerance),
            Permille::new(650)
        );
        assert_eq!(confidence.field(ConfidenceField::Fit), None);
        let mut unsorted = confidence.clone();
        unsorted.fields.reverse();
        assert!(!unsorted.is_valid());
        assert_eq!(
            serde_json::to_value(&confidence).unwrap(),
            serde_json::json!({ "overall": 700, "fields": [
                { "field": "kind", "value": 900 },
                { "field": "tolerance", "value": 650 }
            ]})
        );
    }
}
