param(
    [string]$Version = "",
    [switch]$SkipPack,
    # Velopack channel: stable (win) or beta (win-beta). See docs/RELEASE.md.
    [string]$Channel = "stable"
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

# Built-in CC0 textures and their licence, read from next to the executables.
Copy-Item (Join-Path $root "assets\texture-library") (Join-Path $dist "texture-library") -Recurse

# The assistant docs ship next to the editor exe: the packaged editor reads
# docs/ai from its own directory (see docs_ai_source in plugin_runtime.rs).
# The MCP bridge (rai_engine_mcp.exe) is also bundled next to the editor.
Copy-Item (Join-Path $root "docs\ai") (Join-Path $dist "docs\ai") -Recurse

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
    --icon (Join-Path $root "assets\RAI-ENGINE.ico") `
    --outputDir $releases
if ($LASTEXITCODE -ne 0) { throw "vpk pack fallo" }

Write-Host "==> paquetes Velopack en $releases"
