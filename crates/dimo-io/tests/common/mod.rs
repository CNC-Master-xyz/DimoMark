//! Sample projects shared by the project file tests.
#![allow(dead_code, reason = "each test crate uses a different subset")]
#![allow(clippy::unwrap_used)] // Helpers of a test crate; rust.md allows unwrap in tests.

use std::path::PathBuf;

use dimo_core::characteristic::FieldValue;
use dimo_core::decimal::parse_decimal;
use dimo_core::{
    BalloonMove, BalloonPlacement, BalloonStyleOverride, CharacteristicKind, Command, CustomTable,
    DecimalPlaceRule, DerivationHint, DerivationRule, Document, FixedEnvironment, InsertPolicy,
    LockReason, MultiInstance, NumberingSettings, NumberingStrategy, OrientedBox, Origin,
    ParseHint, Point, Project, ProjectInfo, Proposal, RangeBound, Rect, SheetKind, SheetView, Size,
    SizeRange, SourceRegion, TableClass, TableLookup, TableRef, TextSource, Timestamp,
    ToleranceDerivation, ToleranceSettings, Unit, UnitRounding, ZoneGrid,
};
use dimo_core::{
    ReportFormat, ReportInfoField, ReportKind, ResultCell, ResultEntry, ResultType, SampleField,
    TemplateRef,
};
use dimo_io::project::{ImportedDrawing, ProjectFile, SheetInfo, import_drawing, sha256};

/// Stand-in drawing file. `dimo-io` never parses it, it only stores and hashes it.
pub const DRAWING: &[u8] = b"%PDF-1.7\n% dimo-io test drawing, not a renderable PDF\n%%EOF\n";

/// What the edit scripts run on: a bare document, or a session that journals each command.
pub trait Edits {
    fn project(&self) -> &Project;
    fn execute(
        &mut self,
        command: Command,
        env: &mut dyn dimo_core::Environment,
    ) -> Result<dimo_core::Patch, dimo_core::CommandError>;
}

impl Edits for Document {
    fn project(&self) -> &Project {
        Document::project(self)
    }
    fn execute(
        &mut self,
        command: Command,
        env: &mut dyn dimo_core::Environment,
    ) -> Result<dimo_core::Patch, dimo_core::CommandError> {
        Document::execute(self, command, env)
    }
}

impl Edits for dimo_io::project::ProjectSession {
    fn project(&self) -> &Project {
        dimo_io::project::ProjectSession::project(self)
    }
    fn execute(
        &mut self,
        command: Command,
        env: &mut dyn dimo_core::Environment,
    ) -> Result<dimo_core::Patch, dimo_core::CommandError> {
        dimo_io::project::ProjectSession::execute(self, command, env)
    }
}

/// Who holds the locks of the test sessions.
pub fn owner() -> dimo_io::lock::LockOwner {
    dimo_io::lock::LockOwner {
        user: "tester".to_owned(),
        pid: 1,
        since: Timestamp::parse("2026-03-01T08:00:00Z").unwrap(),
    }
}

pub fn env() -> FixedEnvironment {
    let mut env = FixedEnvironment::new();
    env.set_user("tester");
    env
}

pub fn at(env: &mut FixedEnvironment, time: &str) {
    env.set_time(Timestamp::parse(time).unwrap());
}

/// A drawing with an A3 and an A4 sheet, imported at 2026-03-01T08:00:00Z.
pub fn drawing(env: &mut FixedEnvironment) -> ImportedDrawing {
    at(env, "2026-03-01T08:00:00Z");
    let sheets = [
        SheetInfo {
            size: Size {
                width: 1190.55,
                height: 841.89,
            },
            kind: SheetKind::VectorText,
            raster_dpi: None,
        },
        SheetInfo {
            size: Size {
                width: 595.276,
                height: 841.89,
            },
            kind: SheetKind::Raster,
            raster_dpi: None,
        },
    ];
    import_drawing(
        DRAWING.to_vec(),
        "part-100.pdf",
        dimo_core::DrawingSource::Pdf,
        &sha256(DRAWING),
        &sheets,
        env,
    )
    .unwrap()
}

