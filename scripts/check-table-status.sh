#!/usr/bin/env bash
# D-43 release gate: a release ships only tolerance tables that the owner has verified.
# Usage: ./scripts/check-table-status.sh [dir]   (default: data/tolerances)
#
# Draft tables are part of development builds only. A release build leaves them out
# (ADR 0011): crates/dimo-tolerance/build.rs embeds a table in a release build only when the
# status key of its [table] section is "verified". This script reads the status by the same
# rule and prints which tables ship and which are left out.
#
# Release mode is on with DIMO_RELEASE=1 or on a tag build in CI (GITHUB_REF_TYPE=tag); the
# build script knows the same two switches (and the release profile of cargo).
# In release mode the check fails while a required table is missing or a draft. Required are the
# tables a release cannot do without, by id: DIMO_REQUIRED_TABLES, separated by spaces, default
# below. build.rs holds the same list and fails the release build the same way.
# Outside release mode a required draft only prints a warning.
# A table file without a status in its [table] header always fails.
# Tested by scripts/test-check-table-status.sh with the fixtures in scripts/fixtures/table-status.
set -euo pipefail

dir="${1:-$(dirname "$0")/../data/tolerances}"
required="${DIMO_REQUIRED_TABLES-iso-2768-1 iso-286}"
release=0
if [[ "${DIMO_RELEASE:-}" == "1" || "${GITHUB_REF_TYPE:-}" == "tag" ]]; then
  release=1
fi

shopt -s nullglob
drafts=()
verified=()
for file in "$dir"/*.toml; do
  [[ "$file" == *.test.toml ]] && continue
  name=$(basename "$file" .toml)
  # The status key of the [table] section. Tolerates CRLF line ends.
  status=$(awk '
    /^\[table\][[:space:]]*$/ { in_table = 1; next }
    /^\[/ { in_table = 0 }
    in_table && /^[[:space:]]*status[[:space:]]*=/ {
      value = $0
      sub(/^[^=]*=[[:space:]]*"/, "", value)
      sub(/".*$/, "", value)
      print value
      exit
    }' "$file")
  case "$status" in
    draft) drafts+=("$name") ;;
    verified) verified+=("$name") ;;
    *)
      echo "ERROR: $name.toml has no valid status in its [table] header" >&2
      exit 1
      ;;
  esac
done

count=$((${#drafts[@]} + ${#verified[@]}))
if [[ $count -eq 0 ]]; then
  echo "ERROR: no tolerance tables in $dir" >&2
  exit 1
fi

# Required tables that are not verified: drafts, or not in the folder at all.
blocking=()
for id in $required; do
  found=0
  for name in ${verified[@]+"${verified[@]}"}; do
    [[ "$name" == "$id" ]] && found=1
  done
  [[ $found -eq 1 ]] || blocking+=("$id")
done

if [[ ${#drafts[@]} -eq 0 && ${#blocking[@]} -eq 0 ]]; then
  echo "tolerance tables: all $count verified"
  exit 0
fi
echo "tolerance tables in a release build: ${verified[*]:-none}"
if [[ ${#drafts[@]} -gt 0 ]]; then
  echo "left out of a release build (draft, D-43): ${drafts[*]}"
fi
if [[ ${#blocking[@]} -eq 0 ]]; then
  exit 0
fi
if [[ $release -eq 1 ]]; then
  echo "ERROR (D-43): release blocked, these required tolerance tables are missing or drafts: ${blocking[*]}" >&2
  echo "Only the owner verifies a table against the printed source." >&2
  exit 1
fi
echo "WARNING (D-43): a release build would fail, required tolerance tables are missing or drafts: ${blocking[*]}" >&2
