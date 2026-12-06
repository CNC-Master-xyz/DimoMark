//! Headless command line tool for DimoMark.
#![allow(clippy::print_stdout, clippy::print_stderr)] // Binary: prints its report.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use dimo_cli::auto_evaluation::AUTO_SEEDS;
use dimo_cli::batch::{self, BatchOptions};
use dimo_cli::detect;
use dimo_cli::env::CliEnvironment;
use dimo_cli::error::{CliError, Output};
use dimo_cli::evaluation::{SYNTH_SEEDS, run};
use dimo_cli::export::{parse_format, parse_language};
use dimo_cli::frames_evaluation::FRAME_SEEDS;
use dimo_cli::layout_evaluation::LAYOUT_SEEDS;
use dimo_cli::list::{self, ListFormat};
use dimo_cli::outputs::{self, OutputRequest};
use dimo_cli::project::{self, NewOptions, parse_unit};
use dimo_core::characteristic::Unit;
use dimo_core::{Language, ReportFormat};
use dimo_detect::pipeline::evaluation::Stages;
use dimo_export::ExportFormat;
use dimo_pdf::PdfEngine;
use dimo_report::ReportDocument;

/// What every command says about its exit code.
const EXIT_CODES: &str = "\
Exit codes:
  0  done
  1  the work ran but a part of it failed (one of several outputs, one file of a batch)
  2  usage error, or an input or output error (a file cannot be read or written)

Errors go to standard error, results to standard output. Set SOURCE_DATE_EPOCH to fix the
time written into new projects, so the same input gives the same files.";