pub fn info() -> ProjectInfo {
    ProjectInfo {
        part_number: "P-100".into(),
        part_name: "Bracket".into(),
        customer: "Example customer".into(),
        order_reference: "PO 4711".into(),
    }
}

fn dec(text: &str) -> FieldValue {
    FieldValue::Nominal(parse_decimal(text).into())
}

/// Commands that touch every kind of change: adds with decimals and regions, field updates,
/// balloon moves and styles, deletion and a numbering lock.
#[allow(clippy::too_many_lines, reason = "one linear script of test commands")]
pub fn edit(document: &mut impl Edits, env: &mut FixedEnvironment) {
    let sheet = document.project().revisions[0].sheets[0].id;
    let add = |x: f64, y: f64, values: Vec<FieldValue>| Command::AddCharacteristic {
        sheet,
        position: Point { x, y },
        anchor: Point {
            x: x - 21.3,
            y: y + 0.1,
        },
        region: Some(OrientedBox {
            center: Point { x: x - 40.0, y },
            size: Size {
                width: 33.3,
                height: 7.1,
            },
            angle: 0.1,
        }),
        values,
        insert_after: None,
    };
    at(env, "2026-03-01T08:05:00.120Z");
    document
        .execute(
            add(
                100.25,
                200.5,
                vec![
                    FieldValue::Kind(CharacteristicKind::Diameter),
                    FieldValue::RequirementText("Ø8 ±0.1".into()),
                    dec("8.000"),
                    FieldValue::UpperDev(parse_decimal("0.1").into()),
                    FieldValue::LowerDev(parse_decimal("-0.1").into()),
                ],
            ),
            env,
        )
        .unwrap();
    at(env, "2026-03-01T08:06:10.000Z");
    document
        .execute(
            add(
                300.0,
                1.0 / 3.0,
                vec![
                    FieldValue::Kind(CharacteristicKind::Linear),
                    dec("30.0203"),
                    FieldValue::Unit(Some(Unit::Mm)),
                ],
            ),
            env,
        )
        .unwrap();
    document
        .execute(add(450.0, 600.0, vec![dec("12.5")]), env)
        .unwrap();
    let ids: Vec<_> = document
        .project()
        .characteristics
        .iter()
        .map(|c| c.id)
        .collect();
    let balloons: Vec<_> = document.project().balloons.iter().map(|b| b.id).collect();
    at(env, "2026-03-01T08:07:00.000Z");
    document
        .execute(
            Command::UpdateFields {
                ids: vec![ids[1]],
                values: vec![FieldValue::Comment("check twice".into())],
            },
            env,
        )
        .unwrap();
    document
        .execute(
            Command::MoveBalloons {
                moves: vec![BalloonMove {
                    id: balloons[0],
                    position: Point {
                        x: 0.1 + 0.2,
                        y: 1e-7,
                    },
                    anchor: None,
                }],
            },
            env,
        )
        .unwrap();
    document
        .execute(
            Command::RestyleBalloons {
                ids: vec![balloons[2]],
                style: BalloonStyleOverride {
                    size_mm: Some(7.5),
                    ..BalloonStyleOverride::default()
                },
            },
            env,
        )
        .unwrap();
    document
        .execute(Command::DeleteCharacteristics { ids: vec![ids[2]] }, env)
        .unwrap();
    at(env, "2026-03-01T08:09:59.999Z");
    document
        .execute(
            Command::LockNumbering {
                reason: LockReason::Manual,
            },
            env,
        )
        .unwrap();
}

/// A custom tolerance table stored in the sample project (M2 decision 4). `dimo-io` stores
/// the bytes as they are; this text follows `data/tolerances/README.md`.
pub const TABLE: &[u8] = br#"[table]
id = "shop-table"
title = "Shop general tolerances"
kind = "custom"
unit = "mm"
version = 1
status = "draft"
source = "Example shop standard"

