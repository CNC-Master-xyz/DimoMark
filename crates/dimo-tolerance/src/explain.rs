//! Human readable explanation of a derivation in English and German (FR-TOL-08, M2 decision 3).
//!
//! The project stores only the structured [`ToleranceDerivation`]; this module renders it with
//! the values of the characteristic. The text is plain and written for this program, not taken
//! from any standard.

use dimo_core::Language;
use dimo_core::characteristic::{Characteristic, Length, Unit};
use dimo_core::derivation::{
    DerivationHint, DerivationRule, GeometricDerivation, GeometricLength, RangeBound, SizeRange,
    TableLookup, TableRef, ToleranceDerivation, UnitConversion,
};
use dimo_core::geometric::GeometricSymbol;
use dimo_core::proposal::Proposal;
use rust_decimal::Decimal;

use crate::interpret::Interpretation;
use crate::table::GeometricTolerance;

/// The values an explanation talks about: nominal, unit and deviations as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExplainValues {
    /// Nominal value.
    pub nominal: Option<Decimal>,
    /// Unit of nominal and deviations.
    pub unit: Option<Unit>,
    /// Upper deviation.
    pub upper_dev: Option<Decimal>,
    /// Lower deviation.
    pub lower_dev: Option<Decimal>,
    /// Upper limit, used when a deviation is missing.
    pub upper_limit: Option<Decimal>,
    /// Lower limit, used when a deviation is missing.
    pub lower_limit: Option<Decimal>,
    /// Shorter leg of an angle (T2.9a), named in the explanation of an angular tolerance.
    pub shorter_leg: Option<Length>,
}

impl From<&Characteristic> for ExplainValues {
    fn from(c: &Characteristic) -> Self {
        Self {
            nominal: c.nominal,
            unit: c.unit,
            upper_dev: c.upper_dev,
            lower_dev: c.lower_dev,
            upper_limit: c.upper_limit,
            lower_limit: c.lower_limit,
            shorter_leg: c.shorter_leg,
        }
    }
}

impl From<&Proposal> for ExplainValues {
    fn from(p: &Proposal) -> Self {
        Self {
            nominal: p.nominal,
            unit: p.unit,
            upper_dev: p.upper_dev,
            lower_dev: p.lower_dev,
            upper_limit: p.upper_limit,
            lower_limit: p.lower_limit,
            shorter_leg: p.shorter_leg,
        }
    }
}

impl From<&Interpretation> for ExplainValues {
    fn from(i: &Interpretation) -> Self {
        Self {
            nominal: i.nominal,
            unit: i.unit,
            upper_dev: i.upper_dev,
            lower_dev: i.lower_dev,
            upper_limit: i.upper_limit,
            lower_limit: i.lower_limit,
            shorter_leg: i.shorter_leg,
        }
    }
}

/// The explanation of a derivation, e.g. "No tolerance on the drawing. General tolerance
/// iso-2768-1 version 1, class m, part linear. Nominal 45 mm is in the range over 30 up to and
/// including 120 mm, so ±0.3 mm." (FR-TOL-08). Sentences are separated by one space.
pub fn explain(
    derivation: &ToleranceDerivation,
    values: &ExplainValues,
    language: Language,
) -> String {
    let t = Text { language };
    let mut out: Vec<String> = Vec::new();
    let marked = derivation.hints.iter().any(|h| {
        matches!(
            h,
            DerivationHint::ReferenceDimension | DerivationHint::BasicDimension
        )
    });
    if !(marked && derivation.rule == DerivationRule::NoToleranceDefined) {
        let blocked = derivation.hints.iter().any(|h| {
            matches!(
                h,
                DerivationHint::UnknownFit { .. } | DerivationHint::SizeOutsideTable { .. }
            )
        });
        if blocked && derivation.rule == DerivationRule::NoToleranceDefined {
            out.push(t.pick(
                "No rule gives limits for this dimension, so no limits. Check this characteristic.",
                "Keine Regel ergibt Grenzmaße für dieses Maß, daher keine Grenzmaße. Dieses Merkmal prüfen.",
            ));
        } else if let (Some(geometric), Some(lookup)) =
            (&derivation.geometric, lookup_of(&derivation.rule))
        {
            out.push(t.geometric(lookup, geometric));
        } else {
            out.push(t.rule(&derivation.rule, values));
        }
    }
    for hint in &derivation.hints {
        out.push(t.hint(hint));
    }
    if derivation.draft {
        out.push(t.draft());
    }
    if let Some(conversion) = &derivation.conversion {
        out.push(t.conversion(*conversion));
    }
    out.join(" ")
}

