//! Forward migrations of `project.json` and `audit.jsonl` (NFR-REL-03, ADR 0004).
//!
//! Every increase of [`SCHEMA_VERSION`] adds one [`Migration`] to [`MIGRATIONS`] and one
//! fixture folder `tests/fixtures/v<n>/` (testing.md). Migrations work on JSON values, because
//! the Rust types only describe the current version. Audit entries are migrated too: they hold
//! whole characteristics and balloons as before and after states, and the autosave journal
//! replays them onto the project.

use serde_json::Value;

use super::SCHEMA_VERSION;
use super::error::ProjectError;

/// One step from schema version `from` to `from + 1`.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// The version this step reads.
    pub from: u32,
    /// Rewrites the `project.json` value.
    pub project: fn(&mut Value) -> Result<(), String>,
    /// Rewrites one `audit.jsonl` entry.
    pub audit_entry: fn(&mut Value) -> Result<(), String>,
}

/// All migrations, oldest first. `MIGRATIONS[i].from == i + 1`.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        from: 1,
        project: v1::project,
        audit_entry: v1::audit_entry,
    },
    Migration {
        from: 2,
        project: v2::project,
        audit_entry: v2::audit_entry,
    },
    Migration {
        from: 3,
        project: v3::project,
        audit_entry: v3::audit_entry,
    },
    Migration {
        from: 4,
        project: v4::project,
        audit_entry: v4::audit_entry,
    },
];

fn object<'a>(
    value: &'a mut Value,
    what: &str,
) -> std::result::Result<&'a mut serde_json::Map<String, Value>, String> {
    value
        .as_object_mut()
        .ok_or_else(|| format!("{what} is not an object"))
}

fn array<'a>(value: &'a mut Value, what: &str) -> std::result::Result<&'a mut Vec<Value>, String> {
    value
        .as_array_mut()
        .ok_or_else(|| format!("{what} is not an array"))
}

fn field<'a>(
    map: &'a mut serde_json::Map<String, Value>,
    key: &str,
) -> std::result::Result<&'a mut Value, String> {
    map.get_mut(key).ok_or_else(|| format!("missing {key}"))
}

/// Version 4 to 5 (alpha task A.0, ADR 0011): the data model of milestones M4 to M6 in one
/// step.
///
/// - Characteristics get `role` (`normal`), `geometric`, `parent`, `flag_note`, `confidence`
///   (all `null`) and `revision_state` (`unchanged`).
/// - Sheets get `title_block` (`null`) and `ignored_regions` (empty).
/// - Tolerance settings get `general_geometric` and `thickness` (both `null`).
/// - Proposals inside `accept_proposals` commands get `role` (`normal`), `classification`
///   (`none`), `geometric`, `parent`, `flag_note` and `confidence` (all `null`).
/// - Tolerance derivations get `geometric` (`null`): on characteristics, on proposals and in
///   the `derivation` field values of `add_characteristic` and `update_fields` commands.
/// - The project gets `proposals` (empty) and `profile` (`null`).
///
/// Nothing is derived from old data: a version 4 project holds no information for the new
/// fields. The result source `{"type": "manual"}` keeps its shape.
mod v4 {
    use serde_json::{Value, json};

    use super::{array, field, object};

    type Result = std::result::Result<(), String>;

    /// `value` is a tolerance derivation or `null`.
    fn derivation(value: &mut Value) -> Result {
        if !value.is_null() {
            object(value, "derivation")?.insert("geometric".into(), Value::Null);
        }
        Ok(())
    }

    /// `value` is a list of characteristic field values.
    fn field_values(value: &mut Value) -> Result {
        for v in array(value, "values")? {
            let v = object(v, "field value")?;
            if v.get("field").and_then(Value::as_str) == Some("derivation") {
                derivation(field(v, "value")?)?;
            }
        }
        Ok(())
    }

    fn characteristic(value: &mut Value) -> Result {
        let c = object(value, "characteristic")?;
        derivation(field(c, "derivation")?)?;
        c.insert("role".into(), json!("normal"));
        for key in ["geometric", "parent", "flag_note", "confidence"] {
            c.insert(key.into(), Value::Null);
        }
        c.insert("revision_state".into(), json!("unchanged"));
        Ok(())
    }

    fn sheet(value: &mut Value) -> Result {
        let s = object(value, "sheet")?;
        s.insert("title_block".into(), Value::Null);
        s.insert("ignored_regions".into(), json!([]));
        Ok(())
    }

    /// `value` is a tolerance settings object.
    fn tolerance(value: &mut Value) -> Result {
        let t = object(value, "tolerance settings")?;
        t.insert("general_geometric".into(), Value::Null);
        t.insert("thickness".into(), Value::Null);
        Ok(())
    }

    /// `value` is a project settings object.
    fn settings(value: &mut Value) -> Result {
        tolerance(field(object(value, "settings")?, "tolerance")?)
    }

    fn proposal(value: &mut Value) -> Result {
        let p = object(value, "proposal")?;
        derivation(field(p, "derivation")?)?;
        p.insert("role".into(), json!("normal"));
        p.insert("classification".into(), json!("none"));
        for key in ["geometric", "parent", "flag_note", "confidence"] {
            p.insert(key.into(), Value::Null);
        }
        Ok(())
    }

