#!/usr/bin/env bash
# Game build cook: payload directory -> folder with the standalone engine
# binary, a copy of the project payload and a build.json manifest.
# Usage: scripts/build-game.sh --payload <dir> [--out <dir>]
#                                [--engine 2D|3D] [--no-build | --binary <exe>]
#                                [--platform linux] [--installer]
#                                [--installer-out <dir>] [--pack-id <id>] [--version <v>]
# Format and pipeline: docs/yaml/build/Game_Build.yaml
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

manifest="Cargo.toml"
target="$root/target-release"

payload=""
out=""
engine=""
binary=""
no_build=0
platform_arg=""
installer=0
installer_out=""
pack_id=""
pack_title=""
version="1.0.0"
texture_cook_bin=""

usage() {
    echo "Uso: build-game.sh --payload <carpeta> [--out <carpeta>] [--engine 2D|3D] [--no-build | --binary <exe>] [--platform linux] [--installer] [--installer-out <dir>] [--pack-id <id>] [--version <v>]" >&2
    exit 2
}

while [ $# -gt 0 ]; do
    case "$1" in
        --payload) [ $# -ge 2 ] || usage; payload="$2"; shift 2 ;;
        --payload=*) payload="${1#--payload=}"; shift ;;
        --out) [ $# -ge 2 ] || usage; out="$2"; shift 2 ;;
        --out=*) out="${1#--out=}"; shift ;;
        --engine) [ $# -ge 2 ] || usage; engine="$2"; shift 2 ;;
        --engine=*) engine="${1#--engine=}"; shift ;;
        --binary) [ $# -ge 2 ] || usage; binary="$2"; shift 2 ;;
        --binary=*) binary="${1#--binary=}"; shift ;;
        --no-build) no_build=1; shift ;;
        --platform) [ $# -ge 2 ] || usage; platform_arg="$2"; shift 2 ;;
        --platform=*) platform_arg="${1#--platform=}"; shift ;;
        --installer) installer=1; shift ;;
        --installer-out) [ $# -ge 2 ] || usage; installer_out="$2"; shift 2 ;;
        --installer-out=*) installer_out="${1#--installer-out=}"; shift ;;
        --pack-id) [ $# -ge 2 ] || usage; pack_id="$2"; shift 2 ;;
        --pack-id=*) pack_id="${1#--pack-id=}"; shift ;;
        --pack-title) [ $# -ge 2 ] || usage; pack_title="$2"; shift 2 ;;
        --pack-title=*) pack_title="${1#--pack-title=}"; shift ;;
        --version) [ $# -ge 2 ] || usage; version="$2"; shift 2 ;;
        --version=*) version="${1#--version=}"; shift ;;
        --texture-cook-bin) [ $# -ge 2 ] || usage; texture_cook_bin="$2"; shift 2 ;;
        --texture-cook-bin=*) texture_cook_bin="${1#--texture-cook-bin=}"; shift ;;
        -h|--help) usage ;;
        *) echo "argumento desconocido: $1" >&2; usage ;;
    esac
done

[ -n "$payload" ] || usage
[ -d "$payload" ] || { echo "No se encontro la carpeta de payload: $payload" >&2; exit 1; }
case "$engine" in
    ""|2D|3D) ;;
    *) echo "--engine debe ser 2D o 3D" >&2; exit 1 ;;
esac
case "$platform_arg" in
    ""|windows|linux) ;;
    *) echo "--platform debe ser windows o linux" >&2; exit 1 ;;
esac
# Platform profile: a Windows installer is never faked from a non-Windows
# host; it requires a Windows host (build-game.ps1 there).
platform_final="${platform_arg:-linux}"
if [ "$platform_final" = "windows" ]; then
    echo "el instalador Windows requiere un host Windows: ejecuta scripts/build-game.ps1 en Windows (no se hace cross-build)" >&2
    exit 1
fi
[ -n "$version" ] || { echo "la version del instalador no puede estar vacia" >&2; exit 1; }
command -v python3 >/dev/null 2>&1 || {
    echo "build-game.sh necesita python3 para validar el payload (sin red, no se instala nada)" >&2
    exit 1
}

