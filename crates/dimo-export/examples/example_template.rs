//! Writes the example spreadsheet templates of the tests into a folder, so the app can be tried
//! with them (FR-EXP-05, A.24). No binary file is committed.
//!
//! ```text
//! cargo run -p dimo-export --example example_template -- <folder>
//! ```
//!
//! Files: `example.xlsx` (a check sheet with title, characteristic rows and two result columns,
//! with two placeholders that do not exist), `with-table.xlsx` (an Excel table next to the
//! repeated row: refused), `old.xls` (not a workbook this version reads) and `broken.xlsx`
//! (not a ZIP file).

#![allow(clippy::print_stderr, reason = "an example prints its usage")]

#[path = "../tests/common/template_builder.rs"]
mod template_builder;

use std::path::PathBuf;

use template_builder::{Options, build, example};

fn main() -> std::io::Result<()> {
    let Some(folder) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: example_template <folder>");
        std::process::exit(2);
    };
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("example.xlsx"), example())?;
    std::fs::write(
        folder.join("with-table.xlsx"),
        build(Options {
            table: true,
            ..Options::default()
        }),
    )?;
    std::fs::write(folder.join("old.xls"), b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1")?;
    std::fs::write(folder.join("broken.xlsx"), b"this is not a zip file")?;
    Ok(())
}