/// DimoMark command line interface.
#[derive(Debug, Parser)]
#[command(name = "dimo", bin_name = "dimo", version, about, after_help = EXIT_CODES)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Makes a project from a drawing file (PDF, JPEG, PNG or TIFF), optionally with a customer
    /// profile, a general tolerance and a sheet unit.
    New {
        /// The drawing file.
        drawing: PathBuf,
        /// The project file to write (`.dimo`).
        #[arg(long, short)]
        out: PathBuf,
        /// General tolerance as written on the drawing, for example "ISO 2768-mK". Wins over
        /// the one of the profile.
        #[arg(long)]
        general: Option<String>,
        /// Length unit of every sheet: mm or in.
        #[arg(long, value_parser = parse_unit)]
        unit: Option<Unit>,
        /// A customer profile file (`profile.toml`).
        #[arg(long)]
        profile: Option<PathBuf>,
        /// Replace the project file if it exists.
        #[arg(long)]
        force: bool,
        /// Print a JSON summary instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Prints the characteristic list of a saved project: a table, CSV or JSON.
    List {
        /// The project file (`.dimo`) or folder.
        project: PathBuf,
        /// The JSON list (`docs/schema/characteristics.schema.json`).
        #[arg(long, conflicts_with = "csv")]
        json: bool,
        /// The CSV list of the app.
        #[arg(long)]
        csv: bool,
        /// Language of the CSV headers: en or de.
        #[arg(long, value_parser = parse_language, default_value = "en")]
        language: Language,
    },
    /// Exports a saved project through the same code as the desktop app (MF F2): ballooned PDF,
    /// characteristic list as CSV, XLSX or JSON, several files in one run. Never changes the
    /// project.
    Export {
        /// The project file (`.dimo`) or folder.
        project: PathBuf,
        /// Write the ballooned PDF to this file.
        #[arg(long, value_name = "FILE")]
        ballooned_pdf: Option<PathBuf>,
        /// Write the characteristic list as CSV to this file.
        #[arg(long, value_name = "FILE")]
        csv: Option<PathBuf>,
        /// Write the characteristic list as an Excel workbook to this file.
        #[arg(long, value_name = "FILE")]
        xlsx: Option<PathBuf>,
        /// Write the characteristic list as JSON to this file.
        #[arg(long, value_name = "FILE")]
        json: Option<PathBuf>,
        /// One file of any format, with `--out`: ballooned-pdf, csv, xlsx, json,
        /// check-sheet-pdf, check-sheet-xlsx, inspection-report-pdf, inspection-report-xlsx,
        /// first-article-pdf, first-article-xlsx, initial-sample-pdf or initial-sample-xlsx.
        #[arg(long, value_parser = parse_format, requires = "out")]
        format: Option<ExportFormat>,
        /// The file of `--format`.
        #[arg(long, short, requires = "format")]
        out: Option<PathBuf>,
        /// Language of list headers and reports: en or de.
        #[arg(long, value_parser = parse_language, default_value = "en")]
        language: Language,
        /// Blank result columns of a check sheet without samples, 1 to 10.
        #[arg(long, default_value_t = dimo_report::DEFAULT_BLANK_COLUMNS)]
        blank_columns: u8,
        /// Report date `YYYY-MM-DD` for a project without one (the app stores today's date at
        /// the first report export). Ignored when the project has a report date.
        #[arg(long)]
        date: Option<String>,
        /// Ballooned PDF: balloons as annotations instead of page content.
        #[arg(long)]
        annotations: bool,
    },
    /// Writes a report (check sheet, inspection report, first article forms or initial sample
    /// report) of a saved project, not issued: nothing is recorded in the project.
    Report {
        /// The project file (`.dimo`) or folder.
        project: PathBuf,
        /// The report: check-sheet, inspection-report, first-article or initial-sample.
        #[arg(long, value_parser = parse_kind)]
        template: ReportDocument,
        /// The file format: pdf or xlsx.
        #[arg(long, value_parser = parse_report_format, default_value = "pdf")]
        format: ReportFormat,
        /// Language of the report: en or de.
        #[arg(long, value_parser = parse_language, default_value = "en")]
        language: Language,
        /// Blank result columns of a check sheet without samples, 1 to 10.
        #[arg(long, default_value_t = dimo_report::DEFAULT_BLANK_COLUMNS)]
        blank_columns: u8,
        /// Report date `YYYY-MM-DD` for a project without one. Ignored when the project has a
        /// report date.
        #[arg(long)]
        date: Option<String>,
        /// Render with your own report template set instead of the bundled one: a template
        /// folder or a pack file (`.dimopack`) with one set. `--template` still names the
        /// document, which the set must provide.
        #[arg(long, value_name = "FOLDER_OR_PACK")]
        template_set: Option<PathBuf>,
        /// The file to write.
        #[arg(long, short)]
        out: PathBuf,
    },
    /// Runs the recognition on a drawing or a project and reports the layout (sheet kind, zone
    /// grid, title block fields), the proposals with their confidence and links, and the count
    /// of uncovered text. A project gets the proposals as pending proposals for review in the
    /// app (never accepted) and is saved.
    Detect {
        /// A project file (`.dimo`) or a drawing file (PDF).
        input: PathBuf,
        /// Only this sheet, counted from 1.
        #[arg(long)]
        sheet: Option<u32>,
        /// Print JSON (format `dimo.detect`) instead of text.
        #[arg(long)]
        json: bool,
        /// Only report; do not store the proposals in the project.
        #[arg(long)]
        dry_run: bool,
    },
    /// Makes a project and its exports for every drawing of a folder: new, detect, export. A
    /// file that fails does not stop the run.
    Batch {
        /// The folder with the drawing files (PDF, JPEG, PNG, TIFF).
        folder: PathBuf,
        /// The folder for projects and exports; created if missing.
        #[arg(long)]
        out: PathBuf,
        /// Exports to write per drawing, separated by commas: ballooned-pdf, csv, xlsx, json.
        #[arg(long, value_delimiter = ',', value_parser = parse_list_format)]
        export: Vec<ExportFormat>,
        /// Reports to write per drawing, separated by commas: check-sheet, inspection-report,
        /// first-article, initial-sample. Needs `--date` for projects without a report date.
        #[arg(long, value_delimiter = ',', value_parser = parse_kind)]
        report: Vec<ReportDocument>,
        /// The file format of the reports: pdf or xlsx.
        #[arg(long, value_parser = parse_report_format, default_value = "pdf")]
        report_format: ReportFormat,
        /// General tolerance as written on drawings, for example "ISO 2768-mK".
        #[arg(long)]
        general: Option<String>,
        /// Length unit of every sheet: mm or in.
        #[arg(long, value_parser = parse_unit)]
        unit: Option<Unit>,
        /// A customer profile file (`profile.toml`).
        #[arg(long)]
        profile: Option<PathBuf>,
        /// Language of list headers and reports: en or de.
        #[arg(long, value_parser = parse_language, default_value = "en")]
        language: Language,
        /// Blank result columns of a check sheet, 1 to 10.
        #[arg(long, default_value_t = dimo_report::DEFAULT_BLANK_COLUMNS)]
        blank_columns: u8,
        /// Report date `YYYY-MM-DD` for projects without one.
        #[arg(long)]
        date: Option<String>,
        /// Ballooned PDF: balloons as annotations instead of page content.
        #[arg(long)]
        annotations: bool,
        /// Replace project files that exist.
        #[arg(long)]
        force: bool,
        /// Print the JSON summary (format `dimo.batch`) instead of the table.
        #[arg(long)]
        json: bool,
    },
    /// Evaluations of the recognition (spec 08 Evaluation).
    Eval {
        #[command(subcommand)]
        what: Eval,
    },
}