[[part]]
id = "linear"
kind = "symmetric"
applies_to = "linear"
value_unit = "mm"
columns = ["a"]
rows = [
  { min_inclusive = "0.5", max_inclusive = "30", values = ["0.1"] },
  { min_exclusive = "30", values = ["0.2"] },
]
"#;

fn table_ref(id: &str) -> TableRef {
    TableRef {
        id: id.into(),
        version: 1,
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        origin: Point { x, y },
        size: Size { width, height },
    }
}

/// Commands of data model version 2, after [`edit`] at the same time: tolerance and numbering
/// settings with a custom table, zone grid and views, an accepted proposal inserted with a
/// letter suffix while locked, and a rule derivation (T2.4).
#[allow(clippy::too_many_lines, reason = "one linear script of test commands")]
pub fn edit_v2(document: &mut impl Edits, env: &mut FixedEnvironment) {
    let sheet = document.project().revisions[0].sheets[0].id;
    let first = document.project().characteristics[0].id;
    let second = document.project().characteristics[1].id;
    let commands = vec![
        Command::SetToleranceSettings {
            settings: ToleranceSettings {
                general_geometric: None,
                thickness: None,
                general: Some(TableClass {
                    table: table_ref("iso-2768-1"),
                    class: "m".into(),
                }),
                drawing_rule: Some(TableClass {
                    table: table_ref("shop-table"),
                    class: "a".into(),
                }),
                decimal_rules: vec![
                    DecimalPlaceRule {
                        places: 1,
                        tolerance: parse_decimal("0.1").unwrap(),
                    },
                    DecimalPlaceRule {
                        places: 2,
                        tolerance: parse_decimal("0.05").unwrap(),
                    },
                ],
                unit_rounding: UnitRounding::default(),
                custom_tables: vec![CustomTable {
                    table: table_ref("shop-table"),
                    sha256: sha256(TABLE),
                }],
            },
        },
        Command::SetZoneGrid {
            sheet,
            grid: Some(ZoneGrid {
                frame: rect(20.0, 20.0, 1150.55, 801.89),
                column_labels: (1..=8).map(|i| i.to_string()).collect(),
                row_labels: ["A", "B", "C", "D", "E", "F"].map(String::from).to_vec(),
            }),
        },
        Command::SetViews {
            sheet,
            views: vec![
                SheetView {
                    label: "A-A".into(),
                    rect: rect(40.0, 40.0, 400.0, 300.25),
                },
                SheetView {
                    label: String::new(),
                    rect: rect(500.0, 40.0, 1.0 / 3.0, 300.0),
                },
            ],
        },
        Command::SetNumberingSettings {
            settings: NumberingSettings {
                strategy: NumberingStrategy::SheetZone,
                multi_instance: MultiInstance::SubNumber,
                insert_when_locked: InsertPolicy::LetterSuffix,
            },
        },
        Command::AcceptProposals {
            proposals: vec![Proposal {
                role: dimo_core::DimensionRole::Normal,
                classification: dimo_core::Classification::None,
                geometric: None,
                parent: None,
                flag_note: None,
                confidence: None,
                kind: CharacteristicKind::Diameter,
                requirement_text: "Ø30 H7 +0.0203 0".into(),
                nominal: parse_decimal("30"),
                unit: Some(Unit::Mm),
                upper_dev: parse_decimal("0.0203"),
                lower_dev: parse_decimal("0"),
                upper_limit: parse_decimal("30.0203"),
                lower_limit: parse_decimal("30"),
                fit: Some("H7".into()),
                derivation: Some(ToleranceDerivation {
                    rule: DerivationRule::Explicit,
                    draft: false,
                    hints: vec![DerivationHint::FitDeviationsDiffer {
                        fit: "H7".into(),
                        table_upper_dev: parse_decimal("0.021"),
                        table_lower_dev: parse_decimal("0"),
                    }],
                    conversion: None,
                    geometric: None,
                }),
                quantity: 2,
                inspect: true,
                source: SourceRegion {
                    sheet,
                    region: OrientedBox {
                        center: Point { x: 700.5, y: 400.0 },
                        size: Size {
                            width: 60.0,
                            height: 9.5,
                        },
                        angle: 90.0,
                    },
                    text_source: TextSource::PdfText,
                    raw_text: Some("Ø30 H7 +0.0203 0".into()),
                },
                origin: Origin::BoxSelect,
                placement: BalloonPlacement {
                    position: Point { x: 720.0, y: 380.0 },
                    anchor: Point { x: 700.5, y: 400.0 },
                },
                parse_error: None,
                parse_hints: vec![ParseHint::StackedLinesJoined],
                job_id: None,
                engines: Vec::new(),
                shorter_leg: None,
            }],
            insert_after: Some(first),
        },
        Command::UpdateFields {
            ids: vec![second],
            values: vec![
                FieldValue::UpperLimit(parse_decimal("30.3203").into()),
                FieldValue::LowerLimit(parse_decimal("29.7203").into()),
                FieldValue::Derivation(Some(ToleranceDerivation {
                    rule: DerivationRule::General {
                        lookup: TableLookup {
                            table: table_ref("iso-2768-1"),
                            part: "linear".into(),
                            class: "m".into(),
                            range: SizeRange {
                                min: Some(RangeBound {
                                    value: parse_decimal("6").unwrap(),
                                    inclusive: false,
                                }),
                                max: Some(RangeBound {
                                    value: parse_decimal("30").unwrap(),
                                    inclusive: true,
                                }),
                            },
                        },
                    },
                    draft: true,
                    hints: Vec::new(),
                    conversion: None,
                    geometric: None,
                })),
            ],
        },
    ];
    for command in commands {
        document.execute(command, env).unwrap();
    }
}

