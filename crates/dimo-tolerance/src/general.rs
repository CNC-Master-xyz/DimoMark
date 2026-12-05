//! General tolerance designations of a title block and general geometric tolerances
//! (FR-TOL-02, FR-TOL-03, FR-TOL-05).
//!
//! A designation such as `ISO 2768-mK` names up to two classes: one for linear and angular
//! dimensions and one for geometric tolerances. [`GeneralDesignation::parse`] maps it to the
//! shipped tables and their class columns. [`general_geometric`] answers what the geometric
//! class allows for one characteristic and length.

use dimo_core::derivation::{
    DerivationRule, GeometricDerivation, GeometricLength, TableLookup, TableRef,
    ToleranceDerivation,
};
use dimo_core::geometric::GeometricSymbol;
use rust_decimal::Decimal;

use crate::format::{GeometricCharacteristic, RangeOf};
use crate::interpret::size_range;
use crate::load::TableSet;
use crate::table::{GeometricTolerance, LookupError};

/// Table id of ISO 2768-1: linear and angular dimensions, classes f, m, c, v.
pub const ISO_2768_1: &str = "iso-2768-1";
/// Table id of ISO 2768-2: geometric tolerances, classes H, K, L.
pub const ISO_2768_2: &str = "iso-2768-2";
/// Table id of ISO 13920: welded constructions, classes A to D and E to H.
pub const ISO_13920: &str = "iso-13920";
/// Table id of ISO 9013: thermal cutting, dimensional tolerance classes 1 and 2.
pub const ISO_9013: &str = "iso-9013";

/// A class of a shipped table.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClassChoice {
    /// Table id, e.g. `iso-2768-1`.
    pub table: &'static str,
    /// Class column, e.g. `m`.
    pub class: String,
}

/// What a general tolerance designation names.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GeneralDesignation {
    /// Class for linear and angular dimensions (FR-TOL-01 level 4).
    pub dimensional: Option<ClassChoice>,
    /// Class of the general geometric tolerances (FR-TOL-03).
    pub geometric: Option<ClassChoice>,
}

impl GeneralDesignation {
    /// Parse a designation as written in a title block. At least one class must be named.
    ///
    /// - `ISO 2768-mK`, `ISO 2768-m`, `ISO 2768-K`, `DIN ISO 2768 mK`, `ISO 2768-mK-E`:
    ///   f, m, c or v for dimensions and H, K or L for geometric tolerances. A trailing `E`
    ///   (envelope requirement) is accepted and ignored.
    /// - `ISO 13920-BF`, `EN ISO 13920-B`, `ISO 13920-F`: A to D for dimensions and E to H
    ///   for straightness, flatness and parallelism.
    /// - `ISO 9013-1`, `ISO 9013-342`: the last digit is the dimensional tolerance class 1 or
    ///   2; the two digits before it grade the cut surface and are not used here.
    ///
    /// Letter case is ignored where the letters stay unambiguous. Returns `None` for anything
    /// else.
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = text
            .split(|c: char| c.is_whitespace() || matches!(c, '-' | '\u{2013}' | '\u{2212}' | ':'))
            .filter(|w| !w.is_empty())
            .peekable();
        while words
            .peek()
            .is_some_and(|w| ["DIN", "EN", "ISO"].contains(&w.to_ascii_uppercase().as_str()))
        {
            words.next();
        }
        let number = words.next()?;
        let rest: Vec<&str> = words.collect();
        let found = match number {
            "2768" => iso_2768(&rest)?,
            "13920" => iso_13920(&rest)?,
            "9013" => iso_9013(&rest)?,
            _ => return None,
        };
        (found.dimensional.is_some() || found.geometric.is_some()).then_some(found)
    }
}

fn choice(table: &'static str, class: impl Into<String>) -> ClassChoice {
    ClassChoice {
        table,
        class: class.into(),
    }
}