/// The explanation of a general geometric tolerance (FR-TOL-03, FR-TOL-05, FR-TOL-08), e.g.
/// "No geometric tolerance on the drawing. General geometric tolerance iso-2768-2 version 1,
/// class K, part perpendicularity. The shorter side of 80 mm is in the range up to and
/// including 100 mm, so the perpendicularity tolerance is 0.4 mm." `length` is the length in
/// mm the tolerance was looked up with.
///
/// The same text as [`explain`] gives for the stored derivation
/// ([`GeometricTolerance::derivation`]).
pub fn explain_geometric(
    found: &GeometricTolerance,
    length: Option<Decimal>,
    language: Language,
) -> String {
    explain(
        &found.derivation(length),
        &ExplainValues::default(),
        language,
    )
}

/// The table lookup of a rule that reads a range table.
fn lookup_of(rule: &DerivationRule) -> Option<&TableLookup> {
    match rule {
        DerivationRule::DrawingRule { lookup }
        | DerivationRule::General { lookup }
        | DerivationRule::CustomTable { lookup } => Some(lookup),
        DerivationRule::Explicit
        | DerivationRule::Fit { .. }
        | DerivationRule::DecimalRule { .. }
        | DerivationRule::NoToleranceDefined
        | DerivationRule::Manual => None,
    }
}

struct Text {
    language: Language,
}

