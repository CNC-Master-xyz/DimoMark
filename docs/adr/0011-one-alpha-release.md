# ADR 0011: One alpha release instead of 0.1 to 0.4

Status: proposed

## Context
ADR 0009 planned release 0.1 and then one release per milestone (0.2 after M4, 0.3 after M5, 0.4
after M6), each with a measured exit criterion. Release 0.1 has waited since October for owner
test runs (shop floor test, platform installs, exit runs), and the corpus still has one drawing
(Q-10), so the recognition exit criteria of M4 and M5 cannot be measured by the owner alone.
The owner decided on 2026-12-05 to build the open work of 0.1 and M4 to M6 in one push, publish
it as an alpha, and let community testers do the test runs. After that the project moves to
maintenance and community requests.

## Decision
- Release 0.1.0 is not published. The open 0.1 tasks and milestones M4 to M6 ship together as
  the pre-release `v0.2.0-alpha.1` on GitHub Releases, marked as pre-release. Plan:
  `docs/plan/ALPHA.md`.
- The milestone exit criteria of M4 to M6 stay as they are. They are recorded as "not measured"
  for the alpha and are measured during the alpha phase with testers' drawings. A feature whose
  criterion is not measured is named under "known limits" in the release notes.
- OCR (FR-REC-04, FR-REC-05, FR-REC-11) is in the alpha only as an experimental feature, off by
  default, and only if it is ready in time. The symbol classifier (FR-REC-07) is not in the
  alpha; it needs a trained model.
- The demo drawing is `corpus/drawings/test_drawing_1.pdf` (the owner's own drawing), not a new
  drawing (changes R01 decision 3).
- D-43 is unchanged: a tolerance table ships in a release build only when the owner has verified
  it. Draft tables stay out of the alpha installers.
- The update check also looks at pre-releases when the running version is itself a pre-release.

## Consequences
- Testers get every feature at once; feedback on recognition comes from real drawings instead of
  one corpus file.
- Less is proven at publishing time. The release notes must say plainly what was tested and what
  was not.
- The owner tasks of R01 that are test runs (R.2, R.3, R.14, the R.18 exit run) move to the alpha
  test call.
- The next releases are `0.2.0-alpha.N`, then `0.2.0-beta.N` when the feature set is frozen and
  the exit criteria are measured, then `0.2.0`.
- Supersedes the release sequence of ADR 0009 (its last decision bullet, "ships as its own
  release"). The milestone grouping of ADR 0009 stays.
