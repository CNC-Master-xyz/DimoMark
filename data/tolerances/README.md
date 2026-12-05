# Tolerance tables

Data files of the tolerance engine (`crates/dimo-tolerance`). Values never live in code (D-43).
Tables are embedded into the app at build time: all of them in a development build, only the
verified ones in a release build. Users can add their own tables in the same format (FR-TOL-07).

| File | Table | Status |
|---|---|---|
| `iso-2768-1.toml` | ISO 2768-1:1989 general tolerances, tables 1, 2 and 3 | verified |
| `iso-2768-2.toml` | ISO 2768-2:1989 general geometric tolerances, classes H, K, L: straightness and flatness, perpendicularity, symmetry, circular run-out (tables 1 to 4) | draft |
| `iso-286.toml` | ISO 286-1:2010 standard tolerance grades IT01 to IT18 and fundamental deviations up to 3150 mm, limits cross-checked with ISO 286-2:2010 | verified |
| `iso-13920.toml` | ISO 13920:1996 general tolerances for welded constructions: lengths and angles, classes A to D; straightness, flatness and parallelism, classes E to H (tables 1 to 3) | draft |
| `iso-9013.toml` | ISO 9013:2002 dimensional tolerances for thermal cutting, tolerance classes 1 and 2 by workpiece thickness (tables 5 and 6) | draft |

The status in this list is for reading only; the `[table]` header of the file decides.

## Verification (D-43)

Every table starts as `status = "draft"`. The values are drafted by the agent from its knowledge
of the standards and must be checked by the owner against his Tabellenbuch. Only the owner
changes the status and then also records his name and the date (field names in the schema).
Agents never do this; a hook blocks it.

- Draft tables work in development builds. The UI marks limits derived from them with a badge.
- A release build leaves draft tables out (ADR 0011). `crates/dimo-tolerance/build.rs` writes the
  list of embedded tables from this folder: every table file in a development build, only the
  files with the status verified in a release build. A build is a release build with the release
  profile of cargo (`cargo build --release`, `tauri build`), with `DIMO_RELEASE=1`, or on a tag
  build in CI. A table ships from the moment the owner verifies it, without a code change.
- Tables a release cannot do without are required: `iso-2768-1` and `iso-286`. While one of them
  is a draft or missing, the release build fails.
- `scripts/check-table-status.sh` is the release gate. It reads the status by the same rule as
  the build script, prints which tables a release holds and which it leaves out, and fails with
  `DIMO_RELEASE=1` or on a tag build while a required table is a draft or missing; otherwise it
  only warns. `check.sh` and CI run it.
- A project that names a draft table as general tolerance gets no limits from it in a release
  build: the table is not there. Draft tables are for development and review.

## File format

TOML, schema `docs/schema/tolerance-table.schema.json` (generated from the Rust types in
`crates/dimo-tolerance/src/format.rs`). All values are decimal strings such as `"0.021"`, never
TOML numbers. Unknown keys are errors.

```toml
[table]
id = "iso-2768-1"          # unique across shipped and user tables, lowercase and '-'
title = "ISO 2768-1 general tolerances"
standard = "ISO 2768-1"    # optional for company tables
edition = "1989"           # optional
kind = "general"           # general, fit or custom
unit = "mm"                # unit of all size ranges
version = 1                # increase with every change of a value
status = "draft"
source = "ISO 2768-1:1989, tables 1, 2 and 3"

[[part]]                   # one or more range tables
id = "linear"              # unique in the file, lowercase and '_'
title = "Linear dimensions"  # optional
source = "table 1"         # table number in the source
kind = "symmetric"         # see "Part kinds"
applies_to = "linear"      # symmetric parts: linear, radius_chamfer or angular
range_of = "nominal"       # optional: nominal (default), shorter_leg (angles),
                           # shorter_side or longer_side (geometric parts)
value_unit = "mm"          # mm, or arcmin for angular parts
columns = ["f", "m", "c", "v"]
rows = [
  { min_inclusive = "0.5", max_inclusive = "3", values = ["0.05", "0.1", "0.2", "-"] },
  { min_exclusive = "3", max_inclusive = "6", values = ["0.05", "0.1", "0.3", "0.5"] },
]
```

### Rows and ranges

