#!/usr/bin/env bash
# Feature-aware checks for the shipped binaries (no Node required).
# Mirrors the old scripts/run-rust-suite.mjs.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# Git Bash on Windows does not inherit the Rustup shims by default.
if [ -d "$HOME/.cargo/bin" ]; then
    PATH="$HOME/.cargo/bin:$PATH"
    export PATH
fi
manifest="src/main/Cargo.toml"
# Keep checks isolated from debug and release artifacts.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-src/main/target-ci}"
echo "==> CARGO_TARGET_DIR=$CARGO_TARGET_DIR"

run() {
    echo
    echo "==> $*"
    "$@"
}

run cargo fmt --manifest-path "$manifest" --all -- --check

for feature in engine3d engine2d editor; do
    case "$feature" in
        engine3d) bin="rer_engine_3d" ;;
        engine2d) bin="rer_engine_2d" ;;
        editor) bin="rer_engine_editor" ;;
    esac
    run cargo clippy --manifest-path "$manifest" -p rer-engine \
        --no-default-features --features "$feature" --all-targets -- -D warnings
    run cargo test --manifest-path "$manifest" -p rer-engine \
        --no-default-features --features "$feature"
    run cargo build --manifest-path "$manifest" -p rer-engine \
        --bin "$bin" --no-default-features --features "$feature"
done

run cargo clippy --manifest-path "$manifest" -p rer-launcher --all-targets -- -D warnings
run cargo test --manifest-path "$manifest" -p rer-launcher
run cargo build --manifest-path "$manifest" -p rer-launcher --bin rer_engine_launcher

run cargo clippy --manifest-path "$manifest" -p rer-worldgen --all-targets -- -D warnings
run cargo test --manifest-path "$manifest" -p rer-worldgen
run cargo build --manifest-path "$manifest" -p rer-worldgen

echo
echo "==> feature suites OK"
