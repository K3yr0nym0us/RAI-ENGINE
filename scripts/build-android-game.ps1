<# 
  Build a debug-signed Android APK for a RAI-ENGINE 3D game project.
  Usage:
    pwsh scripts/build-android-game.ps1 -Save <project.raisave> -Out <dir>
      [-TextureCookBin <path>] [-NoBuild]
      [-AndroidSdk <path>] [-Ndk <path>] [-BuildTools <ver>]

  Requirements (Windows host):
    - Rust target: aarch64-linux-android
    - cargo-ndk (cargo install cargo-ndk --locked)
    - Android SDK (build-tools + platform), NDK with host prebuilt
    - JDK (keytool) for debug signing

  Output: <Out>/rai-game-debug.apk (debug-signed)
#>
param(
    [string]$Save = "",
    [string]$Out = "",
    [string]$TextureCookBin = "",
    [switch]$NoBuild,
    [string]$AndroidSdk = "",
    [string]$Ndk = "",
    [string]$BuildTools = "",
    [switch]$CheckOnly
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root "Cargo.toml"
$target = Join-Path $root "target-release"

function Fail([string]$Message) { throw "[build-android-game] $Message" }
function WarnLine([string]$Message) { Write-Host "[preflight] $Message" }

if (-not $CheckOnly) {
    if (-not $Save) { Fail "Uso: build-android-game.ps1 -Save <ruta.raisave> [-Out <carpeta>] [-CheckOnly]" }
    $SavePath = [IO.Path]::GetFullPath($Save)
    if (-not (Test-Path $SavePath -PathType Leaf)) { Fail "No se encontró el save: $SavePath" }
}
if (-not $Out) { $Out = Join-Path $root "game-build-android" }
$OutFull = [IO.Path]::GetFullPath($Out)

$hostPrebuilt = if ($IsWindows -or $env:OS -eq 'Windows_NT') { 'windows-x86_64' } elseif ($IsLinux) { 'linux-x86_64' } else { 'windows-x86_64' }

$sdk = if ($AndroidSdk) { $AndroidSdk } elseif ($env:ANDROID_HOME) { $env:ANDROID_HOME } elseif ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }

function Pick-Ndk([string]$SdkPath) {
    $ndkDir = Join-Path $SdkPath "ndk"
    if (-not (Test-Path $ndkDir)) { return $null }
    $candidates = @(Get-ChildItem $ndkDir -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending)
    foreach ($c in $candidates) {
        $pre = Join-Path $c.FullName ("toolchains/llvm/prebuilt/" + $hostPrebuilt + "/bin")
        if (Test-Path $pre) { return $c.FullName }
    }
    return $null
}

$ndkRoot = ""
$ndkSource = ""
if ($Ndk) { $ndkRoot = $Ndk; $ndkSource = '-Ndk' }
elseif ($env:ANDROID_NDK_HOME) { $ndkRoot = $env:ANDROID_NDK_HOME; $ndkSource = 'ANDROID_NDK_HOME' }
elseif ($env:ANDROID_NDK_ROOT) { $ndkRoot = $env:ANDROID_NDK_ROOT; $ndkSource = 'ANDROID_NDK_ROOT' }
elseif ($env:NDK_HOME) { $ndkRoot = $env:NDK_HOME; $ndkSource = 'NDK_HOME' }
else {
    $picked = Pick-Ndk $sdk
    if ($picked) { $ndkRoot = $picked; $ndkSource = 'auto (SDK ndk/* con prebuilt del host)' }
    else {
        $ndkDir = Join-Path $sdk "ndk"
        $newest = Get-ChildItem $ndkDir -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | Select-Object -First 1
        if ($newest) { $ndkRoot = $newest.FullName; $ndkSource = 'auto (último, pero sin validar)' }
    }
}

# --- Preflight: collect ALL missing items before compiling ---
$missing = @()
function Add-Missing([string]$Id, [string]$Message, [string]$Install) {
    $script:missing += [pscustomobject]@{ id = $Id; message = $Message; install = $Install }
}
if (-not (Test-Path $sdk)) {
    Add-Missing "android_sdk" "Android SDK no encontrado en '$sdk'." "Instala Android Studio / command-line tools y define ANDROID_HOME o pasa -AndroidSdk. (SDK esperado por defecto: %LOCALAPPDATA%\Android\Sdk)"
}

