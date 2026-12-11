# Publicación del artefacto del plugin AI Texture Upscale (Windows).
#
# Ensambla el ZIP que espera el catálogo del editor:
#   plugin.json + rai_ai_upscale.dll
#   + real-esrgan/realesrgan-ncnn-vulkan.exe (+ vcomp140.dll)
#   + real-esrgan/models/realesrgan-x4plus{,-anime}.{param,bin}
#   + real-esrgan/licenses/*
#
# El binario y los modelos NO se commitean: se descargan del portable
# oficial de xinntao/Real-ESRGAN v0.2.5.0, pinneado por URL + SHA-256
# (upstream no publica checksums; el SHA se calculó sobre la descarga
# oficial y este script lo reverifica en cada ensamblado).
#
# Uso:
#   powershell -File scripts\publish-ai-upscale.ps1 [-Version "1.1.0"]
#
# Después: subir el ZIP a un release de GitHub (tag `ai-upscale-v<Version>`)
# y copiar el SHA-256/tamaño que imprime este script a releases.rs
# (TEXTURE_UPSCALE_SHA256 / TEXTURE_UPSCALE_SIZE).
#
# Linux (pendiente, declarado): el portable ubuntu oficial es
#   https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-ubuntu.zip
#   SHA-256 E5AA6EB131234B87C0C51F82B89390F5E3E642B7B70F2B9BBE95B6A285A40C96 (46931474 bytes)
# Falta el ensamblado Linux de la DLL del plugin; hasta entonces la
# instalación en Linux sigue deshabilitada en releases.rs (sha256 = None).

param(
    [string]$Version = "1.1.0"
)

$ErrorActionPreference = "Stop"

# --- Pines upstream (portable oficial Real-ESRGAN v0.2.5.0, 20220424) ---
$UpstreamUrl = "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-windows.zip"
$UpstreamSha256 = "ABC02804E17982A3BE33675E4D471E91EA374E65B70167ABC09E31ACB412802D"
$UpstreamSize = 45474481
$ModelsToBundle = @(
    "realesrgan-x4plus.param", "realesrgan-x4plus.bin",
    "realesrgan-x4plus-anime.param", "realesrgan-x4plus-anime.bin"
)

$engineDir = Join-Path $PSScriptRoot ".."
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $engineDir "target-release" }
$dllPath = Join-Path $targetDir "release\rai_ai_upscale.dll"
$outDir = Join-Path $engineDir "dist\ai-upscale"
$zipName = "rai-texture-upscale-$Version-win-x64.zip"
$zipPath = Join-Path $outDir $zipName
$cacheDir = Join-Path $outDir "cache"
$upstreamZip = Join-Path $cacheDir "realesrgan-ncnn-vulkan-20220424-windows.zip"

Write-Host "== Dependencia upstream Real-ESRGAN (pinneada) =="
New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
$reuse = $false
if (Test-Path $upstreamZip) {
    $cachedSha = (Get-FileHash $upstreamZip -Algorithm SHA256).Hash
    $reuse = ($cachedSha -eq $UpstreamSha256) -and ((Get-Item $upstreamZip).Length -eq $UpstreamSize)
    if (-not $reuse) { Write-Host "  caché inválida (SHA/tamaño no coinciden); re-descargando" }
}
if (-not $reuse) {
    Invoke-WebRequest -Uri $UpstreamUrl -OutFile $upstreamZip
    $sha = (Get-FileHash $upstreamZip -Algorithm SHA256).Hash
    if ($sha -ne $UpstreamSha256) { throw "SHA-256 del portable upstream no coincide: $sha (esperado $UpstreamSha256)" }
    if ((Get-Item $upstreamZip).Length -ne $UpstreamSize) { throw "tamaño del portable upstream inesperado" }
    Write-Host "  descargado y verificado ($UpstreamSize bytes)"
} else {
    Write-Host "  caché reutilizada (SHA verificado)"
}

