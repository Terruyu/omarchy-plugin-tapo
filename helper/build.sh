#!/bin/bash
# Reproducible release build of the helper: pinned toolchain (rust-toolchain.toml),
# locked deps, remapped paths, stripped. CI rebuilds this on a pinned runner and
# requires the result to be byte-identical to the committed bin/eld-tapo.
set -euo pipefail
cd "$(dirname "$0")"
export RUSTFLAGS="--remap-path-prefix=$PWD=/build --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$(rustc --print sysroot)=/sysroot ${RUSTFLAGS:-}"
cargo build --release --locked
strip target/release/eld-tapo
install -m 755 target/release/eld-tapo ../bin/eld-tapo
sha256sum ../bin/eld-tapo