#[derive(Debug, Subcommand)]
enum Eval {
    /// Box select with the tolerance engine on every truth region of the corpus and of the
    /// synthetic drawings, reported per callout category (M2 exit criterion, T2.9). Exits with
    /// status 1 when fewer than 99 percent of the common callouts are correct.
    BoxSelect {
        /// The corpus directory (holds `truth/` and the drawings).
        #[arg(long, default_value = "corpus")]
        corpus: PathBuf,
        /// Number of synthetic drawings (seeds 1 to N). The default is the fixed CI set.
        #[arg(long, default_value_t = *SYNTH_SEEDS.end())]
        seeds: u64,
    },
    /// The layout analysis (sheet kind, zone grid, title block region and fields) on every
    /// `<name>.layout.json` of the corpus and on synthetic drawings with a frame and a title
    /// block, found against expected per sheet, with timings (A.1). Exits with status 1 when
    /// a check differs.
    Layout {
        /// The corpus directory (holds `truth/` and `drawings/`).
        #[arg(long, default_value = "corpus")]
        corpus: PathBuf,
        /// Number of synthetic drawings (seeds 1 to N). The default is the fixed set.
        #[arg(long, default_value_t = *LAYOUT_SEEDS.end())]
        seeds: u64,
        /// List every check of the synthetic drawings too, not only the failed ones.
        #[arg(long)]
        details: bool,
        /// Skip the timing of the A0 stress sheet.
        #[arg(long)]
        no_stress: bool,
    },
    /// Auto detect with the tolerance engine on every sheet of the corpus and of synthetic
    /// drawings, compared with the truth: recall, precision, field accuracy and a calibration
    /// table per set and sheet kind, the misses and false positives of the corpus, and
    /// timings (A.2). Runs the full pipeline (frames, notes, flag notes and dimensions, A.3w)
    /// unless `--dimensions-only`. Exits with status 1 when the recall on vector sheets with
    /// text is below 98 percent (NFR-REC-01).
    AutoDetect {
        /// The corpus directory (holds `truth/` and the drawings).
        #[arg(long, default_value = "corpus")]
        corpus: PathBuf,
        /// Number of synthetic drawings per set (seeds 1 to N). The default is the fixed set.
        #[arg(long, default_value_t = *AUTO_SEEDS.end())]
        seeds: u64,
        /// List the misses, false positives and wrong fields of the synthetic drawings too.
        #[arg(long)]
        details: bool,
        /// Run the dimension detection of A.2 alone, without frames, notes and flag notes.
        #[arg(long)]
        dimensions_only: bool,
        /// Skip the timing of the A0 stress sheet.
        #[arg(long)]
        no_stress: bool,
    },
    /// Feature control frames, basic dimensions, notes and flag notes on synthetic documents
    /// with known truth and on the corpus drawings, found against expected, with timings
    /// (A.3). Exits with status 1 when fewer than 95 percent of the synthetic frames with a
    /// text symbol are read completely or a note of the corpus truth is not proposed.
    Frames {
        /// The corpus directory (holds `truth/` and the drawings).
        #[arg(long, default_value = "corpus")]
        corpus: PathBuf,
        /// Number of synthetic documents (seeds 1 to N). The default is the fixed set.
        #[arg(long, default_value_t = *FRAME_SEEDS.end())]
        seeds: u64,
        /// Skip the timing of the A0 stress sheet.
        #[arg(long)]
        no_stress: bool,
    },
}