$extractDir = Join-Path $cacheDir "extracted"
if (Test-Path $extractDir) { Remove-Item $extractDir -Recurse -Force }
Expand-Archive -Path $upstreamZip -DestinationPath $extractDir
foreach ($required in @("realesrgan-ncnn-vulkan.exe", "vcomp140.dll") + ($ModelsToBundle | ForEach-Object { "models\$_" })) {
    if (-not (Test-Path (Join-Path $extractDir $required))) { throw "falta $required en el portable upstream" }
}

Write-Host "== Build release del crate ai-upscale =="
Push-Location $engineDir
$env:CARGO_TARGET_DIR = $targetDir
cargo build -p rai-ai-upscale --release
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build falló" }
Pop-Location

if (-not (Test-Path $dllPath)) { throw "No se encontró la DLL: $dllPath" }

New-Item -ItemType Directory -Force -Path $outDir | Out-Null
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }

$stage = Join-Path $outDir "stage"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
$bundleDir = Join-Path $stage "real-esrgan"
$modelsDir = Join-Path $bundleDir "models"
$licensesDir = Join-Path $bundleDir "licenses"
New-Item -ItemType Directory -Force -Path $modelsDir, $licensesDir | Out-Null

Copy-Item $dllPath (Join-Path $stage "rai_ai_upscale.dll")
Copy-Item (Join-Path $extractDir "realesrgan-ncnn-vulkan.exe") $bundleDir
Copy-Item (Join-Path $extractDir "vcomp140.dll") $bundleDir
foreach ($model in $ModelsToBundle) {
    Copy-Item (Join-Path $extractDir "models\$model") $modelsDir
}

# Licencias upstream (BSD-3-Clause Real-ESRGAN y ncnn; MIT el wrapper ncnn-vulkan).
Invoke-WebRequest -Uri "https://raw.githubusercontent.com/xinntao/Real-ESRGAN/master/LICENSE" -OutFile (Join-Path $licensesDir "LICENSE-Real-ESRGAN-BSD-3-Clause.txt")
Invoke-WebRequest -Uri "https://raw.githubusercontent.com/Tencent/ncnn/master/LICENSE.txt" -OutFile (Join-Path $licensesDir "LICENSE-ncnn-BSD-3-Clause.txt")
Invoke-WebRequest -Uri "https://raw.githubusercontent.com/xinntao/Real-ESRGAN-ncnn-vulkan/v0.2.0/LICENSE" -OutFile (Join-Path $licensesDir "LICENSE-realesrgan-ncnn-vulkan-MIT.txt")

$manifest = [ordered]@{
    id           = "texture-upscale"
    # Visible name without the "(Real-ESRGAN)" suffix (user adjustment after
    # v1.1.0). Changing this changes plugin.json, so the NEXT published ZIP
    # gets a new SHA-256 to pin in releases.rs; the v1.1.0 ZIP already
    # published locally keeps the old internal name (not user-visible).
    name         = "AI Texture Upscale"
    version      = $Version
    api_version  = 1
    capabilities = @("texture-upscale")
    library      = "rai_ai_upscale.dll"
    description  = "AI texture upscale plugin for RAI-ENGINE (bundled Real-ESRGAN ncnn-Vulkan, models realesrgan-x4plus / -anime)."
} | ConvertTo-Json -Depth 4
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
Write-Host "  1. Crea el release en GitHub con tag 'ai-upscale-v$Version'."
Write-Host "  2. Sube $zipName como asset."
Write-Host "  3. Actualiza en crates/plugin-host/src/releases.rs:"
Write-Host "     TEXTURE_UPSCALE_URL    -> URL del asset"
Write-Host "     TEXTURE_UPSCALE_SIZE   -> $size"
Write-Host "     TEXTURE_UPSCALE_SHA256 -> `"$sha`""
Write-Host "     TEXTURE_UPSCALE_VERSION -> `"$Version`""
