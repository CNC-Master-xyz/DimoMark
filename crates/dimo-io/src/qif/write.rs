//! The QIF writer (FR-EXP-10): plan and, on request, measurement results.
//!
//! One document holds the part, the characteristics (nominal, definition with limits, item) and,
//! for a results export, one `MeasurementResults` per measured part. Ids are positive integers
//! derived from the numbering order and the sample order, so equal projects give equal bytes.
//! Every item carries the characteristic id of the project as an attribute, which is how a
//! results document is matched again on import.
//!
//! Units: the file declares millimetres and degrees. Values of a characteristic in inches are
//! converted to millimetres exactly (25.4 mm per inch); the other values are written with the
//! stored digits.

use std::io::Write;

use dimo_core::hash::Sha256Hex;
use dimo_core::{
    Characteristic, CharacteristicKind, GeometricSymbol, MeasurementResult, Project, ResultCell,
    ResultValue, Sample, Unit, Verdict, ZoneShape, evaluate, measured_characteristics,
};
use rust_decimal::Decimal;

use super::{ID_ATTRIBUTE, QIF_NAMESPACE, QIF_VERSION};
use crate::export::{ExportError, ExportOptions, Exporter};

const NOMINAL_BASE: u32 = 1_000_000;
const DEFINITION_BASE: u32 = 2_000_000;
const ITEM_BASE: u32 = 3_000_000;
const RESULTS_BASE: u32 = 4_000_000;
const MEASUREMENT_BASE: u32 = 5_000_000;

/// Millimetres per inch, exact.
const MM_PER_INCH: Decimal = Decimal::from_parts(254, 0, 0, false, 1);

/// Writes the plan of a project as a QIF document, with its measurement results if `results`.
#[derive(Debug, Clone, Copy, Default)]
pub struct QifExporter {
    /// Also write the results of the measured parts.
    pub results: bool,
}

impl Exporter for QifExporter {
    fn file_extension(&self) -> &'static str {
        "qif"
    }

    fn export(
        &self,
        project: &Project,
        _opts: &ExportOptions,
        out: &mut dyn Write,
    ) -> Result<(), ExportError> {
        out.write_all(document(project, self.results).as_bytes())?;
        Ok(())
    }
}

/// How a characteristic is typed in QIF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Linear,
    Diameter,
    Radius,
    Angle,
    /// A geometric tolerance with the QIF name of its symbol.
    Geometric(&'static str),
    /// Everything QIF has no dimensional type for: threads, notes, surface texture and the like.
    Attribute,
}

impl Family {
    fn of(c: &Characteristic) -> Self {
        use CharacteristicKind as K;
        match c.kind {
            K::Linear | K::Depth => Self::Linear,
            K::Diameter => Self::Diameter,
            K::Radius | K::SphericalRadius => Self::Radius,
            K::Angle => Self::Angle,
            K::Geometric => c
                .geometric
                .as_ref()
                .and_then(|f| f.segments.first())
                .map_or(Self::Attribute, |s| Self::Geometric(symbol_name(s.symbol))),
            _ => Self::Attribute,
        }
    }

    /// The prefix of the element names: `Linear` gives `LinearCharacteristicItem`.
    fn prefix(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Diameter => "Diameter",
            Self::Radius => "Radius",
            Self::Angle => "AngleOfIntersection",
            Self::Geometric(name) => name,
            Self::Attribute => "Attribute",
        }
    }

    fn is_geometric(self) -> bool {
        matches!(self, Self::Geometric(_))
    }
}

fn symbol_name(symbol: GeometricSymbol) -> &'static str {
    use GeometricSymbol as S;
    match symbol {
        S::Straightness => "Straightness",
        S::Flatness => "Flatness",
        S::Circularity => "Circularity",
        S::Cylindricity => "Cylindricity",
        S::ProfileLine => "ProfileOfLine",
        S::ProfileSurface => "ProfileOfSurface",
        S::Parallelism => "Parallelism",
        S::Perpendicularity => "Perpendicularity",
        S::Angularity => "Angularity",
        S::Position => "Position",
        S::Concentricity => "Concentricity",
        S::Symmetry => "Symmetry",
        S::CircularRunout => "CircularRunout",
        S::TotalRunout => "TotalRunout",
    }
}

