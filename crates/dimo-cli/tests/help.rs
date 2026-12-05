//! The `--help` texts of the commands are part of the interface (FR-AUT-01): a change to an
//! option or its wording shows up as a snapshot diff. Needs no PDFium.

#![allow(clippy::unwrap_used)] // Test code (rust.md).

use std::process::Command;

fn help(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_dimo-cli"))
        .args(args)
        .arg("--help")
        .env("COLUMNS", "100")
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}");
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn the_tool_and_every_command_have_help() {
    insta::assert_snapshot!("help_dimo", help(&[]));
    for command in ["new", "list", "export", "report", "detect", "batch"] {
        insta::assert_snapshot!(format!("help_{command}"), help(&[command]));
    }
}

#[test]
fn usage_errors_exit_with_2() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dimo-cli"))
            .args(args)
            .output()
            .unwrap()
            .status
            .code()
            .unwrap()
    };
    assert_eq!(run(&["no-such-command"]), 2);
    assert_eq!(run(&["new"]), 2);
    assert_eq!(run(&["list", "--json", "--csv", "x.dimo"]), 2);
    assert_eq!(run(&["export", "x.dimo", "--format", "csv"]), 2);
    assert_eq!(
        run(&["report", "x.dimo", "--template", "invoice", "-o", "r.pdf"]),
        2
    );
}