    pub(super) fn project(value: &mut Value) -> Result {
        let p = object(value, "project")?;
        for c in array(field(p, "characteristics")?, "characteristics")? {
            characteristic(c)?;
        }
        for revision in array(field(p, "revisions")?, "revisions")? {
            let revision = object(revision, "revision")?;
            for s in array(field(revision, "sheets")?, "sheets")? {
                sheet(s)?;
            }
        }
        settings(field(p, "settings")?)?;
        p.insert("proposals".into(), json!([]));
        p.insert("profile".into(), Value::Null);
        Ok(())
    }

    /// Commands that hold proposals or tolerance settings, also inside batches.
    fn command(value: &mut Value) -> Result {
        let c = object(value, "command")?;
        match c.get("type").and_then(Value::as_str) {
            Some("accept_proposals") => {
                for p in array(field(c, "proposals")?, "proposals")? {
                    proposal(p)?;
                }
            }
            Some("set_tolerance_settings") => tolerance(field(c, "settings")?)?,
            Some("add_characteristic" | "update_fields") => field_values(field(c, "values")?)?,
            Some("batch") => {
                for inner in array(field(c, "commands")?, "commands")? {
                    command(inner)?;
                }
            }
            Some(_) => {}
            None => return Err("command without type".into()),
        }
        Ok(())
    }

    fn change(value: &mut Value) -> Result {
        let c = object(value, "change")?;
        let kind = c
            .get("type")
            .and_then(Value::as_str)
            .ok_or("change without type")?
            .to_owned();
        let keys: &[&str] = match kind.as_str() {
            "characteristic_inserted" | "characteristic_removed" => &["characteristic"],
            "characteristic_changed" | "sheet_changed" | "settings_changed" => &["before", "after"],
            _ => &[],
        };
        for key in keys {
            let state = field(c, key)?;
            match kind.as_str() {
                "sheet_changed" => sheet(state)?,
                "settings_changed" => settings(state)?,
                _ => characteristic(state)?,
            }
        }
        Ok(())
    }

    pub(super) fn audit_entry(value: &mut Value) -> Result {
        let entry = object(value, "audit entry")?;
        let action = object(field(entry, "action")?, "action")?;
        command(field(action, "command")?)?;
        for c in array(field(entry, "changes")?, "changes")? {
            change(c)?;
        }
        Ok(())
    }
}

/// Version 3 to 4 (MF F1, ADR 0010; MF decision 1: F1 and F4 share this step). Drawing
/// revisions get their source: every version 3 drawing is a PDF. Update commands in the audit
/// log become field value lists (MF F4).
///
/// Later parts of schema 4 (F3) add their rewrites here: project changes to [`project`],
/// commands and changes of audit entries to [`audit_entry`].
mod v3 {
    use serde_json::{Value, json};

    use super::{array, field, object};

    type Result = std::result::Result<(), String>;

    /// A version 3 revision: source `pdf`.
    fn revision(value: &mut Value) -> Result {
        let r = object(value, "revision")?;
        r.insert("source".into(), json!({ "type": "pdf" }));
        Ok(())
    }

    pub(super) fn project(value: &mut Value) -> Result {
        let p = object(value, "project")?;
        for r in array(field(p, "revisions")?, "revisions")? {
            revision(r)?;
        }
        Ok(())
    }

    /// Keys of the records that whole record commands carried, in the order of the struct fields.
    const PROJECT_INFO: &[&str] = &["part_number", "part_name", "customer", "order_reference"];
    const REPORT_INFO: &[&str] = &[
        "report_number",
        "report_date",
        "company_name",
        "inspected_by",
        "approved_by",
        "remarks",
    ];
    const SAMPLE: &[&str] = &["serial", "date", "inspector", "gauges", "comment"];

    /// Every key of `record` as a field value `{ "field": key, "value": ... }`, in `keys`
    /// order. The old command set every field, so the list sets every field too: lossless.
    fn values(record: &mut Value, keys: &[&str], what: &str) -> std::result::Result<Value, String> {
        let record = object(record, what)?;
        let values = keys
            .iter()
            .map(|key| {
                let value = record
                    .remove(*key)
                    .ok_or_else(|| format!("{what}: missing {key}"))?;
                Ok(json!({ "field": key, "value": value }))
            })
            .collect::<std::result::Result<Vec<_>, String>>()?;
        // Lossless: no key of the old record may be left over.
        if let Some(key) = record.keys().next() {
            return Err(format!("{what}: unexpected key {key}"));
        }
        Ok(Value::Array(values))
    }

    /// MF F4: the whole record and option per field update commands become field value
    /// lists, also inside batches. `update_project_info` and `update_report_info` list every
    /// field of the old `info`; `update_sample` names the sample by ID and lists every field
    /// of the old sample; `update_sheet` lists the fields that were not `null`, the scale as
    /// its two parts. The changes keep their shape, so the effect is the same.
    fn command(value: &mut Value) -> Result {
        let c = object(value, "command")?;
        match c.get("type").and_then(Value::as_str) {
            Some("update_project_info") => {
                let mut info = c.remove("info").ok_or("update_project_info without info")?;
                c.insert("values".into(), values(&mut info, PROJECT_INFO, "info")?);
            }
            Some("update_report_info") => {
                let mut info = c.remove("info").ok_or("update_report_info without info")?;
                c.insert("values".into(), values(&mut info, REPORT_INFO, "info")?);
            }
            Some("update_sample") => {
                let mut sample = c.remove("sample").ok_or("update_sample without sample")?;
                let id = object(&mut sample, "sample")?
                    .remove("id")
                    .ok_or("sample without id")?;
                c.insert("values".into(), values(&mut sample, SAMPLE, "sample")?);
                c.insert("sample".into(), id);
            }
            Some("update_sheet") => {
                let mut out = Vec::new();
                for key in ["rotation", "unit"] {
                    match c.remove(key) {
                        None | Some(Value::Null) => {}
                        Some(v) => out.push(json!({ "field": key, "value": v })),
                    }
                }
                match c.remove("scale") {
                    None | Some(Value::Null) => {}
                    Some(scale) => {
                        let scale = scale.as_object().ok_or("scale is not an object")?;
                        for (key, name) in
                            [("drawing", "scale_drawing"), ("actual", "scale_actual")]
                        {
                            let part = scale
                                .get(key)
                                .ok_or_else(|| format!("scale without {key}"))?;
                            out.push(json!({ "field": name, "value": part }));
                        }
                    }
                }
                c.insert("values".into(), Value::Array(out));
            }
            Some("batch") => {
                for inner in array(field(c, "commands")?, "commands")? {
                    command(inner)?;
                }
            }
            Some(_) => {}
            None => return Err("command without type".into()),
        }
        Ok(())
    }