/// One characteristic of the plan with its place in the numbering order.
struct Entry<'a> {
    c: &'a Characteristic,
    /// One based position in number order; the ids are derived from it.
    n: u32,
    family: Family,
}

impl Entry<'_> {
    fn nominal_id(&self) -> u32 {
        NOMINAL_BASE + self.n
    }
    fn definition_id(&self) -> u32 {
        DEFINITION_BASE + self.n
    }
    fn item_id(&self) -> u32 {
        ITEM_BASE + self.n
    }
}

/// Value of a characteristic in the unit of the file.
fn file_value(value: Decimal, unit: Option<Unit>) -> Decimal {
    match unit {
        Some(Unit::In) => value.checked_mul(MM_PER_INCH).unwrap_or(value),
        _ => value,
    }
}

/// The document id: a version 8 UUID derived from the current drawing revision and the kind of
/// document, so it is the same for the same project and changes nothing between exports.
fn document_id(project: &Project, kind: &str) -> String {
    let seed = format!("dimomark-qif:{kind}:{}", project.current_revision);
    let mut bytes = *Sha256Hex::of(seed.as_bytes()).as_bytes();
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = Sha256Hex::from_bytes(&bytes).to_hex();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// A user defined attribute of an element.
enum Attr {
    Str(&'static str, String),
    Int(&'static str, u32),
}

/// The XML writer: two spaces per level, `\n` line ends.
struct Xml {
    out: String,
    depth: usize,
}

impl Xml {
    fn indent(&mut self) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
    }

    fn tag(&mut self, name: &str, attrs: &[(&str, String)]) {
        self.out.push('<');
        self.out.push_str(name);
        for (key, value) in attrs {
            self.out.push(' ');
            self.out.push_str(key);
            self.out.push_str("=\"");
            escape(&mut self.out, value, true);
            self.out.push('"');
        }
    }

    fn open(&mut self, name: &str, attrs: &[(&str, String)]) {
        self.indent();
        self.tag(name, attrs);
        self.out.push_str(">\n");
        self.depth += 1;
    }

    fn close(&mut self, name: &str) {
        self.depth = self.depth.saturating_sub(1);
        self.indent();
        self.out.push_str("</");
        self.out.push_str(name);
        self.out.push_str(">\n");
    }

    fn empty(&mut self, name: &str, attrs: &[(&str, String)]) {
        self.indent();
        self.tag(name, attrs);
        self.out.push_str("/>\n");
    }

    fn leaf(&mut self, name: &str, text: &str) {
        self.indent();
        self.tag(name, &[]);
        self.out.push('>');
        escape(&mut self.out, text, false);
        self.out.push_str("</");
        self.out.push_str(name);
        self.out.push_str(">\n");
    }

    fn attributes(&mut self, list: &[Attr]) {
        if list.is_empty() {
            return;
        }
        self.open("Attributes", &[("n", list.len().to_string())]);
        for attr in list {
            let (element, name, value) = match attr {
                Attr::Str(name, value) => ("AttributeStr", *name, value.clone()),
                Attr::Int(name, value) => ("AttributeInt", *name, value.to_string()),
            };
            self.open(element, &[]);
            self.leaf("Name", name);
            self.leaf("Value", &value);
            self.close(element);
        }
        self.close("Attributes");
    }
}

/// Writes `text` with the characters XML needs escaped; characters XML 1.0 does not allow are
/// left out.
fn escape(out: &mut String, text: &str, attribute: bool) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\n' if attribute => out.push_str("&#10;"),
            '\t' if attribute => out.push_str("&#9;"),
            '\n' | '\t' => out.push(ch),
            c if u32::from(c) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
}

fn id(n: u32) -> [(&'static str, String); 1] {
    [("id", n.to_string())]
}

fn count(n: usize) -> [(&'static str, String); 1] {
    [("n", n.to_string())]
}

/// The plan of `project` as a QIF document, with the results of its samples if `with_results`.
/// Rejected, removed and not inspected characteristics are not part of it.
pub fn document(project: &Project, with_results: bool) -> String {
    let entries: Vec<Entry<'_>> = measured_characteristics(project)
        .into_iter()
        .zip(1u32..)
        .map(|(c, n)| Entry {
            c,
            n,
            family: Family::of(c),
        })
        .collect();
    let mut x = Xml {
        out: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"),
        depth: 0,
    };
    let measured: Vec<(u32, &Sample, Vec<&MeasurementResult>)> = if with_results {
        measured_parts(project, &entries)
    } else {
        Vec::new()
    };
    let max_id = measured
        .iter()
        .map(|(n, _, results)| {
            MEASUREMENT_BASE + n * 100_000 + u32::try_from(results.len()).unwrap_or(0)
        })
        .max()
        .unwrap_or(0)
        .max(ITEM_BASE + u32::try_from(entries.len()).unwrap_or(0));
    x.open(
        "QIFDocument",
        &[
            ("xmlns", QIF_NAMESPACE.to_owned()),
            (
                "xmlns:xsi",
                "http://www.w3.org/2001/XMLSchema-instance".to_owned(),
            ),
            ("versionQIF", QIF_VERSION.to_owned()),
            ("idMax", max_id.to_string()),
        ],
    );
    x.leaf(
        "QPId",
        &document_id(project, if with_results { "results" } else { "plan" }),
    );
    x.open("Header", &[]);
    x.open("Application", &[]);
    x.leaf("Name", "DimoMark");
    x.close("Application");
    x.close("Header");
    file_units(&mut x);
    product(&mut x, project);
    characteristics(&mut x, &entries);
    if with_results {
        results(&mut x, &entries, &measured);
    }
    x.close("QIFDocument");
    x.out
}

/// The units of the file: millimetres and degrees.
fn file_units(x: &mut Xml) {
    x.open("FileUnits", &[]);
    x.open("PrimaryUnits", &[]);
    x.open("LinearUnit", &[]);
    x.leaf("SIUnitName", "meter");
    x.open("UnitConversion", &[]);
    x.leaf("Factor", "0.001");
    x.close("UnitConversion");
    x.leaf("UnitName", "mm");
    x.close("LinearUnit");
    x.open("AngularUnit", &[]);
    x.leaf("SIUnitName", "radian");
    x.open("UnitConversion", &[]);
    x.leaf("Factor", "0.017453292519943295");
    x.close("UnitConversion");
    x.leaf("UnitName", "degree");
    x.close("AngularUnit");
    x.close("PrimaryUnits");
    x.close("FileUnits");
}

fn product(x: &mut Xml, project: &Project) {
    let info = &project.info;
    x.open("Product", &[]);
    x.open("PartSet", &count(1));
    x.open("Part", &id(1));
    let name = if info.part_name.is_empty() {
        &info.part_number
    } else {
        &info.part_name
    };
    if !name.is_empty() {
        x.leaf("Name", name);
    }
    if !info.part_number.is_empty() {
        x.leaf("Number", &info.part_number);
    }
    if let Some(revision) = project.current_revision()
        && !revision.label.is_empty()
    {
        x.leaf("Revision", &revision.label);
    }
    let mut attrs = Vec::new();
    if !info.customer.is_empty() {
        attrs.push(Attr::Str("DimoMark.Customer", info.customer.clone()));
    }
    if !info.order_reference.is_empty() {
        attrs.push(Attr::Str("DimoMark.Order", info.order_reference.clone()));
    }
    x.attributes(&attrs);
    x.close("Part");
    x.close("PartSet");
    x.close("Product");
}

fn characteristics(x: &mut Xml, entries: &[Entry<'_>]) {
    x.open("Characteristics", &[]);
    x.open("CharacteristicNominals", &count(entries.len()));
    for e in entries {
        let name = format!("{}CharacteristicNominal", e.family.prefix());
        let target =
            e.c.nominal
                .filter(|_| !e.family.is_geometric() && e.family != Family::Attribute);
        match target {
            Some(value) => {
                x.open(&name, &id(e.nominal_id()));
                x.leaf("TargetValue", &file_value(value, e.c.unit).to_string());
                x.close(&name);
            }
            None => x.empty(&name, &id(e.nominal_id())),
        }
    }
    x.close("CharacteristicNominals");
    x.open("CharacteristicDefinitions", &count(entries.len()));
    for e in entries {
        definition(x, e);
    }
    x.close("CharacteristicDefinitions");
    x.open("CharacteristicItems", &count(entries.len()));
    for e in entries {
        item(x, e);
    }
    x.close("CharacteristicItems");
    x.close("Characteristics");
}

fn definition(x: &mut Xml, e: &Entry<'_>) {
    let name = format!("{}CharacteristicDefinition", e.family.prefix());
    let unit = e.c.unit;
    match e.family {
        Family::Attribute => x.empty(&name, &id(e.definition_id())),
        Family::Geometric(_) => {
            let value =
                e.c.geometric
                    .as_ref()
                    .and_then(|f| f.segments.first())
                    .and_then(|s| s.tolerance)
                    .or(e.c.upper_limit);
            match value {
                Some(value) => {
                    x.open(&name, &id(e.definition_id()));
                    x.leaf("ToleranceValue", &file_value(value, unit).to_string());
                    x.close(&name);
                }
                None => x.empty(&name, &id(e.definition_id())),
            }
        }
        _ => {
            if e.c.upper_limit.is_none() && e.c.lower_limit.is_none() {
                x.empty(&name, &id(e.definition_id()));
                return;
            }
            x.open(&name, &id(e.definition_id()));
            x.open("Tolerance", &[]);
            if let Some(upper) = e.c.upper_limit {
                x.leaf("MaxValue", &file_value(upper, unit).to_string());
            }
            if let Some(lower) = e.c.lower_limit {
                x.leaf("MinValue", &file_value(lower, unit).to_string());
            }
            x.close("Tolerance");
            x.close(&name);
        }
    }
}

fn item(x: &mut Xml, e: &Entry<'_>) {
    let c = e.c;
    let name = format!("{}CharacteristicItem", e.family.prefix());
    x.open(&name, &id(e.item_id()));
    x.leaf("Name", &c.number.to_string());
    x.leaf("CharacteristicNominalId", &e.nominal_id().to_string());
    x.leaf("CharacteristicDefinitionId", &e.definition_id().to_string());
    let mut attrs = vec![
        Attr::Str(ID_ATTRIBUTE, c.id.to_string()),
        Attr::Str("DimoMark.Kind", crate::export::kind_id(c.kind).to_owned()),
    ];
    let mut text = |name, value: &str| {
        if !value.is_empty() {
            attrs.push(Attr::Str(name, value.to_owned()));
        }
    };
    text("DimoMark.Requirement", &c.requirement_text);
    text("DimoMark.Fit", c.fit.as_deref().unwrap_or(""));
    text("DimoMark.Method", &c.inspection.method);
    text("DimoMark.Gauge", &c.inspection.gauge);
    text("DimoMark.Sampling", &c.inspection.sampling);
    text("DimoMark.Frequency", &c.inspection.frequency);
    text("DimoMark.Comment", &c.comment);
    if let Some(unit) = c.unit {
        attrs.push(Attr::Str(
            "DimoMark.Unit",
            crate::export::unit_id(unit).to_owned(),
        ));
    }
    if c.classification != dimo_core::Classification::None {
        attrs.push(Attr::Str(
            "DimoMark.Classification",
            crate::export::classification_id(c.classification).to_owned(),
        ));
    }
    if e.family == Family::Attribute {
        // QIF has no typed limits for these, so the values travel as attributes.
        for (name, value) in [
            ("DimoMark.Nominal", c.nominal),
            ("DimoMark.UpperLimit", c.upper_limit),
            ("DimoMark.LowerLimit", c.lower_limit),
        ] {
            if let Some(value) = value {
                attrs.push(Attr::Str(name, file_value(value, c.unit).to_string()));
            }
        }
    }
    if c.quantity > 1 {
        attrs.push(Attr::Int("DimoMark.Quantity", c.quantity));
    }
    if let Some(segment) = c.geometric.as_ref().and_then(|f| f.segments.first()) {
        match segment.zone_shape {
            ZoneShape::Width => {}
            ZoneShape::Diameter => attrs.push(Attr::Str("DimoMark.Zone", "diameter".to_owned())),
            ZoneShape::SphericalDiameter => {
                attrs.push(Attr::Str("DimoMark.Zone", "spherical_diameter".to_owned()));
            }
        }
        let datums: Vec<&str> = segment.datums().map(|d| d.label.as_str()).collect();
        if !datums.is_empty() {
            attrs.push(Attr::Str("DimoMark.Datums", datums.join("|")));
        }
    }
    x.attributes(&attrs);
    x.close(&name);
}

/// The samples with at least one result of a characteristic of the plan, with their one based
/// position among all samples and those results in the order of `entries`.
fn measured_parts<'a>(
    project: &'a Project,
    entries: &[Entry<'_>],
) -> Vec<(u32, &'a Sample, Vec<&'a MeasurementResult>)> {
    let mut parts = Vec::new();
    for (sample, n) in project.samples.iter().zip(1u32..) {
        let results: Vec<&MeasurementResult> = entries
            .iter()
            .filter_map(|e| {
                project.result(ResultCell {
                    sample: sample.id,
                    characteristic: e.c.id,
                })
            })
            .collect();
        if !results.is_empty() {
            parts.push((n, sample, results));
        }
    }
    parts
}

fn results(x: &mut Xml, entries: &[Entry<'_>], parts: &[(u32, &Sample, Vec<&MeasurementResult>)]) {
    x.open("MeasurementResultsSet", &count(parts.len()));
    for (n, sample, results) in parts {
        x.open("MeasurementResults", &id(RESULTS_BASE + n));
        x.open("InspectionTraceability", &[]);
        x.leaf("SerialNumber", &sample.serial);
        x.close("InspectionTraceability");
        x.open("MeasuredCharacteristics", &[]);
        x.open("CharacteristicMeasurements", &count(results.len()));
        for (result, k) in results.iter().zip(1u32..) {
            let Some(entry) = entries.iter().find(|e| e.c.id == result.characteristic) else {
                continue;
            };
            let name = format!("{}CharacteristicMeasurement", entry.family.prefix());
            x.open(&name, &id(MEASUREMENT_BASE + n * 100_000 + k));
            x.leaf("CharacteristicItemId", &entry.item_id().to_string());
            x.open("Status", &[]);
            x.leaf(
                "CharacteristicStatusEnum",
                match evaluate(entry.c, Some(result)) {
                    Verdict::Pass => "PASS",
                    Verdict::Fail => "FAIL",
                    Verdict::NotEvaluated | Verdict::Missing => "UNKNOWN",
                },
            );
            x.close("Status");
            if let ResultValue::Variable { value } = result.value {
                x.leaf("Value", &file_value(value, entry.c.unit).to_string());
            }
            x.close(&name);
        }
        x.close("CharacteristicMeasurements");
        x.close("MeasuredCharacteristics");
        let mut attrs = Vec::new();
        for (name, value) in [
            ("DimoMark.Date", &sample.date),
            ("DimoMark.Inspector", &sample.inspector),
            ("DimoMark.Gauges", &sample.gauges),
            ("DimoMark.Comment", &sample.comment),
        ] {
            if !value.is_empty() {
                attrs.push(Attr::Str(name, value.clone()));
            }
        }
        x.attributes(&attrs);
        x.close("MeasurementResults");
    }
    x.close("MeasurementResultsSet");
}