pub fn repo_root() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default()).join("../..")
}

pub fn crate_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
}

/// Commands of data model version 3 (T3.1): samples added, edited, moved and deleted, results
/// typed and cleared (variable with typed digits, attribute, comment), a result type, report
/// info, a revision label and an issued report record.
#[allow(clippy::too_many_lines, reason = "one linear script of test commands")]
pub fn edit_v3(document: &mut impl Edits, env: &mut FixedEnvironment) {
    at(env, "2026-03-02T07:30:00Z");
    document
        .execute(Command::AddSamples { count: 3 }, env)
        .unwrap();
    let chars: Vec<_> = document
        .project()
        .characteristics
        .iter()
        .map(|c| c.id)
        .collect();
    let samples: Vec<_> = document.project().samples.iter().map(|s| s.id).collect();
    let third = Command::UpdateSample {
        sample: samples[2],
        values: vec![
            SampleField::Serial(" SN-0042 ".into()),
            SampleField::Date("2026-03-02".into()),
            SampleField::Gauges("Caliper 0-150, plug gauge Ø8 H7".into()),
            SampleField::Comment("first off".into()),
        ],
    };
    let entry = |s: usize, c: usize, text: &str| ResultEntry {
        sample: samples[s],
        characteristic: chars[c],
        text: text.into(),
        comment: None,
    };
    let commands = vec![
        third,
        Command::SetResultType {
            ids: vec![chars[1]],
            result_type: ResultType::Attribute,
        },
        Command::SetResults {
            results: vec![
                entry(0, 0, "8,02"),
                entry(0, 1, "o"),
                ResultEntry {
                    comment: Some("near upper limit".into()),
                    ..entry(0, 2, "30.0100")
                },
                entry(1, 0, "7.950"),
                entry(1, 1, "x"),
                ResultEntry {
                    comment: Some("measured twice".into()),
                    ..entry(1, 2, "\u{2212}30.5")
                },
                entry(2, 0, "8.1"),
            ],
        },
        Command::ClearResults {
            cells: vec![ResultCell {
                sample: samples[1],
                characteristic: chars[2],
            }],
        },
        Command::MoveSamples {
            ids: vec![samples[2]],
            before: Some(samples[0]),
        },
        Command::AddSamples { count: 1 },
    ];
    for command in commands {
        document.execute(command, env).unwrap();
    }
    let added = document.project().samples[3].id;
    document
        .execute(
            Command::SetResults {
                results: vec![ResultEntry {
                    sample: added,
                    characteristic: chars[0],
                    text: "8".into(),
                    comment: None,
                }],
            },
            env,
        )
        .unwrap();
    at(env, "2026-03-02T08:00:00Z");
    let revision = document.project().current_revision;
    let commands = vec![
        Command::DeleteSamples { ids: vec![added] },
        Command::UpdateReportInfo {
            values: vec![
                ReportInfoField::ReportNumber("IR-2026-007".into()),
                ReportInfoField::ReportDate("2026-03-02".into()),
                ReportInfoField::CompanyName("Example shop".into()),
                ReportInfoField::InspectedBy("tester".into()),
                ReportInfoField::ApprovedBy("Head of QA".into()),
                ReportInfoField::Remarks("Lot of 3, all measured.\nSecond line.".into()),
            ],
        },
        Command::UpdateRevisionLabel {
            revision,
            label: "B".into(),
        },
        Command::Batch {
            commands: vec![
                Command::LockNumbering {
                    reason: LockReason::IssuedReport,
                },
                Command::RecordIssuedReport {
                    kind: ReportKind::InspectionReport,
                    template: TemplateRef {
                        id: "dimo-default".into(),
                        version: 1,
                    },
                    format: ReportFormat::Pdf,
                    output_sha256: sha256(b"report"),
                },
            ],
        },
    ];
    for command in commands {
        document.execute(command, env).unwrap();
    }
}

