# Game build cook: payload directory -> folder with the standalone engine
# binary, a copy of the project payload and a build.json manifest.
# Usage: scripts/build-game.ps1 -Payload <dir> [-Out <dir>]
#                                [-Engine 2D|3D] [-NoBuild | -Binary <exe>]
#                                [-Platform windows] [-Installer]
#                                [-InstallerOut <dir>] [-PackId <id>] [-Version <v>]
# Format and pipeline: docs/yaml/build/Game_Build.yaml
param(
    [string]$Payload = "",
    [string]$Out = "",
    [ValidateSet("", "2D", "3D")][string]$Engine = "",
    [string]$Binary = "",
    [switch]$NoBuild,
    [ValidateSet("", "windows", "linux")][string]$Platform = "",
    [switch]$Installer,
    [string]$InstallerOut = "",
    [string]$PackId = "",
    [string]$PackTitle = "",
    [string]$Version = "1.0.0",
    [string]$TextureCookBin = ""
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root "Cargo.toml"
$target = Join-Path $root "target-release"

if (-not $Payload) {
    throw "Uso: build-game.ps1 -Payload <carpeta> [-Out <carpeta>] [-Engine 2D|3D] [-NoBuild | -Binary <exe>]"
}
$PayloadFull = [IO.Path]::GetFullPath($Payload)
if (-not (Test-Path -LiteralPath $PayloadFull -PathType Container)) { throw "No se encontro la carpeta de payload: $PayloadFull" }

if (-not $Out) { $Out = Join-Path $root "game-build" }
$OutFull = [IO.Path]::GetFullPath($Out)
$rootFull = [IO.Path]::GetFullPath($root)
if ($rootFull.StartsWith($OutFull)) {
    throw "El destino ($OutFull) contiene la raiz del repo; elige otra carpeta de build"
}

# Platform profile: this script runs on a Windows host. A Linux installer is
# never faked from here: it requires a Linux host (build-game.sh there).
$platformFinal = if ($Platform) { $Platform } else { "windows" }
if ($platformFinal -eq "linux") {
    throw "el instalador Linux requiere un host Linux: ejecuta scripts/build-game.sh en Linux (no se hace cross-build desde Windows)"
}
if (-not $Version) { throw "la version del instalador no puede estar vacia" }

# ---------------------------------------------------------------------------
# Payload directory helpers
# ---------------------------------------------------------------------------

function Resolve-RealPath([string]$Path, [int]$Depth = 0) {
    # Full path with every existing symlink/junction component resolved.
    if ($Depth -gt 32) { throw "demasiados enlaces encadenados: $Path" }
    $full = [IO.Path]::GetFullPath($Path)
    $current = [IO.Path]::GetPathRoot($full)
    $parts = $full.Substring($current.Length).Split([char[]]@('\', '/'), [StringSplitOptions]::RemoveEmptyEntries)
    foreach ($part in $parts) {
        $next = Join-Path $current $part
        $item = Get-Item -LiteralPath $next -Force -ErrorAction SilentlyContinue
        if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            $linkTarget = @($item.Target)[0]
            if ($linkTarget) {
                if (-not [IO.Path]::IsPathRooted($linkTarget)) { $linkTarget = Join-Path $current $linkTarget }
                $next = Resolve-RealPath $linkTarget ($Depth + 1)
            }
        }
        $current = $next
    }
    return $current
}

function Test-PathOverlap([string]$First, [string]$Second) {
    $a = (Resolve-RealPath $First).TrimEnd('\', '/') + [IO.Path]::DirectorySeparatorChar
    $b = (Resolve-RealPath $Second).TrimEnd('\', '/') + [IO.Path]::DirectorySeparatorChar
    $comparison = [StringComparison]::OrdinalIgnoreCase
    return $a.StartsWith($b, $comparison) -or $b.StartsWith($a, $comparison)
}

function Get-PayloadFiles([string]$PayloadRoot) {
    # Relative '/' paths of every payload file, ordinal order. Links are
    # rejected and therefore never followed.
    $files = [System.Collections.Generic.List[string]]::new()
    $pending = [System.Collections.Generic.Stack[string]]::new()
    $pending.Push($PayloadRoot)
    $prefix = $PayloadRoot.TrimEnd('\', '/').Length + 1
    while ($pending.Count -gt 0) {
        foreach ($item in @(Get-ChildItem -LiteralPath $pending.Pop() -Force)) {
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                throw "el payload contiene un enlace simbolico o junction: $($item.FullName)"
            }
            if ($item.PSIsContainer) {
                $pending.Push($item.FullName)
            } else {
                $files.Add($item.FullName.Substring($prefix).Replace('\', '/'))
            }
        }
    }
    $sorted = $files.ToArray()
    [Array]::Sort($sorted, [StringComparer]::Ordinal)
    return $sorted
}

function Copy-PayloadFiles([string]$PayloadRoot, [string[]]$Files, [string]$Destination) {
    foreach ($relative in $Files) {
        $targetPath = Join-Path $Destination $relative
        New-Item -ItemType Directory -Path (Split-Path -Parent $targetPath) -Force | Out-Null
        Copy-Item -LiteralPath (Join-Path $PayloadRoot $relative) -Destination $targetPath
    }
}

# ---------------------------------------------------------------------------
# Minimal MessagePack reader: root map string fields only (type/gameStyle).
# Everything else is skipped structurally, never interpreted.
# ---------------------------------------------------------------------------

function Assert-MsgpackAvailable($State, [long]$Count) {
    if ($State.P + $Count -gt $State.B.Length) { throw "MessagePack truncado" }
}

function Read-MsgpackBeInt($State, [int]$Count) {
    Assert-MsgpackAvailable $State $Count
    $value = 0
    for ($k = 0; $k -lt $Count; $k++) {
        $value = $value * 256 + [int]$State.B[$State.P]
        $State.P++
    }
    return $value
}

function Skip-MsgpackValue($State, [int]$Depth) {
    if ($Depth -gt 128) { throw "MessagePack demasiado anidado" }
    Assert-MsgpackAvailable $State 1
    $type = [int]$State.B[$State.P]; $State.P++
    if ($type -le 0x7F -or $type -ge 0xE0) { return } # fixint
    if ($type -ge 0x80 -and $type -le 0x8F) {
        $count = $type - 0x80
        for ($k = 0; $k -lt $count; $k++) {
            Skip-MsgpackValue $State ($Depth + 1)
            Skip-MsgpackValue $State ($Depth + 1)
        }
        return
    }
    if ($type -ge 0x90 -and $type -le 0x9F) {
        $count = $type - 0x90
        for ($k = 0; $k -lt $count; $k++) { Skip-MsgpackValue $State ($Depth + 1) }
        return
    }
    if ($type -ge 0xA0 -and $type -le 0xBF) {
        $length = $type - 0xA0
        Assert-MsgpackAvailable $State $length
        $State.P += $length
        return
    }
    switch ($type) {
        0xC0 { return } # nil
        0xC2 { return } # false
        0xC3 { return } # true
        0xC4 { $len = Read-MsgpackBeInt $State 1; Assert-MsgpackAvailable $State $len; $State.P += $len; return }
        0xC5 { $len = Read-MsgpackBeInt $State 2; Assert-MsgpackAvailable $State $len; $State.P += $len; return }
        0xC6 { $len = Read-MsgpackBeInt $State 4; Assert-MsgpackAvailable $State $len; $State.P += $len; return }
        0xC7 { $len = Read-MsgpackBeInt $State 1; Assert-MsgpackAvailable $State ($len + 1); $State.P += $len + 1; return }
        0xC8 { $len = Read-MsgpackBeInt $State 2; Assert-MsgpackAvailable $State ($len + 1); $State.P += $len + 1; return }
        0xC9 { $len = Read-MsgpackBeInt $State 4; Assert-MsgpackAvailable $State ($len + 1); $State.P += $len + 1; return }
        0xCA { Assert-MsgpackAvailable $State 4; $State.P += 4; return }
        0xCB { Assert-MsgpackAvailable $State 8; $State.P += 8; return }
        0xCC { Assert-MsgpackAvailable $State 1; $State.P += 1; return }
        0xCD { Assert-MsgpackAvailable $State 2; $State.P += 2; return }
        0xCE { Assert-MsgpackAvailable $State 4; $State.P += 4; return }
        0xCF { Assert-MsgpackAvailable $State 8; $State.P += 8; return }
        0xD0 { Assert-MsgpackAvailable $State 1; $State.P += 1; return }
        0xD1 { Assert-MsgpackAvailable $State 2; $State.P += 2; return }
        0xD2 { Assert-MsgpackAvailable $State 4; $State.P += 4; return }
        0xD3 { Assert-MsgpackAvailable $State 8; $State.P += 8; return }
        0xD4 { Assert-MsgpackAvailable $State 2; $State.P += 2; return }
        0xD5 { Assert-MsgpackAvailable $State 3; $State.P += 3; return }
        0xD6 { Assert-MsgpackAvailable $State 5; $State.P += 5; return }
        0xD7 { Assert-MsgpackAvailable $State 9; $State.P += 9; return }
        0xD8 { Assert-MsgpackAvailable $State 17; $State.P += 17; return }
        0xD9 { $len = Read-MsgpackBeInt $State 1; Assert-MsgpackAvailable $State $len; $State.P += $len; return }
        0xDA { $len = Read-MsgpackBeInt $State 2; Assert-MsgpackAvailable $State $len; $State.P += $len; return }
        0xDB { $len = Read-MsgpackBeInt $State 4; Assert-MsgpackAvailable $State $len; $State.P += $len; return }
        0xDC { $count = Read-MsgpackBeInt $State 2; for ($k = 0; $k -lt $count; $k++) { Skip-MsgpackValue $State ($Depth + 1) }; return }
        0xDD { $count = Read-MsgpackBeInt $State 4; for ($k = 0; $k -lt $count; $k++) { Skip-MsgpackValue $State ($Depth + 1) }; return }
        0xDE { $count = Read-MsgpackBeInt $State 2; for ($k = 0; $k -lt $count; $k++) { Skip-MsgpackValue $State ($Depth + 1); Skip-MsgpackValue $State ($Depth + 1) }; return }
        0xDF { $count = Read-MsgpackBeInt $State 4; for ($k = 0; $k -lt $count; $k++) { Skip-MsgpackValue $State ($Depth + 1); Skip-MsgpackValue $State ($Depth + 1) }; return }
        default { throw "byte MessagePack desconocido: 0x$($type.ToString('X2'))" }
    }
}

function Read-MsgpackStringOrSkip($State) {
    Assert-MsgpackAvailable $State 1
    $type = [int]$State.B[$State.P]
    $length = -1
    $prefix = 0
    if ($type -ge 0xA0 -and $type -le 0xBF) { $length = $type - 0xA0; $prefix = 1 }
    elseif ($type -eq 0xD9) { $prefix = 1 }
    elseif ($type -eq 0xDA) { $prefix = 2 }
    elseif ($type -eq 0xDB) { $prefix = 4 }
    if ($length -lt 0 -and $prefix -eq 0) {
        Skip-MsgpackValue $State 0
        return $null
    }
    $State.P++
    if ($length -lt 0) { $length = Read-MsgpackBeInt $State $prefix }
    Assert-MsgpackAvailable $State $length
    $text = [Text.Encoding]::UTF8.GetString($State.B, $State.P, $length)
    $State.P += $length
    return $text
}

function Get-RaisaveManifestInfo([byte[]]$Bytes) {
    # RAISAVE\0 + u16 LE version + MessagePack payload (save_format.rs).
    if ($Bytes.Length -lt 11) { return $null }
    $magic = [byte[]]@(0x52, 0x41, 0x49, 0x53, 0x41, 0x56, 0x45, 0x00) # RAISAVE\0
    for ($k = 0; $k -lt 8; $k++) {
        if ($Bytes[$k] -ne $magic[$k]) { return $null }
    }
    $state = @{ B = $Bytes; P = 10 }
    $type = [int]$Bytes[10]
    if ($type -ge 0x80 -and $type -le 0x8F) { $count = $type - 0x80; $state.P++ }
    elseif ($type -eq 0xDE) { $state.P++; $count = Read-MsgpackBeInt $state 2 }
    elseif ($type -eq 0xDF) { $state.P++; $count = Read-MsgpackBeInt $state 4 }
    else { return $null }
    $info = @{}
    for ($k = 0; $k -lt $count; $k++) {
        $key = Read-MsgpackStringOrSkip $state
        if ($key -eq "type" -or $key -eq "gameStyle") {
            $value = Read-MsgpackStringOrSkip $state
            if ($null -ne $value) { $info[$key] = $value }
        } else {
            Skip-MsgpackValue $state 0
        }
    }
    return $info
}

# ---------------------------------------------------------------------------
# Texture compression step (card #16 integration point)
# ---------------------------------------------------------------------------

$script:TextureExtensions = @(".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp", ".tga", ".rtex")
$script:TranscodedModels = @()

function Invoke-TextureCookStep {
    param(
        [string]$BuildRoot,
        [string[]]$Textures,
        [string]$Platform
    )
    # Texture transcode for the target platform (core API via texture_cook CLI).
    # Editor-baked BC7/BC5 model textures pass through untouched; RGBA8 leftovers
    # (<64px) are encoded by role/platform and partial mip chains
    # are completed. Runs only on staged copies under $BuildRoot, never on repo
    # or project source files. Loose payload images stay as saved (compression_type 0).
    $modelFiles = @(
        Get-ChildItem $BuildRoot -Recurse -File -Filter "*.raiasset" | Sort-Object FullName
    )
    $script:TranscodedModels = @()
    if ($modelFiles.Count -eq 0) { return "none" }

    $cookBin = ""
    if ($TextureCookBin) {
        $cookBin = [IO.Path]::GetFullPath($TextureCookBin)
        if (-not (Test-Path $cookBin -PathType Leaf)) {
            throw "no se encontro el binario de transcodificacion indicado: $cookBin"
        }
    } else {
        $candidate = Join-Path $target "release\texture_cook.exe"
        if (-not $NoBuild) {
            Write-Host "==> cargo build texture_cook (release, target-release)"
            Invoke-ReleaseBuild @(
                "build", "--manifest-path", $manifest, "--release", "-p", "rai-engine-core",
                "--bin", "texture_cook"
            )
            if (Test-Path $candidate -PathType Leaf) { $cookBin = $candidate }
        } elseif (Test-Path $candidate -PathType Leaf) {
            $cookBin = $candidate
        }
    }
    if (-not $cookBin) {
        throw "[build-game] hay $($modelFiles.Count) .raiasset pero no hay texture_cook disponible (compilalo sin -NoBuild o pasa -TextureCookBin); abortando para no empaquetar texturas RGBA sin perfil (profile:none prohibido)"
    }

    foreach ($model in $modelFiles) {
        $inputPath = $model.FullName
        $relative = $inputPath.Substring($BuildRoot.Length + 1).Replace("\", "/")
        $tempOut = "$inputPath.cooking.tmp"
        $cookOutput = & $cookBin $inputPath $tempOut --platform $Platform
        if ($LASTEXITCODE -ne 0) { throw "texture_cook fallo al transcodificar $relative" }
        if ($cookOutput) { Write-Host "    $cookOutput" }
        Move-Item $tempOut $inputPath -Force
        $script:TranscodedModels += $relative
    }
    Write-Host "==> texturas transcodificadas para $Platform ($($script:TranscodedModels.Count) .raiasset)"
    return "platform:$Platform"
}

# ---------------------------------------------------------------------------
# Release build (same pattern as build-dist.ps1)
# ---------------------------------------------------------------------------

$env:CARGO_TARGET_DIR = $target
$releaseOptLevel = 3
function Invoke-ReleaseBuild([string[]]$CargoArgs) {
    if ($releaseOptLevel -eq 3) {
        & cargo @CargoArgs
        if ($LASTEXITCODE -eq 0) { return }

        Write-Warning "[build-game] fallo en release opt-level=3. Limpiando release y reintentando con opt-level=2..."
        & cargo clean --manifest-path $manifest --release
        $script:releaseOptLevel = 2
    }

    $env:CARGO_PROFILE_RELEASE_OPT_LEVEL = "2"
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) { throw "[build-game] cargo build fallo con opt-level=2" }
}

function Invoke-GameInstaller {
    param(
        [string]$BuildDir,
        [string]$ExeName,
        [string]$InstallerOutDir,
        [string]$ResolvedPackId,
        [string]$ResolvedPackTitle
    )
    # Game installer from the cooked build folder with Velopack, reusing the
    # build-dist pattern. This packages the GAME (its own packId), never the
    # editor/launcher distribution.
    $vpk = Get-Command vpk -ErrorAction SilentlyContinue
    if (-not $vpk) {
        throw "vpk no esta en PATH. Instala el SDK de .NET 8 y ejecuta: dotnet tool install -g vpk --version 1.2.161 (mismo requisito que build-dist.ps1). La carpeta de build quedo lista en $BuildDir"
    }
    New-Item -ItemType Directory -Path $InstallerOutDir -Force | Out-Null
    Write-Host "==> vpk pack (instalador del juego)"
    vpk pack `
        --packId $ResolvedPackId `
        --packVersion $Version `
        --packDir $BuildDir `
        --mainExe $ExeName `
        --channel win `
        --packTitle $ResolvedPackTitle `
        --packAuthors "RAI-ENGINE" `
        --outputDir $InstallerOutDir
    if ($LASTEXITCODE -ne 0) { throw "vpk pack fallo" }
    $setup = Get-ChildItem $InstallerOutDir -File -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -like "*Setup*" } | Select-Object -First 1
    if ($setup) {
        Write-Host "==> instalador: $($setup.FullName)"
    } else {
        Write-Host "==> instalador generado en $InstallerOutDir"
    }
}

# ---------------------------------------------------------------------------
# Validate the payload directory (binary manifest.json + assets)
# ---------------------------------------------------------------------------

if (Test-PathOverlap $OutFull $PayloadFull) {
    throw "El destino ($OutFull) y el payload ($PayloadFull) no pueden contenerse entre si"
}
if ((Get-Item -LiteralPath $PayloadFull -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw "la carpeta de payload no puede ser un enlace simbolico o junction: $PayloadFull"
}
$payloadFiles = @(Get-PayloadFiles $PayloadFull)
if ($payloadFiles -cnotcontains "manifest.json") { throw "el payload no contiene manifest.json" }

$detectedType = $null
$detectedStyle = $null
try {
    $info = Get-RaisaveManifestInfo ([IO.File]::ReadAllBytes((Join-Path $PayloadFull "manifest.json")))
    if ($null -ne $info) {
        $detectedType = $info["type"]
        $detectedStyle = $info["gameStyle"]
    }
} catch {
    Write-Warning "[build-game] no se pudo leer type/gameStyle del manifiesto: $($_.Exception.Message)"
}

# ---------------------------------------------------------------------------
# Engine + binary
# ---------------------------------------------------------------------------

$engineFinal = $Engine
if (-not $engineFinal) {
    if ($detectedType -eq "2D" -or $detectedType -eq "3D") {
        $engineFinal = $detectedType
    } else {
        throw "no se pudo detectar el motor desde el manifiesto; pasa -Engine 2D|3D"
    }
}
if ($detectedType -eq "2D" -or $detectedType -eq "3D") {
    if ($detectedType -ne $engineFinal) {
        throw "el manifiesto declara type=$detectedType pero se pidio -Engine ${engineFinal}: ese build no cargaria en su propio binario"
    }
}

$exeName = if ($engineFinal -eq "2D") { "rai_engine_2d.exe" } else { "rai_engine_3d.exe" }
$packageName = if ($engineFinal -eq "2D") { "rai-engine-2d" } else { "rai-engine-3d" }

if ($Binary) {
    $sourceExe = [IO.Path]::GetFullPath($Binary)
    if (-not (Test-Path $sourceExe -PathType Leaf)) { throw "no se encontro el binario indicado: $sourceExe" }
} elseif ($NoBuild) {
    $sourceExe = Join-Path $target "release\$exeName"
    if (-not (Test-Path $sourceExe -PathType Leaf)) {
        throw "no-build: no existe $sourceExe; compila antes (o quita -NoBuild)"
    }
} else {
    Write-Host "==> cargo build $exeName (release, target-release)"
    Invoke-ReleaseBuild @(
        "build", "--manifest-path", $manifest, "--release", "-p", $packageName,
        "--bin", $exeName.Replace(".exe", "")
    )
    $sourceExe = Join-Path $target "release\$exeName"
    if (-not (Test-Path $sourceExe -PathType Leaf)) { throw "cargo build no produjo $sourceExe" }
}

# ---------------------------------------------------------------------------
# Assemble <Out>/ (exe + payload copy) and the texture step
# ---------------------------------------------------------------------------

if (Test-Path $OutFull) { Remove-Item $OutFull -Recurse -Force }
$payloadDir = Join-Path $OutFull "game"
New-Item -ItemType Directory -Path $payloadDir -Force | Out-Null

Copy-Item $sourceExe (Join-Path $OutFull $exeName)

Copy-PayloadFiles $PayloadFull $payloadFiles $payloadDir

# Copy runtime engine assets needed by the standalone game. Only bundled
# precooked assets are shipped (no source .glb/fonts/i18n repo copies).
# Copies go under <Out>/assets so the runtime finds them next to the executable.
$runtimeAssetsDir = Join-Path $OutFull "assets"
if ($engineFinal -eq "3D") {
    $modelsOut = Join-Path $runtimeAssetsDir "models-library"
    New-Item -ItemType Directory -Path $modelsOut -Force | Out-Null
    foreach ($rel in @("character/player_demo_model.raiasset", "animal/pbr_velociraptor_animated.raiasset", "weapon/demo_pistol.raiasset", "weapon/demo_rifle.raiasset", "weapon/demo_sniper.raiasset", "weapon/demo_ammo.raiasset")) {
        $src = Join-Path $root ("assets\models-library\" + $rel.Replace('/', '\'))
        if (Test-Path $src -PathType Leaf) {
            $dst = Join-Path $modelsOut $rel.Replace('/', '\')
            New-Item -ItemType Directory -Path (Split-Path $dst -Parent) -Force | Out-Null
            Copy-Item $src $dst -Force
            Write-Host "==> asset runtime incluido: assets/models-library/$rel"
        }
    }

    $srcDir = Join-Path $root "assets\models-library\environment"
    if (Test-Path $srcDir -PathType Container) {
        Copy-Item $srcDir (Join-Path $modelsOut "environment") -Recurse -Force
        Write-Host "==> asset runtime incluido: assets/models-library/environment"
    }
    foreach ($rel in @("masonry\Brick Wall-2.jpg", "organic\Football-1.jpg")) {
        $src = Join-Path $root "assets\texture-library\$rel"
        if (Test-Path $src -PathType Leaf) {
            $dst = Join-Path $runtimeAssetsDir "texture-library\$rel"
            New-Item -ItemType Directory -Path (Split-Path $dst -Parent) -Force | Out-Null
            Copy-Item $src $dst -Force
            Write-Host "==> asset runtime incluido: assets/texture-library/$($rel.Replace('\', '/'))"
        }
    }
}

$texturePaths = @(
    $payloadFiles | Where-Object {
        $script:TextureExtensions -contains [IO.Path]::GetExtension($_).ToLowerInvariant()
    }
)
# Cook staged copies under the whole build output (payload + bundled runtime
# assets). Never touches repo/project source files.
$compressionProfile = Invoke-TextureCookStep -BuildRoot $OutFull -Textures $texturePaths -Platform $platformFinal

# ---------------------------------------------------------------------------
# build.json (format: docs/yaml/build/Game_Build.yaml)
# ---------------------------------------------------------------------------

$versionMatch = Select-String -Path $manifest -Pattern '^version = "(.+)"' | Select-Object -First 1
$engineVersion = if ($versionMatch) { $versionMatch.Matches[0].Groups[1].Value } else { "" }

$buildDoc = [ordered]@{
    formatVersion      = 1
    engine             = $engineFinal
    platform           = "windows-x64"
    executable         = $exeName
    payload            = "game"
    textureCompression = [ordered]@{
        profile          = $compressionProfile
        integration      = "card #16-bis core API transcode_raiasset_textures via texture_cook CLI; see Invoke-TextureCookStep in this script and docs/yaml/build/Game_Build.yaml"
        textures         = @(
            $texturePaths | ForEach-Object {
                [ordered]@{ path = $_; compression_type = 0 }
            }
        )
        transcodedModels = @($script:TranscodedModels)
    }
    assets             = @(
        $payloadFiles | ForEach-Object {
            $kind = if ($_ -ceq "manifest.json") { "Manifest" }
                elseif ($_.StartsWith("i18n/")) { "Catalog" }
                elseif ($_.StartsWith("scripting/")) { "Script" }
                elseif ($_.EndsWith(".raiasset")) { "Model" }
                else { "Asset" }
            [ordered]@{
                path = $_
                kind = $kind
                size = (Get-Item -LiteralPath (Join-Path $PayloadFull $_) -Force).Length
            }
        }
    )
    engineVersion      = $engineVersion
    builtAt            = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ", [Globalization.CultureInfo]::InvariantCulture)
}
if ($detectedType -or $detectedStyle) {
    $project = [ordered]@{}
    if ($detectedType) { $project["type"] = $detectedType }
    if ($detectedStyle) { $project["gameStyle"] = $detectedStyle }
    # Insert project right after payload for readability.
    $reordered = [ordered]@{}
    foreach ($key in $buildDoc.Keys) {
        $reordered[$key] = $buildDoc[$key]
        if ($key -eq "payload") { $reordered["project"] = $project }
    }
    $buildDoc = $reordered
}

$buildDoc | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $OutFull "build.json") -Encoding utf8

if ($Installer) {
    $resolvedPackId = if ($PackId) { $PackId } else { "rai-game" }
    $resolvedPackTitle = if ($PackTitle) { $PackTitle } else { $resolvedPackId }
    $resolvedInstallerOut = if ($InstallerOut) { [IO.Path]::GetFullPath($InstallerOut) } else { Join-Path $OutFull "installer" }
    Invoke-GameInstaller -BuildDir $OutFull -ExeName $exeName -InstallerOutDir $resolvedInstallerOut `
        -ResolvedPackId $resolvedPackId -ResolvedPackTitle $resolvedPackTitle
}

Write-Host "==> build de juego listo en $OutFull"
Write-Host "    ejecutable: $(Join-Path $OutFull $exeName) ($($payloadFiles.Count) archivos, compresion de texturas: $compressionProfile)"
Write-Host "    manifiesto: $(Join-Path $OutFull 'build.json')"
