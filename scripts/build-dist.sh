#!/usr/bin/env bash
# Builds the release binaries and packs the Linux AppImage with Velopack.
# Usage: scripts/build-dist.sh [version] [--skip-pack] [--channel stable|beta]
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

manifest="Cargo.toml"
target="$root/target-release"
dist="$root/dist"
releases="$root/Releases"
version=""
skip_pack=""
channel="stable"
while [ $# -gt 0 ]; do
    case "$1" in
        --skip-pack) skip_pack="--skip-pack" ;;
        --channel) shift; channel="${1:-}" ;;
        --channel=*) channel="${1#--channel=}" ;;
        *) [ -z "$version" ] && version="$1" ;;
    esac
    shift
done
case "$channel" in
    stable) velo_channel="linux" ;;
    beta) velo_channel="linux-beta" ;;
    *) echo "Canal no valido: $channel (usa stable o beta)" >&2; exit 1 ;;
esac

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

echo "==> cargo build rai_engine_editor (release)"
release_build build --manifest-path "$manifest" --release -p rai-editor \
    --bin rai_engine_editor

echo "==> cargo build rai_engine_launcher (release)"
release_build build --manifest-path "$manifest" --release -p rai-launcher \
    --bin rai_engine_launcher

echo "==> cargo build rai_engine_mcp (release)"
release_build build --manifest-path "$manifest" --release -p rai-engine-mcp \
    --bin rai_engine_mcp

rm -rf "$dist"
mkdir -p "$dist/assets"
cp "$target/release/rai_engine_launcher" "$dist/"
cp "$target/release/rai_engine_editor" "$dist/"
# MCP bridge (stdio <-> editor loopback HTTP) shipped next to the editor.
cp "$target/release/rai_engine_mcp" "$dist/"
cp -R "assets/Models" "$dist/Models"
cp "assets/Brick_Wall_BaseColor.jpg" "$dist/assets/"
cp "assets/FootBall_BaseColor.jpg" "$dist/assets/"

# Opt-in: ship the CC0 figure textures inside the package (about 560 MiB more).
if [ "${RAI_BUNDLE_TEXTURES:-}" = "1" ]; then
    node "$root/scripts/fetch-textures.mjs" "$dist/texture-library"
fi

# The assistant docs ship next to the editor exe: the packaged editor reads
# docs/ai from its own directory (see docs_ai_source in plugin_runtime.rs).
# The MCP bridge (rai_engine_mcp) is also bundled next to the editor.
mkdir -p "$dist/docs/ai"
cp -R "docs/ai/." "$dist/docs/ai/"

# NOTE (Linux gap): the OpenCode binary is NOT bundled on Linux yet. Unlike
# Windows (see build-dist.ps1, which fetches the "latest" ZIP next to the
# editor exe and validates it by structure, with no size pin), this script
# does not fetch opencode-linux-x64.zip and the editor never downloads it
# at runtime; the launcher update check is Windows-only for now.
# The runtime resolves a bundled binary next to the editor first, then the
# legacy user-data copy; with neither present the settings popup shows an
# explanatory message instead of a download button.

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
    --packId RAI-ENGINE \
    --packVersion "$version" \
    --packDir "$dist" \
    --mainExe rai_engine_launcher \
    --channel "$velo_channel" \
    --packTitle "RAI-ENGINE" \
    --packAuthors "Kevin Martinez" \
    --categories Development \
    --icon "$root/assets/RAI-ENGINE-LOGO.png" \
    --outputDir "$releases"

echo "==> paquetes Velopack en $releases"
