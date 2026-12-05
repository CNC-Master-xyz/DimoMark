//! Feature control frames of geometric tolerances (data model `geometric`, FR-REC-06,
//! FR-CHR-03).
//!
//! A frame is stored as its segments. A plain frame has one segment. A multi-segment frame
//! has several complete segments stacked below each other, each with its own symbol. A
//! composite frame has several segments that share one symbol cell.
//!
//! The names follow the symbols of the geometrical tolerancing standards (ISO 1101,
//! ASME Y14.5); the model stores what is printed and does not interpret it.

use rust_decimal::Decimal;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::decimal::decimal_option_schema;

/// The geometric characteristic symbol of a frame segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GeometricSymbol {
    /// Straightness.
    Straightness,
    /// Flatness.
    Flatness,
    /// Circularity (roundness).
    Circularity,
    /// Cylindricity.
    Cylindricity,
    /// Profile of a line.
    ProfileLine,
    /// Profile of a surface.
    ProfileSurface,
    /// Parallelism.
    Parallelism,
    /// Perpendicularity.
    Perpendicularity,
    /// Angularity.
    Angularity,
    /// Position.
    Position,
    /// Concentricity or coaxiality.
    Concentricity,
    /// Symmetry.
    Symmetry,
    /// Circular run-out.
    CircularRunout,
    /// Total run-out.
    TotalRunout,
}

/// Shape of the tolerance zone, from the sign before the tolerance value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ZoneShape {
    /// No sign: the zone is a width between two lines or planes.
    #[default]
    Width,
    /// Diameter sign: a cylindrical or circular zone.
    Diameter,
    /// Spherical diameter sign: a spherical zone.
    SphericalDiameter,
}

/// A modifier after the tolerance value of a frame segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ToleranceModifier {
    /// Maximum material requirement, circled `M`.
    MaximumMaterial,
    /// Least material requirement, circled `L`.
    LeastMaterial,
    /// Regardless of feature size, circled `S` (older drawings).
    RegardlessOfFeatureSize,
    /// Reciprocity requirement, circled `R`.
    Reciprocity,
    /// Projected tolerance zone, circled `P`.
    ProjectedZone,
    /// Free state, circled `F`.
    FreeState,
    /// Tangent plane, circled `T`.
    TangentPlane,
    /// Unequally disposed profile, circled `U`.
    UnequallyDisposed,
    /// Statistical tolerance, `ST`.
    Statistical,
    /// Continuous feature, `CF`.
    ContinuousFeature,
    /// Common zone, `CZ`.
    CommonZone,
    /// Separate zones, `SZ`.
    SeparateZones,
}

/// A modifier after a datum letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum DatumModifier {
    /// Maximum material, circled `M`.
    MaximumMaterial,
    /// Least material, circled `L`.
    LeastMaterial,
    /// Regardless of feature size, circled `S` (older drawings).
    RegardlessOfFeatureSize,
    /// Translation modifier (a triangle after the letter).
    Translation,
}

/// One datum reference of a frame segment: the content of one datum cell.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct DatumReference {
    /// The datum letters as printed, such as `A`, or `A-B` for a common datum. Trimmed, not
    /// empty, at most 16 bytes.
    pub label: String,
    /// Modifiers after the letters, in printed order.
    pub modifiers: Vec<DatumModifier>,
}

/// One segment (row) of a feature control frame.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct FrameSegment {
    /// The geometric characteristic symbol. The segments of a composite frame all carry the
    /// symbol of the shared cell.
    pub symbol: GeometricSymbol,
    /// Shape of the tolerance zone.
    pub zone_shape: ZoneShape,
    /// The tolerance value in the unit of the characteristic, positive; `null` if it could not
    /// be read.
    #[serde(with = "crate::decimal::serde_str_nullable")]
    #[schemars(schema_with = "decimal_option_schema")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub tolerance: Option<Decimal>,
    /// Modifiers after the tolerance value, in printed order.
    pub modifiers: Vec<ToleranceModifier>,
    /// Anything else printed in the tolerance cell that has no modifier of its own, as text in
    /// printed order: the height of a projected zone, the value after an unequally disposed
    /// sign, `ACS`, `NC` and the like. Each entry trimmed and not empty.
    pub extra: Vec<String>,
    /// Primary datum reference.
    pub primary: Option<DatumReference>,
    /// Secondary datum reference; only with a primary one.
    pub secondary: Option<DatumReference>,
    /// Tertiary datum reference; only with a secondary one.
    pub tertiary: Option<DatumReference>,
}

impl FrameSegment {
    /// A segment with a symbol and a tolerance value, a width zone, no modifiers and no datums.
    pub fn new(symbol: GeometricSymbol, tolerance: Option<Decimal>) -> Self {
        Self {
            symbol,
            zone_shape: ZoneShape::Width,
            tolerance,
            modifiers: Vec::new(),
            extra: Vec::new(),
            primary: None,
            secondary: None,
            tertiary: None,
        }
    }

    /// The datum references in order: primary, secondary, tertiary.
    pub fn datums(&self) -> impl Iterator<Item = &DatumReference> {
        [&self.primary, &self.secondary, &self.tertiary]
            .into_iter()
            .flatten()
    }
}

/// How the segments of a frame belong together (FR-CHR-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum FrameKind {
    /// One segment.
    #[default]
    Single,
    /// Two or more complete segments stacked below each other, each with its own symbol.
    MultiSegment,
    /// Two or more segments that share one symbol cell.
    Composite,
}