impl Text {
    /// The sentences of a general geometric tolerance, from what the derivation stores.
    fn geometric(&self, lookup: &TableLookup, g: &GeometricDerivation) -> String {
        use GeometricSymbol as S;
        let language = self.language;
        let table = self.table(&lookup.table);
        let (class, part) = (&lookup.class, &lookup.part);
        let source = match language {
            Language::En => format!(
                "No geometric tolerance on the drawing. General geometric tolerance {table}, class {class}, part {part}."
            ),
            Language::De => format!(
                "Keine geometrische Toleranz in der Zeichnung. Allgemeintoleranz für Form und Lage {table}, Klasse {class}, Teil {part}."
            ),
        };
        let value = self.with_unit(&self.num(g.zone), Some(Unit::Mm));
        let name = match (language, g.symbol) {
            (Language::En, S::Straightness) => "straightness tolerance",
            (Language::En, S::Flatness) => "flatness tolerance",
            (Language::En, S::Circularity) => "roundness tolerance",
            (Language::En, S::Cylindricity) => "cylindricity tolerance",
            (Language::En, S::ProfileLine) => "line profile tolerance",
            (Language::En, S::ProfileSurface) => "surface profile tolerance",
            (Language::En, S::Parallelism) => "parallelism tolerance",
            (Language::En, S::Perpendicularity) => "perpendicularity tolerance",
            (Language::En, S::Angularity) => "angularity tolerance",
            (Language::En, S::Position) => "position tolerance",
            (Language::En, S::Concentricity) => "concentricity tolerance",
            (Language::En, S::Symmetry) => "symmetry tolerance",
            (Language::En, S::CircularRunout) => "circular run-out tolerance",
            (Language::En, S::TotalRunout) => "total run-out tolerance",
            (Language::De, S::Straightness) => "Geradheitstoleranz",
            (Language::De, S::Flatness) => "Ebenheitstoleranz",
            (Language::De, S::Circularity) => "Rundheitstoleranz",
            (Language::De, S::Cylindricity) => "Zylindrizitätstoleranz",
            (Language::De, S::ProfileLine) => "Linienformtoleranz",
            (Language::De, S::ProfileSurface) => "Flächenformtoleranz",
            (Language::De, S::Parallelism) => "Parallelitätstoleranz",
            (Language::De, S::Perpendicularity) => "Rechtwinkligkeitstoleranz",
            (Language::De, S::Angularity) => "Neigungstoleranz",
            (Language::De, S::Position) => "Positionstoleranz",
            (Language::De, S::Concentricity) => "Konzentrizitätstoleranz",
            (Language::De, S::Symmetry) => "Symmetrietoleranz",
            (Language::De, S::CircularRunout) => "Lauftoleranz",
            (Language::De, S::TotalRunout) => "Gesamtlauftoleranz",
        };
        let subject = match (language, g.length_of) {
            (Language::En, GeometricLength::ShorterSide) => "The shorter side",
            (Language::En, GeometricLength::LongerSide) => "The longer side",
            (Language::En, GeometricLength::Feature) => "The length",
            (Language::De, GeometricLength::ShorterSide) => "Die kürzere Seite",
            (Language::De, GeometricLength::LongerSide) => "Die längere Seite",
            (Language::De, GeometricLength::Feature) => "Die Länge",
        };
        let range = self.range(&lookup.range);
        let unbounded = lookup.range.min.is_none() && lookup.range.max.is_none();
        let length = g
            .length
            .map(|l| self.with_unit(&self.num(l), Some(Unit::Mm)));
        let result = match (language, unbounded, length) {
            (Language::En, true, _) => {
                format!("The value holds for any length, so the {name} is {value}.")
            }
            (Language::De, true, _) => {
                format!("Der Wert gilt für jede Länge, daher beträgt die {name} {value}.")
            }
            (Language::En, false, Some(length)) => format!(
                "{subject} of {length} is in the range {range} mm, so the {name} is {value}."
            ),
            (Language::En, false, None) => {
                format!("{subject} is in the range {range} mm, so the {name} is {value}.")
            }
            (Language::De, false, Some(length)) => format!(
                "{subject} von {length} liegt im Bereich {range} mm, daher beträgt die {name} {value}."
            ),
            (Language::De, false, None) => {
                format!("{subject} liegt im Bereich {range} mm, daher beträgt die {name} {value}.")
            }
        };
        format!("{source} {result}")
    }

    fn pick(&self, en: &str, de: &str) -> String {
        match self.language {
            Language::En => en.to_owned(),
            Language::De => de.to_owned(),
        }
    }

    fn draft(&self) -> String {
        self.pick(
            "The table is a draft and not verified yet.",
            "Die Tabelle ist ein Entwurf und noch nicht geprüft.",
        )
    }

