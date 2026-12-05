# dimo-tolerance

Tolerance engine: fit tables, general tolerance tables and limit derivation with exact decimal numbers. Data driven and pure.

The table values live in `data/tolerances/` (format and verification rules in its README).
`interpret` turns a parsed callout (`dimo-notation`) into nominal, deviations, limits and a
structured `ToleranceDerivation` with the precedence of FR-TOL-01; `explain` renders a derivation
in English or German (FR-TOL-08). `general` reads general tolerance designations such as
`ISO 2768-mK`, `ISO 13920-BF` or `ISO 9013-342` and answers general geometric tolerances
(FR-TOL-03, FR-TOL-05).

`build.rs` embeds the table files: all of them in a development build, only the verified ones in a
release build (D-43, ADR 0011).

Tests:

```sh
cargo test -p dimo-tolerance                                    # all, including the test vectors
cargo test -p dimo-tolerance --test interpret                   # precedence and conflict cases
cargo test -p dimo-tolerance --test corpus_truth                # limits of corpus/truth/*.truth.json
cargo test -p dimo-tolerance --test general                     # geometric, welding and cutting tables
DIMO_RELEASE=1 cargo test -p dimo-tolerance                     # with the tables of a release build
cargo insta review                                              # after explanation text changes
DIMO_UPDATE_SCHEMA=1 cargo test -p dimo-tolerance --test schema # regenerate the table schema
```
