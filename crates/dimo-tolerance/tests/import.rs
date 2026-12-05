//! Import of a custom table into the project settings (T2.8, FR-TOL-07, M2 decision 4).

#![allow(clippy::unwrap_used)] // Test crate; rust.md allows unwrap in tests.

mod common;

use common::context::{Cfg, SHOP_TABLE, settings};
use dimo_core::derivation::TableRef;
use dimo_core::sheet::Sha256Hex;
use dimo_tolerance::{ContextError, TableError, TableSet, import_custom_table};

fn hash(c: char) -> Sha256Hex {
    Sha256Hex::parse(&c.to_string().repeat(64)).unwrap()
}

#[test]
fn a_new_table_is_added_sorted_by_id() {
    let current = settings(Cfg::DrawingRule);
    let other = SHOP_TABLE.replace(r#"id = "shop""#, r#"id = "alpha""#);
    let (next, table) = import_custom_table(
        &current,
        TableSet::shipped().unwrap(),
        [("shop", SHOP_TABLE)],
        "alpha.toml",
        &other,
        hash('b'),
    )
    .unwrap();
    assert_eq!(
        table,
        TableRef {
            id: "alpha".into(),
            version: 2
        }
    );
    let ids: Vec<&str> = next
        .custom_tables
        .iter()
        .map(|t| t.table.id.as_str())
        .collect();
    assert_eq!(ids, ["alpha", "shop"]);
    assert_eq!(next.drawing_rule, current.drawing_rule);
    assert_eq!(next.general, current.general);
}

#[test]
fn a_new_version_replaces_the_table_and_the_settings_follow() {
    let current = settings(Cfg::DrawingRule);
    let newer = SHOP_TABLE.replace("version = 2", "version = 3");
    let (next, _) = import_custom_table(
        &current,
        TableSet::shipped().unwrap(),
        [("shop", SHOP_TABLE)],
        "shop.toml",
        &newer,
        hash('c'),
    )
    .unwrap();
    assert_eq!(next.custom_tables.len(), 1);
    assert_eq!(next.custom_tables[0].table.version, 3);
    assert_eq!(next.custom_tables[0].sha256, hash('c'));
    assert_eq!(next.drawing_rule.unwrap().table.version, 3);
}

#[test]
fn refusals() {
    let current = settings(Cfg::DrawingRule);
    let import = |text: &str| {
        import_custom_table(
            &current,
            TableSet::shipped().unwrap(),
            [("shop", SHOP_TABLE)],
            "x.toml",
            text,
            hash('d'),
        )
        .unwrap_err()
    };
    // Syntax error: with the line.
    let broken = SHOP_TABLE.replace(r#"kind = "custom""#, "kind = custom");
    let error = import(&broken);
    assert!(matches!(
        error,
        ContextError::Table(TableError::Parse { .. })
    ));
    assert_eq!(error.line(), Some(5));
    // A general table cannot be a custom table.
    let general = SHOP_TABLE.replace(r#"kind = "custom""#, r#"kind = "general""#);
    assert!(matches!(import(&general), ContextError::WrongKind { .. }));
    // The id of a shipped table.
    let shipped = SHOP_TABLE.replace(r#"id = "shop""#, r#"id = "iso-2768-1""#);
    assert!(matches!(
        import(&shipped),
        ContextError::Table(TableError::Duplicate { .. })
    ));
    // The drawing rule names class a; the new version lacks it.
    let no_class = SHOP_TABLE
        .replace("version = 2", "version = 3")
        .replace(r#"columns = ["a"]"#, r#"columns = ["b"]"#);
    assert!(matches!(
        import(&no_class),
        ContextError::UnknownClass { .. }
    ));
}

// MF D.5: the import rules of a file (FR-TOL-07) in one plan: size, text, validity, and
// whether anything changes. Table driven; the shell only reads the file and carries it out.
#[test]
fn the_import_plan_of_a_file() {
    use dimo_tolerance::{MAX_TABLE_BYTES, TableImportError, TableImportPlan, plan_table_import};
    type Check = fn(&TableImportError) -> bool;

    let current = settings(Cfg::DrawingRule);
    let stored = [("shop", SHOP_TABLE)];
    let plan = |bytes: &[u8]| plan_table_import(&current, stored, "x.toml", bytes, hash('e'));

    // The same file again, under the hash the settings already name: nothing to do.
    let same = plan_table_import(
        &current,
        stored,
        "shop.toml",
        SHOP_TABLE.as_bytes(),
        current.custom_tables[0].sha256,
    );
    assert!(matches!(same, Ok(TableImportPlan::Unchanged { table }) if table.id == "shop"));

    // A newer version: store the file, then these settings.
    let newer = SHOP_TABLE.replace("version = 2", "version = 3");
    let Ok(TableImportPlan::Import { table, settings }) = plan(newer.as_bytes()) else {
        panic!("a newer version is imported");
    };
    assert_eq!(table.version, 3);
    assert_eq!(settings.custom_tables[0].sha256, hash('e'));
    assert_eq!(settings.drawing_rule.as_ref().unwrap().table.version, 3);
    // The plan equals what `import_custom_table` gives against the shipped tables.
    let (direct, _) = import_custom_table(
        &current,
        TableSet::shipped().unwrap(),
        stored,
        "x.toml",
        &newer,
        hash('e'),
    )
    .unwrap();
    assert_eq!(*settings, direct);

    let refusals: [(&str, Vec<u8>, Check); 4] = [
        ("not text", vec![0xFF, 0xFE, 0x00], |e| {
            matches!(e, TableImportError::NotText)
        }),
        (
            "too large",
            vec![b' '; usize::try_from(MAX_TABLE_BYTES).unwrap() + 1],
            |e| matches!(e, TableImportError::TooLarge),
        ),
        (
            "syntax error",
            SHOP_TABLE
                .replace(r#"kind = "custom""#, "kind = custom")
                .into_bytes(),
            |e| matches!(e, TableImportError::Invalid(ContextError::Table(_))),
        ),
        (
            "not a custom table",
            SHOP_TABLE
                .replace(r#"kind = "custom""#, r#"kind = "general""#)
                .into_bytes(),
            |e| matches!(e, TableImportError::Invalid(ContextError::WrongKind { .. })),
        ),
    ];
    for (name, bytes, expected) in refusals {
        let error = plan(&bytes).unwrap_err();
        assert!(expected(&error), "{name}: {error:?}");
    }
    // Exactly at the limit the size is fine (and the content is then judged).
    let at_limit = vec![b' '; usize::try_from(MAX_TABLE_BYTES).unwrap()];
    assert!(!matches!(plan(&at_limit), Err(TableImportError::TooLarge)));
}

// MF D.5: the context of a project is the shipped tables plus its stored tables, built in one
// place and equal to building it by hand.
#[test]
fn the_context_of_a_project_uses_the_shared_shipped_tables() {
    use dimo_tolerance::{ProjectContextError, ToleranceContext};

    let current = settings(Cfg::DrawingRule);
    let built = ToleranceContext::of_project(&current, [("shop", SHOP_TABLE)]).unwrap();
    let by_hand = ToleranceContext::for_project(
        &current,
        TableSet::shipped().unwrap(),
        [("shop", SHOP_TABLE)],
    )
    .unwrap();
    assert_eq!(built, by_hand);
    assert!(std::ptr::eq(
        TableSet::shipped_shared().unwrap(),
        TableSet::shipped_shared().unwrap()
    ));
    // Settings that name a table the project does not hold: an error, never a silent default.
    let missing = ToleranceContext::of_project(&current, []);
    assert!(matches!(
        missing,
        Err(ProjectContextError::Settings(ContextError::MissingTable(id))) if id == "shop"
    ));
}
