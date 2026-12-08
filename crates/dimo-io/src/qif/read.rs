//! The QIF results reader (FR-MEA-05).
//!
//! Reads what the writer of this module writes and what other documents commonly hold in the
//! same places: characteristic items (`*CharacteristicItem` with an `id`, a `Name` and
//! attributes) and measurement results (`MeasurementResults` with a serial number and
//! `*CharacteristicMeasurement` entries that name an item and hold a value or a status).
//! Everything else is ignored. Matching of an item to a characteristic of the project: the id
//! this app wrote as [`ID_ATTRIBUTE`], else the item name read as display number.
//!
//! The result is a [`ResultTable`] with one row per measurement, so the import plan of
//! `dimo_core::result_import` does the rest. Values are converted to the unit of the matched
//! characteristic; a document in inches read against a characteristic in millimetres is
//! converted exactly, the other way round the quotient is rounded to 8 decimals.

use std::collections::HashMap;
use std::str::FromStr;

use dimo_core::result_import::MAX_ROWS;
use dimo_core::{ResultTable, Unit};
use roxmltree::{Document, Node, ParsingOptions};
use rust_decimal::Decimal;

use super::{ID_ATTRIBUTE, MAX_NODES, QifError, QifTarget, QifTargets, TABLE_HEADER};

/// Millimetres per inch, exact.
const MM_PER_INCH: Decimal = Decimal::from_parts(254, 0, 0, false, 1);

/// What the document counts in.
struct Units {
    /// Millimetres per linear unit of the file.
    mm_per_unit: Decimal,
    /// True if angles are in degrees, the only angular unit that is read.
    degrees: bool,
}

/// An item of the document's plan, resolved against the project.
struct Item<'t> {
    /// What the characteristic cell of the table says.
    label: String,
    target: Option<&'t QifTarget>,
    angular: bool,
}

/// Reads the measurement results of the QIF document `text` against `targets` into a table of
/// one row per measurement: characteristic, part, value (see [`TABLE_HEADER`]).
pub fn read_results(text: &str, targets: &QifTargets) -> Result<ResultTable, QifError> {
    if super::nested_too_deep(text) {
        return Err(QifError::TooDeep);
    }
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_NODES,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options).map_err(|e| match e {
        roxmltree::Error::DtdDetected => QifError::Dtd,
        other => QifError::NotXml(other.to_string()),
    })?;
    let root = document.root_element();
    if root.tag_name().name() != "QIFDocument" {
        return Err(QifError::NotQif);
    }
    let units = units(root)?;
    let items = items(root, targets);

    let mut rows: Vec<Vec<String>> = vec![TABLE_HEADER.iter().map(|h| (*h).to_owned()).collect()];
    let mut any = false;
    for results in elements(root, |name| name == "MeasurementResults") {
        any = true;
        let serial = elements(results, |name| name == "SerialNumber")
            .next()
            .map(text_of)
            .unwrap_or_default();
        for measurement in elements(results, |name| name.ends_with("CharacteristicMeasurement")) {
            let Some(item) = child(measurement, "CharacteristicItemId")
                .map(text_of)
                .and_then(|id| items.get(id.as_str()))
            else {
                continue;
            };
            let Some(value) = measured_text(measurement, item, &units)? else {
                continue;
            };
            if rows.len() > MAX_ROWS {
                return Err(QifError::TooManyRows);
            }
            rows.push(vec![item.label.clone(), serial.clone(), value]);
        }
    }
    if !any {
        return Err(QifError::NoResults);
    }
    Ok(ResultTable::new(rows))
}

/// Descendant elements of `node` whose local name satisfies `test`, in document order.
fn elements<'a, 'i: 'a>(
    node: Node<'a, 'i>,
    test: impl Fn(&str) -> bool + 'a,
) -> impl Iterator<Item = Node<'a, 'i>> {
    node.descendants()
        .filter(move |n| n.is_element() && test(n.tag_name().name()))
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}

/// The trimmed text of an element.
fn text_of(node: Node<'_, '_>) -> String {
    node.text().unwrap_or("").trim().to_owned()
}

