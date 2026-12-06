//! `dimo-synth`: write a synthetic drawing PDF and its truth file.
#![allow(clippy::print_stdout)] // Binary: reports the written files.

use std::path::PathBuf;

use clap::Parser;
use dimo_synth::{Options, generate_annotated, generate_revision, generate_stress, generate_with};

/// Generate a synthetic dimensioned drawing and its ground truth from a seed.
#[derive(Debug, Parser)]
#[command(name = "dimo-synth", version, about)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one switch per command line flag"
)]
struct Cli {
    /// Seed. The same seed and tool version always produce byte identical files.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Number of callouts on the sheet (1 to 15).
    #[arg(long, default_value_t = 12)]
    count: usize,
    /// Also draw a drawing frame with zone labels and a title block, and write their truth to
    /// `<out>/synth_layout_<seed>.layout.json` (A.1). The files are then named
    /// `synth_layout_<seed>`.
    #[arg(long, conflicts_with = "stress")]
    layout: bool,
    /// Also draw what auto detect has to cope with: neighbouring dimensions, a hole callout
    /// in three text objects and text that is no dimension (A.2). The files are then named
    /// `synth_clutter_<seed>` or `synth_layout_clutter_<seed>`.
    #[arg(long, conflicts_with = "stress")]
    clutter: bool,
    /// Write a document of two sheets with feature control frames, basic dimensions, a note
    /// list and flag notes instead of a dimensioned drawing (A.3): `<out>/synth_annotated_<seed>.pdf`
    /// and its truth `<out>/synth_annotated_<seed>.annotations.json`. `--count` is ignored.
    #[arg(long, conflicts_with_all = ["stress", "layout"])]
    annotated: bool,
    /// Write revision B of the seed instead (A.20): one changed value, one removed dimension,
    /// a moved view and one added dimension, as `<out>/synth_<seed>_b.pdf` with its truth.
    /// `--count` must be 6 to 15.
    #[arg(long, conflicts_with_all = ["stress", "layout", "clutter", "annotated"])]
    revision: bool,
    /// Write a stress document for the performance harness (T0.9) instead of a dimensioned
    /// drawing: `--sheets` A0 sheets of dense line work and text in `<out>/stress_<seed>_<sheets>.pdf`.
    /// No truth file. `--count` is ignored.
    #[arg(long)]
    stress: bool,
    /// Number of A0 sheets of the stress document.
    #[arg(long, default_value_t = 50, requires = "stress")]
    sheets: usize,
    /// Output directory (created if missing). Do not point it into `corpus/`.
    #[arg(long, default_value = "target/synth")]
    out: PathBuf,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    if cli.stress {
        std::fs::create_dir_all(&cli.out)?;
        let pdf = cli
            .out
            .join(format!("stress_{}_{}.pdf", cli.seed, cli.sheets));
        std::fs::write(&pdf, generate_stress(cli.seed, cli.sheets))?;
        println!("{}", pdf.display());
        return Ok(());
    }
    if cli.annotated {
        std::fs::create_dir_all(&cli.out)?;
        let drawing = generate_annotated(cli.seed);
        let pdf = cli.out.join(format!("{}.pdf", drawing.name));
        let truth = cli.out.join(format!("{}.annotations.json", drawing.name));
        std::fs::write(&pdf, &drawing.pdf)?;
        std::fs::write(&truth, &drawing.truth_json)?;
        println!("{}\n{}", pdf.display(), truth.display());
        return Ok(());
    }
    let options = Options {
        layout: cli.layout,
        clutter: cli.clutter,
    };
    let drawing = if cli.revision {
        generate_revision(cli.seed, cli.count)?.0
    } else {
        generate_with(cli.seed, cli.count, options)?
    };
    std::fs::create_dir_all(&cli.out)?;
    let pdf = cli.out.join(format!("{}.pdf", drawing.name));
    let truth = cli.out.join(format!("{}.truth.json", drawing.name));
    std::fs::write(&pdf, &drawing.pdf)?;
    std::fs::write(&truth, &drawing.truth_json)?;
    println!("{}\n{}", pdf.display(), truth.display());
    if let Some(json) = &drawing.layout_json {
        let layout = cli.out.join(format!("{}.layout.json", drawing.name));
        std::fs::write(&layout, json)?;
        println!("{}", layout.display());
    }
    Ok(())
}
