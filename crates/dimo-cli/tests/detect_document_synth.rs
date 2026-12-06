//! A.3w: the document entry point of detection (`dimo_detect::detect_document`) on synthetic
//! drawings of `dimo-synth`: the annotated documents (frames, basic dimensions, notes, flag
//! notes on two sheets) and the cluttered dimension sheets. Here and not in `dimo-detect`,
//! because only the CLI may depend on the generator.
//!
//! What is checked: frames, notes and plain dimensions come out of one run; the links of
//! frames and flags point at the right proposals, also across sheets; no text is proposed
//! twice; the result is a valid `AddProposals` command; and the dimensions of the clutter
//! sheets are all still found.
//!
//! Skips without PDFium like the `dimo-pdf` tests, fails instead with `CI=true` or
//! `DIMO_REQUIRE_PDFIUM=1`.

#![allow(clippy::unwrap_used, clippy::print_stderr)] // Test crate; rust.md allows unwrap in tests.

use dimo_core::characteristic::{CharacteristicKind, DimensionRole, Unit};
use dimo_core::id::SheetId;
use dimo_core::proposal::{LinkKind, Proposal, ProposalLink};
use dimo_core::{Environment as _, FixedEnvironment};
use dimo_detect::evaluation::engine_for;
use dimo_detect::pipeline::evaluation::{AutoEvaluation, Stages, evaluate_drawing};
use dimo_detect::{
    CalloutOnly, DetectScope, DocumentContext, DocumentDetection, DocumentSheet, detect_document,
};
use dimo_pdf::{PdfEngine, PdfError};
use dimo_synth::annotated::generate_annotated;

fn pdfium_required() -> bool {
    std::env::var("CI").is_ok_and(|v| v == "true")
        || std::env::var("DIMO_REQUIRE_PDFIUM").is_ok_and(|v| !v.is_empty() && v != "0")
}

