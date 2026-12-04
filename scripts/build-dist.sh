#!/usr/bin/env bash
# Builds the release binaries and packs the Linux AppImage with Velopack.
# Usage: scripts/build-dist.sh [version] [--skip-pack]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

manifest="src/main/Cargo.toml"
target="$root/src/main/target-release"
dist="$root/dist"
releases="$root/Releases"
version="${1:-}"
skip_pack="${2:-}"

if [ -z "$version" ]; then
    version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$manifest" | head -n1)"
fi
if [ -z "$version" ]; then
    echo "No se pudo leer la version del workspace en $manifest" >&2
    exit 1
fi

export CARGO_TARGET_DIR="$target"

# rustc can crash (STATUS_ACCESS_VIOLATION) with release opt-level=3 on this
# workspace. Fall back to opt-level=2: clean the release profile once and
# rebuild every target with opt-level=2.
release_opt_level=3
release_build() {
    if [ "$release_opt_level" -eq 3 ]; then
        if cargo "$@"; then
            return 0
        fi
        echo "[build-dist] fallo en release opt-level=3. Limpiando release y reintentando con opt-level=2..." >&2
        cargo clean --manifest-path "$manifest" --release
        release_opt_level=2
    fi
    CARGO_PROFILE_RELEASE_OPT_LEVEL=2 cargo "$@"
}

echo "==> cargo build rer_engine_editor (release)"
release_build build --manifest-path "$manifest" --release -p rer-engine \
    --bin rer_engine_editor --no-default-features --features editor

echo "==> cargo build rer_engine_launcher (release)"
release_build build --manifest-path "$manifest" --release -p rer-launcher \
    --bin rer_engine_launcher

rm -rf "$dist"
mkdir -p "$dist/assets"
cp "$target/release/rer_engine_launcher" "$dist/"
cp "$target/release/rer_engine_editor" "$dist/"
cp -R "src/main/Models" "$dist/Models"
cp "src/main/assets/Brick_Wall_BaseColor.jpg" "$dist/assets/"
cp "src/main/assets/FootBall_BaseColor.jpg" "$dist/assets/"

echo "==> dist listo en $dist (version $version)"

if [ "$skip_pack" = "--skip-pack" ]; then
    echo "==> empaquetado omitido (--skip-pack)"
    exit 0
fi

if ! command -v vpk >/dev/null 2>&1; then
    echo "vpk no esta en PATH. Instala el SDK de .NET 8 y ejecuta: dotnet tool install -g vpk --version 1.2.161" >&2
    exit 1
fi

echo "==> vpk pack"
vpk pack \
    --packId RER-ENGINE \
    --packVersion "$version" \
    --packDir "$dist" \
    --mainExe rer_engine_launcher \
    --channel linux \
    --packTitle "RER-ENGINE" \
    --packAuthors "Kevin Martinez" \
    --categories Development \
    --outputDir "$releases"

echo "==> paquetes Velopack en $releases"