/// The report named `name` on the command line.
fn parse_kind(name: &str) -> Result<ReportDocument, String> {
    dimo_export::report_of_template(name).ok_or_else(|| {
        let names: Vec<&str> = dimo_export::REPORT_DOCUMENTS
            .iter()
            .map(|(name, _)| *name)
            .collect();
        format!(
            "unknown report {name:?}, expected one of {}",
            names.join(", ")
        )
    })
}

/// The report file format named `name`.
fn parse_report_format(name: &str) -> Result<ReportFormat, String> {
    match name {
        "pdf" => Ok(ReportFormat::Pdf),
        "xlsx" => Ok(ReportFormat::Xlsx),
        _ => Err(format!("unknown format {name:?}, expected pdf or xlsx")),
    }
}

/// A drawing or list export of a batch.
fn parse_list_format(name: &str) -> Result<ExportFormat, String> {
    let format = parse_format(name)?;
    if format.report().is_some() {
        return Err(format!(
            "{name:?} is a report; reports are asked for with --report"
        ));
    }
    Ok(format)
}

#[allow(clippy::too_many_lines, reason = "one arm per command")]
fn main() -> ExitCode {
    let Some(command) = Cli::parse().command else {
        return ExitCode::SUCCESS;
    };
    match command {
        Command::Eval {
            what: Eval::BoxSelect { corpus, seeds },
        } => eval_box_select(&corpus, seeds),
        Command::Eval {
            what:
                Eval::Layout {
                    corpus,
                    seeds,
                    details,
                    no_stress,
                },
        } => eval_layout(&corpus, seeds, details, !no_stress),
        Command::Eval {
            what:
                Eval::AutoDetect {
                    corpus,
                    seeds,
                    details,
                    no_stress,
                    dimensions_only,
                },
        } => eval_auto_detect(
            &corpus,
            seeds,
            details,
            !no_stress,
            if dimensions_only {
                Stages::Dimensions
            } else {
                Stages::Full
            },
        ),
        Command::Eval {
            what:
                Eval::Frames {
                    corpus,
                    seeds,
                    no_stress,
                },
        } => eval_frames(&corpus, seeds, !no_stress),
        Command::New {
            drawing,
            out,
            general,
            unit,
            profile,
            force,
            json,
        } => finish(command_new(
            &drawing,
            &out,
            &NewOptions {
                general,
                unit,
                profile,
                force,
            },
            json,
        )),
        Command::List {
            project,
            json,
            csv,
            language,
        } => {
            let format = if json {
                ListFormat::Json
            } else if csv {
                ListFormat::Csv
            } else {
                ListFormat::Table
            };
            finish(list::list_project(&project, format, language))
        }
        Command::Export {
            project,
            ballooned_pdf,
            csv,
            xlsx,
            json,
            format,
            out,
            language,
            blank_columns,
            date,
            annotations,
        } => {
            let mut files: Vec<(ExportFormat, PathBuf)> = Vec::new();
            for (format, path) in [
                (ExportFormat::BalloonedPdf, ballooned_pdf),
                (ExportFormat::Csv, csv),
                (ExportFormat::Xlsx, xlsx),
                (ExportFormat::CharacteristicsJson, json),
            ] {
                files.extend(path.map(|path| (format, path)));
            }
            files.extend(format.zip(out));
            if files.is_empty() {
                return finish(Err(CliError::usage(
                    "nothing to export: give --ballooned-pdf, --csv, --xlsx, --json or --format with --out",
                )));
            }
            finish(export_files(
                &project,
                &OutputRequest {
                    files,
                    language,
                    blank_columns,
                    date,
                    annotations,
                    template: None,
                },
            ))
        }
        Command::Report {
            project,
            template,
            format,
            language,
            blank_columns,
            date,
            template_set,
            out,
        } => finish(load_template_set(template_set.as_deref()).and_then(|set| {
            export_files(
                &project,
                &OutputRequest {
                    files: vec![(ExportFormat::report_export(template, format), out)],
                    language,
                    blank_columns,
                    date,
                    annotations: false,
                    template: set,
                },
            )
        })),
        Command::Detect {
            input,
            sheet,
            json,
            dry_run,
        } => finish(command_detect(&input, sheet, json, dry_run)),
        Command::Batch {
            folder,
            out,
            export,
            report,
            report_format,
            general,
            unit,
            profile,
            language,
            blank_columns,
            date,
            annotations,
            force,
            json,
        } => finish(command_batch(
            &folder,
            &out,
            &BatchOptions {
                new: NewOptions {
                    general,
                    unit,
                    profile,
                    force,
                },
                exports: export,
                reports: report,
                report_format,
                language,
                blank_columns,
                date,
                annotations,
            },
            json,
        )),
    }
}

