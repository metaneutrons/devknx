#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/../.." && pwd)
output=${1:-licenses/THIRD-PARTY-LICENSES.txt}
if [[ $# -gt 1 ]]; then
  echo 'Usage: generate-licenses.sh [output-file]' >&2
  exit 2
fi

if ! command -v cargo-about >/dev/null 2>&1; then
  echo 'cargo-about 0.9.2 is required to generate release dependency notices.' >&2
  echo 'Install it in your local tool environment, then run this script again.' >&2
  exit 127
fi
version=$(cargo about --version)
if [[ $version != 'cargo-about 0.9.2' ]]; then
  echo "Expected cargo-about 0.9.2, found: $version" >&2
  exit 1
fi

if [[ $output != /* ]]; then
  output="$repo_root/$output"
fi
mkdir -p "$(dirname "$output")"
cd "$repo_root"
cargo about generate --locked --fail --no-default-features --features full \
  --output-file "$output" about.hbs
if [[ ! -s $output ]]; then
  echo "cargo-about produced an empty notice file: $output" >&2
  exit 1
fi
