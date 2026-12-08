#!/usr/bin/env bash
# Downloads the OCR models and the ONNX Runtime library listed in data/models/manifest.toml
# (A.30, experimental; D-04, D-40) and prints the SHA-256 of every file.
#
#   models    -> vendor/models/<file>
#   runtime   -> vendor/onnxruntime/<target>/   (the library path is `library` in the manifest)
#
# vendor/ is git ignored. The owner runs this by hand; no build step calls it. A file whose
# `sha256` in the manifest is filled in must match it, else the script stops. A file whose
# `sha256` is empty is downloaded and its checksum printed: check the file, then enter the
# checksum in the manifest. DimoMark loads no model with an empty or wrong checksum.
#
# On Windows use scripts/fetch-models.ps1: the win-x64 runtime is a .zip, which the GNU tar of
# Git Bash cannot unpack.
#
# Usage: ./scripts/fetch-models.sh [--all | <target>...]
#   no argument   models and the runtime of the host target (for example win-x64)
#   --all         models and the runtime of every target in the manifest
#   <target>      models and the runtime of these targets
set -euo pipefail
cd "$(dirname "$0")/.."

MANIFEST=data/models/manifest.toml
MODELS=vendor/models
RUNTIME=vendor/onnxruntime

# Prints the value of `key` in section `section` ("" for the top level) of the manifest.
toml_get() {
  local section="$1" key="$2"
  awk -v want="$section" -v key="$key" '
    /^[[:space:]]*#/ { next }
    /^\[/ { gsub(/^\[|\][[:space:]]*$/, ""); current = $0; next }
    current == want {
      line = $0
      if (match(line, "^[[:space:]]*" key "[[:space:]]*=[[:space:]]*\"")) {
        value = substr(line, RLENGTH + 1)
        sub(/".*$/, "", value)
        print value
        exit
      }
    }' "$MANIFEST"
}

all_targets() {
  sed -n 's/^\[runtime\.\(.*\)\][[:space:]]*$/\1/p' "$MANIFEST"
}

host_target() {
  local os arch
  case "$(uname -s)" in
    Darwin) os=mac ;;
    Linux) os=linux ;;
    MINGW* | MSYS* | CYGWIN*) os=win ;;
    *) echo "unsupported OS: $(uname -s)" >&2; return 1 ;;
  esac
  case "$(uname -m)" in
    arm64 | aarch64) arch=arm64 ;;
    x86_64 | amd64) arch=x64 ;;
    *) echo "unsupported architecture: $(uname -m)" >&2; return 1 ;;
  esac
  echo "${os}-${arch}"
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

# Checks `file` against `expected` (may be empty) and prints the result. Returns 1 on a
# mismatch.
check() {
  local name="$1" file="$2" expected="$3" actual
  actual=$(sha256_of "$file")
  if [[ -z "$expected" ]]; then
    echo "$name: sha256 = \"$actual\"   (not in the manifest yet: check the file, then enter it)"
  elif [[ "$actual" != "$expected" ]]; then
    echo "$name: checksum mismatch" >&2
    echo "  expected $expected" >&2
    echo "  actual   $actual" >&2
    return 1
  else
    echo "$name: sha256 matches the manifest"
  fi
}

fetch_model() {
  local role="$1" section="models.$1"
  local file url sha
  file=$(toml_get "$section" file)
  url=$(toml_get "$section" url)
  sha=$(toml_get "$section" sha256)
  if [[ -z "$file" || -z "$url" ]]; then
    echo "model '$role' is not in $MANIFEST" >&2
    return 1
  fi
  mkdir -p "$MODELS"
  if [[ -n "$sha" && -f "$MODELS/$file" && "$(sha256_of "$MODELS/$file")" == "$sha" ]]; then
    echo "$file: up to date ($MODELS/$file)"
    return 0
  fi
  echo "$file: downloading $url"
  curl -fsSL --retry 3 -o "$MODELS/$file.part" "$url"
  if ! check "$file" "$MODELS/$file.part" "$sha"; then
    rm -f "$MODELS/$file.part"
    return 1
  fi
  mv "$MODELS/$file.part" "$MODELS/$file"
}

fetch_runtime() {
  local target="$1" section="runtime.$1"
  local archive sha library base dest
  archive=$(toml_get "$section" archive)
  sha=$(toml_get "$section" sha256)
  library=$(toml_get "$section" library)
  base=$(toml_get runtime base_url)
  if [[ -z "$archive" || -z "$library" ]]; then
    echo "unknown target '$target' (known: $(all_targets | tr '\n' ' '))" >&2
    return 1
  fi
  dest="$RUNTIME/$target"
  if [[ -n "$sha" && -f "$dest/.sha256" && "$(cat "$dest/.sha256")" == "$sha" && -f "$dest/$library" ]]; then
    echo "onnxruntime $target: up to date ($dest)"
    return 0
  fi
  mkdir -p "$RUNTIME"
  local tmp
  tmp=$(mktemp -d "$RUNTIME/.fetch-$target.XXXXXX")
  # shellcheck disable=SC2064 # expand now: tmp is local
  trap "rm -rf '$tmp'" RETURN
  echo "onnxruntime $target: downloading $archive"
  curl -fsSL --retry 3 -o "$tmp/$archive" "$base/$archive"
  check "onnxruntime $target ($archive)" "$tmp/$archive" "$sha"
  mkdir "$tmp/out"
  tar -xf "$tmp/$archive" -C "$tmp/out"
  if [[ ! -f "$tmp/out/$library" ]]; then
    echo "onnxruntime $target: $library missing in $archive" >&2
    return 1
  fi
  sha256_of "$tmp/$archive" >"$tmp/out/.sha256"
  rm -rf "$dest"
  mv "$tmp/out" "$dest"
  echo "onnxruntime $target: installed $dest/$library"
}

targets=()
if [[ $# -eq 0 ]]; then
  targets=("$(host_target)")
elif [[ "$1" == "--all" ]]; then
  while IFS= read -r t; do targets+=("$t"); done < <(all_targets)
else
  targets=("$@")
fi

for role in detection recognition dictionary; do
  fetch_model "$role"
done
for t in "${targets[@]}"; do
  fetch_runtime "$t"
done

echo
echo "Done. Enter every printed checksum that is not in $MANIFEST yet, then build with"
echo "  cargo build -p dimo-desktop --features ocr"