if [ -z "$out" ]; then out="$root/game-build"; fi
out_abs="$(python3 -c 'import os, sys; print(os.path.abspath(sys.argv[1]))' "$out")"
case "$root/" in
    "$out_abs"/*)
        echo "El destino ($out_abs) contiene la raiz del repo; elige otra carpeta de build" >&2
        exit 1
        ;;
esac

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
info_json="$stage/info.json"

# ---------------------------------------------------------------------------
# Validate the payload directory (binary manifest.json + assets) with embedded
# python3, plus the minimal MessagePack root reader for type/gameStyle. Writes
# info.json; nothing is deleted or copied before this succeeds.
# ---------------------------------------------------------------------------
python3 - "$payload" "$out_abs" "$info_json" <<'PY'
import json
import os
import sys

payload_dir, out_dir, info_path = sys.argv[1], sys.argv[2], sys.argv[3]

TEXTURE_EXTS = {".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp", ".tga", ".rtex"}


def fail(message):
    print(f"build-game: {message}", file=sys.stderr)
    sys.exit(1)


def kind_by_path(name):
    if name == "manifest.json":
        return "Manifest"
    if name.startswith("i18n/"):
        return "Catalog"
    if name.startswith("scripting/"):
        return "Script"
    if name.endswith(".raiasset"):
        return "Model"
    return "Asset"


def walk_error(error):
    raise error


class MsgpackReader:
    def __init__(self, data, pos):
        self.data = data
        self.pos = pos

    def available(self, count):
        if self.pos + count > len(self.data):
            fail("MessagePack truncado")

    def read_be(self, count):
        self.available(count)
        value = 0
        for _ in range(count):
            value = value * 256 + self.data[self.pos]
            self.pos += 1
        return value

    def skip_value(self, depth=0):
        if depth > 128:
            fail("MessagePack demasiado anidado")
        self.available(1)
        t = self.data[self.pos]
        self.pos += 1
        if t <= 0x7F or t >= 0xE0:
            return
        if 0x80 <= t <= 0x8F:
            for _ in range(t - 0x80):
                self.skip_value(depth + 1)
                self.skip_value(depth + 1)
            return
        if 0x90 <= t <= 0x9F:
            for _ in range(t - 0x90):
                self.skip_value(depth + 1)
            return
        if 0xA0 <= t <= 0xBF:
            length = t - 0xA0
            self.available(length)
            self.pos += length
            return
        if t in (0xC0, 0xC2, 0xC3):
            return
        if t == 0xC4:
            length = self.read_be(1); self.available(length); self.pos += length; return
        if t == 0xC5:
            length = self.read_be(2); self.available(length); self.pos += length; return
        if t == 0xC6:
            length = self.read_be(4); self.available(length); self.pos += length; return
        if t == 0xC7:
            length = self.read_be(1); self.available(length + 1); self.pos += length + 1; return
        if t == 0xC8:
            length = self.read_be(2); self.available(length + 1); self.pos += length + 1; return
        if t == 0xC9:
            length = self.read_be(4); self.available(length + 1); self.pos += length + 1; return
        if t == 0xCA:
            self.available(4); self.pos += 4; return
        if t == 0xCB:
            self.available(8); self.pos += 8; return
        if t in (0xCC, 0xD0):
            self.available(1); self.pos += 1; return
        if t in (0xCD, 0xD1):
            self.available(2); self.pos += 2; return
        if t in (0xCE, 0xD2):
            self.available(4); self.pos += 4; return
        if t in (0xCF, 0xD3):
            self.available(8); self.pos += 8; return
        if t == 0xD4:
            self.available(2); self.pos += 2; return
        if t == 0xD5:
            self.available(3); self.pos += 3; return
        if t == 0xD6:
            self.available(5); self.pos += 5; return
        if t == 0xD7:
            self.available(9); self.pos += 9; return
        if t == 0xD8:
            self.available(17); self.pos += 17; return
        if t == 0xD9:
            length = self.read_be(1); self.available(length); self.pos += length; return
        if t == 0xDA:
            length = self.read_be(2); self.available(length); self.pos += length; return
        if t == 0xDB:
            length = self.read_be(4); self.available(length); self.pos += length; return
        if t == 0xDC:
            for _ in range(self.read_be(2)):
                self.skip_value(depth + 1)
            return
        if t == 0xDD:
            for _ in range(self.read_be(4)):
                self.skip_value(depth + 1)
            return
        if t == 0xDE:
            for _ in range(self.read_be(2)):
                self.skip_value(depth + 1)
                self.skip_value(depth + 1)
            return
        if t == 0xDF:
            for _ in range(self.read_be(4)):
                self.skip_value(depth + 1)
                self.skip_value(depth + 1)
            return
        fail(f"byte MessagePack desconocido: 0x{t:02X}")

    def read_string_or_skip(self):
        self.available(1)
        t = self.data[self.pos]
        length = -1
        prefix = 0
        if 0xA0 <= t <= 0xBF:
            length = t - 0xA0
            prefix = 1
        elif t == 0xD9:
            prefix = 1
        elif t == 0xDA:
            prefix = 2
        elif t == 0xDB:
            prefix = 4
        if length < 0 and prefix == 0:
            self.skip_value()
            return None
        self.pos += 1
        if length < 0:
            length = self.read_be(prefix)
        self.available(length)
        text = self.data[self.pos:self.pos + length].decode("utf-8", errors="replace")
        self.pos += length
        return text


def manifest_info(data):
    # RAISAVE\0 + u16 LE version + MessagePack payload (save_format.rs).
    if len(data) < 11 or data[:8] != b"RAISAVE\x00":
        return {}
    reader = MsgpackReader(data, 10)
    t = data[10]
    if 0x80 <= t <= 0x8F:
        count = t - 0x80
        reader.pos += 1
    elif t == 0xDE:
        reader.pos += 1
        count = reader.read_be(2)
    elif t == 0xDF:
        reader.pos += 1
        count = reader.read_be(4)
    else:
        return {}
    info = {}
    for _ in range(count):
        key = reader.read_string_or_skip()
        if key in ("type", "gameStyle"):
            value = reader.read_string_or_skip()
            if value is not None:
                info[key] = value
        else:
            reader.skip_value()
    return info


def main():
    payload_real = os.path.join(os.path.realpath(payload_dir), "")
    out_real = os.path.join(os.path.realpath(out_dir), "")
    if payload_real.startswith(out_real) or out_real.startswith(payload_real):
        fail(f"el destino ({out_dir}) y el payload ({payload_dir}) no pueden contenerse entre si")
    if os.path.islink(payload_dir.rstrip("/")):
        fail("la carpeta de payload no puede ser un enlace simbolico")

    files = []
    for current, dirs, names in os.walk(payload_dir, onerror=walk_error):
        for name in dirs + names:
            path = os.path.join(current, name)
            if os.path.islink(path):
                fail(f"el payload contiene un enlace simbolico: {path}")
        for name in names:
            path = os.path.join(current, name)
            if not os.path.isfile(path):
                fail(f"el payload contiene un archivo especial: {path}")
            files.append((os.path.relpath(path, payload_dir).replace(os.sep, "/"), path))
    files.sort()

    assets = []
    textures = []
    info = {}
    for name, path in files:
        assets.append({"path": name, "kind": kind_by_path(name), "size": os.path.getsize(path)})
        if os.path.splitext(name)[1].lower() in TEXTURE_EXTS:
            textures.append(name)

    if not any(asset["path"] == "manifest.json" for asset in assets):
        fail("el payload no contiene manifest.json")
    with open(os.path.join(payload_dir, "manifest.json"), "rb") as handle:
        info.update(manifest_info(handle.read()))

    with open(info_path, "w", encoding="utf-8") as handle:
        json.dump({
            "detectedType": info.get("type"),
            "detectedStyle": info.get("gameStyle"),
            "assets": assets,
            "textures": textures,
        }, handle, indent=2)


try:
    main()
except SystemExit:
    raise
except Exception as error:  # keep the cook output readable, no traceback wall
    fail(str(error))
PY

detected_type="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1], encoding="utf-8")).get("detectedType") or "")' "$info_json")"
detected_style="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1], encoding="utf-8")).get("detectedStyle") or "")' "$info_json")"

engine_final="$engine"
if [ -z "$engine_final" ]; then
    case "$detected_type" in
        2D|3D) engine_final="$detected_type" ;;
        *) echo "no se pudo detectar el motor desde el manifiesto; pasa --engine 2D|3D" >&2; exit 1 ;;
    esac
fi
case "$detected_type" in
    2D|3D)
        if [ "$detected_type" != "$engine_final" ]; then
            echo "el manifiesto declara type=$detected_type pero se pidio --engine $engine_final: ese build no cargaria en su propio binario" >&2
            exit 1
        fi
        ;;
esac

if [ "$engine_final" = "2D" ]; then
    exe_name="rai_engine_2d"
    package_name="rai-engine-2d"
else
    exe_name="rai_engine_3d"
    package_name="rai-engine-3d"
fi

export CARGO_TARGET_DIR="$target"

# Same release-build pattern as build-dist.sh (opt-level=3 -> 2 fallback):
# rustc can crash (STATUS_ACCESS_VIOLATION) with release opt-level=3 here.
release_opt_level=3
release_build() {
    if [ "$release_opt_level" -eq 3 ]; then
        if cargo "$@"; then
            return 0
        fi
        echo "[build-game] fallo en release opt-level=3. Limpiando release y reintentando con opt-level=2..." >&2
        cargo clean --manifest-path "$manifest" --release
        release_opt_level=2
    fi
    CARGO_PROFILE_RELEASE_OPT_LEVEL=2 cargo "$@"
}

if [ -n "$binary" ]; then
    [ -f "$binary" ] || { echo "no se encontro el binario indicado: $binary" >&2; exit 1; }
    source_exe="$binary"
elif [ "$no_build" = "1" ]; then
    source_exe="$target/release/$exe_name"
    [ -f "$source_exe" ] || { echo "no-build: no existe $source_exe; compila antes (o quita --no-build)" >&2; exit 1; }
else
    echo "==> cargo build $exe_name (release, target-release)"
    release_build build --manifest-path "$manifest" --release -p "$package_name" --bin "$exe_name"
    source_exe="$target/release/$exe_name"
    [ -f "$source_exe" ] || { echo "cargo build no produjo $source_exe" >&2; exit 1; }
fi

# Texture transcode for the target platform (core API via texture_cook CLI).
# Editor-baked BC7/BC5 model textures pass through untouched; RGBA8 leftovers
# (<64px) are encoded by role/platform and partial mip chains
# are completed. Runs only on staged copies under the output dir, never on
# repo/project source files. Loose payload images stay as saved (compression_type 0).
transcoded_list="$stage/transcoded.txt"
: > "$transcoded_list"
texture_profile="none"
invoke_texture_cook_step() {
    local build_root="$1"
    local cook_bin=""
    local models=()
    while IFS= read -r -d '' found; do
        models+=("$found")
    done < <(find "$build_root" -name '*.raiasset' -print0)
    if [ "${#models[@]}" -eq 0 ]; then
        texture_profile="none"
        return 0
    fi
    if [ -n "$texture_cook_bin" ]; then
        [ -f "$texture_cook_bin" ] || { echo "no se encontro el binario de transcodificacion indicado: $texture_cook_bin" >&2; exit 1; }
        cook_bin="$texture_cook_bin"
    elif [ "$no_build" != "1" ]; then
        echo "==> cargo build texture_cook (release, target-release)"
        release_build build --manifest-path "$manifest" --release -p rai-engine-core --bin texture_cook
        [ -f "$target/release/texture_cook" ] && cook_bin="$target/release/texture_cook"
    elif [ -f "$target/release/texture_cook" ]; then
        cook_bin="$target/release/texture_cook"
    fi
    if [ -z "$cook_bin" ]; then
        echo "[build-game] hay ${#models[@]} .raiasset pero no hay texture_cook disponible (compilalo sin --no-build o pasa --texture-cook-bin); abortando para no empaquetar texturas RGBA sin perfil (profile:none prohibido)" >&2
        exit 1
    fi
    for model_path in "${models[@]}"; do
        "$cook_bin" "$model_path" "$model_path.cooking.tmp" --platform "$platform_final"
        mv "$model_path.cooking.tmp" "$model_path"
        printf '%s\n' "${model_path#$build_root/}" >> "$transcoded_list"
    done
    echo "==> texturas transcodificadas para $platform_final (${#models[@]} .raiasset)"
    texture_profile="platform:$platform_final"
}

rm -rf "$out_abs"
mkdir -p "$out_abs"
cp "$source_exe" "$out_abs/$exe_name"
mkdir "$out_abs/game"
cp -R "$payload/." "$out_abs/game/"

# Copy runtime engine assets needed by the standalone game. Only bundled
# precooked assets are shipped (no source .glb/fonts/i18n repo copies).
# Copies go under <Out>/assets so the runtime finds them next to the executable.
if [ "$engine_final" = "3D" ]; then
    mkdir -p "$out_abs/assets/models-library"
    for rel in character/player_demo_model.raiasset animal/pbr_velociraptor_animated.raiasset \
        weapon/demo_pistol.raiasset weapon/demo_rifle.raiasset weapon/demo_sniper.raiasset weapon/demo_ammo.raiasset; do
        src="$root/assets/models-library/$rel"
        if [ -f "$src" ]; then
            mkdir -p "$(dirname "$out_abs/assets/models-library/$rel")"
            cp "$src" "$out_abs/assets/models-library/$rel"
            echo "==> asset runtime incluido: assets/models-library/$rel"
        fi
    done

    src_dir="$root/assets/models-library/environment"
    if [ -d "$src_dir" ]; then
        cp -R "$src_dir" "$out_abs/assets/models-library/environment"
        echo "==> asset runtime incluido: assets/models-library/environment"
    fi
    for rel in "masonry/Brick Wall-2.jpg" "organic/Football-1.jpg"; do
        src="$root/assets/texture-library/$rel"
        if [ -f "$src" ]; then
            mkdir -p "$(dirname "$out_abs/assets/texture-library/$rel")"
            cp "$src" "$out_abs/assets/texture-library/$rel"
            echo "==> asset runtime incluido: assets/texture-library/$rel"
        fi
    done
fi

# Cook staged copies under the whole build output (payload + bundled runtime
# assets). Never touches repo/project source files.
invoke_texture_cook_step "$out_abs"

engine_version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$manifest" | head -n1)"
arch="$(uname -m)"
case "$arch" in
    x86_64|amd64) arch="x64" ;;
esac
os_name="$(uname -s | tr '[:upper:]' '[:lower:]')"
platform="$os_name-$arch"

# build.json (format: docs/yaml/build/Game_Build.yaml)
python3 - "$info_json" "$out_abs/build.json" "$engine_final" "$exe_name" "$platform" "$engine_version" "$texture_profile" "$transcoded_list" <<'PY'
import json
import os
import sys
from datetime import datetime, timezone

info_path, build_path, engine, exe_name, platform, engine_version, texture_profile, transcoded_path = sys.argv[1:9]
with open(info_path, encoding="utf-8") as handle:
    info = json.load(handle)

document = {
    "formatVersion": 1,
    "engine": engine,
    "platform": platform,
    "executable": exe_name,
    "payload": "game",
}
project = {}
if info.get("detectedType"):
    project["type"] = info["detectedType"]
if info.get("detectedStyle"):
    project["gameStyle"] = info["detectedStyle"]
if project:
    document["project"] = project
transcoded_models = []
if os.path.exists(transcoded_path):
    with open(transcoded_path, encoding="utf-8") as handle:
        transcoded_models = [line.strip() for line in handle if line.strip()]
document["textureCompression"] = {
    "profile": texture_profile,
    "integration": "card #16-bis core API transcode_raiasset_textures via texture_cook CLI; see invoke_texture_cook_step in this script and docs/yaml/build/Game_Build.yaml",
    "textures": [{"path": path, "compression_type": 0} for path in info.get("textures", [])],
    "transcodedModels": transcoded_models,
}
document["assets"] = info.get("assets", [])
document["engineVersion"] = engine_version
document["builtAt"] = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

with open(build_path, "w", encoding="utf-8") as handle:
    json.dump(document, handle, indent=2)
    handle.write("\n")
PY

if [ "$installer" = "1" ]; then
    # Game installer from the cooked build folder with Velopack (same pattern
    # as build-dist.sh). This packages the GAME, never the editor/launcher.
    [ -n "$pack_id" ] || pack_id="rai-game"
    [ -n "$pack_title" ] || pack_title="$pack_id"
    [ -n "$installer_out" ] || installer_out="$out_abs/installer"
    command -v vpk >/dev/null 2>&1 || {
        echo "vpk no esta en PATH. Instala el SDK de .NET 8 y ejecuta: dotnet tool install -g vpk --version 1.2.161 (mismo requisito que build-dist.sh). La carpeta de build quedo lista en $out_abs" >&2
        exit 1
    }
    mkdir -p "$installer_out"
    echo "==> vpk pack (instalador del juego)"
    vpk pack \
        --packId "$pack_id" \
        --packVersion "$version" \
        --packDir "$out_abs" \
        --mainExe "$exe_name" \
        --channel linux \
        --packTitle "$pack_title" \
        --packAuthors "RAI-ENGINE" \
        --outputDir "$installer_out"
    setup_file="$(find "$installer_out" -maxdepth 1 -name '*Setup*' | head -n1)"
    if [ -n "$setup_file" ]; then
        echo "==> instalador: $setup_file"
    else
        echo "==> instalador generado en $installer_out"
    fi
fi

entry_count="$(python3 -c 'import json, sys; print(len(json.load(open(sys.argv[1], encoding="utf-8")).get("assets", [])))' "$info_json")"
echo "==> build de juego listo en $out_abs"
echo "    ejecutable: $out_abs/$exe_name ($entry_count archivos, compresion de texturas: $texture_profile)"
echo "    manifiesto: $out_abs/build.json"