    fn rule(&self, rule: &DerivationRule, v: &ExplainValues) -> String {
        let no_tol = self.pick(
            "No tolerance on the drawing.",
            "Keine Toleranz in der Zeichnung.",
        );
        match rule {
            DerivationRule::Explicit => match self.language {
                Language::En => format!("Tolerance written on the drawing: {}.", self.devs(v)),
                Language::De => {
                    format!("Toleranz in der Zeichnung angegeben: {}.", self.devs(v))
                }
            },
            DerivationRule::Fit { table, fit, range } => {
                let source = match self.language {
                    Language::En => format!("Fit {fit} from table {}.", self.table(table)),
                    Language::De => {
                        format!("Passung {fit} aus Tabelle {}.", self.table(table))
                    }
                };
                format!("{source} {}", self.in_range(v, range.as_ref(), false))
            }
            DerivationRule::DrawingRule { lookup } => {
                let source = match self.language {
                    Language::En => {
                        format!("Drawing rule from table {}.", self.lookup(lookup))
                    }
                    Language::De => {
                        format!("Zeichnungsregel aus Tabelle {}.", self.lookup(lookup))
                    }
                };
                format!("{no_tol} {source} {}", self.in_range(v, Some(&lookup.range), true))
            }
            DerivationRule::General { lookup } => {
                let source = match self.language {
                    Language::En => format!("General tolerance {}.", self.lookup(lookup)),
                    Language::De => format!("Allgemeintoleranz {}.", self.lookup(lookup)),
                };
                format!("{no_tol} {source} {}", self.in_range(v, Some(&lookup.range), true))
            }
            DerivationRule::CustomTable { lookup } => {
                let source = match self.language {
                    Language::En => format!("Custom table {}.", self.lookup(lookup)),
                    Language::De => format!("Eigene Tabelle {}.", self.lookup(lookup)),
                };
                format!("{no_tol} {source} {}", self.in_range(v, Some(&lookup.range), true))
            }
            DerivationRule::DecimalRule { places, tolerance } => {
                let tol = self.with_unit(&format!("±{}", self.num(*tolerance)), v.unit);
                match self.language {
                    Language::En => format!(
                        "{no_tol} The nominal is written with {places} decimal places, so the decimal place rule gives {tol}."
                    ),
                    Language::De => format!(
                        "{no_tol} Das Nennmaß hat {places} Nachkommastellen, daher gilt nach der Regel für Nachkommastellen {tol}."
                    ),
                }
            }
            DerivationRule::NoToleranceDefined => self.pick(
                "No tolerance on the drawing and no general tolerance defined, so no limits. Check this characteristic.",
                "Keine Toleranz in der Zeichnung und keine Allgemeintoleranz festgelegt, daher keine Grenzmaße. Dieses Merkmal prüfen.",
            ),
            DerivationRule::Manual => {
                self.pick("Limits entered by hand.", "Grenzmaße von Hand eingegeben.")
            }
        }
    }

    fn hint(&self, hint: &DerivationHint) -> String {
        match hint {
            DerivationHint::FitDeviationsDiffer {
                fit,
                table_upper_dev,
                table_lower_dev,
            } => {
                let table = self.with_unit(
                    &format!(
                        "{} / {}",
                        self.signed_opt(*table_upper_dev),
                        self.signed_opt(*table_lower_dev)
                    ),
                    Some(Unit::Mm),
                );
                match self.language {
                    Language::En => format!(
                        "The written deviations differ from fit {fit} in the table ({table}). The written values are kept."
                    ),
                    Language::De => format!(
                        "Die angegebenen Abmaße weichen von der Passung {fit} in der Tabelle ab ({table}). Die angegebenen Werte gelten."
                    ),
                }
            }
            DerivationHint::UnknownFit { fit } => match self.language {
                Language::En => {
                    format!("Fit {fit} is not in the fit table, so it gives no limits.")
                }
                Language::De => format!(
                    "Die Passung {fit} ist nicht in der Passungstabelle, daher keine Grenzmaße daraus."
                ),
            },
            DerivationHint::SizeOutsideTable { table } => match self.language {
                Language::En => format!(
                    "The size is outside the ranges of table {}.",
                    self.table(table)
                ),
                Language::De => format!(
                    "Das Maß liegt außerhalb der Bereiche von Tabelle {}.",
                    self.table(table)
                ),
            },
            DerivationHint::ReferenceDimension => self.pick(
                "Reference dimension: no tolerance and not inspected unless chosen.",
                "Hilfsmaß: keine Toleranz und nur auf Wunsch geprüft.",
            ),
            DerivationHint::BasicDimension => self.pick(
                "Theoretically exact dimension: no tolerance and not inspected unless chosen.",
                "Theoretisch genaues Maß: keine Toleranz und nur auf Wunsch geprüft.",
            ),
        }
    }

    fn conversion(&self, c: UnitConversion) -> String {
        let (from, to) = (self.unit_name(c.from), self.unit_name(c.to));
        let places = c.places;
        match self.language {
            Language::En => format!(
                "Values converted from {from} to {to} and rounded to {places} decimal places."
            ),
            Language::De => format!(
                "Werte von {from} in {to} umgerechnet und auf {places} Nachkommastellen gerundet."
            ),
        }
    }