Each row has at most one lower bound (`min_inclusive` or `min_exclusive`) and at most one upper
bound (`max_inclusive` or `max_exclusive`). Write the bounds exactly as the source states them:
"over 30 up to and including 120" is `min_exclusive = "30"`, `max_inclusive = "120"`.

- Rows are ascending and contiguous: each row starts where the previous one ends, and the bound
  belongs to exactly one of the two rows.
- Only the first row may omit the lower bound (it then starts above zero). Only the last row
  may omit the upper bound (open ended).
- `values` has one entry per column. `"-"` means the source defines no value there.
- Sizes outside all rows have no value.

### Part kinds

| Kind | Values | Columns | Used by |
|---|---|---|---|
| `symmetric` | tolerance `t`, deviations are `+t` and `-t` | classes, e.g. `f`, `m` | general and custom tables |
| `standard_tolerance` | standard tolerance grade | `IT01`, `IT0`, `IT1` to `IT18` | fit tables |
| `fundamental_deviation` | fundamental deviation, signed; needs `feature` (`shaft`, `hole`) and `deviation` (`upper`, `lower`) | deviation letters | fit tables |
| `delta` | delta values for holes | `IT3` to `IT8` | fit tables |
| `override` | fundamental deviation that replaces the computed one | tolerance classes, e.g. `M6` | fit tables |
| `geometric` | width `t` of a geometric tolerance zone; needs `characteristics` | classes, e.g. `H`, `K` | general and custom tables |

General and custom tables hold only `symmetric` and `geometric` parts. There is at most one
`symmetric` part per `applies_to`, unless the parts go by workpiece thickness (see below). Fit
tables hold neither kind.

Angular values are in minutes of arc (`value_unit = "arcmin"`, 60 is one degree), because values
such as 20' have no exact decimal in degrees.

### Geometric parts (FR-TOL-03)

A `geometric` part holds general geometric tolerances: each value is the width of the tolerance
zone in mm, not a deviation.

```toml
[[part]]
id = "perpendicularity"
source = "table 2"
kind = "geometric"
characteristics = ["perpendicularity"]
range_of = "shorter_side"
value_unit = "mm"
columns = ["H", "K", "L"]
rows = [
  { max_inclusive = "100", values = ["0.2", "0.4", "0.6"] },
  { min_exclusive = "100", max_inclusive = "300", values = ["0.3", "0.6", "1"] },
]
```

- `characteristics` lists what the values hold for: `straightness`, `flatness`, `parallelism`,
  `perpendicularity`, `symmetry`, `circular_run_out`. One part may hold several, each
  characteristic is in at most one part of a table.
- `range_of` names the length that selects the row: `nominal` (the length of the feature),
  `shorter_side` (the shorter of the two sides of a right angle) or `longer_side` (the longer
  side of a surface). The explanation uses it.
- A part with one row without bounds holds for any length (circular run-out in ISO 2768-2).
- A table may hold `symmetric` and `geometric` parts with different class columns (ISO 13920:
  A to D and E to H). Only the classes of the `symmetric` parts are offered as general tolerance
  of a project.

### Parts by workpiece thickness (FR-TOL-05)

Thermal cutting tolerances depend on the workpiece thickness and on the nominal dimension. Such
a table has one `symmetric` part per thickness range, with the range in `thickness`:

```toml
[[part]]
id = "thickness_over_10_up_to_50"
source = "tables 5 and 6"
kind = "symmetric"
applies_to = "linear"
thickness = { min_exclusive = "10", max_inclusive = "50" }
value_unit = "mm"
columns = ["1", "2"]
rows = [
  { min_inclusive = "3", max_exclusive = "10", values = ["0.6", "1.8"] },
]
```

`thickness` uses the bound keys of a row, in the unit of the table. The parts of one
`applies_to` follow each other like rows: ascending, without gaps, the bound in exactly one of
two neighbours. Either every part of an `applies_to` has a `thickness` or none has. Without a
known thickness such a table gives no limits.

### Fit tables (ISO 286, FR-TOL-04)

A fit table (`kind = "fit"`) has one `standard_tolerance` part, one `delta` part, four
`fundamental_deviation` parts (shaft upper, shaft lower, hole upper, hole lower) and optionally
one `override` part. Values are in mm, converted from the micrometres of the standard. The
fundamental deviation parts share one row grid with the intermediate steps of the standard, so
columns without intermediate steps repeat their value; a split row at 1 mm marks the classes
that the standard does not use up to 1 mm.