/// `m`, `K`, `mK`, `m K`, also with the part number in front (`1 m`, `2 K`) and `E` behind.
fn iso_2768(words: &[&str]) -> Option<GeneralDesignation> {
    let mut letters = String::new();
    for (i, word) in words.iter().enumerate() {
        if i == 0 && matches!(*word, "1" | "2") {
            continue;
        }
        letters.push_str(word);
    }
    let mut found = GeneralDesignation {
        dimensional: None,
        geometric: None,
    };
    let mut envelope = false;
    for c in letters.chars() {
        let lower = c.to_ascii_lowercase();
        let first = found.dimensional.is_none() && found.geometric.is_none();
        match lower {
            _ if envelope => return None,
            'f' | 'm' | 'c' | 'v' if first => found.dimensional = Some(choice(ISO_2768_1, lower)),
            'h' | 'k' | 'l' if found.geometric.is_none() => {
                found.geometric = Some(choice(ISO_2768_2, c.to_ascii_uppercase()));
            }
            'e' => envelope = true,
            _ => return None,
        }
    }
    Some(found)
}

/// `B`, `F`, `BF`, `B F`.
fn iso_13920(words: &[&str]) -> Option<GeneralDesignation> {
    let mut found = GeneralDesignation {
        dimensional: None,
        geometric: None,
    };
    for c in words.concat().chars() {
        let upper = c.to_ascii_uppercase();
        let first = found.dimensional.is_none() && found.geometric.is_none();
        match upper {
            'A'..='D' if first => found.dimensional = Some(choice(ISO_13920, upper)),
            'E'..='H' if found.geometric.is_none() => {
                found.geometric = Some(choice(ISO_13920, upper));
            }
            _ => return None,
        }
    }
    Some(found)
}

/// `1`, `2`, or three digits whose last is the tolerance class.
fn iso_9013(words: &[&str]) -> Option<GeneralDesignation> {
    let digits = words.concat();
    if !matches!(digits.len(), 1 | 3) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let class = digits.chars().last().filter(|c| matches!(c, '1' | '2'))?;
    Some(GeneralDesignation {
        dimensional: Some(choice(ISO_9013, class)),
        geometric: None,
    })
}

/// The general geometric tolerance for `characteristic` under `class` of table `table`
/// (FR-TOL-03, FR-TOL-05): the width of the tolerance zone in mm with the row it came from.
///
/// `length` in mm is the length that selects the row, see [`crate::Table::geometric`]. `None`
/// is enough where the value holds for any length (circular run-out in ISO 2768-2).
pub fn general_geometric(
    tables: &TableSet,
    table: &str,
    class: &str,
    characteristic: GeometricCharacteristic,
    length: Option<Decimal>,
) -> Result<GeometricTolerance, LookupError> {
    tables
        .get(table)
        .ok_or_else(|| LookupError::NoGeometricPart {
            table: table.to_owned(),
            characteristic,
        })?
        .geometric(characteristic, class, length)
}

impl GeometricCharacteristic {
    /// The symbol of a feature control frame for this characteristic (data model
    /// `geometric`).
    pub fn symbol(self) -> GeometricSymbol {
        match self {
            Self::Straightness => GeometricSymbol::Straightness,
            Self::Flatness => GeometricSymbol::Flatness,
            Self::Parallelism => GeometricSymbol::Parallelism,
            Self::Perpendicularity => GeometricSymbol::Perpendicularity,
            Self::Symmetry => GeometricSymbol::Symmetry,
            Self::CircularRunOut => GeometricSymbol::CircularRunout,
        }
    }

    /// The characteristic general tolerance tables can hold for a frame symbol; `None` for
    /// symbols without general tolerances (ISO 2768-2 gives none for them).
    pub fn of_symbol(symbol: GeometricSymbol) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.symbol() == symbol)
    }
}