/// Stand-in file of a second drawing revision, see [`DRAWING`].
pub const DRAWING_B: &[u8] = b"%PDF-1.7\n% dimo-io test drawing, revision B\n%%EOF\n";

/// Commands of data model version 5 (alpha task A.0), after [`edit_v3`]: pending proposals
/// with confidence, a feature control frame and links (stored, edited, rejected, discarded and
/// accepted), a review state, role and links of characteristics, title block, ignored regions
/// and sheet kind, imported results and a profile. Runs on a document and on a session.
#[allow(clippy::too_many_lines, reason = "one linear script of test commands")]
pub fn edit_v5(document: &mut impl Edits, env: &mut FixedEnvironment) {
    use dimo_core::{
        CharacteristicStatus, Classification, Confidence, ConfidenceField, DatumReference,
        DimensionRole, FieldConfidence, FrameKind, FrameSegment, GeometricFrame, GeometricSymbol,
        IgnoredRegion, ImportSample, ImportedResult, ImportedSample, LinkKind, Permille, Profile,
        ProfileDecimalRule, ProposalLink, SheetField, TitleBlock, TitleBlockField, TitleBlockKey,
        ToleranceModifier, ZoneShape,
    };
    at(env, "2026-03-03T09:00:00Z");
    let sheet = document.project().revisions[0].sheets[0].id;
    let second_sheet = document.project().revisions[0].sheets[1].id;
    let region = |x: f64, y: f64| OrientedBox {
        center: Point { x, y },
        size: Size {
            width: 48.5,
            height: 9.0,
        },
        angle: 0.0,
    };
    let permille = |value: u16| Permille::new(value).unwrap();
    let proposal = |kind: CharacteristicKind, text: &str, x: f64| {
        let mut p = Proposal::new(
            SourceRegion {
                sheet,
                region: region(x, 520.0),
                text_source: TextSource::PdfText,
                raw_text: Some(text.into()),
            },
            Origin::AutoDetect,
            BalloonPlacement {
                position: Point { x, y: 490.0 },
                anchor: Point { x, y: 515.5 },
            },
        );
        p.kind = kind;
        p.requirement_text = text.into();
        p.job_id = Some(12);
        p.engines = vec![
            dimo_core::EngineVersion::new("dimo-detect", "0.2.0"),
            dimo_core::EngineVersion::new("dimo-notation", "0.2.0"),
        ];
        p.confidence = Some(Confidence::new(
            permille(870),
            [
                FieldConfidence {
                    field: ConfidenceField::Tolerance,
                    value: permille(640),
                },
                FieldConfidence {
                    field: ConfidenceField::Kind,
                    value: permille(990),
                },
            ],
        ));
        p
    };
    let datum = |label: &str| {
        Some(DatumReference {
            label: label.into(),
            modifiers: Vec::new(),
        })
    };
    let mut hole = proposal(CharacteristicKind::Diameter, "Ø12 H8", 150.0);
    hole.nominal = parse_decimal("12");
    hole.unit = Some(Unit::Mm);
    hole.fit = Some("H8".into());
    hole.upper_limit = parse_decimal("12.027");
    hole.lower_limit = parse_decimal("12.000");
    hole.upper_dev = parse_decimal("0.027");
    hole.lower_dev = parse_decimal("0");
    let mut position = proposal(CharacteristicKind::Geometric, "⌖ Ø0.1 Ⓜ A B", 230.0);
    position.unit = Some(Unit::Mm);
    position.upper_limit = parse_decimal("0.1");
    position.lower_limit = parse_decimal("0");
    position.geometric = Some(GeometricFrame::single(FrameSegment {
        zone_shape: ZoneShape::Diameter,
        modifiers: vec![ToleranceModifier::MaximumMaterial],
        primary: datum("A"),
        secondary: datum("B"),
        ..FrameSegment::new(GeometricSymbol::Position, parse_decimal("0.1"))
    }));
    let mut note = proposal(CharacteristicKind::FlagNote, "1 DEBURR ALL EDGES", 310.0);
    note.confidence = None;
    let mut flatness = proposal(CharacteristicKind::Geometric, "⏥ 0.05 / ⏥ 0.02", 390.0);
    flatness.classification = Classification::Major;
    flatness.geometric = Some(GeometricFrame {
        kind: FrameKind::Composite,
        segments: vec![
            FrameSegment::new(GeometricSymbol::Flatness, parse_decimal("0.05")),
            FrameSegment {
                extra: vec!["/25".into()],
                ..FrameSegment::new(GeometricSymbol::Flatness, parse_decimal("0.02"))
            },
        ],
    });
    let mut basic = proposal(CharacteristicKind::Linear, "[40]", 470.0);
    basic.nominal = parse_decimal("40");
    basic.role = DimensionRole::Basic;
    let noise = proposal(CharacteristicKind::Other, "SCALE 1:2", 550.0);
    // A general geometric tolerance: no frame on the drawing, the derivation says what the
    // table was asked (FR-TOL-03).
    let mut square = proposal(CharacteristicKind::Geometric, "ISO 2768-K", 630.0);
    square.unit = Some(Unit::Mm);
    square.upper_limit = parse_decimal("0.4");
    square.lower_limit = parse_decimal("0");
    square.derivation = Some(ToleranceDerivation {
        draft: true,
        geometric: Some(dimo_core::GeometricDerivation {
            symbol: GeometricSymbol::Perpendicularity,
            length_of: dimo_core::GeometricLength::ShorterSide,
            length: parse_decimal("80"),
            zone: parse_decimal("0.4").unwrap(),
        }),
        ..ToleranceDerivation::new(DerivationRule::General {
            lookup: TableLookup {
                table: table_ref("iso-2768-2"),
                part: "perpendicularity".into(),
                class: "K".into(),
                range: SizeRange {
                    min: None,
                    max: Some(RangeBound {
                        value: parse_decimal("100").unwrap(),
                        inclusive: true,
                    }),
                },
            },
        })
    });
    document
        .execute(
            Command::AddProposals {
                proposals: vec![hole, position, note, flatness, basic, noise, square],
                links: vec![
                    ProposalLink {
                        from: 1,
                        to: 0,
                        kind: LinkKind::Parent,
                    },
                    ProposalLink {
                        from: 0,
                        to: 2,
                        kind: LinkKind::FlagNote,
                    },
                ],
            },
            env,
        )
        .unwrap();
    let pending: Vec<_> = document.project().proposals.iter().map(|p| p.id).collect();
    let first = document.project().characteristics[0].id;
    let commands = vec![
        Command::UpdateProposal {
            id: pending[0],
            values: vec![
                FieldValue::RequirementText("Ø12 H8 (+0.027 0)".into()),
                FieldValue::Classification(Classification::Critical),
            ],
            source: None,
            placement: Some(BalloonPlacement {
                position: Point { x: 162.5, y: 480.0 },
                anchor: Point { x: 150.0, y: 515.5 },
            }),
        },
        Command::SetProposalsRejected {
            ids: vec![pending[4]],
            rejected: true,
        },
        Command::DiscardProposals {
            ids: vec![pending[5]],
        },
        // The note first, so the hole keeps its flag note link; the position frame stays
        // pending and its parent becomes the accepted hole.
        Command::AcceptPending {
            ids: vec![pending[2], pending[0], pending[3], pending[6]],
            insert_after: Some(first),
        },
        Command::SetStatus {
            ids: vec![first],
            status: CharacteristicStatus::Verified,
        },
    ];
    for command in commands {
        document.execute(command, env).unwrap();
    }
    at(env, "2026-03-03T09:20:00Z");
    let hole_id = document
        .project()
        .characteristics
        .iter()
        .find(|c| c.fit.as_deref() == Some("H8"))
        .unwrap()
        .id;
    let chars: Vec<_> = document
        .project()
        .characteristics
        .iter()
        .map(|c| c.id)
        .collect();
    let samples: Vec<_> = document.project().samples.iter().map(|s| s.id).collect();
    let ignored = |x: f64, text: &str| IgnoredRegion {
        region: region(x, 780.25),
        text: text.into(),
    };
    let field = |key: TitleBlockKey, text: &str| TitleBlockField {
        key,
        text: text.into(),
        region: None,
        confidence: None,
    };
    let profile = |name: &str| {
        let mut profile = Profile::named(name);
        profile.numbering.strategy = NumberingStrategy::SheetZone;
        profile.numbering.multi_instance = MultiInstance::SubNumber;
        profile.numbering.insert_when_locked = InsertPolicy::LetterSuffix;
        profile.numbering.lock_on_issue = false;
        profile.balloon.size_mm = 6.5;
        profile.tolerance.default_general = "ISO 2768-mK".into();
        profile.tolerance.decimal_rules = vec![ProfileDecimalRule {
            places: 2,
            tol: parse_decimal("0.05").unwrap(),
        }];
        profile.classification.critical_markers = vec!["CC".into(), "<C>".into()];
        profile.export.templates = vec!["dimo-default".into()];
        profile
    };
    let commands = vec![
        Command::UpdateFields {
            ids: vec![chars[0]],
            values: vec![
                FieldValue::Parent(Some(hole_id)),
                FieldValue::Role(DimensionRole::Reference),
                FieldValue::Confidence(Some(Confidence::new(permille(1000), []))),
            ],
        },
        Command::SetTitleBlock {
            sheet,
            title_block: Some(Box::new(TitleBlock {
                region: Some(rect(800.0, 700.0, 370.55, 121.89)),
                fields: vec![
                    TitleBlockField {
                        region: Some(rect(810.0, 710.0, 120.0, 12.5)),
                        confidence: Some(permille(930)),
                        ..field(TitleBlockKey::PartNumber, "P-100")
                    },
                    field(TitleBlockKey::GeneralTolerance, "ISO 2768-mK"),
                    field(TitleBlockKey::Scale, "1:2"),
                ],
            })),
        },
        Command::UpdateTitleBlock {
            sheet,
            values: vec![
                field(TitleBlockKey::Material, "EN AW-6082 T6"),
                field(TitleBlockKey::Scale, ""),
            ],
        },
        Command::IgnoreRegions {
            sheet,
            regions: vec![ignored(60.0, "SCALE 1:2"), ignored(140.0, "")],
        },
        Command::UnignoreRegions {
            sheet,
            regions: vec![ignored(140.0, "")],
        },
        Command::UpdateSheet {
            sheet: second_sheet,
            values: vec![SheetField::Kind(SheetKind::VectorOutlined)],
        },
        Command::ImportResults {
            file_name: "cmm-2026-03-03.csv".into(),
            samples: vec![ImportedSample {
                serial: "SN-0100".into(),
                date: "2026-03-03".into(),
                inspector: "tester".into(),
                gauges: "CMM".into(),
            }],
            results: vec![
                ImportedResult {
                    sample: ImportSample::Existing { id: samples[1] },
                    characteristic: chars[0],
                    text: "8.03".into(),
                    row: 2,
                },
                ImportedResult {
                    sample: ImportSample::New { index: 0 },
                    characteristic: chars[0],
                    text: "7,98".into(),
                    row: 3,
                },
                ImportedResult {
                    sample: ImportSample::New { index: 0 },
                    characteristic: hole_id,
                    text: "12.010".into(),
                    row: 4,
                },
            ],
        },
        Command::UpdateToleranceSettings {
            values: vec![dimo_core::ToleranceField::Thickness(Some(
                dimo_core::Length {
                    value: parse_decimal("12.5").unwrap(),
                    unit: Unit::Mm,
                },
            ))],
        },
        Command::ApplyProfile {
            profile: Box::new(profile("Draft customer")),
            general: None,
            general_geometric: None,
        },
        Command::ClearProfile,
        Command::ApplyProfile {
            profile: Box::new(profile("Example customer")),
            general: None,
            general_geometric: Some(TableClass {
                table: table_ref("iso-2768-2"),
                class: "K".into(),
            }),
        },
    ];
    for command in commands {
        document.execute(command, env).unwrap();
    }
}