/// A feature control frame (data model `geometric`, FR-REC-06).
///
/// A characteristic of kind `geometric` normally has `nominal` `null`, the tolerance of the
/// first segment as `upper_limit` and `0` as `lower_limit`, so a measured deviation is judged
/// like any other value. The model does not enforce this; the task that fills the frame sets
/// the limits in the same command.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct GeometricFrame {
    /// How the segments belong together.
    pub kind: FrameKind,
    /// The segments, top to bottom. Exactly one for `single`, two to
    /// [`GeometricFrame::MAX_SEGMENTS`] otherwise.
    pub segments: Vec<FrameSegment>,
}

impl GeometricFrame {
    /// Most segments of one frame.
    pub const MAX_SEGMENTS: usize = 8;

    /// A plain frame of one segment.
    pub fn single(segment: FrameSegment) -> Self {
        Self {
            kind: FrameKind::Single,
            segments: vec![segment],
        }
    }

    /// Checks the rules listed on the fields. Returns what is wrong.
    pub fn validate(&self) -> Result<(), &'static str> {
        let count_ok = match self.kind {
            FrameKind::Single => self.segments.len() == 1,
            FrameKind::MultiSegment | FrameKind::Composite => {
                (2..=Self::MAX_SEGMENTS).contains(&self.segments.len())
            }
        };
        if !count_ok {
            return Err("a single frame has one segment, other frames two to eight");
        }
        if self.kind == FrameKind::Composite
            && self.segments.windows(2).any(|w| w[0].symbol != w[1].symbol)
        {
            return Err("the segments of a composite frame share one symbol");
        }
        for segment in &self.segments {
            if segment.tolerance.is_some_and(|t| t <= Decimal::ZERO) {
                return Err("a geometric tolerance value must be positive");
            }
            if segment
                .extra
                .iter()
                .any(|e| e.is_empty() || e.trim() != e || e.len() > 64)
            {
                return Err("extra frame text must be trimmed, not empty and at most 64 bytes");
            }
            if segment.extra.len() > 16 || segment.modifiers.len() > 16 {
                return Err("a frame segment has at most 16 modifiers and 16 extra texts");
            }
            if (segment.secondary.is_some() && segment.primary.is_none())
                || (segment.tertiary.is_some() && segment.secondary.is_none())
            {
                return Err("datum references are filled from primary to tertiary");
            }
            for datum in segment.datums() {
                let label = &datum.label;
                if label.is_empty() || label.trim() != label || label.len() > 16 {
                    return Err("a datum label must be trimmed, not empty and at most 16 bytes");
                }
                if datum.modifiers.len() > 4 {
                    return Err("a datum reference has at most 4 modifiers");
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Option<Decimal> {
        crate::decimal::parse_decimal(text)
    }

    fn datum(label: &str) -> DatumReference {
        DatumReference {
            label: label.into(),
            modifiers: Vec::new(),
        }
    }

    fn position() -> FrameSegment {
        FrameSegment {
            zone_shape: ZoneShape::Diameter,
            modifiers: vec![ToleranceModifier::MaximumMaterial],
            primary: Some(datum("A")),
            secondary: Some(DatumReference {
                label: "B".into(),
                modifiers: vec![DatumModifier::MaximumMaterial],
            }),
            ..FrameSegment::new(GeometricSymbol::Position, dec("0.05"))
        }
    }

    #[test]
    fn frames_serialize_with_decimal_strings() {
        let frame = GeometricFrame::single(position());
        assert_eq!(frame.validate(), Ok(()));
        let json = serde_json::to_value(&frame).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "single", "segments": [{
                "symbol": "position", "zone_shape": "diameter", "tolerance": "0.05",
                "modifiers": ["maximum_material"], "extra": [],
                "primary": { "label": "A", "modifiers": [] },
                "secondary": { "label": "B", "modifiers": ["maximum_material"] },
                "tertiary": null
            }]})
        );
        assert_eq!(
            serde_json::from_value::<GeometricFrame>(json).unwrap(),
            frame
        );
    }

    #[test]
    fn frame_rules() {
        let lower = FrameSegment {
            primary: Some(datum("A")),
            ..FrameSegment::new(GeometricSymbol::Position, dec("0.02"))
        };
        let composite = GeometricFrame {
            kind: FrameKind::Composite,
            segments: vec![position(), lower.clone()],
        };
        assert_eq!(composite.validate(), Ok(()));
        let multi = GeometricFrame {
            kind: FrameKind::MultiSegment,
            segments: vec![
                position(),
                FrameSegment::new(GeometricSymbol::Flatness, dec("0.1")),
            ],
        };
        assert_eq!(multi.validate(), Ok(()));

        let broken: [fn(&mut GeometricFrame); 8] = [
            |f| f.kind = FrameKind::Single,
            |f| f.segments.truncate(1),
            |f| f.segments[1].symbol = GeometricSymbol::Flatness,
            |f| f.segments[0].tolerance = Some(Decimal::ZERO),
            |f| f.segments[0].primary = None,
            |f| f.segments[0].primary = Some(datum(" A")),
            |f| f.segments[0].extra = vec![String::new()],
            |f| f.segments[1].tertiary = Some(datum("C")),
        ];
        for (i, edit) in broken.iter().enumerate() {
            let mut frame = composite.clone();
            edit(&mut frame);
            assert!(frame.validate().is_err(), "case {i}");
        }
        // A value that could not be read is allowed.
        let mut unread = GeometricFrame::single(position());
        unread.segments[0].tolerance = None;
        assert_eq!(unread.validate(), Ok(()));
    }
}
