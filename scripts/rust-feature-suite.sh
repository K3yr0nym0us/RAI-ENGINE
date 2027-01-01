#!/usr/bin/env bash
# Checks and builds for the shipped binaries (no Node required).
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
# Verification only: incremental data just fills the disk.
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
echo "==> CARGO_TARGET_DIR=$CARGO_TARGET_DIR"

run() {
    echo
    echo "==> $*"
    "$@"
}

run cargo fmt --manifest-path "$manifest" --all -- --check

run cargo clippy --manifest-path "$manifest" --workspace --all-targets --all-features -- -D warnings
# Build the worldgen cdylib first so the engine conformance test can load it.
run cargo build --manifest-path "$manifest" -p rai-worldgen
run cargo nextest run --manifest-path "$manifest" --workspace --all-features
run cargo test --manifest-path "$manifest" --workspace --doc
run cargo build --manifest-path "$manifest" -p rai-engine-3d --bin rai_engine_3d
run cargo build --manifest-path "$manifest" -p rai-engine-2d --bin rai_engine_2d
run cargo build --manifest-path "$manifest" -p rai-editor --bin rai_engine_editor

run cargo clippy --manifest-path "$manifest" -p rai-launcher --all-targets -- -D warnings
run cargo nextest run --manifest-path "$manifest" -p rai-launcher
run cargo build --manifest-path "$manifest" -p rai-launcher --bin rai_engine_launcher

run cargo clippy --manifest-path "$manifest" -p rai-worldgen --all-targets -- -D warnings
run cargo nextest run --manifest-path "$manifest" -p rai-worldgen
run cargo build --manifest-path "$manifest" -p rai-worldgen

run cargo clippy --manifest-path "$manifest" -p rai-engine-mcp --all-targets -- -D warnings
run cargo nextest run --manifest-path "$manifest" -p rai-engine-mcp
run cargo build --manifest-path "$manifest" -p rai-engine-mcp --bin rai_engine_mcp

echo
echo "==> feature suites OK"
