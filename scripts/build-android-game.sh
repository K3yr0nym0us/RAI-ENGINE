#!/usr/bin/env bash
# Android APK build + preflight for RAI-ENGINE 3D game projects.
# Usage:
#   scripts/build-android-game.sh --save <project.raisave> --out <dir> [--texture-cook-bin <path>] [--no-build] [--android-sdk <path>] [--ndk <path>] [--build-tools <ver>]
#   scripts/build-android-game.sh --check-only [--android-sdk <path>] [--ndk <path>] [--build-tools <ver>]
# Output (build): <out>/rai-game-debug.apk (debug-signed)
# Output (--check-only): JSON report to stdout; exit 0 when ok, 2 when missing requirements.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

manifest="$root/Cargo.toml"
target="$root/target-release"

save=""
out=""
texture_cook_bin=""
no_build=0
android_sdk=""
ndk_arg=""
build_tools_arg=""
check_only=0

usage() {
    echo "Uso: build-android-game.sh (--check-only | --save <ruta.raisave> [--out <carpeta>]) [--texture-cook-bin <path>] [--no-build] [--android-sdk <path>] [--ndk <path>] [--build-tools <ver>]" >&2
    exit 2
}

while [ $# -gt 0 ]; do
    case "$1" in
        --save) [ $# -ge 2 ] || usage; save="$2"; shift 2 ;;
        --save=*) save="${1#--save=}"; shift ;;
        --out) [ $# -ge 2 ] || usage; out="$2"; shift 2 ;;
        --out=*) out="${1#--out=}"; shift ;;
        --texture-cook-bin) [ $# -ge 2 ] || usage; texture_cook_bin="$2"; shift 2 ;;
        --texture-cook-bin=*) texture_cook_bin="${1#--texture-cook-bin=}"; shift ;;
        --no-build) no_build=1; shift ;;
        --android-sdk) [ $# -ge 2 ] || usage; android_sdk="$2"; shift 2 ;;
        --android-sdk=*) android_sdk="${1#--android-sdk=}"; shift ;;
        --ndk) [ $# -ge 2 ] || usage; ndk_arg="$2"; shift 2 ;;
        --ndk=*) ndk_arg="${1#--ndk=}"; shift ;;
        --build-tools) [ $# -ge 2 ] || usage; build_tools_arg="$2"; shift 2 ;;
        --build-tools=*) build_tools_arg="${1#--build-tools=}"; shift ;;
        --check-only) check_only=1; shift ;;
        -h|--help) usage ;;
        *) echo "argumento desconocido: $1" >&2; usage ;;
    esac
done

if [ "$check_only" -eq 0 ]; then
    [ -n "$save" ] || usage
    [ -f "$save" ] || { echo "[build-android-game] No se encontró el save: $save" >&2; exit 1; }
    if [ -z "$out" ]; then out="$root/game-build-android"; fi
fi

host_prebuilt="linux-x86_64"
case "$(uname -s)" in
    Linux*) host_prebuilt="linux-x86_64" ;;
    MINGW*|MSYS*|CYGWIN*) host_prebuilt="windows-x86_64" ;;
    *) host_prebuilt="linux-x86_64" ;;
esac

sdk="${android_sdk:-${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}}"

