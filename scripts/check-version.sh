#!/usr/bin/env bash
# Checks that the app version is the same in Cargo.toml, tauri.conf.json and package.json, that
# the MSI version in tauri.release.windows.json fits it, and, when a tag is given, that the tag
# is exactly that version with a leading v (R.13 release gate, A.43).
#
# The version is X.Y.Z, or a pre-release X.Y.0-alpha.N, X.Y.0-beta.N or X.Y.0-rc.N (ADR 0011).
#
# MSI version: Windows Installer takes numbers only, so the bundler refuses a pre-release such
# as 0.2.0-alpha.1 for the MSI. A pre-release therefore sets bundle.windows.wix.version, and the
# number must be different in its first three fields from every other build, because Windows
# Installer compares only those when it replaces an installed version:
#   X.Y.0-alpha.N -> X.Y.(1000+N)    X.Y.0-beta.N -> X.Y.(2000+N)    X.Y.0-rc.N -> X.Y.(3000+N)
# A full release X.Y.Z sets no MSI version, the bundler takes X.Y.Z.
#
# Usage: ./scripts/check-version.sh [tag]   for example: ./scripts/check-version.sh v0.2.0-alpha.1
# Prints the version on success.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
tauri=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' apps/desktop/src-tauri/tauri.conf.json)
npm=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' apps/desktop/package.json)
# The only "version" key in this file is bundle.windows.wix.version.
msi=$(sed -n 's/.*"version": "\([^"]*\)".*/\1/p' apps/desktop/src-tauri/tauri.release.windows.json)

if [[ -z "$cargo" || "$cargo" != "$tauri" || "$cargo" != "$npm" ]]; then
  echo "version mismatch: Cargo.toml '$cargo', tauri.conf.json '$tauri', package.json '$npm'" >&2
  exit 1
fi

number='(0|[1-9][0-9]*)'
if [[ "$cargo" =~ ^$number\.$number\.$number$ ]]; then
  expected_msi=""
elif [[ "$cargo" =~ ^$number\.$number\.0-(alpha|beta|rc)\.([1-9][0-9]{0,2})$ ]]; then
  case "${BASH_REMATCH[3]}" in
    alpha) stage=1000 ;;
    beta) stage=2000 ;;
    rc) stage=3000 ;;
  esac
  expected_msi="${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.$((stage + BASH_REMATCH[4]))"
else
  echo "version '$cargo' is not X.Y.Z or X.Y.0-alpha.N, -beta.N, -rc.N with N from 1 to 999" >&2
  exit 1
fi
if [[ "$msi" != "$expected_msi" ]]; then
  echo "MSI version mismatch for $cargo: bundle.windows.wix.version in tauri.release.windows.json" \
    "is '${msi:-not set}', expected '${expected_msi:-not set}'" >&2
  exit 1
fi

if [[ $# -ge 1 && "$1" != "v$cargo" ]]; then
  echo "tag '$1' does not match the app version $cargo (expected v$cargo)" >&2
  exit 1
fi
echo "$cargo"