$ndkPrebuilt = if ($ndkRoot) { Join-Path $ndkRoot ("toolchains/llvm/prebuilt/" + $hostPrebuilt + "/bin") } else { "" }
if (-not $ndkRoot) {
    Add-Missing "android_ndk" "Android NDK no encontrado." "Instala un NDK desde SDK Manager y define ANDROID_NDK_HOME o pasa -Ndk. Se necesita un NDK con prebuilt '$hostPrebuilt'."
} elseif (-not (Test-Path $ndkRoot)) {
    Add-Missing "android_ndk" "NDK configurado no existe: '$ndkRoot' (origen: $ndkSource)." "Corrige la ruta o instala un NDK y define ANDROID_NDK_HOME."
} elseif (-not (Test-Path $ndkPrebuilt)) {
    $available = @()
    $preRoot = Join-Path $ndkRoot "toolchains/llvm/prebuilt"
    if (Test-Path $preRoot) { $available = @(Get-ChildItem $preRoot -Directory -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name) }
    $hint = if ($available.Count -gt 0) { "Prebuilts disponibles: $($available -join ', ')." } else { "No se encontraron prebuilts." }
    Add-Missing "android_ndk_host" "El NDK '$ndkRoot' no trae toolchain para el host actual '$hostPrebuilt'. $hint" "Instala un NDK con prebuilts $hostPrebuilt (ej. NDK 27.x) o define ANDROID_NDK_HOME a uno compatible."
}

$btDir = ""
$aapt2 = ""; $zipalign = ""; $apksigner = ""
if (Test-Path $sdk) {
    $btRoot = Join-Path $sdk "build-tools"
    $btPick = $null
    if ($BuildTools) { $btPick = $BuildTools }
    else {
        $cand = Get-ChildItem $btRoot -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | Select-Object -First 1
        if ($cand) { $btPick = $cand.Name }
    }
    if (-not $btPick) {
        Add-Missing "android_build_tools" "Android build-tools no encontrado en '$btRoot'." "Instala 'Android SDK Build-Tools' desde SDK Manager (ej. 35.0.0)."
    } else {
        $btDir = Join-Path $btRoot $btPick
        $aapt2 = Join-Path $btDir "aapt2.exe"
        $zipalign = Join-Path $btDir "zipalign.exe"
        $apksigner = Join-Path $btDir "apksigner.bat"
        if (-not (Test-Path $aapt2)) { Add-Missing "aapt2" "Falta aapt2: '$aapt2'." "Instala Android SDK Build-Tools ($btPick) completo." }
        if (-not (Test-Path $zipalign)) { Add-Missing "zipalign" "Falta zipalign: '$zipalign'." "Instala Android SDK Build-Tools ($btPick) completo." }
        if (-not (Test-Path $apksigner)) { Add-Missing "apksigner" "Falta apksigner/apksigner.bat: '$apksigner'." "Instala Android SDK Build-Tools ($btPick) completo." }
    }

    $platformJar = Join-Path $sdk "platforms\android-35\android.jar"
    if (-not (Test-Path $platformJar)) {
        $plat = Get-ChildItem (Join-Path $sdk "platforms") -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | Select-Object -First 1
        if ($plat) { $platformJar = Join-Path $plat.FullName "android.jar" }
    }
    if (-not (Test-Path $platformJar)) {
        Add-Missing "android_platform" "No se encontró android.jar en SDK platforms." "Instala una plataforma Android (ej. 'platforms;android-35') con sdkmanager."
    }
} else {
    $platformJar = ""
}

$keytool = Get-Command keytool -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
if (-not $keytool) { Add-Missing "jdk_keytool" "keytool no encontrado (necesario para firmar APK debug)." "Instala JDK 17+ y agrega JAVA_HOME/bin al PATH." }

$rustTarget = "aarch64-linux-android"
$installedTargets = @(& rustup target list --installed 2>$null)
if (-not ($installedTargets | Select-String -SimpleMatch $rustTarget)) {
    Add-Missing "rust_target_android" "Rust target '$rustTarget' no instalado." "Instala con: rustup target add $rustTarget"
}
$cargoNdk = Get-Command cargo-ndk -ErrorAction SilentlyContinue
if (-not $cargoNdk) { Add-Missing "cargo_ndk" "cargo-ndk no encontrado." "Instala con: cargo install cargo-ndk --locked" }

