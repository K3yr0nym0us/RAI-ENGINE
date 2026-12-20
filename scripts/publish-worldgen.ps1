# Publicación del artefacto del plugin world-gen (Windows).
#
# Construye `rai_worldgen.dll` en release, lo empaqueta en un ZIP con el nombre
# que espera el catálogo del editor y calcula el SHA-256 para pegarlo en
# `pluginCatalog.ts`.
#
# Uso:
#   powershell -File scripts\publish-worldgen.ps1 [-Version "1.0.0"]
#
# Después: subir el ZIP a un release de GitHub (tag `worldgen-v<Version>`) y
# copiar el SHA-256 al campo `artifact.sha256` del catálogo.

param(
    [string]$Version = "2.0.0",
    [switch]$IncludeTerrain
)

$ErrorActionPreference = "Stop"

$engineDir = Join-Path $PSScriptRoot ".."
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $engineDir "target-release" }
$dllPath = Join-Path $targetDir "release\rai_worldgen.dll"
$outDir = Join-Path $engineDir "dist\worldgen"
$zipName = "rai-worldgen-$Version-win-x64.zip"
$zipPath = Join-Path $outDir $zipName

Write-Host "== Build release del crate worldgen =="
Push-Location $engineDir
$env:CARGO_TARGET_DIR = $targetDir
cargo build -p rai-worldgen --release
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build falló" }
Pop-Location

if (-not (Test-Path $dllPath)) { throw "No se encontró la DLL: $dllPath" }

New-Item -ItemType Directory -Force -Path $outDir | Out-Null
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }

# El catálogo espera `rai_worldgen.dll`, `terrain/*.jpg` y `models/` dentro del ZIP.
$terrainSrc = Join-Path $engineDir "plugins\worldgen\assets\terrain"
$modelsSrc = Join-Path $engineDir "plugins\worldgen\assets\models"
$stage = Join-Path $outDir "stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item $dllPath (Join-Path $stage "rai_worldgen.dll")
if ($IncludeTerrain) {
    $terrainDst = Join-Path $stage "terrain"
    New-Item -ItemType Directory -Force -Path $terrainDst | Out-Null
    Copy-Item (Join-Path $terrainSrc "*.jpg") $terrainDst
}
if (Test-Path $modelsSrc) {
    Copy-Item $modelsSrc (Join-Path $stage "models") -Recurse
}

$manifest = [ordered]@{
    id           = "world-gen"
    name         = "World Generator"
    version      = $Version
    api_version  = 1
    capabilities = @("worldgen")
    library      = "rai_worldgen.dll"
    description  = "Procedural 3D world generation plugin for RAI-ENGINE."
} | ConvertTo-Json -Depth 4
# Sin BOM en ambas ediciones: en Windows PowerShell 5.1, `-Encoding utf8`
# antepone EF BB BF y serde_json lo rechaza al leer el manifiesto
# ("expected value at line 1 column 1"). UTF8Encoding($false) es UTF-8 sin
# BOM también donde `utf8NoBOM` (PS 7+) no existe.
[System.IO.File]::WriteAllText(
    (Join-Path $stage "plugin.json"),
    "$manifest`n",
    (New-Object System.Text.UTF8Encoding $false)
)

Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zipPath
Remove-Item $stage -Recurse -Force

$sha = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$size = (Get-Item $zipPath).Length

Write-Host ""
Write-Host "Artefacto listo:"
Write-Host "  ZIP      : $zipPath"
Write-Host "  Tamaño   : $size bytes"
Write-Host "  SHA-256  : $sha"
Write-Host ""
Write-Host "Pasos siguientes:"
Write-Host "  1. Crea el release en GitHub con tag 'worldgen-v$Version'."
Write-Host "  2. Sube $zipName como asset."
Write-Host "  3. Actualiza en crates/plugin-host/src/releases.rs:"
Write-Host "     WORLDGEN_URL    -> URL del asset"
Write-Host "     WORLDGEN_SIZE   -> $size"
Write-Host "     WORLDGEN_SHA256 -> `"$sha`""
