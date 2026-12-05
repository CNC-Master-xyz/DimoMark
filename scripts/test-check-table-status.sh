#!/usr/bin/env bash
# Tests the D-43 release gate scripts/check-table-status.sh with fixtures. Run by check.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

gate=scripts/check-table-status.sh
fixtures=scripts/fixtures/table-status
failures=0
output=""

# expect <exit code> <description> <env assignments...> -- <dir>
# Leaves what the gate printed (stdout and stderr) in $output.
expect() {
  local want=$1 what=$2
  shift 2
  local vars=()
  while [[ $1 != "--" ]]; do
    vars+=("$1")
    shift
  done
  shift
  local got=0
  output=$(env -u DIMO_RELEASE -u GITHUB_REF_TYPE -u DIMO_REQUIRED_TABLES \
    ${vars[@]+"${vars[@]}"} "$gate" "$1" 2>&1) || got=$?
  if [[ $got -ne $want ]]; then
    echo "FAIL: $what: exit $got, expected $want" >&2
    failures=$((failures + 1))
  fi
}

# prints <description> <text>: the last gate output must hold the text.
prints() {
  if [[ "$output" != *"$2"* ]]; then
    echo "FAIL: $1: output lacks \"$2\"" >&2
    failures=$((failures + 1))
  fi
}

need_draft="DIMO_REQUIRED_TABLES=fixture-draft"
need_verified="DIMO_REQUIRED_TABLES=fixture-verified"

# A required table that is a draft blocks a release.
expect 0 "required draft in a normal build only warns" "$need_draft" -- "$fixtures/draft"
prints "required draft in a normal build" "WARNING (D-43)"
expect 1 "required draft with DIMO_RELEASE=1 fails" DIMO_RELEASE=1 "$need_draft" -- "$fixtures/draft"
expect 1 "required draft on a tag build fails" GITHUB_REF_TYPE=tag "$need_draft" -- "$fixtures/draft"
expect 0 "required draft on a branch build only warns" GITHUB_REF_TYPE=branch "$need_draft" -- "$fixtures/draft"
expect 1 "required table missing with DIMO_RELEASE=1 fails" DIMO_RELEASE=1 "$need_verified" -- "$fixtures/draft"
expect 1 "default required tables missing with DIMO_RELEASE=1 fails" DIMO_RELEASE=1 -- "$fixtures/verified"

# A draft that is not required is left out of the release and does not block it (ADR 0011).
expect 0 "other draft with DIMO_RELEASE=1 passes" DIMO_RELEASE=1 "$need_verified" -- "$fixtures/mixed"
prints "other draft with DIMO_RELEASE=1" "tolerance tables in a release build: fixture-verified"
prints "other draft with DIMO_RELEASE=1" "left out of a release build (draft, D-43): fixture-draft"
expect 0 "other draft on a tag build passes" GITHUB_REF_TYPE=tag "$need_verified" -- "$fixtures/mixed"
expect 0 "other draft in a normal build passes" "$need_verified" -- "$fixtures/mixed"
prints "other draft in a normal build" "left out of a release build (draft, D-43): fixture-draft"
expect 1 "required draft next to a verified table fails" DIMO_RELEASE=1 \
  "DIMO_REQUIRED_TABLES=fixture-verified fixture-draft" -- "$fixtures/mixed"

expect 0 "no draft table with DIMO_RELEASE=1 passes" DIMO_RELEASE=1 "$need_verified" -- "$fixtures/verified"
prints "no draft table with DIMO_RELEASE=1" "all 1 verified"
expect 0 "no draft table on a tag build passes" GITHUB_REF_TYPE=tag "$need_verified" -- "$fixtures/verified"
expect 1 "table without status fails" DIMO_REQUIRED_TABLES= -- "$fixtures/no-status"
expect 1 "folder without tables fails" DIMO_REQUIRED_TABLES= -- "$fixtures/empty"

if [[ $failures -ne 0 ]]; then
  echo "release gate tests: $failures failed" >&2
  exit 1
fi
echo "release gate tests passed"