function Emit-PreflightReport([bool]$Ok) {
    $report = [ordered]@{
        ok      = $Ok
        missing = @($missing | ForEach-Object {
            [ordered]@{ id = $_.id; message = $_.message; install = $_.install }
        })
    }
    $json = $report | ConvertTo-Json -Depth 5 -Compress
    [Console]::Out.WriteLine($json)
}

if ($CheckOnly) {
    $ok = $missing.Count -eq 0
    Emit-PreflightReport $ok
    if ($ok) { exit 0 } else { exit 2 }
}

if ($missing.Count -gt 0) {
    Write-Host "[preflight] Faltan dependencias para build Android ($($missing.Count)):"
    $i = 1
    foreach ($m in $missing) { Write-Host ("  {0}. {1} {2}" -f $i, $m.message, $m.install); $i++ }
    throw "[build-android-game] Preflight falló: faltan $($missing.Count) requisito(s). Revisa la lista anterior."
}

Write-Host "[preflight] OK"
Write-Host "  SDK: $sdk"
Write-Host "  NDK: $ndkRoot ($ndkSource, host=$hostPrebuilt)"
Write-Host "  Build-tools: $btDir"
Write-Host "  Platform: $platformJar"
Write-Host "  keytool: $keytool"
Write-Host "  cargo-ndk: $($cargoNdk.Source)"
Write-Host "  Rust target: $rustTarget"

# --- Cook game payload ---
$staging = Join-Path $OutFull "staging"
if (Test-Path $staging) { Remove-Item $staging -Recurse -Force }
New-Item -ItemType Directory -Path $staging -Force | Out-Null
$payloadDir = Join-Path $staging "game"
New-Item -ItemType Directory -Path $payloadDir -Force | Out-Null

