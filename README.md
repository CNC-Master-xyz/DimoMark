# DimoMark

DimoMark is an open-source **drawing ballooning and inspection planning** desktop application for Windows, macOS and Linux. It works offline, without an account.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/dimomark-drawing-ballooning-dark.png">
  <img src="docs/img/dimomark-drawing-ballooning-light.png" alt="DimoMark: a balloon is placed on a dimension of an engineering drawing, the limits of the fit come from the ISO 286 table, the characteristic list is below the drawing">
</picture>

It reads engineering drawings (vector PDF, outlined PDF, scanned raster), finds every inspectable characteristic, numbers it with a balloon, interprets its tolerance, and produces the inspection documents a supplier needs: ballooned drawing, characteristic list, first article and initial sample reports, measurement records.

Status: **pre-release 0.2.0-alpha.1, for testers**. It is not a finished product: expect wrong proposals and rough edges. Read the [release notes](docs/release/0.2.0-alpha.1.md) for install steps, known limits and what to test. Progress: [docs/plan/STATUS.md](docs/plan/STATUS.md).

## Download

Installers are on the [release page](https://github.com/CNC-Master-xyz/DimoMark/releases). Check the files against `SHA256SUMS.txt`. The installers are unsigned, so each system shows a warning on first start. The [release notes](docs/release/0.2.0-alpha.1.md) say how to continue.

| System | File |
|---|---|
| Windows 10 and 11 | MSI installer, or the portable zip (no installation) |
| macOS (Apple Silicon and Intel) | DMG |
| Linux | AppImage, or the `.deb` package |

Found a wrong proposal or a bug? Open an [issue](https://github.com/CNC-Master-xyz/DimoMark/issues). Product page: [cnc-master.xyz](https://cnc-master.xyz/en/dimomark/).

## What the alpha does

- Balloons by hand (box or click) and automatic detection in PDF text and vector drawings, with a review queue and a coverage view.
- Reads nominal values, fits, written tolerances, notes and feature control frames, and works out the limits from ISO 286 and ISO 2768-1 or your own tables.
- Automatic balloon placement, numbering strategies, drawing revisions with comparison, customer profiles.
- Result import from CSV and XLSX, pass or fail per part.
- Exports: ballooned PDF, characteristic list (CSV, Excel, JSON), check sheet, inspection report, first article forms, initial sample report, your own Excel templates.
- Command line tool `dimo` for batch use.
- Not yet: OCR for scans and photos (they can be ballooned by hand), signed installers.

[Changelog](CHANGELOG.md), [release notes](docs/release/0.2.0-alpha.1.md), user guide in [English](docs/user/en/README.md) and [Deutsch](docs/user/de/README.md).

## Guiding principles

1. **Local first.** Drawings never leave the machine unless the user exports them. No account, no license server, no telemetry.
2. **Human in the loop.** Automation proposes, the inspector confirms. Nothing unverified is exported silently.
3. **Traceable.** Every value can be traced back to the exact drawing region and rule it came from.
4. **Manual is first class.** Fast manual ballooning is not a fallback, it is a core workflow.
5. **Open formats.** Project files, report templates, tolerance tables and exports are documented plain formats.
6. **Independent design.** Features are derived from public standards and from user problems, never from other products. See the clean room policy.

## Specification

| Doc | Content |
|---|---|
| [00 Clean room policy](docs/spec/00-clean-room-policy.md) | Rules for independent development |
| [01 Vision and scope](docs/spec/01-vision-and-scope.md) | Problem, users, scope, glossary |
| [02 User pain points](docs/spec/02-user-pain-points.md) | Digested market feedback and our answer to each point |
| [03 Functional requirements](docs/spec/03-functional-requirements.md) | Numbered requirements with priority |
| [04 Non-functional requirements](docs/spec/04-non-functional-requirements.md) | Performance, privacy, quality targets |
| [05 Architecture](docs/spec/05-architecture.md) | Components, data flow, IPC, crate layout |
| [06 Tech stack](docs/spec/06-tech-stack.md) | Technology choices and the frontend framework comparison |
| [07 Data model](docs/spec/07-data-model.md) | Entities and project file format |
| [08 Recognition pipeline](docs/spec/08-recognition-pipeline.md) | Text recognition, parsing, tolerance interpretation |
| [09 Roadmap](docs/spec/09-roadmap.md) | Milestones from MVP to 1.0 |
| [10 Licensing](docs/spec/10-licensing.md) | Apache 2.0 and alternatives, trade-offs |
| [11 Open questions](docs/spec/11-open-questions.md) | Decision log for former open questions |
| [12 Implementation defaults](docs/spec/12-implementation-defaults.md) | Binding defaults so implementation needs no further questions |
| [ADRs](docs/adr/) | Architecture decision records |

## User guide

[English](docs/user/en/README.md) and [Deutsch](docs/user/de/README.md): getting started, every
view and the keyboard shortcuts.

## Development

- Setup: [docs/dev/setup.md](docs/dev/setup.md)
- Contributing: [CONTRIBUTING.md](CONTRIBUTING.md) (DCO sign-off, clean room policy)
- AI agent instructions: [AGENTS.md](AGENTS.md)

## License

Apache License 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