impl GeometricTolerance {
    /// The derivation to store on a characteristic that gets this general geometric tolerance
    /// (FR-TOL-08): rule `general` with the table row, and what was asked of the table.
    /// `length` is the length in mm the tolerance was looked up with. The limits of the
    /// characteristic are `0` and [`GeometricTolerance::value`] in mm.
    pub fn derivation(&self, length: Option<Decimal>) -> ToleranceDerivation {
        ToleranceDerivation {
            draft: self.draft,
            geometric: Some(GeometricDerivation {
                symbol: self.characteristic.symbol(),
                length_of: match self.range_of {
                    RangeOf::ShorterSide => GeometricLength::ShorterSide,
                    RangeOf::LongerSide => GeometricLength::LongerSide,
                    RangeOf::Nominal | RangeOf::ShorterLeg => GeometricLength::Feature,
                },
                length,
                zone: self.value,
            }),
            ..ToleranceDerivation::new(DerivationRule::General {
                lookup: TableLookup {
                    table: TableRef {
                        id: self.table.clone(),
                        version: self.version,
                    },
                    part: self.part.clone(),
                    class: self.class.clone(),
                    range: size_range(&self.range),
                },
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> (Option<String>, Option<String>) {
        let d = GeneralDesignation::parse(text).unwrap_or(GeneralDesignation {
            dimensional: None,
            geometric: None,
        });
        let show = |c: Option<ClassChoice>| c.map(|c| format!("{} {}", c.table, c.class));
        (show(d.dimensional), show(d.geometric))
    }

    fn both(dimensional: &str, geometric: &str) -> (Option<String>, Option<String>) {
        let some = |s: &str| (!s.is_empty()).then(|| s.to_owned());
        (some(dimensional), some(geometric))
    }

    #[test]
    fn iso_2768_designations() {
        let mk = both("iso-2768-1 m", "iso-2768-2 K");
        for text in [
            "ISO 2768-mK",
            "ISO 2768 - mK",
            "DIN ISO 2768-mK",
            "iso 2768 m K",
            "ISO 2768-m-K",
            "ISO 2768-mK-E",
            "ISO 2768\u{2013}mK",
            "2768-mK",
            "ISO 2768-MK",
        ] {
            assert_eq!(parsed(text), mk, "{text}");
        }
        assert_eq!(parsed("ISO 2768-f"), both("iso-2768-1 f", ""));
        assert_eq!(parsed("ISO 2768-1-c"), both("iso-2768-1 c", ""));
        assert_eq!(parsed("ISO 2768-2-L"), both("", "iso-2768-2 L"));
        assert_eq!(parsed("ISO 2768-vH"), both("iso-2768-1 v", "iso-2768-2 H"));
        for bad in [
            "ISO 2768",
            "ISO 2768-x",
            "ISO 2768-mm",
            "ISO 2768-Km",
            "ISO 2768-mKK",
            "ISO 2768-mEK",
            "ISO 2768-E",
            "ISO 286-H7",
            "",
        ] {
            assert_eq!(GeneralDesignation::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn iso_13920_designations() {
        assert_eq!(parsed("ISO 13920-BF"), both("iso-13920 B", "iso-13920 F"));
        assert_eq!(parsed("DIN EN ISO 13920-B"), both("iso-13920 B", ""));
        assert_eq!(
            parsed("EN ISO 13920 - a e"),
            both("iso-13920 A", "iso-13920 E")
        );
        assert_eq!(parsed("ISO 13920-H"), both("", "iso-13920 H"));
        for bad in ["ISO 13920", "ISO 13920-FB", "ISO 13920-BB", "ISO 13920-K"] {
            assert_eq!(GeneralDesignation::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn iso_9013_designations() {
        assert_eq!(parsed("ISO 9013-1"), both("iso-9013 1", ""));
        assert_eq!(parsed("EN ISO 9013-342"), both("iso-9013 2", ""));
        assert_eq!(parsed("ISO 9013 231"), both("iso-9013 1", ""));
        for bad in [
            "ISO 9013",
            "ISO 9013-3",
            "ISO 9013-34",
            "ISO 9013-343",
            "ISO 9013-a",
        ] {
            assert_eq!(GeneralDesignation::parse(bad), None, "{bad}");
        }
    }
}