/// The PDF engine, or the usage error that says why there is none.
fn engine() -> Result<PdfEngine, CliError> {
    PdfEngine::start().map_err(|e| CliError::usage(format!("cannot start the PDF library: {e}")))
}

fn command_new(
    drawing: &Path,
    out: &Path,
    options: &NewOptions,
    json: bool,
) -> Result<Output, CliError> {
    let mut env = CliEnvironment::from_process();
    let report = project::new_project(&engine()?, drawing, out, options, &mut env)?;
    Ok(Output::text(if json {
        let mut text = serde_json::to_string_pretty(&report).unwrap_or_default();
        text.push('\n');
        text
    } else {
        project::describe(&report)
    }))
}

/// The template set at `path` (`--template-set`), `None` without the option.
fn load_template_set(path: Option<&Path>) -> Result<Option<dimo_report::TemplateSet>, CliError> {
    path.map(|path| {
        dimo_report::library::load_path(path)
            .map_err(|e| CliError::usage(format!("template set {}: {e}", path.display())))
    })
    .transpose()
}

fn export_files(project: &Path, request: &OutputRequest) -> Result<Output, CliError> {
    let engine = if outputs::needs_engine(&request.files) {
        Some(engine()?)
    } else {
        None
    };
    outputs::run(project, engine.as_ref(), request)
}

fn command_detect(
    input: &Path,
    sheet: Option<u32>,
    json: bool,
    dry_run: bool,
) -> Result<Output, CliError> {
    let mut env = CliEnvironment::from_process();
    detect::run(&engine()?, input, sheet, json, dry_run, &mut env)
}

fn command_batch(
    folder: &Path,
    out: &Path,
    options: &BatchOptions,
    json: bool,
) -> Result<Output, CliError> {
    let env = CliEnvironment::from_process();
    batch::run(&engine()?, folder, out, options, json, &env)
}

/// Prints what a command made and turns it into the exit code.
fn finish(result: Result<Output, CliError>) -> ExitCode {
    let output = match result {
        Ok(output) => output,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(error.exit_code());
        }
    };
    // A closed pipe (`dimo list | head`) is not an error of the command.
    let mut stdout = std::io::stdout().lock();
    if stdout
        .write_all(&output.stdout)
        .and_then(|()| stdout.flush())
        .is_err()
    {
        return ExitCode::from(2);
    }
    if !output.stderr.is_empty() {
        eprint!("{}", output.stderr);
    }
    ExitCode::from(output.code)
}

fn eval_box_select(corpus: &Path, seeds: u64) -> ExitCode {
    let engine = match PdfEngine::start() {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    match run(&engine, corpus, 1..=seeds) {
        Ok(evaluation) => {
            print!("{}", evaluation.report());
            if evaluation.passes() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn eval_layout(corpus: &Path, seeds: u64, details: bool, stress: bool) -> ExitCode {
    let engine = match PdfEngine::start() {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    match dimo_cli::layout_evaluation::run(&engine, corpus, 1..=seeds, stress) {
        Ok(run) => {
            print!("{}", run.report(details));
            if run.evaluation.all_correct() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn eval_auto_detect(
    corpus: &Path,
    seeds: u64,
    details: bool,
    stress: bool,
    stages: Stages,
) -> ExitCode {
    let engine = match PdfEngine::start() {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    match dimo_cli::auto_evaluation::run(&engine, corpus, 1..=seeds, stress, stages) {
        Ok(run) => {
            print!("{}", run.report(details));
            if run.evaluation.reaches_recall() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn eval_frames(corpus: &Path, seeds: u64, stress: bool) -> ExitCode {
    let engine = match PdfEngine::start() {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    match dimo_cli::frames_evaluation::run(&engine, corpus, 1..=seeds, stress) {
        Ok(run) => {
            print!("{}", run.report());
            if run.passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