The engine combines the values with the rules of the ISO system
(`crates/dimo-tolerance/src/fit.rs`). Column names of the fundamental deviation parts:

| Part | Columns | Meaning |
|---|---|---|
| shaft, upper | `a` to `h`, `cd`, `ef`, `fg` | es; ei = es - IT |
| shaft, lower | `j5`, `j6`, `j7`, `j8` | ei of j for that grade |
| shaft, lower | `k` | ei of k for IT4 to IT7 |
| shaft, lower | `k_other` | ei of k for the other grades |
| shaft, lower | `m` to `zc` | ei; es = ei + IT |
| hole, lower | `A` to `H`, `CD`, `EF`, `FG` | EI; ES = EI + IT |
| hole, upper | `J6`, `J7`, `J8` | ES of J for that grade |
| hole, upper | `K`, `M`, `N` | ES for grades up to IT8 before adding delta |
| hole, upper | `K_above_IT8`, `M_above_IT8`, `N_above_IT8` | ES for grades above IT8 |
| hole, upper | `P` to `ZC` | ES for grades above IT7; delta is added up to IT7 |

js and JS have no column: their deviations are exactly +IT/2 and -IT/2, also when that gives
half micrometres (ISO 286-2:2010). `override` columns name a tolerance class and replace its
fundamental deviation in the given range (M6 from 250 to 315 mm). The intermediate deviations
`CD`, `EF`, `FG` and `cd`, `ef`, `fg` are defined up to 50 mm.

Above 500 mm the standard defines no IT01, IT0 and no delta values, and gives K, M, N and P to U
without delta; the delta part therefore holds zero there. a to c, A to C, j, J, v to zc and V
to ZC end at 500 mm.

### Custom tables (FR-TOL-07)

A company table uses `kind = "custom"`, any id that is not taken, and `symmetric` parts. Name the
company document in `source`. Import the file in the tolerance settings ("Import table"); DimoMark
validates it and refuses it with the file name and the line or the part and row of the problem.
A project that uses a custom table stores a copy, so it opens with the same limits elsewhere.

## Test vectors

Each table has a test vector file `<id>.test.toml` next to it. `cargo test -p dimo-tolerance`
runs every vector, also for draft tables in a release build. General tables use `general` and
`geometric` vectors, fit tables `fit` vectors.

```toml
table = "iso-2768-1"
checked_by_owner = false
general = [
  { applies_to = "linear", class = "m", size = "30", value = "0.2", derived_by = "agent" },
  { applies_to = "linear", class = "v", size = "0.5", value = "-", derived_by = "agent" },
]
```

```toml
table = "iso-2768-2"
checked_by_owner = false
geometric = [
  { characteristic = "perpendicularity", class = "K", size = "100", value = "0.4", derived_by = "agent" },
  { characteristic = "circular_run_out", class = "K", value = "0.2", derived_by = "agent" },
]
```

```toml
table = "iso-286"
checked_by_owner = false
fit = [
  { fit = "H7", nominal = "30", upper = "0.021", lower = "0", derived_by = "agent", note = "corpus truth c03" },
]
```

- `value = "-"` (or `upper = "-"`, `lower = "-"`) expects no value (size outside the table or
  no value defined). `upper` and `lower` are deviations in mm. `note` is optional.
- `general` vectors of a table by workpiece thickness carry `thickness = "12"` (mm). `size` of a
  `geometric` vector is the length that selects the row; leave it out where the value holds for
  any length.
- Comments at the top of a vector file tell the owner which values the agent is least sure of.
- Vectors cover every range bound: on the bound and just above it.
- `derived_by = "agent"` marks vectors written by the agent. `checked_by_owner` holds for the
  whole file: the owner sets it to `true` after comparing the vectors with the printed table. A
  table with `status = "verified"` needs `checked_by_owner = true` in its vector file (test).

## Adding a shipped table

1. Write the table and its test vector file here, `status = "draft"`, the file named after the
   table id. The build picks it up from the folder; there is no list in the code.
2. If a release cannot do without it, add its id to `REQUIRED` in
   `crates/dimo-tolerance/build.rs` and to the default of `DIMO_REQUIRED_TABLES` in
   `scripts/check-table-status.sh` (a test compares the two).
3. Add it to the table above and to "Waiting for the owner" in `docs/plan/STATUS.md` with the
   values to verify.
