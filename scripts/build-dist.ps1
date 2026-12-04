param(
    [string]$Version = "",
    [switch]$SkipPack
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root "src\main\Cargo.toml"
$target = Join-Path $root "src\main\target-release"
$dist = Join-Path $root "dist"
$releases = Join-Path $root "Releases"

if (-not $Version) {
    $match = Select-String -Path $manifest -Pattern '^version = "(.+)"' | Select-Object -First 1
    if (-not $match) { throw "No se pudo leer la version del workspace en $manifest" }
    $Version = $match.Matches[0].Groups[1].Value
}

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

Write-Host "==> cargo build rer_engine_editor (release)"
Invoke-ReleaseBuild @(
    "build", "--manifest-path", $manifest, "--release", "-p", "rer-engine",
    "--bin", "rer_engine_editor", "--no-default-features", "--features", "editor"
)

Write-Host "==> cargo build rer_engine_launcher (release)"
Invoke-ReleaseBuild @(
    "build", "--manifest-path", $manifest, "--release", "-p", "rer-launcher",
    "--bin", "rer_engine_launcher"
)

if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $dist "assets") -Force | Out-Null

$releaseDir = Join-Path $target "release"
Copy-Item (Join-Path $releaseDir "rer_engine_launcher.exe") $dist
Copy-Item (Join-Path $releaseDir "rer_engine_editor.exe") $dist
Copy-Item (Join-Path $root "src\main\Models") (Join-Path $dist "Models") -Recurse
Copy-Item (Join-Path $root "src\main\assets\Brick_Wall_BaseColor.jpg") (Join-Path $dist "assets")
Copy-Item (Join-Path $root "src\main\assets\FootBall_BaseColor.jpg") (Join-Path $dist "assets")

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
    --packId RER-ENGINE `
    --packVersion $Version `
    --packDir $dist `
    --mainExe rer_engine_launcher.exe `
    --channel win `
    --packTitle "RER-ENGINE" `
    --packAuthors "Kevin Martinez" `
    --outputDir $releases
if ($LASTEXITCODE -ne 0) { throw "vpk pack fallo" }

Write-Host "==> paquetes Velopack en $releases"