    fn table(&self, table: &TableRef) -> String {
        match self.language {
            Language::En => format!("{} version {}", table.id, table.version),
            Language::De => format!("{} Version {}", table.id, table.version),
        }
    }

    fn lookup(&self, lookup: &TableLookup) -> String {
        match self.language {
            Language::En => format!(
                "{}, class {}, part {}",
                self.table(&lookup.table),
                lookup.class,
                lookup.part
            ),
            Language::De => format!(
                "{}, Klasse {}, Teil {}",
                self.table(&lookup.table),
                lookup.class,
                lookup.part
            ),
        }
    }

    /// "Nominal 45 mm is in the range over 30 up to and including 120 mm, so ±0.3 mm." For
    /// angles the range is of the shorter leg.
    fn in_range(&self, v: &ExplainValues, range: Option<&SizeRange>, symmetric: bool) -> String {
        let devs = if symmetric {
            self.devs(v)
        } else {
            self.devs_split(v)
        };
        let Some(range) = range else {
            return match self.language {
                Language::En => format!("Deviations {devs}."),
                Language::De => format!("Abmaße {devs}."),
            };
        };
        let range = self.range(range);
        if v.unit == Some(Unit::Deg) {
            return self.angle_range(v, &range, &devs);
        }
        let nominal = v
            .nominal
            .map(|n| self.with_unit(&self.num(n), v.unit))
            .unwrap_or_default();
        let table_unit = if v.unit == Some(Unit::In) { " mm" } else { "" };
        let range_unit = if table_unit.is_empty() {
            self.with_unit(&range, v.unit)
        } else {
            format!("{range}{table_unit}")
        };
        match self.language {
            Language::En => {
                format!("Nominal {nominal} is in the range {range_unit}, so {devs}.")
            }
            Language::De => {
                format!("Nennmaß {nominal} liegt im Bereich {range_unit}, daher {devs}.")
            }
        }
    }

    /// "The shorter leg is 40 mm, in the range over 10 up to and including 50 mm, so ±0.5°.
    /// Limits 29.5° to 30.5°." (T2.9a). Inch legs show their mm value, the unit of the table.
    fn angle_range(&self, v: &ExplainValues, range: &str, devs: &str) -> String {
        let leg = v.shorter_leg.map(|leg| {
            let typed = self.with_unit(&self.num(leg.value), Some(leg.unit));
            match (leg.unit, leg.to_mm()) {
                (Unit::In, Some(mm)) => {
                    format!(
                        "{typed} ({})",
                        self.with_unit(&self.num(mm.normalize()), Some(Unit::Mm))
                    )
                }
                _ => typed,
            }
        });
        let mut text = match (self.language, leg) {
            (Language::En, Some(leg)) => {
                format!("The shorter leg is {leg}, in the range {range} mm, so {devs}.")
            }
            (Language::En, None) => {
                format!("The shorter leg is in the range {range} mm, so {devs}.")
            }
            (Language::De, Some(leg)) => format!(
                "Der kürzere Schenkel ist {leg} lang und liegt im Bereich {range} mm, daher {devs}."
            ),
            (Language::De, None) => {
                format!("Der kürzere Schenkel liegt im Bereich {range} mm, daher {devs}.")
            }
        };
        if let (Some(lower), Some(upper)) = (v.lower_limit, v.upper_limit) {
            let (lower, upper) = (
                self.with_unit(&self.num(lower), Some(Unit::Deg)),
                self.with_unit(&self.num(upper), Some(Unit::Deg)),
            );
            let (word, to) = match self.language {
                Language::En => ("Limits", "to"),
                Language::De => ("Grenzmaße", "bis"),
            };
            for part in [" ", word, " ", &lower, " ", to, " ", &upper, "."] {
                text.push_str(part);
            }
        }
        text
    }