    /// Commands: see [`command`]. No version 3 change holds a whole revision
    /// (`revision_label_changed` holds the label only), so the changes keep their shape.
    /// Checked: every change has a type.
    pub(super) fn audit_entry(value: &mut Value) -> Result {
        let entry = object(value, "audit entry")?;
        let action = object(field(entry, "action")?, "action")?;
        command(field(action, "command")?)?;
        for change in array(field(entry, "changes")?, "changes")? {
            let c = object(change, "change")?;
            if c.get("type").and_then(Value::as_str).is_none() {
                return Err("change without type".into());
            }
        }
        Ok(())
    }
}

/// Version 2 to 3 (T3.1, M3 decision 1): samples, results, report info and issued reports;
/// characteristics get a result type. `shorter_leg` (T2.9a, optional under version 2) is kept,
/// or written as `null` where a version 2 file has no key.
mod v2 {
    use serde_json::{Value, json};

    use super::{array, field, object};

    type Result = std::result::Result<(), String>;

    /// Result type `auto` (M3 decision 4); `shorter_leg` kept or `null`.
    fn characteristic(value: &mut Value) -> Result {
        let c = object(value, "characteristic")?;
        c.entry("shorter_leg").or_insert(Value::Null);
        c.insert("result_type".into(), json!("auto"));
        Ok(())
    }

    /// No samples, results or issued reports; empty report info.
    pub(super) fn project(value: &mut Value) -> Result {
        let p = object(value, "project")?;
        for c in array(field(p, "characteristics")?, "characteristics")? {
            characteristic(c)?;
        }
        p.insert("samples".into(), json!([]));
        p.insert("results".into(), json!([]));
        p.insert(
            "report_info".into(),
            json!({
                "report_number": "",
                "report_date": "",
                "company_name": "",
                "inspected_by": "",
                "approved_by": "",
                "remarks": ""
            }),
        );
        p.insert("issued_reports".into(), json!([]));
        Ok(())
    }

    /// Characteristic states in changes get the result type. Commands of version 2 keep their
    /// shape: no command holds a characteristic.
    pub(super) fn audit_entry(value: &mut Value) -> Result {
        let entry = object(value, "audit entry")?;
        for change in array(field(entry, "changes")?, "changes")? {
            let c = object(change, "change")?;
            let keys: &[&str] = match c.get("type").and_then(Value::as_str) {
                Some("characteristic_inserted" | "characteristic_removed") => &["characteristic"],
                Some("characteristic_changed") => &["before", "after"],
                Some(_) => &[],
                None => return Err("change without type".into()),
            };
            for key in keys {
                characteristic(field(c, key)?)?;
            }
        }
        Ok(())
    }
}

/// Version 1 to 2 (T2.4): structured display numbers, tolerance derivations, zone grids and
/// views, numbering and tolerance settings, insert anchors.
mod v1 {
    use serde_json::{Value, json};

    use super::{array, field, object};

    type Result = std::result::Result<(), String>;

    /// `number` becomes the display number text; limits that exist were typed by hand, so their
    /// derivation is `manual` (FR-TOL-08).
    fn characteristic(value: &mut Value) -> Result {
        let c = object(value, "characteristic")?;
        let number = field(c, "number")?
            .as_u64()
            .filter(|n| *n >= 1)
            .ok_or("number is not a positive integer")?;
        c.insert("number".into(), Value::String(number.to_string()));
        let has_limits = ["upper_limit", "lower_limit"]
            .iter()
            .any(|key| c.get(*key).is_some_and(|v| !v.is_null()));
        let derivation = if has_limits {
            json!({ "rule": { "rule": "manual" }, "draft": false, "hints": [], "conversion": null })
        } else {
            Value::Null
        };
        // Key order does not matter: the result is read into the Rust types.
        c.insert("derivation".into(), derivation);
        Ok(())
    }

    /// Sheets get no zone grid and no views.
    fn sheet(value: &mut Value) -> Result {
        let s = object(value, "sheet")?;
        s.insert("zone_grid".into(), Value::Null);
        s.insert("views".into(), json!([]));
        Ok(())
    }

    /// The insert policy moves from the lock to the numbering settings; the lock gets the list
    /// of numbers given while locked (none in version 1).
    fn numbering(value: &mut Value) -> Result {
        let n = object(value, "numbering")?;
        if let Some(lock) = n.get_mut("lock").filter(|l| !l.is_null()) {
            let lock = object(lock, "lock")?;
            match lock.remove("insert_policy") {
                Some(Value::String(policy)) if policy == "next_free" => {}
                other => return Err(format!("unexpected insert policy {other:?}")),
            }
            lock.insert("given".into(), json!([]));
        }
        Ok(())
    }

