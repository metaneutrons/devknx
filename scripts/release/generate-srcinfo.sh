#!/usr/bin/env bash
# Writes <package>.SRCINFO next to each <package>.PKGBUILD, with the makepkg of
# a pinned Arch image. The AUR shows .SRCINFO and builds PKGBUILD, so both are
# released together. GitHub renames assets with a leading dot, hence the name.
#
#   generate-srcinfo.sh <directory> [image]
set -euo pipefail

directory=${1:?usage: generate-srcinfo.sh <directory> [image]}
image=${2:-archlinux:base-devel@sha256:8745817f349ed24373341ddb92776209eeec3f0364ea48f7f645ac5800d30a50}

for package in devknx devknx-bin; do
  recipe="$directory/$package.PKGBUILD"
  target="$directory/$package.SRCINFO"
  [[ -s "$recipe" ]] || { echo "::error::missing $recipe" >&2; exit 1; }
  [[ ! -e "$target" ]] || { echo "::error::refusing to overwrite $target" >&2; exit 1; }
  # makepkg refuses to run as root and wants a writable directory.
  docker run --rm --interactive --network none --user 1000:1000 --env HOME=/tmp \
    --workdir /tmp "$image" \
    bash -euc 'cat > PKGBUILD; makepkg --printsrcinfo' < "$recipe" > "$target"
  grep -Fxq "pkgbase = $package" "$target" || { echo "::error::$target is not the one of $package" >&2; exit 1; }
done
