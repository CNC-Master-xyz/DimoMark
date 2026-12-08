#!/usr/bin/env bash
# Single entry point for local checks and CI. Skips parts that do not exist yet.
# Usage: ./scripts/check.sh [--fast]   (--fast skips cargo deny and frontend tests)
set -euo pipefail
cd "$(dirname "$0")/.."

FAST=0
[[ "${1:-}" == "--fast" ]] && FAST=1

step() { printf '\n==> %s\n' "$*"; }

if [[ -f Cargo.toml ]]; then
  step "cargo fmt"
  cargo fmt --all -- --check
  step "cargo clippy"
  cargo clippy --workspace --all-targets -- -D warnings
  # A.30: the experimental OCR feature compiles without network (ort with load-dynamic).
  cargo clippy --workspace --all-targets --features dimo-desktop/ocr,dimo-detect/ocr -- -D warnings
  # Before the long test run: committed generated files match the code (seconds instead of
  # half an hour into `cargo test`). Fix a failure with ./scripts/regen.sh and review the diff.
  step "generated files"
  for target in "dimo-core corpus_truth" "dimo-io schema" "dimo-report report" "dimo-tolerance schema"; do
    read -r crate test <<<"$target"
    cargo test -q -p "$crate" --test "$test" committed_schema_is_current
  done
  cargo test -q -p dimo-desktop --test bindings
  cargo test -q -p dimo-desktop --test balloon_layout
  if [[ $FAST -eq 0 && -f apps/desktop/package.json ]] && compgen -G "vendor/pdfium/*/licenses" >/dev/null; then
    # T3.23: THIRD_PARTY_LICENSES matches Cargo.lock, the frontend bundle and PDFium.
    node scripts/third-party-licenses.mjs --check
  fi
  step "cargo test"
  # --no-fail-fast: one failing test binary does not hide the failures of the next ones.
  cargo test --workspace --no-fail-fast
  # T2.9: the M2 exit criterion is also a test in dimo-cli; this prints the per category
  # report. Needs PDFium, so it runs where PDFium is required (CI, DIMO_REQUIRE_PDFIUM=1).
  if [[ "${CI:-}" == "true" || ( -n "${DIMO_REQUIRE_PDFIUM:-}" && "${DIMO_REQUIRE_PDFIUM}" != "0" ) ]]; then
    step "box select evaluation (M2 exit criterion)"
    cargo run -q -p dimo-cli -- eval box-select
  fi
  if [[ $FAST -eq 0 ]]; then
    if command -v cargo-deny >/dev/null 2>&1; then
      step "cargo deny"
      cargo deny check
    else
      echo "cargo-deny not installed, skipping (install: cargo install --locked cargo-deny)" >&2
      [[ "${CI:-}" == "true" ]] && exit 1
    fi
  fi
else
  echo "No Cargo.toml yet, skipping Rust checks"
fi

if [[ -d data/tolerances ]]; then
  # D-43: fails with DIMO_RELEASE=1 or on a tag build while a required table is a draft,
  # only warns otherwise. Other drafts are left out of release builds (ADR 0011).
  step "tolerance tables release gate"
  ./scripts/test-check-table-status.sh
  ./scripts/check-table-status.sh
fi

if [[ -f apps/desktop/package.json ]]; then
  step "frontend check"
  pnpm -C apps/desktop check
  step "frontend lint"
  pnpm -C apps/desktop lint
  step "npm licenses"
  node scripts/check-npm-licenses.mjs
  if [[ $FAST -eq 0 ]]; then
    # MF F8: the production bundle holds no code of the development tools.
    step "release bundle without dev code"
    node scripts/check-release-bundle.mjs
    # T3.23: the license list itself is checked with the generated files above.
    if ! compgen -G "vendor/pdfium/*/licenses" >/dev/null; then
      echo "PDFium not fetched, third party license list not checked (run ./scripts/fetch-pdfium.sh)" >&2
      [[ "${CI:-}" == "true" ]] && exit 1
    fi
    step "frontend test"
    pnpm -C apps/desktop test
  fi
else
  echo "No frontend yet, skipping frontend checks"
fi

step "all checks passed"
