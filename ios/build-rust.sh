#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Fabian Schmieder

set -euo pipefail

case "${PLATFORM_NAME:?}" in
  iphoneos) target=aarch64-apple-ios ;;
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) echo "error: no Rust target for platform ${PLATFORM_NAME}" >&2; exit 1 ;;
esac

case "${CONFIGURATION:?}" in
  Release) profile=release; build_flags=(--release) ;;
  *) profile=debug; build_flags=() ;;
esac

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="${HOME}/.cargo/bin:${PATH}"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-18.0}"

env -u SDKROOT -u SDK_DIR -u PLATFORM_DIR -u LLVM_TARGET_TRIPLE_SUFFIX \
  cargo build --locked --jobs 2 --manifest-path "${root}/ios/rust/Cargo.toml" \
    --target "${target}" "${build_flags[@]}"

mkdir -p "${BUILT_PRODUCTS_DIR:?}"
cp -f "${root}/ios/rust/target/${target}/${profile}/libdevknx_ios.a" \
  "${BUILT_PRODUCTS_DIR}/libdevknx_ios.a"
