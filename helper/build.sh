#!/bin/bash
# Reproducible release build of the helper. Same rustc (rust-toolchain.toml),
# same locked deps, remapped paths, stripped: identical bytes on any machine.
set -euo pipefail
cd "$(dirname "$0")"
export RUSTFLAGS="--remap-path-prefix=$PWD=/build ${RUSTFLAGS:-}"
cargo build --release --locked
strip target/release/eld-tapo
install -m 755 target/release/eld-tapo ../bin/eld-tapo
sha256sum ../bin/eld-tapo