# Extract RAIS .raisave
$saveBytes = [IO.File]::ReadAllBytes($SavePath)
if ($saveBytes.Length -lt 8) { Fail "Save demasiado corto." }
if (-not ($saveBytes[0] -eq 0x52 -and $saveBytes[1] -eq 0x41 -and $saveBytes[2] -eq 0x49 -and $saveBytes[3] -eq 0x53)) {
    Fail "Formato de save no soportado para build Android (se espera contenedor RAIS .raisave)."
}
function Read-U16LE([byte[]]$b,[int]$o){ [BitConverter]::ToUInt16($b,$o) }
function Read-U32LE([byte[]]$b,[int]$o){ [BitConverter]::ToUInt32($b,$o) }
function Read-U64LE([byte[]]$b,[int]$o){ [BitConverter]::ToUInt64($b,$o) }
$version = Read-U16LE $saveBytes 4
if ($version -ne 1) { Fail "Versión de contenedor .raisave no soportada: $version" }
$entryCount = [int](Read-U64LE $saveBytes 8)
$dirOffset = [int](Read-U64LE $saveBytes 16)
$namesOffset = [int](Read-U64LE $saveBytes 24)
$recSize = 64
for ($i=0; $i -lt $entryCount; $i++) {
    $base = $dirOffset + ($i * $recSize)
    $nameOff = [int](Read-U32LE $saveBytes $base)
    $nameLen = [int](Read-U16LE $saveBytes ($base+4))
    $codec = $saveBytes[$base+6]
    $rawSize = [int](Read-U64LE $saveBytes ($base+8))
    $storedSize = [int](Read-U64LE $saveBytes ($base+16))
    $payloadOff = [int](Read-U64LE $saveBytes ($base+24))
    $name = [Text.Encoding]::UTF8.GetString($saveBytes, $namesOffset + $nameOff, $nameLen)
    $name = $name.Replace('\','/')
    if ([string]::IsNullOrWhiteSpace($name) -or $name.Contains('..') -or $name.StartsWith('/')) { Fail "Nombre de entrada inseguro en .raisave: $name" }
    $stored = New-Object byte[] $storedSize
    [Array]::Copy($saveBytes, $payloadOff, $stored, 0, $storedSize)
    $data = $stored
    if ($codec -eq 1) {
        if ($storedSize -lt 4) { Fail "Entrada LZ4 inválida: $name" }
        $declared = [int](Read-U32LE $stored 0)
        $src = New-Object byte[] ($storedSize - 4)
        [Array]::Copy($stored, 4, $src, 0, $src.Length)
        $outBuf = New-Object byte[] $declared
        $ip=0; $op=0
        while ($ip -lt $src.Length) {
            $token = [int]$src[$ip]; $ip++
            $lit = ($token -shr 4) -band 0xF
            if ($lit -eq 15) { do { if($ip -ge $src.Length){break}; $b=[int]$src[$ip]; $ip++; $lit+=$b } while ($b -eq 255) }
            if ($lit -gt 0) { [Array]::Copy($src,$ip,$outBuf,$op,$lit); $ip+=$lit; $op+=$lit }
            if ($ip -ge $src.Length) { break }
            $off = [int]$src[$ip] + ([int]$src[$ip+1] -shl 8); $ip+=2
            if ($off -le 0) { Fail "LZ4 offset inválido en $name" }
            $m = ($token -band 0xF) + 4
            if (($token -band 0xF) -eq 15) { do { if($ip -ge $src.Length){break}; $b=[int]$src[$ip]; $ip++; $m+=$b } while ($b -eq 255) }
            for($k=0; $k -lt $m -and $op -lt $outBuf.Length; $k++){ $outBuf[$op] = $outBuf[$op-$off]; $op++ }
        }
        $data = $outBuf
    } elseif ($codec -ne 0) { Fail "Codec desconocido $codec en $name" }
    $dest = Join-Path $payloadDir ($name.Replace('/', [IO.Path]::DirectorySeparatorChar))
    $parent = Split-Path -Parent $dest
    if ($parent) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    [IO.File]::WriteAllBytes($dest, $data)
}

# --- Transcode textures to Android ASTC (all .raiasset tiers present) ---
$cookBin = ""
if ($TextureCookBin) {
    $cookBin = [IO.Path]::GetFullPath($TextureCookBin)
    if (-not (Test-Path $cookBin -PathType Leaf)) { Fail "texture_cook no encontrado: $cookBin" }
} else {
    $candidate = Join-Path $target "release\texture_cook.exe"
    if (-not $NoBuild) {
        Write-Host "==> compilando texture_cook (release)"
        $env:CARGO_TARGET_DIR = $target
        & cargo build --manifest-path $manifest --release -p rai-engine-core --bin texture_cook
        if ($LASTEXITCODE -ne 0) { Fail "No se pudo compilar texture_cook" }
        if (Test-Path $candidate -PathType Leaf) { $cookBin = $candidate }
    } elseif (Test-Path $candidate -PathType Leaf) {
        $cookBin = $candidate
    }
}
$modelFiles = @(Get-ChildItem $payloadDir -Recurse -File -Filter "*.raiasset" -ErrorAction SilentlyContinue)
if ($modelFiles.Count -gt 0) {
    if (-not $cookBin) { Fail "Hay $($modelFiles.Count) .raiasset pero no hay texture_cook. Compila texture_cook o pasa -TextureCookBin." }
    foreach ($m in $modelFiles) {
        $tmp = "$($m.FullName).tmp"
        & $cookBin $m.FullName $tmp --platform android
        if ($LASTEXITCODE -ne 0) { Fail "texture_cook falló para $($m.Name)" }
        Move-Item $tmp $m.FullName -Force
        Write-Host "    transcodificado (android/ASTC): $($m.Name)"
    }
}
Write-Host "[cook] .raiasset transcodificados: $($modelFiles.Count) (todas las variantes/tier presentes en el save)"

# --- build.json ---
$saveHash = (Get-FileHash $SavePath -Algorithm SHA256).Hash.ToLowerInvariant()
$buildJson = [ordered]@{
    formatVersion = 1
    engine = "3D"
    platform = "android-arm64"
    executable = "librai_engine_3d.so"
    payload = "game"
    sourceSave = [IO.Path]::GetFileName($SavePath)
    sourceSaveSha256 = $saveHash
    textureCompression = [ordered]@{ profile = "platform:android"; integration = "texture_cook --platform android (ASTC 6x6)"; tiersIncluded = "all-present-in-save" }
    builtAt = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
} | ConvertTo-Json -Depth 5
$buildJsonPath = Join-Path $staging "build.json"
Set-Content -Path $buildJsonPath -Value $buildJson -Encoding utf8

# --- Copy runtime assets that engine may load from disk (fonts/i18n/bundled models) ---
$runtimeAssets = Join-Path $staging "assets"
New-Item -ItemType Directory -Path $runtimeAssets -Force | Out-Null
foreach ($name in @('i18n','Models','fonts')) {
    $src = Join-Path $root ("assets\" + $name)
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $runtimeAssets $name) -Recurse -Force
        Write-Host "[assets] incluido: assets/$name"
    } else {
        Write-Host "[assets] aviso: no existe assets/$name (se omite)"
    }
}