json_escape() {
    if command -v python3 >/dev/null 2>&1; then
        python3 -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$1"
    else
        local s="$1"
        s=${s//\\/\\\\}
        s=${s//\"/\\\"}
        s=${s//$'\n'/\\n}
        s=${s//$'\r'/\\r}
        s=${s//$'\t'/\\t}
        printf '"%s"' "$s"
    fi
}

missing_ids=()
missing_messages=()
missing_installs=()
add_missing() {
    missing_ids+=("$1")
    missing_messages+=("$2")
    missing_installs+=("$3")
}

# Resolve NDK
ndk_root=""
ndk_source=""
if [ -n "$ndk_arg" ]; then ndk_root="$ndk_arg"; ndk_source="--ndk";
elif [ -n "${ANDROID_NDK_HOME:-}" ]; then ndk_root="$ANDROID_NDK_HOME"; ndk_source="ANDROID_NDK_HOME";
elif [ -n "${ANDROID_NDK_ROOT:-}" ]; then ndk_root="$ANDROID_NDK_ROOT"; ndk_source="ANDROID_NDK_ROOT";
elif [ -n "${NDK_HOME:-}" ]; then ndk_root="$NDK_HOME"; ndk_source="NDK_HOME";
else
    if [ -d "$sdk/ndk" ]; then
        while IFS= read -r cand; do
            [ -n "$cand" ] || continue
            if [ -d "$cand/toolchains/llvm/prebuilt/$host_prebuilt/bin" ]; then
                ndk_root="$cand"; ndk_source="auto (SDK ndk/* con prebuilt del host)"; break
            fi
        done < <(ls -1d "$sdk"/ndk/*/ 2>/dev/null | sed 's:/$::' | sort -r)
        if [ -z "$ndk_root" ]; then
            newest="$(ls -1d "$sdk"/ndk/*/ 2>/dev/null | sed 's:/$::' | sort -r | head -n1 || true)"
            if [ -n "$newest" ]; then ndk_root="$newest"; ndk_source="auto (último, sin validar)"; fi
        fi
    fi
fi

if [ ! -d "$sdk" ]; then
    add_missing "android_sdk" "Android SDK no encontrado en '$sdk'." "Instala Android command-line tools/Studio y define ANDROID_HOME o pasa --android-sdk. (por defecto: ~/Android/Sdk)"
fi

ndk_prebuilt=""
if [ -n "$ndk_root" ]; then ndk_prebuilt="$ndk_root/toolchains/llvm/prebuilt/$host_prebuilt/bin"; fi
if [ -z "$ndk_root" ]; then
    add_missing "android_ndk" "Android NDK no encontrado." "Instala un NDK desde SDK Manager y define ANDROID_NDK_HOME o pasa --ndk. Se necesita un NDK con prebuilt '$host_prebuilt'."
elif [ ! -d "$ndk_root" ]; then
    add_missing "android_ndk" "NDK configurado no existe: '$ndk_root' (origen: $ndk_source)." "Corrige la ruta o instala un NDK y define ANDROID_NDK_HOME."
elif [ ! -d "$ndk_prebuilt" ]; then
    avail=""
    if [ -d "$ndk_root/toolchains/llvm/prebuilt" ]; then avail="$(ls -1 "$ndk_root/toolchains/llvm/prebuilt" 2>/dev/null | tr '\n' ' ' || true)"; fi
    add_missing "android_ndk_host" "El NDK '$ndk_root' no trae toolchain para el host '$host_prebuilt'." "Instala un NDK con prebuilts $host_prebuilt (ej. NDK 27.x). Prebuilts disponibles: ${avail:-ninguno}."
fi

bt_dir=""
aapt2=""; zipalign=""; apksigner=""; platform_jar=""
if [ -d "$sdk" ]; then
    bt_root="$sdk/build-tools"
    bt_pick="${build_tools_arg:-}"
    if [ -z "$bt_pick" ] && [ -d "$bt_root" ]; then
        bt_pick="$(ls -1 "$bt_root" 2>/dev/null | sort -r | head -n1 || true)"
    fi
    if [ -z "$bt_pick" ]; then
        add_missing "android_build_tools" "Android build-tools no encontrado en '$bt_root'." "Instala 'Android SDK Build-Tools' (ej. 35.0.0) con sdkmanager."
    else
        bt_dir="$bt_root/$bt_pick"
        aapt2="$bt_dir/aapt2"
        zipalign="$bt_dir/zipalign"
        apksigner="$bt_dir/apksigner"
        [ -f "$aapt2" ] || add_missing "aapt2" "Falta aapt2: '$aapt2'." "Instala Android SDK Build-Tools ($bt_pick) completo."
        [ -f "$zipalign" ] || add_missing "zipalign" "Falta zipalign: '$zipalign'." "Instala Android SDK Build-Tools ($bt_pick) completo."
        if [ ! -f "$apksigner" ] && [ ! -f "$apksigner.bat" ]; then
            add_missing "apksigner" "Falta apksigner: '$apksigner'." "Instala Android SDK Build-Tools ($bt_pick) completo."
        fi
    fi

    platform_jar="$sdk/platforms/android-35/android.jar"
    if [ ! -f "$platform_jar" ]; then
        plat_dir="$(ls -1d "$sdk"/platforms/android-*/ 2>/dev/null | sort -r | head -n1 || true)"
        if [ -n "$plat_dir" ] && [ -f "${plat_dir}android.jar" ]; then platform_jar="${plat_dir}android.jar"; fi
    fi
    if [ ! -f "$platform_jar" ]; then
        add_missing "android_platform" "No se encontró android.jar en SDK platforms." "Instala una plataforma Android (ej. 'platforms;android-35') con sdkmanager."
    fi
fi

if ! command -v keytool >/dev/null 2>&1; then
    add_missing "jdk_keytool" "keytool no encontrado (necesario para firmar APK debug)." "Instala JDK 17+ y agrega JAVA_HOME/bin al PATH."
fi
if ! command -v python3 >/dev/null 2>&1; then
    add_missing "python3" "python3 no encontrado (necesario para desempaquetar el .raisave)." "Instala Python 3 y asegúrate de que 'python3' esté en PATH."
fi
if ! command -v cargo >/dev/null 2>&1; then
    add_missing "cargo" "cargo no encontrado." "Instala Rust mediante rustup (https://rustup.rs)."
fi
if ! command -v rustup >/dev/null 2>&1; then
    add_missing "rustup" "rustup no encontrado." "Instala Rust mediante rustup (https://rustup.rs)."
fi

rust_target="aarch64-linux-android"
if command -v rustup >/dev/null 2>&1; then
    if ! rustup target list --installed 2>/dev/null | grep -qx "$rust_target"; then
        add_missing "rust_target_android" "Rust target '$rust_target' no instalado." "Instala con: rustup target add $rust_target"
    fi
fi
if ! command -v cargo-ndk >/dev/null 2>&1; then
    add_missing "cargo_ndk" "cargo-ndk no encontrado." "Instala con: cargo install cargo-ndk --locked"
fi

emit_report() {
    local ok="$1"
    printf '{"ok":%s,"missing":[' "$ok"
    local i
    for i in "${!missing_ids[@]}"; do
        [ "$i" -gt 0 ] && printf ','
        printf '{"id":%s,"message":%s,"install":%s}' "$(json_escape "${missing_ids[$i]}")" "$(json_escape "${missing_messages[$i]}")" "$(json_escape "${missing_installs[$i]}")"
    done
    printf ']}\n'
}

if [ "$check_only" -eq 1 ]; then
    if [ "${#missing_ids[@]}" -eq 0 ]; then
        emit_report true
        exit 0
    fi
    emit_report false
    exit 2
fi

if [ "${#missing_ids[@]}" -gt 0 ]; then
    echo "[preflight] Faltan dependencias para build Android (${#missing_ids[@]}):" >&2
    i=1
    for idx in "${!missing_messages[@]}"; do
        echo "  $i. ${missing_messages[$idx]} ${missing_installs[$idx]}" >&2
        i=$((i+1))
    done
    echo "[build-android-game] Preflight falló: faltan ${#missing_ids[@]} requisito(s)." >&2
    exit 2
fi

echo "[preflight] OK"
echo "  SDK: $sdk"
echo "  NDK: $ndk_root ($ndk_source, host=$host_prebuilt)"
echo "  Build-tools: $bt_dir"
echo "  Platform: $platform_jar"
echo "  keytool: $(command -v keytool)"
echo "  cargo-ndk: $(command -v cargo-ndk)"
echo "  Rust target: $rust_target"

# --- Build path (not check-only) ---
out_full="$(python3 -c 'import os,sys; print(os.path.abspath(sys.argv[1]))' "$out")"
save_path="$(python3 -c 'import os,sys; print(os.path.abspath(sys.argv[1]))' "$save")"
staging="$out_full/staging"
rm -rf "$staging"
mkdir -p "$staging/game"

# Extract RAIS .raisave
python3 - "$save_path" "$staging/game" <<'PY'
import os, struct, sys
save_path, payload_dir = sys.argv[1], sys.argv[2]

def fail(msg):
    print(f"[build-android-game] {msg}", file=sys.stderr); sys.exit(1)

def lz4_decompress(src, expected):
    dst = bytearray(); i = 0
    while i < len(src):
        token = src[i]; i += 1
        lit = token >> 4
        if lit == 15:
            while True:
                if i >= len(src): fail("bloque LZ4 truncado (literales)")
                extra = src[i]; i += 1; lit += extra
                if extra != 255: break
        if i + lit > len(src): fail("bloque LZ4 truncado (literales)")
        dst += src[i:i+lit]; i += lit
        if i >= len(src): break
        if i + 2 > len(src): fail("bloque LZ4 truncado (offset)")
        off = src[i] | (src[i+1] << 8); i += 2
        if off == 0 or off > len(dst): fail(f"bloque LZ4 con offset invalido: {off}")
        match = (token & 15) + 4
        if (token & 15) == 15:
            while True:
                if i >= len(src): fail("bloque LZ4 truncado (match)")
                extra = src[i]; i += 1; match += extra
                if extra != 255: break
        start = len(dst) - off
        for k in range(match): dst.append(dst[start+k])
    if len(dst) != expected: fail(f"bloque LZ4 desempaqueta a {len(dst)} bytes, se esperaban {expected}")
    return bytes(dst)

data = open(save_path,'rb').read()
if len(data) < 8: fail("Save demasiado corto.")
if data[:4] != b'RAIS': fail("Formato de save no soportado para build Android (se espera contenedor RAIS .raisave).")
version = struct.unpack_from('<H', data, 4)[0]
if version != 1: fail(f"Versión de contenedor .raisave no soportada: {version}")
entry_count = struct.unpack_from('<Q', data, 8)[0]
dir_offset = struct.unpack_from('<Q', data, 16)[0]
names_offset = struct.unpack_from('<Q', data, 24)[0]
rec = 64
for idx in range(entry_count):
    base = dir_offset + idx*rec
    name_off = struct.unpack_from('<I', data, base)[0]
    name_len = struct.unpack_from('<H', data, base+4)[0]
    codec = data[base+6]
    raw_size = struct.unpack_from('<Q', data, base+8)[0]
    stored_size = struct.unpack_from('<Q', data, base+16)[0]
    payload_off = struct.unpack_from('<Q', data, base+24)[0]
    name = data[names_offset+name_off:names_offset+name_off+name_len].decode('utf-8').replace('\\','/')
    if not name or '..' in name.split('/') or name.startswith('/'):
        fail(f"Nombre de entrada inseguro en .raisave: {name}")
    stored = data[payload_off:payload_off+stored_size]
    if codec == 1:
        if len(stored) < 4: fail(f"Entrada LZ4 inválida: {name}")
        declared = struct.unpack_from('<I', stored, 0)[0]
        payload = lz4_decompress(stored[4:], declared)
    elif codec == 0:
        payload = stored
    else:
        fail(f"Codec desconocido {codec} en {name}")
    dest = os.path.join(payload_dir, *name.split('/'))
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    open(dest,'wb').write(payload)
PY

# Transcode textures to Android ASTC
cook_bin=""
if [ -n "$texture_cook_bin" ]; then
    cook_bin="$(python3 -c 'import os,sys; print(os.path.abspath(sys.argv[1]))' "$texture_cook_bin")"
    [ -f "$cook_bin" ] || { echo "[build-android-game] texture_cook no encontrado: $cook_bin" >&2; exit 1; }
else
    candidate="$target/release/texture_cook"
    if [ "$no_build" -eq 0 ]; then
        echo "==> compilando texture_cook (release)"
        CARGO_TARGET_DIR="$target" cargo build --manifest-path "$manifest" --release -p rai-engine-core --bin texture_cook
        [ -f "$candidate" ] && cook_bin="$candidate"
    elif [ -f "$candidate" ]; then
        cook_bin="$candidate"
    fi
fi

mapfile -t model_files < <(find "$staging/game" -type f -name '*.raiasset' 2>/dev/null || true)
if [ "${#model_files[@]}" -gt 0 ]; then
    [ -n "$cook_bin" ] || { echo "[build-android-game] Hay ${#model_files[@]} .raiasset pero no hay texture_cook. Compila texture_cook o pasa --texture-cook-bin." >&2; exit 1; }
    for m in "${model_files[@]}"; do
        tmp="$m.tmp"
        "$cook_bin" "$m" "$tmp" --platform android
        mv -f "$tmp" "$m"
        echo "    transcodificado (android/ASTC): $(basename "$m")"
    done
fi
echo "[cook] .raiasset transcodificados: ${#model_files[@]} (todas las variantes/tier presentes en el save)"

# build.json
save_hash="$(python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$save_path")"
built_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
python3 - "$staging/build.json" "$save_hash" "$(basename "$save_path")" "$built_at" <<'PY'
import json,sys
path,save_hash,source_save,built_at=sys.argv[1:5]
obj={"formatVersion":1,"engine":"3D","platform":"android-arm64","executable":"librai_engine_3d.so","payload":"game","sourceSave":source_save,"sourceSaveSha256":save_hash,"textureCompression":{"profile":"platform:android","integration":"texture_cook --platform android (ASTC 6x6)","tiersIncluded":"all-present-in-save"},"builtAt":built_at}
open(path,'w',encoding='utf-8').write(json.dumps(obj,ensure_ascii=False,indent=2))
PY

# Runtime assets
runtime_assets="$staging/assets"
mkdir -p "$runtime_assets"
for name in i18n Models fonts; do
    src="$root/assets/$name"
    if [ -d "$src" ]; then
        rm -rf "$runtime_assets/$name"
        cp -r "$src" "$runtime_assets/$name"
        echo "[assets] incluido: assets/$name"
    else
        echo "[assets] aviso: no existe assets/$name (se omite)"
    fi
done

# Build native .so
jni_libs="$staging/jniLibs"
mkdir -p "$jni_libs/arm64-v8a"
export CARGO_TARGET_DIR="$target"
export ANDROID_NDK_HOME="$ndk_root"
export ANDROID_NDK_ROOT="$ndk_root"
echo "==> compilando lib nativa Android (arm64-v8a, release)"
cargo ndk -t arm64-v8a --platform 28 -o "$jni_libs" build --manifest-path "$manifest" -p rai-engine-3d --lib --release
built_so="$target/aarch64-linux-android/release/librai_engine_3d.so"
jni_so="$jni_libs/arm64-v8a/librai_engine_3d.so"
if [ -f "$built_so" ]; then cp -f "$built_so" "$jni_so"; fi
[ -f "$jni_so" ] || { echo "[build-android-game] No se encontró librai_engine_3d.so compilada." >&2; exit 1; }

# Assemble APK
apk_dir="$out_full/apk"
rm -rf "$apk_dir"
mkdir -p "$apk_dir"
manifest_xml="$apk_dir/AndroidManifest.xml"
cat > "$manifest_xml" <<'XML'
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="com.rai_engine.game"
    android:versionCode="1"
    android:versionName="1.0">
    <uses-sdk android:minSdkVersion="28" android:targetSdkVersion="35" />
    <uses-feature android:glEsVersion="0x00030000" android:required="true" />
    <uses-permission android:name="android.permission.VIBRATE" />
    <application android:label="RAI-ENGINE Game" android:hasCode="false" android:debuggable="true">
        <activity android:name="android.app.NativeActivity"
            android:label="RAI-ENGINE Game"
            android:configChanges="orientation|keyboardHidden|screenSize|screenLayout|uiMode|density"
            android:exported="true"
            android:launchMode="singleTask"
            android:theme="@android:style/Theme.NoTitleBar.Fullscreen">
            <meta-data android:name="android.app.lib_name" android:value="rai_engine_3d" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
XML

apk_assets_dir="$apk_dir/assets"
mkdir -p "$apk_assets_dir"
cp -f "$staging/build.json" "$apk_assets_dir/build.json"
cp -r "$staging/game" "$apk_assets_dir/game"
if [ -d "$runtime_assets" ]; then cp -r "$runtime_assets" "$apk_assets_dir/assets"; fi

unaligned="$apk_dir/app-unaligned.apk"
unsigned="$apk_dir/app-unsigned.apk"
apk_out="$out_full/rai-game-debug.apk"

echo "==> empaquetando APK"
"$aapt2" link -o "$unaligned" --manifest "$manifest_xml" -I "$platform_jar" -A "$apk_assets_dir"

# Inject .so into APK (zip)
python3 - "$unaligned" "$jni_so" <<'PY'
import sys, zipfile
apk, so = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(apk,'a',compression=zipfile.ZIP_DEFLATED) as z:
    name = 'lib/arm64-v8a/librai_engine_3d.so'
    # remove existing if any
    try:
        z.getinfo(name)
        # python stdlib can't delete; rebuild
        raise SystemExit
    except KeyError:
        z.write(so, name)
PY
# fallback rebuild if needed
python3 - "$unaligned" "$jni_so" <<'PY'
import sys, zipfile, os, tempfile, shutil
apk, so = sys.argv[1], sys.argv[2]
name = 'lib/arm64-v8a/librai_engine_3d.so'
with zipfile.ZipFile(apk,'r') as z:
    names = z.namelist()
if name in names:
    tmp = apk + '.tmp'
    with zipfile.ZipFile(apk,'r') as zin, zipfile.ZipFile(tmp,'w',compression=zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            if item.filename == name: continue
            zout.writestr(item, zin.read(item.filename))
        zout.write(so, name)
    shutil.move(tmp, apk)
else:
    # already added by previous step; nothing
    pass
PY

echo "==> zipalign"
"$zipalign" -f -p 4 "$unaligned" "$unsigned"

debug_ks="$HOME/.android/debug.keystore"
if [ ! -f "$debug_ks" ]; then
    mkdir -p "$(dirname "$debug_ks")"
    echo "==> generando debug keystore"
    keytool -genkeypair -v -keystore "$debug_ks" -storepass android -alias androiddebugkey -keypass android -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
fi

echo "==> firmando APK (debug)"
apksigner_cmd="$apksigner"
[ -f "$apksigner_cmd" ] || apksigner_cmd="$apksigner.bat"
"$apksigner_cmd" sign --ks "$debug_ks" --ks-pass pass:android --key-pass pass:android --out "$apk_out" "$unsigned"

size_mb="$(python3 -c 'import os,sys; print(round(os.path.getsize(sys.argv[1])/1048576,2))' "$apk_out")"
echo ""
echo "APK generado: $apk_out (${size_mb} MB)"
echo "Instalar: adb install -r \"$apk_out\""