    /// Version 1 projects keep their placement order: strategy `manual`. Version 1 had only
    /// the next free insert policy and no tolerance settings.
    fn settings(value: &mut Value) -> Result {
        let s = object(value, "settings")?;
        s.insert(
            "numbering".into(),
            json!({
                "strategy": "manual",
                "multi_instance": "quantity",
                "insert_when_locked": "next_free"
            }),
        );
        s.insert(
            "tolerance".into(),
            json!({
                "general": null,
                "drawing_rule": null,
                "decimal_rules": [],
                "unit_rounding": { "mm_places": 3, "inch_places": 4 },
                "custom_tables": []
            }),
        );
        Ok(())
    }

    pub(super) fn project(value: &mut Value) -> Result {
        let p = object(value, "project")?;
        for c in array(field(p, "characteristics")?, "characteristics")? {
            characteristic(c)?;
        }
        for revision in array(field(p, "revisions")?, "revisions")? {
            let revision = object(revision, "revision")?;
            for s in array(field(revision, "sheets")?, "sheets")? {
                sheet(s)?;
            }
        }
        numbering(field(p, "numbering")?)?;
        settings(field(p, "settings")?)
    }

    /// `add_characteristic` commands get `insert_after: null`, also inside batches.
    fn command(value: &mut Value) -> Result {
        let c = object(value, "command")?;
        match c.get("type").and_then(Value::as_str) {
            Some("add_characteristic") => {
                c.insert("insert_after".into(), Value::Null);
            }
            Some("batch") => {
                for inner in array(field(c, "commands")?, "commands")? {
                    command(inner)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn change(value: &mut Value) -> Result {
        let c = object(value, "change")?;
        let kind = c
            .get("type")
            .and_then(Value::as_str)
            .ok_or("change without type")?
            .to_owned();
        let keys: &[&str] = match kind.as_str() {
            "characteristic_inserted" | "characteristic_removed" => &["characteristic"],
            "characteristic_changed"
            | "sheet_changed"
            | "numbering_changed"
            | "settings_changed" => &["before", "after"],
            _ => &[],
        };
        for key in keys {
            let state = field(c, key)?;
            match kind.as_str() {
                "sheet_changed" => sheet(state)?,
                "numbering_changed" => numbering(state)?,
                "settings_changed" => settings(state)?,
                _ => characteristic(state)?,
            }
        }
        Ok(())
    }

    pub(super) fn audit_entry(value: &mut Value) -> Result {
        let entry = object(value, "audit entry")?;
        let action = object(field(entry, "action")?, "action")?;
        command(field(action, "command")?)?;
        for c in array(field(entry, "changes")?, "changes")? {
            change(c)?;
        }
        Ok(())
    }
}

/// Brings a project and its audit entries from schema version `from` to [`SCHEMA_VERSION`].
pub fn migrate(from: u32, project: &mut Value, audit: &mut [Value]) -> Result<(), ProjectError> {
    run(MIGRATIONS, from, SCHEMA_VERSION, project, audit)
}

pub(crate) fn run(
    migrations: &[Migration],
    from: u32,
    to: u32,
    project: &mut Value,
    audit: &mut [Value],
) -> Result<(), ProjectError> {
    if from == 0 || from > to {
        return Err(ProjectError::UnknownVersion(from));
    }
    for version in from..to {
        let step = migrations
            .iter()
            .find(|m| m.from == version)
            .ok_or_else(|| ProjectError::Migration {
                from: version,
                message: "no migration registered".into(),
            })?;
        let fail = |message| ProjectError::Migration {
            from: version,
            message,
        };
        (step.project)(project).map_err(fail)?;
        for (line, entry) in audit.iter_mut().enumerate() {
            (step.audit_entry)(entry).map_err(|m| fail(format!("audit line {}: {m}", line + 1)))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn add_flag(value: &mut Value) -> Result<(), String> {
        value
            .as_object_mut()
            .ok_or("not an object")?
            .insert("flag".into(), json!(true));
        Ok(())
    }

    fn rename_note(value: &mut Value) -> Result<(), String> {
        let object = value.as_object_mut().ok_or("not an object")?;
        let note = object.remove("note").ok_or("no note")?;
        object.insert("comment".into(), note);
        Ok(())
    }

    const STEPS: &[Migration] = &[
        Migration {
            from: 1,
            project: add_flag,
            audit_entry: add_flag,
        },
        Migration {
            from: 2,
            project: rename_note,
            audit_entry: |_| Ok(()),
        },
    ];

    #[test]
    fn steps_run_in_order_from_the_file_version() {
        let mut project = json!({ "note": "x" });
        let mut audit = vec![json!({}), json!({})];
        run(STEPS, 1, 3, &mut project, &mut audit).unwrap();
        assert_eq!(project, json!({ "comment": "x", "flag": true }));
        assert_eq!(audit, vec![json!({ "flag": true }); 2]);

        let mut project = json!({ "note": "y" });
        run(STEPS, 2, 3, &mut project, &mut []).unwrap();
        assert_eq!(project, json!({ "comment": "y" }));
    }

    #[test]
    fn failures_name_the_step() {
        let mut project = json!({});
        let error = run(STEPS, 2, 3, &mut project, &mut []).unwrap_err();
        assert!(matches!(error, ProjectError::Migration { from: 2, .. }));
        let error = run(STEPS, 1, 4, &mut json!({ "note": 1 }), &mut []).unwrap_err();
        assert!(matches!(error, ProjectError::Migration { from: 3, .. }));
        assert!(matches!(
            run(STEPS, 0, 3, &mut project, &mut []),
            Err(ProjectError::UnknownVersion(0))
        ));
    }

    fn v1_characteristic(number: u64, limits: bool) -> Value {
        let limit = if limits { json!("8.1") } else { Value::Null };
        json!({
            "id": "00000000-0000-0000-0000-000000000004", "number": number, "kind": "linear",
            "requirement_text": "", "nominal": "8", "unit": "mm", "upper_dev": null,
            "lower_dev": null, "upper_limit": limit, "lower_limit": null, "fit": null,
            "quantity": 1, "classification": "none",
            "inspection": { "method": "", "gauge": "", "sampling": "", "frequency": "" },
            "inspect": true, "status": "accepted", "origin": "manual", "sources": [],
            "comment": ""
        })
    }

    fn v1_sheet() -> Value {
        json!({
            "id": "00000000-0000-0000-0000-000000000002", "index": 0,
            "size": { "width": 10.0, "height": 10.0 }, "rotation": "deg0",
            "kind": "vector_text", "raster_dpi": null, "unit": "mm",
            "scale": { "drawing": 1, "actual": 1 }
        })
    }

    fn v1_settings() -> Value {
        json!({ "balloon_style": {
            "shape": "circle", "size_mm": 7.0, "outline_mm": 0.35, "outline_color": "#0057B8",
            "fill_color": "#FFFFFF", "text_color": "#000000", "leader": true
        }})
    }

    /// Every branch of the version 1 audit migration: nested batches, undo and redo
    /// actions, sheet, settings, numbering and characteristic changes (ADR 0004).
    #[test]
    fn version_1_audit_entries_of_every_kind_migrate() {
        let lock = json!({
            "reason": "manual", "locked_at": "2026-03-01T08:00:00Z", "locked_by": "t",
            "insert_policy": "next_free", "highest_number": 1
        });
        let add = json!({
            "type": "add_characteristic", "sheet": "00000000-0000-0000-0000-000000000002",
            "position": { "x": 1.0, "y": 1.0 }, "anchor": { "x": 2.0, "y": 2.0 },
            "region": null, "values": []
        });
        let changes = json!([
            { "type": "characteristic_inserted", "index": 0,
              "characteristic": v1_characteristic(1, true) },
            { "type": "characteristic_changed", "before": v1_characteristic(1, true),
              "after": v1_characteristic(2, false) },
            { "type": "characteristic_removed", "index": 0,
              "characteristic": v1_characteristic(2, false) },
            { "type": "sheet_changed", "before": v1_sheet(), "after": v1_sheet() },
            { "type": "settings_changed", "before": v1_settings(), "after": v1_settings() },
            { "type": "numbering_changed", "before": { "lock": null }, "after": { "lock": lock } },
            { "type": "order_changed", "before": [], "after": [] }
        ]);
        for action in ["command", "undo", "redo"] {
            let mut entry = json!({
                "timestamp": "2026-03-01T08:00:00Z", "user": "t",
                "action": { "type": action, "command": {
                    "type": "batch",
                    "commands": [add.clone(), { "type": "batch", "commands": [add.clone()] }]
                }},
                "changes": changes.clone()
            });
            (MIGRATIONS[0].audit_entry)(&mut entry).unwrap();
            // The later steps bring it to the current types.
            for step in &MIGRATIONS[1..] {
                (step.audit_entry)(&mut entry).unwrap();
            }
            let typed: dimo_core::AuditEntry = serde_json::from_value(entry.clone())
                .unwrap_or_else(|e| panic!("{action}: {e}\n{entry:#}"));
            assert_eq!(typed.changes.len(), 7);
            let inner = &entry["action"]["command"]["commands"];
            assert!(
                inner[0]["insert_after"].is_null()
                    && inner[1]["commands"][0]["insert_after"].is_null()
            );
            assert_eq!(entry["changes"][0]["characteristic"]["number"], "1");
            assert_eq!(
                entry["changes"][0]["characteristic"]["derivation"]["rule"]["rule"],
                "manual"
            );
            assert!(entry["changes"][1]["after"]["derivation"].is_null());
            assert_eq!(entry["changes"][5]["after"]["lock"]["given"], json!([]));
        }

        // An insert policy version 1 never wrote is refused.
        let mut entry = json!({
            "timestamp": "2026-03-01T08:00:00Z", "user": "t",
            "action": { "type": "command", "command": { "type": "unlock_numbering" } },
            "changes": [{ "type": "numbering_changed", "before": { "lock": null },
                "after": { "lock": { "insert_policy": "other" } } }]
        });
        assert!((MIGRATIONS[0].audit_entry)(&mut entry).is_err());
    }

    /// Version 2 to 3: characteristics in the project and in audit changes get `result_type`
    /// and keep `shorter_leg` (T2.9a), or get `null` without the key; the project gets the new
    /// lists and the empty report info.
    #[test]
    fn version_2_characteristics_and_audit_entries_migrate() {
        let mut v2_char = v1_characteristic(1, true);
        {
            let c = v2_char.as_object_mut().unwrap();
            c.insert("number".into(), json!("1"));
            c.insert("derivation".into(), Value::Null);
        }
        let mut with_leg = v2_char.clone();
        with_leg["shorter_leg"] = json!({ "value": "40", "unit": "mm" });

        let mut entry = json!({
            "timestamp": "2026-03-01T08:00:00Z", "user": "t",
            "action": { "type": "command", "command": { "type": "unlock_numbering" } },
            "changes": [
                { "type": "characteristic_inserted", "index": 0, "characteristic": v2_char.clone() },
                { "type": "characteristic_changed", "before": v2_char.clone(),
                  "after": with_leg.clone() },
                { "type": "characteristic_removed", "index": 0, "characteristic": with_leg.clone() },
                { "type": "order_changed", "before": [], "after": [] }
            ]
        });
        (MIGRATIONS[1].audit_entry)(&mut entry).unwrap();
        // The later steps bring it to the current types.
        for step in &MIGRATIONS[2..] {
            (step.audit_entry)(&mut entry).unwrap();
        }
        let typed: dimo_core::AuditEntry =
            serde_json::from_value(entry.clone()).unwrap_or_else(|e| panic!("{e}\n{entry:#}"));
        assert_eq!(typed.changes.len(), 4);
        for (path, leg) in [
            (&entry["changes"][0]["characteristic"], Value::Null),
            (&entry["changes"][1]["before"], Value::Null),
            (
                &entry["changes"][1]["after"],
                with_leg["shorter_leg"].clone(),
            ),
            (
                &entry["changes"][2]["characteristic"],
                with_leg["shorter_leg"].clone(),
            ),
        ] {
            assert_eq!(path["result_type"], "auto");
            assert_eq!(path["shorter_leg"], leg);
        }

        let mut project = json!({ "characteristics": [v2_char, with_leg] });
        (MIGRATIONS[1].project)(&mut project).unwrap();
        assert_eq!(project["characteristics"][1]["shorter_leg"]["value"], "40");
        assert!(project["characteristics"][0]["shorter_leg"].is_null());
        assert_eq!(project["samples"], json!([]));
        assert_eq!(project["results"], json!([]));
        assert_eq!(project["issued_reports"], json!([]));
        let info: dimo_core::ReportInfo =
            serde_json::from_value(project["report_info"].clone()).unwrap();
        assert_eq!(info, dimo_core::ReportInfo::default());

        let mut broken = json!({ "timestamp": "x", "changes": [{ "index": 0 }] });
        assert!((MIGRATIONS[1].audit_entry)(&mut broken).is_err());
    }

    /// Version 3 to 4: every revision becomes a PDF source; audit entries keep their shape and
    /// read as the current types.
    #[test]
    fn version_3_revisions_become_pdf_sources() {
        let mut project = json!({ "revisions": [
            { "id": "00000000-0000-0000-0000-000000000001", "label": "A" },
            { "id": "00000000-0000-0000-0000-000000000003", "label": "B" }
        ]});
        (MIGRATIONS[2].project)(&mut project).unwrap();
        for revision in project["revisions"].as_array().unwrap() {
            let source: dimo_core::DrawingSource =
                serde_json::from_value(revision["source"].clone()).unwrap();
            assert_eq!(source, dimo_core::DrawingSource::Pdf);
        }
        assert!((MIGRATIONS[2].project)(&mut json!({ "revisions": {} })).is_err());

        let mut entry = json!({
            "timestamp": "2026-03-01T08:00:00Z", "user": "t",
            "action": { "type": "command", "command": { "type": "update_revision_label",
                "revision": "00000000-0000-0000-0000-000000000001", "label": "B" } },
            "changes": [{ "type": "revision_label_changed",
                "revision": "00000000-0000-0000-0000-000000000001", "before": "A", "after": "B" }]
        });
        let before = entry.clone();
        (MIGRATIONS[2].audit_entry)(&mut entry).unwrap();
        assert_eq!(entry, before);
        let typed: dimo_core::AuditEntry = serde_json::from_value(entry).unwrap();
        assert_eq!(typed.changes.len(), 1);
        let mut broken = json!({ "changes": [{ "index": 0 }] });
        assert!((MIGRATIONS[2].audit_entry)(&mut broken).is_err());
    }

    /// Version 3 to 4 (MF F4): whole record and option per field update commands become field
    /// value lists with the same effect, also nested in batches and in undo and redo entries.
    #[test]
    fn version_3_update_commands_become_field_lists() {
        use dimo_core::{
            AuditAction, Command, ProjectInfoField as P, ReportInfoField as R, Rotation,
            SampleField as S, SampleId, SheetField as F, SheetId, Unit,
        };
        let sheet = "00000000-0000-0000-0000-000000000002";
        let sample = "00000000-0000-0000-0000-000000000005";
        let old = json!({ "type": "batch", "commands": [
            { "type": "update_project_info", "info": { "part_number": "4711", "part_name": "Shaft",
              "customer": "", "order_reference": "PO-1" } },
            { "type": "update_report_info", "info": { "report_number": "IR-7",
              "report_date": "2026-03-02", "company_name": "Shop", "inspected_by": "t",
              "approved_by": "", "remarks": "x" } },
            { "type": "update_sample", "sample": { "id": sample, "serial": "SN-1",
              "date": "", "inspector": "t", "gauges": "caliper", "comment": "" } },
            { "type": "batch", "commands": [
                { "type": "update_sheet", "sheet": sheet, "rotation": "deg90", "unit": null,
                  "scale": { "drawing": 1, "actual": 2 } },
                { "type": "update_sheet", "sheet": sheet, "rotation": null, "unit": "in",
                  "scale": null }
            ]},
            { "type": "unlock_numbering" }
        ]});
        let text = |s: &str| s.to_owned();
        let sheet_id: SheetId = serde_json::from_value(json!(sheet)).unwrap();
        let expected = Command::Batch {
            commands: vec![
                Command::UpdateProjectInfo {
                    values: vec![
                        P::PartNumber(text("4711")),
                        P::PartName(text("Shaft")),
                        P::Customer(String::new()),
                        P::OrderReference(text("PO-1")),
                    ],
                },
                Command::UpdateReportInfo {
                    values: vec![
                        R::ReportNumber(text("IR-7")),
                        R::ReportDate(text("2026-03-02")),
                        R::CompanyName(text("Shop")),
                        R::InspectedBy(text("t")),
                        R::ApprovedBy(String::new()),
                        R::Remarks(text("x")),
                    ],
                },
                Command::UpdateSample {
                    sample: serde_json::from_value::<SampleId>(json!(sample)).unwrap(),
                    values: vec![
                        S::Serial(text("SN-1")),
                        S::Date(String::new()),
                        S::Inspector(text("t")),
                        S::Gauges(text("caliper")),
                        S::Comment(String::new()),
                    ],
                },
                Command::Batch {
                    commands: vec![
                        Command::UpdateSheet {
                            sheet: sheet_id,
                            values: vec![
                                F::Rotation(Rotation::Deg90),
                                F::ScaleDrawing(1),
                                F::ScaleActual(2),
                            ],
                        },
                        Command::UpdateSheet {
                            sheet: sheet_id,
                            values: vec![F::Unit(Unit::In)],
                        },
                    ],
                },
                Command::UnlockNumbering,
            ],
        };
        for action in ["command", "undo", "redo"] {
            let mut entry = json!({
                "timestamp": "2026-03-01T08:00:00Z", "user": "t",
                "action": { "type": action, "command": old.clone() },
                "changes": []
            });
            (MIGRATIONS[2].audit_entry)(&mut entry).unwrap();
            let typed: dimo_core::AuditEntry =
                serde_json::from_value(entry.clone()).unwrap_or_else(|e| panic!("{e}\n{entry:#}"));
            let (AuditAction::Command { command }
            | AuditAction::Undo { command }
            | AuditAction::Redo { command }) = typed.action;
            assert_eq!(command, expected, "{action}");
        }

        for broken in [
            json!({ "type": "update_project_info" }),
            json!({ "type": "update_report_info", "info": { "report_number": "" } }),
            json!({ "type": "update_sample", "sample": { "serial": "1" } }),
            json!({ "type": "update_project_info", "info": { "part_number": "", "part_name": "",
              "customer": "", "order_reference": "", "drawing_number": "" } }),
            json!({ "type": "update_sheet", "sheet": sheet, "scale": 2 }),
            json!({ "commands": [] }),
        ] {
            let mut entry = json!({ "action": { "type": "command", "command": broken },
                "changes": [] });
            assert!((MIGRATIONS[2].audit_entry)(&mut entry).is_err(), "{entry}");
        }
    }

    /// Version 4 to 5: characteristics, sheets, tolerance settings and proposals get the new
    /// keys, in the project and in every audit change and command that embeds them, also
    /// nested in batches and in undo and redo entries.
    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "one state of every kind and its migrated form"
    )]
    fn version_4_states_get_the_schema_5_fields() {
        let v4_derivation = json!({
            "rule": { "rule": "manual" }, "draft": false, "hints": [], "conversion": null
        });
        let mut v4_char = v1_characteristic(1, true);
        {
            let c = v4_char.as_object_mut().unwrap();
            c.insert("number".into(), json!("1"));
            c.insert("derivation".into(), v4_derivation.clone());
            c.insert("shorter_leg".into(), Value::Null);
            c.insert("result_type".into(), json!("auto"));
        }
        let mut v4_sheet = v1_sheet();
        v4_sheet["zone_grid"] = Value::Null;
        v4_sheet["views"] = json!([]);
        let tolerance = json!({
            "general": null, "drawing_rule": null, "decimal_rules": [],
            "unit_rounding": { "mm_places": 3, "inch_places": 4 }, "custom_tables": []
        });
        let mut v4_settings = v1_settings();
        v4_settings["numbering"] = json!({
            "strategy": "manual", "multi_instance": "quantity", "insert_when_locked": "next_free"
        });
        v4_settings["tolerance"] = tolerance.clone();
        let v4_proposal = json!({
            "kind": "diameter", "requirement_text": "Ø8", "nominal": "8", "unit": "mm",
            "upper_dev": null, "lower_dev": null, "upper_limit": null, "lower_limit": null,
            "fit": null, "derivation": v4_derivation.clone(), "quantity": 1, "inspect": true,
            "source": { "sheet": "00000000-0000-0000-0000-000000000002",
                "region": { "center": { "x": 1.0, "y": 1.0 },
                    "size": { "width": 2.0, "height": 2.0 }, "angle": 0.0 },
                "text_source": { "type": "pdf_text" }, "raw_text": "Ø8" },
            "origin": "box_select",
            "placement": { "position": { "x": 5.0, "y": 5.0 }, "anchor": { "x": 1.0, "y": 1.0 } },
            "parse_error": null, "parse_hints": [], "job_id": 1, "engines": [],
            "shorter_leg": null
        });
        let old_command = json!({ "type": "batch", "commands": [
            { "type": "accept_proposals", "proposals": [v4_proposal.clone()],
              "insert_after": null },
            { "type": "batch", "commands": [
                { "type": "set_tolerance_settings", "settings": tolerance.clone() },
                { "type": "update_fields", "ids": [], "values": [
                    { "field": "comment", "value": "x" },
                    { "field": "derivation", "value": v4_derivation.clone() },
                    { "field": "derivation", "value": null }
                ]}
            ]},
            { "type": "add_characteristic", "sheet": "00000000-0000-0000-0000-000000000002",
              "position": { "x": 1.0, "y": 1.0 }, "anchor": { "x": 2.0, "y": 2.0 },
              "region": null, "values": [{ "field": "derivation", "value": v4_derivation }],
              "insert_after": null },
            { "type": "unlock_numbering" }
        ]});
        let changes = json!([
            { "type": "characteristic_inserted", "index": 0, "characteristic": v4_char.clone() },
            { "type": "characteristic_changed", "before": v4_char.clone(),
              "after": v4_char.clone() },
            { "type": "characteristic_removed", "index": 0, "characteristic": v4_char.clone() },
            { "type": "sheet_changed", "before": v4_sheet.clone(), "after": v4_sheet.clone() },
            { "type": "settings_changed", "before": v4_settings.clone(),
              "after": v4_settings.clone() },
            { "type": "order_changed", "before": [], "after": [] }
        ]);
        for action in ["command", "undo", "redo"] {
            let mut entry = json!({
                "timestamp": "2026-03-01T08:00:00Z", "user": "t",
                "action": { "type": action, "command": old_command.clone() },
                "changes": changes.clone()
            });
            (MIGRATIONS[3].audit_entry)(&mut entry).unwrap();
            let typed: dimo_core::AuditEntry = serde_json::from_value(entry.clone())
                .unwrap_or_else(|e| panic!("{action}: {e}\n{entry:#}"));
            assert_eq!(typed.changes.len(), 6);
            // The typed entry writes exactly what the migration made: no key is missing and
            // none is left over.
            assert_eq!(serde_json::to_value(&typed).unwrap(), entry, "{action}");
            let proposal = &entry["action"]["command"]["commands"][0]["proposals"][0];
            assert_eq!(proposal["role"], "normal");
            assert_eq!(proposal["classification"], "none");
            assert!(proposal["confidence"].is_null() && proposal["parent"].is_null());
            let has = |value: &Value, key: &str| value.as_object().unwrap().contains_key(key);
            assert!(has(&proposal["derivation"], "geometric"));
            let nested = &entry["action"]["command"]["commands"][1]["commands"];
            assert!(has(&nested[0]["settings"], "general_geometric"));
            assert!(has(&nested[0]["settings"], "thickness"));
            assert!(has(&nested[1]["values"][1]["value"], "geometric"));
            assert!(nested[1]["values"][2]["value"].is_null());
            let added = &entry["action"]["command"]["commands"][2];
            assert!(has(&added["values"][0]["value"], "geometric"));
            for state in [
                &entry["changes"][0]["characteristic"],
                &entry["changes"][1]["before"],
                &entry["changes"][1]["after"],
                &entry["changes"][2]["characteristic"],
            ] {
                assert_eq!(state["role"], "normal");
                assert_eq!(state["revision_state"], "unchanged");
                assert!(state["derivation"]["geometric"].is_null());
                assert!(has(&state["derivation"], "geometric"));
                for key in ["geometric", "parent", "flag_note", "confidence"] {
                    assert!(state.as_object().unwrap().contains_key(key), "{key}");
                }
            }
            assert_eq!(entry["changes"][3]["after"]["ignored_regions"], json!([]));
            assert!(entry["changes"][3]["before"]["title_block"].is_null());
            assert!(entry["changes"][4]["after"]["tolerance"]["general_geometric"].is_null());
        }

        let mut project = json!({
            "characteristics": [v4_char],
            "revisions": [{ "sheets": [v4_sheet] }],
            "settings": v4_settings
        });
        (MIGRATIONS[3].project)(&mut project).unwrap();
        assert_eq!(project["proposals"], json!([]));
        assert!(project["profile"].is_null());
        assert_eq!(project["characteristics"][0]["role"], "normal");
        assert_eq!(
            project["revisions"][0]["sheets"][0]["ignored_regions"],
            json!([])
        );
        assert!(project["settings"]["tolerance"]["general_geometric"].is_null());
        assert!(
            project["settings"]["tolerance"]
                .as_object()
                .unwrap()
                .contains_key("thickness")
        );
        assert!(
            project["characteristics"][0]["derivation"]
                .as_object()
                .unwrap()
                .contains_key("geometric")
        );

        for broken in [
            json!({ "action": { "type": "command", "command": { "commands": [] } },
                "changes": [] }),
            json!({ "action": { "type": "command", "command": { "type": "accept_proposals" } },
                "changes": [] }),
            json!({ "action": { "type": "command", "command": { "type": "unlock_numbering" } },
                "changes": [{ "index": 0 }] }),
            json!({ "action": { "type": "command", "command": { "type": "unlock_numbering" } },
                "changes": [{ "type": "settings_changed", "before": {}, "after": {} }] }),
        ] {
            let mut entry = broken;
            assert!((MIGRATIONS[3].audit_entry)(&mut entry).is_err(), "{entry}");
        }
        assert!((MIGRATIONS[3].project)(&mut json!({ "characteristics": [] })).is_err());
    }

    #[test]
    fn registry_covers_every_version() {
        for (i, step) in MIGRATIONS.iter().enumerate() {
            assert_eq!(step.from, u32::try_from(i).unwrap() + 1);
        }
        assert_eq!(
            u32::try_from(MIGRATIONS.len()).unwrap() + 1,
            SCHEMA_VERSION,
            "every schema version increase needs a migration"
        );
    }
}