fn engine() -> Option<PdfEngine> {
    match PdfEngine::start() {
        Ok(engine) => Some(engine),
        Err(e @ PdfError::LibraryNotFound { .. }) if !pdfium_required() => {
            eprintln!("SKIPPED (PDFium missing): {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

/// The whole document, one sheet ID per page.
fn detect(engine: &PdfEngine, pdf: Vec<u8>) -> DocumentDetection {
    let doc = engine.open(pdf).unwrap();
    let mut env = FixedEnvironment::new();
    let sheets: Vec<DocumentSheet> = (0..doc.sheet_count())
        .map(|index| DocumentSheet {
            id: SheetId::from_uuid(env.new_uuid()),
            index,
            unit: Unit::Mm,
            ignored: Vec::new(),
            scope: DetectScope::Sheet,
            balloons: Vec::new(),
        })
        .collect();
    let context = DocumentContext::new(&CalloutOnly, 1);
    let mut steps = 0;
    let found = detect_document(&doc, &sheets, &context, &mut |_| steps += 1, &|| false).unwrap();
    assert_eq!(
        steps,
        2 * sheets.len(),
        "one progress call per sheet and step"
    );
    found
}

/// Checks that hold for every result: valid proposals, links inside the command, no text
/// proposed twice.
fn check_command(found: &DocumentDetection) -> Vec<Proposal> {
    let (proposals, links) = found.to_parts();
    for p in &proposals {
        assert!(p.validate().is_ok(), "{}", p.requirement_text);
    }
    let count = u32::try_from(proposals.len()).unwrap();
    for link in &links {
        assert!(
            link.from < count && link.to < count && link.from != link.to,
            "{link:?}"
        );
    }
    // No two proposals of one sheet start from the same text: their regions never share a
    // centre.
    for (i, a) in proposals.iter().enumerate() {
        for b in &proposals[i + 1..] {
            let (ca, cb) = (a.source.region.center, b.source.region.center);
            let same = a.source.sheet == b.source.sheet
                && (ca.x - cb.x).abs() < 1.0
                && (ca.y - cb.y).abs() < 1.0;
            assert!(
                !same,
                "proposed twice: {:?} and {:?}",
                a.requirement_text, b.requirement_text
            );
        }
    }
    proposals
}

fn has_link(links: &[ProposalLink], from: usize, to: usize, kind: LinkKind) -> bool {
    links
        .iter()
        .any(|l| l.from as usize == from && l.to as usize == to && l.kind == kind)
}

// FR-CHR-03, FR-CHR-05, FR-CHR-06, FR-CHR-08: one run gives frames, basic dimensions, notes,
// flag notes and the dimensions, linked.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one scenario per truth item, read top to bottom"
)]
fn annotated_documents_give_linked_proposals() {
    let Some(engine) = engine() else { return };
    let (mut frames, mut frames_found) = (0, 0);
    let (mut attached, mut attached_linked) = (0, 0);
    let (mut notes, mut notes_found) = (0, 0);
    let (mut flags, mut flags_linked) = (0, 0);
    let (mut basics, mut basics_found) = (0, 0);
    let (mut dimensions, mut dimensions_found) = (0, 0);
    let mut cross_sheet = 0;
    for seed in 1..=10 {
        let drawing = generate_annotated(seed);
        let found = detect(&engine, drawing.pdf.clone());
        let proposals = check_command(&found);
        let links = &found.links;
        let sheet_ids: Vec<SheetId> = found.sheets.iter().map(|s| s.sheet).collect();
        let (ids, all) = (&sheet_ids, &proposals);
        let on = |sheet: usize| {
            all.iter()
                .enumerate()
                .filter(move |(_, p)| p.source.sheet == ids[sheet])
        };
        for (sheet, truth) in drawing.sheets.iter().enumerate() {
            // Frames with a text symbol: a geometric proposal with the frame of the truth.
            for frame in truth.frames.iter().filter(|f| !f.drawn_symbol) {
                frames += 1;
                let hit = on(sheet).find(|(_, p)| {
                    p.kind == CharacteristicKind::Geometric
                        && p.geometric.as_ref() == Some(&frame.frame)
                });
                frames_found += usize::from(hit.is_some());
                // A frame below a dimension is a part of its proposal.
                if let (Some((at, _)), Some(text)) = (hit, &frame.attached_to) {
                    attached += 1;
                    let linked = on(sheet).any(|(dim, p)| {
                        p.requirement_text == *text && has_link(links, at, dim, LinkKind::Parent)
                    });
                    attached_linked += usize::from(linked);
                }
            }
            // Basic dimensions: role basic, not inspected.
            for (text, _) in &truth.basic_dimensions {
                basics += 1;
                basics_found += usize::from(on(sheet).any(|(_, p)| {
                    p.requirement_text == *text && p.role == DimensionRole::Basic && !p.inspect
                }));
            }
            // Notes: one proposal per note with its text.
            for note in &truth.notes {
                notes += 1;
                notes_found += usize::from(on(sheet).any(|(_, p)| {
                    p.requirement_text == note.text
                        && matches!(
                            p.kind,
                            CharacteristicKind::Note | CharacteristicKind::FlagNote
                        )
                }));
            }
            // Flags with a note: a flag note link to a proposal with the text of the note, on
            // the sheet the truth names.
            for flag in &truth.flags {
                let Some(note_sheet) = flag.note_sheet else {
                    continue;
                };
                flags += 1;
                let Some(text) = drawing.sheets[note_sheet]
                    .notes
                    .iter()
                    .find(|n| n.number == flag.number)
                    .map(|n| n.text.clone())
                else {
                    continue;
                };
                let targets: Vec<usize> = on(note_sheet)
                    .filter(|(_, p)| p.requirement_text == text)
                    .filter(|(_, p)| p.kind == CharacteristicKind::FlagNote)
                    .map(|(i, _)| i)
                    .collect();
                let linked = on(sheet).any(|(from, p)| {
                    let source_fits = match &flag.attached_to {
                        Some(dimension) => p.requirement_text == *dimension,
                        None => p.kind == CharacteristicKind::Note && p.requirement_text == text,
                    };
                    source_fits
                        && targets
                            .iter()
                            .any(|&to| has_link(links, from, to, LinkKind::FlagNote))
                });
                flags_linked += usize::from(linked);
                cross_sheet += usize::from(linked && note_sheet != sheet);
            }
            // Plain dimensions: proposed by the dimension detection, once each. The generator
            // may draw the same text twice on a sheet, so the counts are per text.
            let mut texts: Vec<&String> = truth.dimensions.iter().collect();
            texts.sort_unstable();
            texts.dedup();
            for text in texts {
                let drawn = truth.dimensions.iter().filter(|t| *t == text).count();
                let count = on(sheet)
                    .filter(|(_, p)| p.requirement_text == *text)
                    .count();
                assert!(
                    count <= drawn,
                    "{text} drawn {drawn} times, proposed {count} times (seed {seed})"
                );
                dimensions += drawn;
                dimensions_found += count;
            }
        }
    }
    eprintln!(
        "frames {frames_found}/{frames}, attached {attached_linked}/{attached}, basic {basics_found}/{basics}, notes {notes_found}/{notes}, flags {flags_linked}/{flags} ({cross_sheet} across sheets), dimensions {dimensions_found}/{dimensions}"
    );
    // The thresholds are the measured values of 2026-12-06 (see the line above): regression
    // guards for the joining of A.3 and A.2, not targets of the readers.
    assert!(frames > 0 && notes > 0 && flags > 0 && dimensions > 0);
    assert!(
        frames_found * 100 >= frames * 95,
        "frames {frames_found}/{frames}"
    );
    assert_eq!(attached_linked, attached, "frames on a dimension");
    assert_eq!(basics_found, basics, "basic dimensions");
    assert_eq!(notes_found, notes, "notes");
    assert_eq!(flags_linked, flags, "flags");
    assert!(cross_sheet > 0, "a flag on sheet 2 links a note of sheet 1");
    assert_eq!(dimensions_found, dimensions, "plain dimensions");
}

// A.2 and A.3w: on the cluttered dimension sheets the full pipeline still finds every
// dimension, proposes nothing twice and stores as one valid command.
#[test]
fn clutter_sheets_keep_every_dimension() {
    let Some(engine) = engine() else { return };
    let mut evaluation = AutoEvaluation::default();
    for seed in 1..=10 {
        let options = dimo_synth::Options {
            layout: true,
            clutter: true,
        };
        let drawing =
            dimo_synth::generate_with(seed, dimo_cli::evaluation::SYNTH_COUNT, options).unwrap();
        let found = detect(&engine, drawing.pdf.clone());
        check_command(&found);
        assert!(found.add_proposals().is_some());
        let interpreter = engine_for(&drawing.truth).unwrap();
        let doc = engine.open(drawing.pdf).unwrap();
        evaluation.sheets.extend(
            evaluate_drawing(
                &doc,
                &drawing.truth,
                &drawing.name,
                "clutter",
                &interpreter,
                Stages::Full,
            )
            .unwrap(),
        );
    }
    let m = evaluation.set("clutter");
    let report = evaluation.report(|_| false);
    eprintln!("{report}");
    assert_eq!(m.recall.correct, m.recall.count, "{report}");
    assert_eq!(m.all_fields.correct, m.all_fields.count, "{report}");
}
