#!/usr/bin/env bash
# Checks and builds for the shipped binaries (no Node required).
# Mirrors the old scripts/run-rust-suite.mjs.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# Git Bash on Windows does not inherit the Rustup shims by default.
if [ -d "$HOME/.cargo/bin" ]; then
    PATH="$HOME/.cargo/bin:$PATH"
    export PATH
fi
manifest="Cargo.toml"
# Keep checks isolated from debug and release artifacts.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target-ci}"
echo "==> CARGO_TARGET_DIR=$CARGO_TARGET_DIR"

run() {
    echo
    echo "==> $*"
    "$@"
}

run cargo fmt --manifest-path "$manifest" --all -- --check

run cargo clippy --manifest-path "$manifest" --workspace --all-targets --all-features -- -D warnings
# Build the worldgen cdylib first so the engine conformance test can load it.
run cargo build --manifest-path "$manifest" -p rer-worldgen
run cargo test --manifest-path "$manifest" --workspace --all-features
run cargo build --manifest-path "$manifest" -p rer-engine-3d --bin rer_engine_3d
run cargo build --manifest-path "$manifest" -p rer-engine-2d --bin rer_engine_2d
run cargo build --manifest-path "$manifest" -p rer-editor --bin rer_engine_editor

run cargo clippy --manifest-path "$manifest" -p rer-launcher --all-targets -- -D warnings
run cargo test --manifest-path "$manifest" -p rer-launcher
run cargo build --manifest-path "$manifest" -p rer-launcher --bin rer_engine_launcher

run cargo clippy --manifest-path "$manifest" -p rer-worldgen --all-targets -- -D warnings
run cargo test --manifest-path "$manifest" -p rer-worldgen
run cargo build --manifest-path "$manifest" -p rer-worldgen

echo
echo "==> feature suites OK"
