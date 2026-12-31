#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
mkdir -p resources/png target

# Rasterize at the target resolution to keep small strokes sharp.
rsvg-convert -w 1024 resources/icon.svg -o resources/icon-master.png
for size in 16 32 48 64 128 256 512; do
  rsvg-convert -w "$size" resources/icon.svg -o "resources/png/devknx-${size}.png"
done

rustc --edition=2024 scripts/pack-ico.rs -o target/icon-pack
target/icon-pack resources/devknx.ico \
  resources/png/devknx-16.png \
  resources/png/devknx-32.png \
  resources/png/devknx-48.png \
  resources/png/devknx-256.png