/// The revision part of data model version 5, after [`edit_v5`]: a second revision is added
/// and kept, the current revision changes and changes back, and a third revision is added and
/// removed. The project needs the bytes [`DRAWING_B`] afterwards. Not for sessions without
/// that drawing: they refuse `AddRevision` (the journal carries no drawing files).
pub fn edit_v5_revisions(document: &mut impl Edits, env: &mut FixedEnvironment) {
    at(env, "2026-03-04T10:00:00Z");
    let sheets = [SheetInfo {
        size: Size {
            width: 1190.55,
            height: 841.89,
        },
        kind: SheetKind::VectorText,
        raster_dpi: None,
    }];
    let mut import = || {
        import_drawing(
            DRAWING_B.to_vec(),
            "part-100-b.pdf",
            dimo_core::DrawingSource::Pdf,
            &sha256(DRAWING_B),
            &sheets,
            env,
        )
        .unwrap()
        .revision
    };
    let (kept, dropped) = (import(), import());
    let (kept_id, dropped_id) = (kept.id, dropped.id);
    let current = document.project().current_revision;
    let commands = vec![
        Command::AddRevision {
            revision: Box::new(kept),
            make_current: true,
        },
        Command::SetCurrentRevision { revision: current },
        Command::UpdateRevisionLabel {
            revision: kept_id,
            label: "C".into(),
        },
        Command::AddRevision {
            revision: Box::new(dropped),
            make_current: false,
        },
        Command::RemoveRevision {
            revision: dropped_id,
        },
    ];
    for command in commands {
        document.execute(command, env).unwrap();
    }
}

/// A project file after [`edit`], [`edit_v2`], [`edit_v3`], [`edit_v5`] and
/// [`edit_v5_revisions`], with its audit log, both drawings and the custom table.
pub fn sample() -> ProjectFile {
    let mut env = env();
    let drawing = drawing(&mut env);
    let mut document = Document::new(Project::new(info(), drawing.revision.clone()));
    edit(&mut document, &mut env);
    edit_v2(&mut document, &mut env);
    edit_v3(&mut document, &mut env);
    edit_v5(&mut document, &mut env);
    edit_v5_revisions(&mut document, &mut env);
    let mut file = ProjectFile::new(document.project().clone(), drawing.revision.imported_at);
    file.audit = document.take_audit();
    file.insert_drawing(drawing.bytes);
    file.insert_drawing(DRAWING_B.to_vec());
    file.insert_table(TABLE.to_vec());
    file
}
