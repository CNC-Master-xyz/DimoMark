//! QIF plans and results, a subset (FR-EXP-10, FR-MEA-05, A.26).
//!
//! QIF is the XML standard of ISO 23952 (version 3.0 is written). This module writes the
//! inspection plan of a project, with its results on request, and reads the results of a QIF
//! document into the table the result import plans from (`dimo_core::result_import`). It is a
//! subset: what is written and read is listed in `docs/user/en/qif.md`. The element names were
//! written from knowledge of the public standard without the schema files at hand, so the
//! documents are not validated against the official schema and no conformance is claimed.
//!
//! - [`QifExporter`] writes the document (an [`Exporter`](crate::export::Exporter)). The bytes
//!   depend on the project only: ids are derived from the numbering order and the sample order,
//!   the document id from the current drawing revision, and there is no time stamp (rule 11).
//!   Numbers are the stored decimal text (rule 5).
//! - [`read_results`] reads a document's measurement results. A measurement is matched to a
//!   characteristic by the id this app wrote into the plan, else by the item name as display
//!   number. The cells are [`ResultTable`] rows in the layout of [`import_mapping`], so the
//!   preview, the conflicts and the undo step are those of the CSV and spreadsheet import.
//!
//! Reading refuses a document type declaration, so no entity is expanded and nothing outside the
//! file is read.

mod read;
mod write;

use dimo_core::{
    CharId, Characteristic, DecimalSign, ImportLayout, ImportMapping, Project, Unit,
    evaluation::is_measured,
};

pub use read::read_results;
pub use write::{QifExporter, document};

/// The QIF version written, as the `versionQIF` attribute.
pub const QIF_VERSION: &str = "3.0.0";

/// The XML namespace of QIF 3.
pub const QIF_NAMESPACE: &str = "http://qifstandards.org/xsd/qif3";

/// Name of the attribute that carries the characteristic id of the project (a UUID) on every
/// characteristic item of a plan. A results document read back is matched by it first.
pub const ID_ATTRIBUTE: &str = "DimoMark.CharacteristicId";

/// Largest document read, as for the CSV and spreadsheet import.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Most nodes of a document the reader accepts.
const MAX_NODES: u32 = 4_000_000;

/// Deepest element nesting the XML readers accept. The parser of `roxmltree` recurses per level,
/// so a document nested deeper than a real one ever is would overflow the stack.
pub(crate) const MAX_DEPTH: usize = 128;

/// True if `text` nests elements deeper than [`MAX_DEPTH`]. A scan of the tags, so it is safe to
/// run before parsing; comments, CDATA sections and instructions are skipped, a quoted `>` in an
/// attribute does not end a tag.
pub(crate) fn nested_too_deep(text: &str) -> bool {
    let bytes = text.as_bytes();
    let find = |from: usize, needle: &[u8]| {
        bytes[from..]
            .windows(needle.len())
            .position(|w| w == needle)
            .map_or(bytes.len(), |p| from + p + needle.len())
    };
    let (mut at, mut depth) = (0usize, 0usize);
    while let Some(offset) = bytes[at..].iter().position(|b| *b == b'<') {
        at += offset;
        let rest = &bytes[at..];
        if rest.starts_with(b"<!--") {
            at = find(at, b"-->");
        } else if rest.starts_with(b"<![CDATA[") {
            at = find(at, b"]]>");
        } else if rest.starts_with(b"<?") {
            at = find(at, b"?>");
        } else if rest.starts_with(b"<!") {
            at = find(at, b">");
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            at = find(at, b">");
        } else {
            let mut quote: Option<u8> = None;
            let mut end = bytes.len();
            for (i, b) in bytes.iter().enumerate().skip(at + 1) {
                match (*b, quote) {
                    (b'"' | b'\'', None) => quote = Some(*b),
                    (q, Some(open)) if q == open => quote = None,
                    (b'>', None) => {
                        end = i;
                        break;
                    }
                    _ => {}
                }
            }
            if end > 0 && bytes.get(end - 1) != Some(&b'/') {
                depth += 1;
                if depth > MAX_DEPTH {
                    return true;
                }
            }
            at = end.saturating_add(1);
        }
        if at >= bytes.len() {
            break;
        }
    }
    false
}

/// Header of the table [`read_results`] returns: characteristic, part, value.
pub const TABLE_HEADER: [&str; 3] = ["Characteristic", "Serial", "Value"];

/// The mapping of the table [`read_results`] returns: one row per measurement, header in row 1,
/// values with a decimal point. The planner reads a QIF document with it, so the dialog needs no
/// mapping step.
pub fn import_mapping() -> ImportMapping {
    ImportMapping {
        layout: ImportLayout::MeasurementRows,
        header_row: Some(1),
        characteristic_column: 0,
        first_value_column: 1,
        last_value_column: None,
        serial_column: 1,
        value_column: 2,
        decimal: DecimalSign::Point,
    }
}

/// Why a QIF document cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QifError {
    /// Not well formed XML.
    #[error("the file is not valid XML: {0}")]
    NotXml(String),
    /// The document has a document type declaration. It is refused, so no entity is expanded.
    #[error("the file has a document type declaration, which is not read")]
    Dtd,
    /// XML, but the root element is not `QIFDocument`.
    #[error("the file is XML but not a QIF document")]
    NotQif,
    /// A QIF document without measurement results, for example a plan.
    #[error("the document holds no measurement results")]
    NoResults,
    /// The document counts in a unit that is not read.
    #[error("the document uses a unit that is not read: {0}")]
    Unit(String),
    /// Elements nested deeper than any real document.
    #[error("the document nests elements more than {MAX_DEPTH} levels deep")]
    TooDeep,
    /// More measurements than the import reads.
    #[error(
        "the document has more than {} measurements",
        dimo_core::result_import::MAX_ROWS
    )]
    TooManyRows,
}

/// One characteristic of the project a measurement can be matched to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QifTarget {
    /// The id of the characteristic, written into a plan as [`ID_ATTRIBUTE`].
    pub id: CharId,
    /// Display number, the key of the import plan.
    pub number: String,
    /// Unit of the characteristic; values of the document are converted to it.
    pub unit: Option<Unit>,
    /// True if the characteristic is judged OK or not OK, so the status of a measurement counts.
    pub attribute: bool,
    /// True if the characteristic is measured (inspected, not rejected, not removed).
    pub measured: bool,
}

/// The characteristics of the project a QIF document is read against.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QifTargets {
    items: Vec<QifTarget>,
}

impl QifTargets {
    /// The targets of `project`, in placement order.
    pub fn of(project: &Project) -> Self {
        Self {
            items: project.characteristics.iter().map(target).collect(),
        }
    }

    pub(crate) fn by_id(&self, id: &str) -> Option<&QifTarget> {
        self.items.iter().find(|t| t.id.to_string() == id)
    }

    /// The target with display number `number`; of equal numbers the measured one.
    pub(crate) fn by_number(&self, number: &str) -> Option<&QifTarget> {
        let mut found: Option<&QifTarget> = None;
        for item in self.items.iter().filter(|t| t.number == number) {
            if found.is_none_or(|f| !f.measured && item.measured) {
                found = Some(item);
            }
        }
        found
    }
}

fn target(c: &Characteristic) -> QifTarget {
    QifTarget {
        id: c.id,
        number: c.number.to_string(),
        unit: c.unit,
        attribute: c.effective_result_type() == dimo_core::ResultType::Attribute,
        measured: is_measured(c),
    }
}