# --- Build native .so ---
$jniLibs = Join-Path $staging "jniLibs"
New-Item -ItemType Directory -Path $jniLibs -Force | Out-Null
$env:CARGO_TARGET_DIR = $target
$env:ANDROID_NDK_HOME = $ndkRoot
$env:ANDROID_NDK_ROOT = $ndkRoot
Write-Host "==> compilando lib nativa Android (arm64-v8a, release)"
& cargo ndk -t arm64-v8a --platform 28 -o $jniLibs build --manifest-path $manifest -p rai-engine-3d --lib --release
if ($LASTEXITCODE -ne 0) { Fail "Compilación Android falló (cargo ndk). Revisa NDK/target." }
$builtSo = Join-Path $target "aarch64-linux-android\release\librai_engine_3d.so"
$jniSo = Join-Path $jniLibs "arm64-v8a\librai_engine_3d.so"
if (Test-Path $builtSo) {
    New-Item -ItemType Directory -Path (Split-Path -Parent $jniSo) -Force | Out-Null
    Copy-Item $builtSo $jniSo -Force
}
if (-not (Test-Path $jniSo)) { Fail "No se encontró librai_engine_3d.so compilada." }

# --- Assemble APK ---
$apkDir = Join-Path $OutFull "apk"
if (Test-Path $apkDir) { Remove-Item $apkDir -Recurse -Force }
New-Item -ItemType Directory -Path $apkDir -Force | Out-Null
$manifestXml = Join-Path $apkDir "AndroidManifest.xml"
$xml = @"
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
"@
Set-Content -Path $manifestXml -Value $xml -Encoding utf8

$apkAssetsDir = Join-Path $apkDir "assets"
New-Item -ItemType Directory -Path $apkAssetsDir -Force | Out-Null
Copy-Item $buildJsonPath (Join-Path $apkAssetsDir "build.json") -Force
Copy-Item $payloadDir (Join-Path $apkAssetsDir "game") -Recurse -Force
if (Test-Path $runtimeAssets) {
    Copy-Item $runtimeAssets (Join-Path $apkAssetsDir "assets") -Recurse -Force
}

$unaligned = Join-Path $apkDir "app-unaligned.apk"
$unsigned = Join-Path $apkDir "app-unsigned.apk"
$apkOut = Join-Path $OutFull "rai-game-debug.apk"

Write-Host "==> empaquetando APK"
& $aapt2 link -o $unaligned --manifest $manifestXml -I $platformJar -A $apkAssetsDir
if ($LASTEXITCODE -ne 0) { Fail "aapt2 link falló" }

Add-Type -AssemblyName System.IO.Compression -ErrorAction SilentlyContinue | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem -ErrorAction SilentlyContinue | Out-Null
$zip = [System.IO.Compression.ZipFile]::Open($unaligned, [System.IO.Compression.ZipArchiveMode]::Update)
try {
    $entryName = "lib/arm64-v8a/librai_engine_3d.so"
    $existing = $zip.GetEntry($entryName)
    if ($existing) { $existing.Delete() }
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $jniSo, $entryName) | Out-Null
} finally { $zip.Dispose() }

Write-Host "==> zipalign"
& $zipalign -f -p 4 $unaligned $unsigned
if ($LASTEXITCODE -ne 0) { Fail "zipalign falló" }

$debugKs = Join-Path $env:USERPROFILE ".android\debug.keystore"
if (-not (Test-Path $debugKs)) {
    $ksDir = Split-Path -Parent $debugKs
    New-Item -ItemType Directory -Path $ksDir -Force | Out-Null
    Write-Host "==> generando debug keystore"
    & $keytool -genkeypair -v -keystore $debugKs -storepass android -alias androiddebugkey -keypass android -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
    if ($LASTEXITCODE -ne 0) { Fail "No se pudo generar debug keystore" }
}

Write-Host "==> firmando APK (debug)"
& $apksigner sign --ks $debugKs --ks-pass pass:android --key-pass pass:android --out $apkOut $unsigned
if ($LASTEXITCODE -ne 0) { Fail "apksigner falló" }

$sizeMb = [Math]::Round((Get-Item $apkOut).Length / 1MB, 2)
Write-Host ""
Write-Host "APK generado: $apkOut ($sizeMb MB)"
Write-Host "Instalar: adb install -r ""$apkOut"""