    fn range(&self, range: &SizeRange) -> String {
        let mut parts = Vec::new();
        let (from, over, upto, below, any) = match self.language {
            Language::En => ("from", "over", "up to and including", "below", "any size"),
            Language::De => ("ab", "über", "bis einschließlich", "unter", "jede Größe"),
        };
        match range.min {
            Some(RangeBound {
                value,
                inclusive: true,
            }) => parts.push(format!("{from} {}", self.num(value))),
            Some(RangeBound { value, .. }) => parts.push(format!("{over} {}", self.num(value))),
            None => {}
        }
        match range.max {
            Some(RangeBound {
                value,
                inclusive: true,
            }) => parts.push(format!("{upto} {}", self.num(value))),
            Some(RangeBound { value, .. }) => parts.push(format!("{below} {}", self.num(value))),
            None => {}
        }
        if parts.is_empty() {
            parts.push(any.to_owned());
        }
        parts.join(" ")
    }

    /// `±0.1 mm` for symmetric deviations, else `+0.0203 / 0 mm`.
    fn devs(&self, v: &ExplainValues) -> String {
        if let (Some(u), Some(l)) = (v.upper_dev, v.lower_dev)
            && u > Decimal::ZERO
            && u == -l
        {
            return self.with_unit(&format!("±{}", self.num(u)), v.unit);
        }
        self.devs_split(v)
    }

    /// `+0.0203 / 0 mm`; one sided limits as `lower limit 10 mm` or `upper limit 10 mm`.
    #[allow(
        clippy::single_match_else,
        reason = "the two cases read better as a match"
    )]
    fn devs_split(&self, v: &ExplainValues) -> String {
        match (v.upper_dev, v.lower_dev) {
            (Some(u), Some(l)) => {
                self.with_unit(&format!("{} / {}", self.signed(u), self.signed(l)), v.unit)
            }
            _ => {
                let mut parts = Vec::new();
                let (upper, lower, none) = match self.language {
                    Language::En => ("upper limit", "lower limit", "no limits"),
                    Language::De => ("Höchstmaß", "Mindestmaß", "keine Grenzmaße"),
                };
                if let Some(l) = v.lower_limit {
                    parts.push(format!("{lower} {}", self.with_unit(&self.num(l), v.unit)));
                }
                if let Some(u) = v.upper_limit {
                    parts.push(format!("{upper} {}", self.with_unit(&self.num(u), v.unit)));
                }
                if parts.is_empty() {
                    none.to_owned()
                } else {
                    parts.join(", ")
                }
            }
        }
    }

    fn signed_opt(&self, value: Option<Decimal>) -> String {
        value.map_or_else(|| "?".to_owned(), |v| self.signed(v))
    }

    /// `+0.1`, `-0.1` or `0`.
    fn signed(&self, value: Decimal) -> String {
        if value.is_zero() {
            "0".to_owned()
        } else if value.is_sign_positive() {
            format!("+{}", self.num(value))
        } else {
            format!("-{}", self.num(value.abs()))
        }
    }

    /// A number with its stored digits; German uses a decimal comma.
    fn num(&self, value: Decimal) -> String {
        let text = if value.is_zero() {
            "0".to_owned()
        } else {
            value.to_string()
        };
        match self.language {
            Language::En => text,
            Language::De => text.replace('.', ","),
        }
    }

    #[allow(
        clippy::unused_self,
        reason = "kept a method so all formatting reads alike"
    )]
    /// Unit symbol; German writes inch as `Zoll`.
    fn unit_name(&self, unit: Unit) -> &'static str {
        match (self.language, unit) {
            (Language::De, Unit::In) => "Zoll",
            _ => unit_name_en(unit),
        }
    }

    fn with_unit(&self, text: &str, unit: Option<Unit>) -> String {
        match unit {
            Some(Unit::Deg) => format!("{text}°"),
            Some(unit) => format!("{text} {}", self.unit_name(unit)),
            None => text.to_owned(),
        }
    }
}

fn unit_name_en(unit: Unit) -> &'static str {
    match unit {
        Unit::Mm => "mm",
        Unit::In => "in",
        Unit::Deg => "°",
    }
}
