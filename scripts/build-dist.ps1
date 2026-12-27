param(
    [string]$Version = "",
    [switch]$SkipPack,
    # Velopack channel: stable (win) or beta (win-beta). See docs/RELEASE.md.
    [string]$Channel = "stable",
    # Ship the CC0 figure textures inside the package (adds about 560 MiB).
    [switch]$IncludeTextures
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root "Cargo.toml"
$target = Join-Path $root "target-release"
$dist = Join-Path $root "dist"
$releases = Join-Path $root "Releases"

if (-not $Version) {
    $match = Select-String -Path $manifest -Pattern '^version = "(.+)"' | Select-Object -First 1
    if (-not $match) { throw "No se pudo leer la version del workspace en $manifest" }
    $Version = $match.Matches[0].Groups[1].Value
}

if ($Channel -notin @("stable", "beta")) { throw "Canal no valido: $Channel (usa stable o beta)" }
$veloChannel = if ($Channel -eq "beta") { "win-beta" } else { "win" }

$env:CARGO_TARGET_DIR = $target

# rustc can crash (STATUS_ACCESS_VIOLATION) with release opt-level=3 on this
# workspace. Fall back to opt-level=2: clean the release profile once and
# rebuild every target with opt-level=2.
$releaseOptLevel = 3
function Invoke-ReleaseBuild([string[]]$CargoArgs) {
    if ($releaseOptLevel -eq 3) {
        & cargo @CargoArgs
        if ($LASTEXITCODE -eq 0) { return }

        Write-Warning "[build-dist] fallo en release opt-level=3. Limpiando release y reintentando con opt-level=2..."
        & cargo clean --manifest-path $manifest --release
        $script:releaseOptLevel = 2
    }

    $env:CARGO_PROFILE_RELEASE_OPT_LEVEL = "2"
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) { throw "[build-dist] cargo build fallo con opt-level=2" }
}

Write-Host "==> cargo build rai_engine_editor (release)"
Invoke-ReleaseBuild @(
    "build", "--manifest-path", $manifest, "--release", "-p", "rai-editor",
    "--bin", "rai_engine_editor"
)

Write-Host "==> cargo build rai_engine_launcher (release)"
Invoke-ReleaseBuild @(
    "build", "--manifest-path", $manifest, "--release", "-p", "rai-launcher",
    "--bin", "rai_engine_launcher"
)

Write-Host "==> cargo build rai_engine_mcp (release)"
Invoke-ReleaseBuild @(
    "build", "--manifest-path", $manifest, "--release", "-p", "rai-engine-mcp",
    "--bin", "rai_engine_mcp"
)

if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $dist "assets") -Force | Out-Null

$releaseDir = Join-Path $target "release"
Copy-Item (Join-Path $releaseDir "rai_engine_launcher.exe") $dist
Copy-Item (Join-Path $releaseDir "rai_engine_editor.exe") $dist
# MCP bridge (stdio <-> editor loopback HTTP) shipped next to the editor.
Copy-Item (Join-Path $releaseDir "rai_engine_mcp.exe") $dist
Copy-Item (Join-Path $root "assets\Models") (Join-Path $dist "Models") -Recurse
Copy-Item (Join-Path $root "assets\Brick_Wall_BaseColor.jpg") (Join-Path $dist "assets")
Copy-Item (Join-Path $root "assets\FootBall_BaseColor.jpg") (Join-Path $dist "assets")

if ($IncludeTextures) {
    & node (Join-Path $root "scripts\fetch-textures.mjs") (Join-Path $dist "texture-library")
    if ($LASTEXITCODE -ne 0) { throw "[build-dist] no se pudieron descargar las texturas" }
}

# The assistant docs ship next to the editor exe: the packaged editor reads
# docs/ai from its own directory (see docs_ai_source in plugin_runtime.rs).
# The MCP bridge (rai_engine_mcp.exe) is also bundled next to the editor.
Copy-Item (Join-Path $root "docs\ai") (Join-Path $dist "docs\ai") -Recurse