fn units(root: Node<'_, '_>) -> Result<Units, QifError> {
    let mut units = Units {
        mm_per_unit: Decimal::ONE,
        degrees: true,
    };
    if let Some(linear) = elements(root, |n| n == "LinearUnit").next() {
        let factor = factor(linear);
        let name = child(linear, "UnitName").map(text_of).unwrap_or_default();
        units.mm_per_unit = match (factor, name.to_lowercase().as_str()) {
            (Some(factor), _) => factor
                .checked_mul(Decimal::ONE_THOUSAND)
                .ok_or_else(|| QifError::Unit(name.clone()))?,
            (None, "" | "mm" | "millimeter" | "millimetre") => Decimal::ONE,
            (None, "in" | "inch") => MM_PER_INCH,
            (None, "cm" | "centimeter" | "centimetre") => Decimal::TEN,
            (None, "m" | "meter" | "metre") => Decimal::ONE_THOUSAND,
            _ => return Err(QifError::Unit(name)),
        };
        if units.mm_per_unit <= Decimal::ZERO {
            return Err(QifError::Unit(name));
        }
    }
    if let Some(angular) = elements(root, |n| n == "AngularUnit").next() {
        let name = child(angular, "UnitName")
            .map(text_of)
            .unwrap_or_default()
            .to_lowercase();
        let si = child(angular, "SIUnitName")
            .map(text_of)
            .unwrap_or_default()
            .to_lowercase();
        let degree_factor = Decimal::new(17453, 6);
        units.degrees = match (factor(angular), name.as_str()) {
            (Some(factor), _) => factor.round_dp(6) == degree_factor,
            (None, "deg" | "degree" | "degrees") => true,
            // Only the SI unit of angles: radians.
            (None, "") => si != "radian",
            _ => false,
        };
    }
    Ok(units)
}

/// The conversion factor of a unit element.
fn factor(unit: Node<'_, '_>) -> Option<Decimal> {
    let text = child(unit, "UnitConversion")
        .and_then(|c| child(c, "Factor"))
        .map(text_of)?;
    parse_decimal(&text)
}

/// A decimal from text with or without an exponent.
fn parse_decimal(text: &str) -> Option<Decimal> {
    let text = text.trim();
    if text.contains(['e', 'E']) {
        Decimal::from_scientific(text).ok()
    } else {
        Decimal::from_str(text).ok()
    }
}

/// The items of the document by their `id`, resolved against `targets`.
fn items<'t>(root: Node<'_, '_>, targets: &'t QifTargets) -> HashMap<String, Item<'t>> {
    let mut items = HashMap::new();
    for node in elements(root, |n| n.ends_with("CharacteristicItem")) {
        let Some(id) = node.attribute("id") else {
            continue;
        };
        let name = child(node, "Name").map(text_of).unwrap_or_default();
        let target = written_id(node)
            .and_then(|uuid| targets.by_id(&uuid))
            .or_else(|| targets.by_number(&name));
        let label = match target {
            Some(t) => t.number.clone(),
            None if !name.is_empty() => name,
            None => format!("#{id}"),
        };
        items.insert(
            id.trim().to_owned(),
            Item {
                label,
                target,
                angular: node.tag_name().name().starts_with("Angle"),
            },
        );
    }
    items
}

/// The characteristic id this app wrote into an item.
fn written_id(item: Node<'_, '_>) -> Option<String> {
    let attributes = child(item, "Attributes")?;
    attributes
        .children()
        .filter(Node::is_element)
        .find(|a| child(*a, "Name").map(text_of).as_deref() == Some(ID_ATTRIBUTE))
        .and_then(|a| child(a, "Value"))
        .map(text_of)
}

/// The text of the value cell of one measurement, `None` if it holds neither a value nor a
/// status that says pass or fail.
fn measured_text(
    measurement: Node<'_, '_>,
    item: &Item<'_>,
    units: &Units,
) -> Result<Option<String>, QifError> {
    let value = child(measurement, "Value")
        .map(text_of)
        .filter(|v| !v.is_empty());
    let status = elements(measurement, |n| n == "CharacteristicStatusEnum")
        .next()
        .map(text_of)
        .and_then(|s| match s.to_uppercase().as_str() {
            "PASS" => Some("ok".to_owned()),
            "FAIL" => Some("not ok".to_owned()),
            _ => None,
        });
    // A characteristic judged OK or not OK takes the status, any other the value.
    if item.target.is_some_and(|t| t.attribute)
        && let Some(status) = status
    {
        return Ok(Some(status));
    }
    match value {
        Some(value) => convert(&value, item, units).map(Some),
        None => Ok(status),
    }
}

/// A measured value in the unit of the matched characteristic.
fn convert(text: &str, item: &Item<'_>, units: &Units) -> Result<String, QifError> {
    let unit = item.target.and_then(|t| t.unit);
    let Some(value) = parse_decimal(text) else {
        return Ok(text.to_owned());
    };
    if item.angular || unit == Some(Unit::Deg) {
        if !units.degrees {
            return Err(QifError::Unit("angular unit".to_owned()));
        }
        return Ok(if text.contains(['e', 'E']) {
            value.to_string()
        } else {
            text.to_owned()
        });
    }
    let into_inch = unit == Some(Unit::In);
    if units.mm_per_unit == Decimal::ONE && !into_inch {
        return Ok(if text.contains(['e', 'E']) {
            value.to_string()
        } else {
            text.to_owned()
        });
    }
    let Some(mm) = value.checked_mul(units.mm_per_unit) else {
        return Ok(text.to_owned());
    };
    if !into_inch {
        return Ok(mm.to_string());
    }
    Ok(mm.checked_div(MM_PER_INCH).map_or_else(
        || text.to_owned(),
        |v| v.round_dp(8).normalize().to_string(),
    ))
}