# Bundle OpenCode inside the package, next to rai_engine_editor.exe, so a
# fresh install needs no download or install step. The ZIP is fetched at
# packaging time and cached under target-release (git-ignored, never commit
# the binary). No size pin: upstream publishes new versions unannounced at
# the versionless "latest" URL, so integrity is validated by ZIP STRUCTURE
# (a readable ZIP containing opencode.exe at its root) instead of an exact
# byte count. Packaging still fails hard when no valid exe can be bundled.
# The shipped opencode.sha256 sidecar records the bundled hashes; the
# launcher re-checks upstream at every open and updates the exe in place,
# so a later Velopack package carrying an older bundled exe is corrected
# on the next launch (accepted behavior).
$opencodeUrl = "https://opencode.ai/update/api/latest/cli/opencode/opencode-windows-x64.zip"
$opencodeCache = Join-Path $target "opencode-cache"
$opencodeZip = Join-Path $opencodeCache "opencode-windows-x64.zip"
function Test-OpenCodeZip([string]$Path) {
    if (-not (Test-Path $Path)) { return $false }
    try {
        Add-Type -AssemblyName System.IO.Compression.FileSystem -ErrorAction SilentlyContinue | Out-Null
        $archive = [System.IO.Compression.ZipFile]::OpenRead($Path)
        try {
            return [bool]($archive.Entries | Where-Object { $_.FullName -eq "opencode.exe" })
        } finally {
            $archive.Dispose()
        }
    } catch {
        return $false
    }
}
if (-not (Test-OpenCodeZip $opencodeZip)) {
    New-Item -ItemType Directory -Path $opencodeCache -Force | Out-Null
    Write-Host "==> downloading bundled OpenCode ($opencodeUrl)"
    $previousProgressPreference = $ProgressPreference
    $ProgressPreference = "SilentlyContinue"
    Invoke-WebRequest -Uri $opencodeUrl -OutFile $opencodeZip
    $ProgressPreference = $previousProgressPreference
    if (-not (Test-OpenCodeZip $opencodeZip)) {
        throw "bundled OpenCode ZIP is invalid or does not contain opencode.exe at its root: $opencodeZip"
    }
}
$opencodeExtract = Join-Path $opencodeCache "extracted"
if (Test-Path $opencodeExtract) { Remove-Item $opencodeExtract -Recurse -Force }
Expand-Archive -Path $opencodeZip -DestinationPath $opencodeExtract -Force
Copy-Item (Join-Path $opencodeExtract "opencode.exe") (Join-Path $dist "opencode.exe")
if (-not (Test-Path (Join-Path $dist "opencode.exe"))) {
    throw "bundled OpenCode extraction did not produce opencode.exe"
}
$opencodeExeHash = (Get-FileHash (Join-Path $dist "opencode.exe") -Algorithm SHA256).Hash.ToLowerInvariant()
$opencodeZipHash = (Get-FileHash $opencodeZip -Algorithm SHA256).Hash.ToLowerInvariant()
@(
    "exe_sha256=$opencodeExeHash",
    "zip_sha256=$opencodeZipHash",
    "zip_size=$((Get-Item $opencodeZip).Length)"
) | Set-Content -Path (Join-Path $dist "opencode.sha256") -Encoding utf8

Write-Host "==> dist listo en $dist (version $Version)"

if ($SkipPack) {
    Write-Host "==> empaquetado omitido (-SkipPack)"
    exit 0
}

$vpk = Get-Command vpk -ErrorAction SilentlyContinue
if (-not $vpk) {
    throw "vpk no esta en PATH. Instala el SDK de .NET 8 y ejecuta: dotnet tool install -g vpk --version 1.2.161"
}

Write-Host "==> vpk pack"
vpk pack `
    --packId RAI-ENGINE `
    --packVersion $Version `
    --packDir $dist `
    --mainExe rai_engine_launcher.exe `
    --channel $veloChannel `
    --packTitle "RAI-ENGINE" `
    --packAuthors "Kevin Martinez" `
    --outputDir $releases
if ($LASTEXITCODE -ne 0) { throw "vpk pack fallo" }

Write-Host "==> paquetes Velopack en $releases"
