# Game build cook: .raisave -> folder with the standalone engine binary,
# the unpacked project payload and a build.json manifest.
# Usage: scripts/build-game.ps1 -Save <project.raisave> [-Out <dir>]
#                                [-Engine 2D|3D] [-NoBuild | -Binary <exe>]
#                                [-Platform windows] [-Installer]
#                                [-InstallerOut <dir>] [-PackId <id>] [-Version <v>]
# Format and pipeline: docs/yaml/build/Game_Build.yaml
param(
    [string]$Save = "",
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

if (-not $Save) {
    throw "Uso: build-game.ps1 -Save <ruta.raisave> [-Out <carpeta>] [-Engine 2D|3D] [-NoBuild | -Binary <exe>]"
}
$SavePath = [IO.Path]::GetFullPath($Save)
if (-not (Test-Path $SavePath -PathType Leaf)) { throw "No se encontro el save: $SavePath" }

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
# Container helpers (.raisave RAIS; see crates/core/src/save_container.rs)
# ---------------------------------------------------------------------------

$script:EntryKindNames = @("Manifest", "Asset", "Catalog", "Script", "Model")
$script:EntryCodecNames = @("Store", "Lz4")
$script:TextureExtensions = @(".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp", ".tga", ".rtex")

function Test-SafeEntryName([string]$Name) {
    if ([string]::IsNullOrEmpty($Name)) { return $false }
    if ($Name.StartsWith("/")) { return $false }
    if ($Name.Contains(':')) { return $false }
    if ($Name.IndexOf([char]0) -ge 0) { return $false }
    $deviceNames = @(
        "CON", "PRN", "AUX", "NUL",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"
    )
    foreach ($part in $Name.Split("/")) {
        if ($part -eq "" -or $part -eq "." -or $part -eq "..") { return $false }
        $stem = $part.Split(".")[0].ToUpperInvariant()
        if ($deviceNames -contains $stem) { return $false }
    }
    return $true
}

function Get-EntryKindByPath([string]$Name) {
    # Same classification as classify_entry in apps/editor/src/editor/save/pack.rs.
    if ($Name -eq "manifest.json") { return "Manifest" }
    if ($Name.StartsWith("i18n/")) { return "Catalog" }
    if ($Name.StartsWith("scripting/")) { return "Script" }
    if ($Name.EndsWith(".raiasset")) { return "Model" }
    return "Asset"
}

function Slice-Bytes([byte[]]$Bytes, [long]$Offset, [long]$Length) {
    $slice = New-Object byte[] ([int]$Length)
    if ($Length -gt 0) { [Array]::Copy($Bytes, $Offset, $slice, 0, $Length) }
    return $slice
}

function Expand-Lz4Block([byte[]]$Src, [long]$ExpectedSize) {
    # LZ4 block format (as written by lz4_flex::compress_prepend_size, minus
    # the prepended u32 which the caller validates against the index).
    $dst = [System.Collections.Generic.List[byte]]::new()
    $i = 0
    while ($i -lt $Src.Length) {
        $token = [int]$Src[$i]; $i++
        $literalLength = $token -shr 4
        if ($literalLength -eq 15) {
            do {
                if ($i -ge $Src.Length) { throw "bloque LZ4 truncado (longitud de literales)" }
                $extra = [int]$Src[$i]; $i++
                $literalLength += $extra
            } while ($extra -eq 255)
        }
        if ($literalLength -gt 0) {
            if ($i + $literalLength -gt $Src.Length) { throw "bloque LZ4 truncado (literales)" }
            $chunk = New-Object byte[] $literalLength
            [Array]::Copy($Src, $i, $chunk, 0, $literalLength)
            $dst.AddRange($chunk)
            $i += $literalLength
        }
        if ($i -ge $Src.Length) { break }
        if ($i + 2 -gt $Src.Length) { throw "bloque LZ4 truncado (offset)" }
        $offset = [int]$Src[$i] -bor ([int]$Src[$i + 1] -shl 8); $i += 2
        if ($offset -eq 0 -or $offset -gt $dst.Count) { throw "bloque LZ4 con offset invalido: $offset" }
        $matchLength = ($token -band 15) + 4
        if (($token -band 15) -eq 15) {
            do {
                if ($i -ge $Src.Length) { throw "bloque LZ4 truncado (longitud de match)" }
                $extra = [int]$Src[$i]; $i++
                $matchLength += $extra
            } while ($extra -eq 255)
        }
        $start = $dst.Count - $offset
        for ($k = 0; $k -lt $matchLength; $k++) { $dst.Add($dst[$start + $k]) }
    }
    if ($dst.Count -ne $ExpectedSize) {
        throw "bloque LZ4 desempaqueta a $($dst.Count) bytes, se esperaban $ExpectedSize"
    }
    return $dst.ToArray()
}

function Expand-ContainerEntry([byte[]]$Bytes, $Entry) {
    $stored = Slice-Bytes $Bytes $Entry.Offset $Entry.StoredSize
    if ($Entry.Codec -eq 0) {
        if ($stored.Length -ne $Entry.RawSize) {
            throw "la entrada '$($Entry.Name)' esta guardada sin comprimir pero los tamanos no coinciden"
        }
        return $stored
    }
    if ($Entry.Codec -eq 1) {
        if ($stored.Length -lt 4) { throw "la entrada '$($Entry.Name)' (LZ4) es demasiado corta" }
        $prepended = [BitConverter]::ToUInt32($stored, 0)
        if ($prepended -ne $Entry.RawSize) {
            throw "la entrada '$($Entry.Name)' declara un tamano LZ4 distinto del indice"
        }
        $body = Slice-Bytes $stored 4 ($stored.Length - 4)
        return Expand-Lz4Block $body $Entry.RawSize
    }
    throw "codec de contenedor desconocido: $($Entry.Codec) en '$($Entry.Name)'"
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

$script:TranscodedModels = @()

function Invoke-TextureCookStep {
    param(
        [string]$BuildRoot,
        [string[]]$Textures,
        [string]$Platform
    )
    # Texture transcode for the target platform (core API via texture_cook CLI).
    # Editor-baked BC7/BC5 model textures pass through untouched; RGBA8 leftovers
    # (legacy projects, <64px) are encoded by role/platform and partial mip chains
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
# Parse the save (container .raisave, or legacy ZIP .save imported once)
# ---------------------------------------------------------------------------

$saveBytes = [IO.File]::ReadAllBytes($SavePath)
if ($saveBytes.Length -lt 4) { throw "el save es demasiado corto: $SavePath" }

$entries = [System.Collections.Generic.List[object]]::new()
$payloadFiles = [System.Collections.Generic.List[object]]::new() # @{ Name; Data }
$detectedType = $null
$detectedStyle = $null

if ($saveBytes[0] -eq 0x52 -and $saveBytes[1] -eq 0x41 -and $saveBytes[2] -eq 0x49 -and $saveBytes[3] -eq 0x53) {
    # RAIS container: header 128 B, directory 64 B/entry (save_container.rs).
    if ($saveBytes.Length -lt 128) { throw "contenedor .raisave truncado (cabecera)" }
    $version = [BitConverter]::ToUInt16($saveBytes, 4)
    if ($version -ne 1) { throw "version de contenedor .raisave no soportada: $version" }
    $headerSize = [BitConverter]::ToUInt16($saveBytes, 6)
    if ($headerSize -ne 128) { throw "cabecera de contenedor .raisave invalida: $headerSize" }
    $entryCount = [BitConverter]::ToUInt64($saveBytes, 8)
    $directoryOffset = [BitConverter]::ToUInt64($saveBytes, 16)
    $namesOffset = [BitConverter]::ToUInt64($saveBytes, 24)
    $namesLength = [BitConverter]::ToUInt64($saveBytes, 32)
    if ($directoryOffset + $entryCount * 64 -gt $saveBytes.Length) { throw "contenedor .raisave truncado (directorio)" }
    if ($namesOffset + $namesLength -gt $saveBytes.Length) { throw "contenedor .raisave truncado (nombres)" }

    $seen = @{}
    for ($index = 0; $index -lt $entryCount; $index++) {
        $record = $directoryOffset + $index * 64
        $nameOffset = [BitConverter]::ToUInt32($saveBytes, [int]$record)
        $nameLength = [BitConverter]::ToUInt16($saveBytes, [int]$record + 4)
        $name = [Text.Encoding]::UTF8.GetString($saveBytes, [int]($namesOffset + $nameOffset), $nameLength)
        $name = $name.Replace("\", "/")
        if (-not (Test-SafeEntryName $name)) { throw "nombre de entrada invalido en el contenedor: '$name'" }
        if ($seen.ContainsKey($name)) { throw "entrada duplicada en el contenedor .raisave: '$name'" }
        $seen[$name] = $true
        $codec = [int]$saveBytes[[int]$record + 6]
        $kind = [int]$saveBytes[[int]$record + 7]
        if ($kind -lt 0 -or $kind -ge $script:EntryKindNames.Length) { throw "tipo de entrada desconocido en '$name': $kind" }
        if ($codec -lt 0 -or $codec -ge $script:EntryCodecNames.Length) { throw "codec desconocido en '$name': $codec" }
        $entry = [pscustomobject]@{
            Name       = $name
            Kind       = $kind
            Codec      = $codec
            RawSize    = [BitConverter]::ToUInt64($saveBytes, [int]$record + 8)
            StoredSize = [BitConverter]::ToUInt64($saveBytes, [int]$record + 16)
            Offset     = [BitConverter]::ToUInt64($saveBytes, [int]$record + 24)
        }
        if ($entry.Offset + $entry.StoredSize -gt $saveBytes.Length) {
            throw "contenedor .raisave truncado: falta la entrada '$name'"
        }
        $entries.Add($entry)
    }

    foreach ($entry in $entries) {
        $data = Expand-ContainerEntry $saveBytes $entry
        $payloadFiles.Add(@{ Name = $entry.Name; Data = $data })
        if ($entry.Name -eq "manifest.json") {
            try {
                $info = Get-RaisaveManifestInfo $data
                if ($null -ne $info) {
                    $detectedType = $info["type"]
                    $detectedStyle = $info["gameStyle"]
                }
            } catch {
                Write-Warning "[build-game] no se pudo leer type/gameStyle del manifiesto: $($_.Exception.Message)"
            }
        }
    }
} elseif ($saveBytes[0] -eq 0x50 -and $saveBytes[1] -eq 0x4B) {
    # Legacy .save ZIP: imported once, same as the editor does on open.
    Add-Type -AssemblyName System.IO.Compression.FileSystem -ErrorAction SilentlyContinue | Out-Null
    $archive = [System.IO.Compression.ZipFile]::OpenRead($SavePath)
    try {
        $seen = @{}
        foreach ($zipEntry in $archive.Entries) {
            $name = $zipEntry.FullName.Replace("\", "/")
            if ([string]::IsNullOrEmpty($name) -or $name.EndsWith("/")) { continue }
            if (-not (Test-SafeEntryName $name)) { throw "nombre de entrada invalido en el ZIP: '$name'" }
            if ($seen.ContainsKey($name)) { throw "entrada duplicada en el ZIP: '$name'" }
            $seen[$name] = $true
            $stream = $zipEntry.Open()
            try {
                $memory = [IO.MemoryStream]::new()
                $stream.CopyTo($memory)
                $data = $memory.ToArray()
            } finally {
                $stream.Dispose()
            }
            $payloadFiles.Add(@{ Name = $name; Data = $data })
            $entries.Add([pscustomobject]@{
                Name       = $name
                Kind       = [Array]::IndexOf($script:EntryKindNames, (Get-EntryKindByPath $name))
                Codec      = 0
                RawSize    = [long]$data.Length
                StoredSize = [long]$data.Length
                Offset     = 0
            })
            if ($name -eq "manifest.json") {
                try {
                    $info = Get-RaisaveManifestInfo $data
                    if ($null -ne $info) {
                        $detectedType = $info["type"]
                        $detectedStyle = $info["gameStyle"]
                    }
                } catch {
                    Write-Warning "[build-game] no se pudo leer type/gameStyle del manifiesto: $($_.Exception.Message)"
                }
            }
        }
    } finally {
        $archive.Dispose()
    }
} else {
    throw "'$SavePath' no es un contenedor .raisave (RAIS) ni un .save ZIP legacy (PK)"
}

if ($entries.Count -eq 0) { throw "el save no contiene entradas" }
if (-not ($entries | Where-Object { $_.Name -eq "manifest.json" })) {
    throw "el save no contiene manifest.json"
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
# Assemble <Out>/ (exe + unpacked payload) and the texture step
# ---------------------------------------------------------------------------

if (Test-Path $OutFull) { Remove-Item $OutFull -Recurse -Force }
$payloadDir = Join-Path $OutFull "game"
New-Item -ItemType Directory -Path $payloadDir -Force | Out-Null

Copy-Item $sourceExe (Join-Path $OutFull $exeName)

$separator = [IO.Path]::DirectorySeparatorChar
foreach ($file in $payloadFiles) {
    $relative = $file.Name.Replace("/", $separator)
    $destination = Join-Path $payloadDir $relative
    $parent = Split-Path -Parent $destination
    if ($parent) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    [IO.File]::WriteAllBytes($destination, $file.Data)
}

# Copy runtime engine assets needed by the standalone game. Only bundled
# precooked assets are shipped (no source .glb/fonts/i18n repo copies).
# Copies go under <Out>/assets so the runtime finds them next to the executable.
$runtimeAssetsDir = Join-Path $OutFull "assets"
if ($engineFinal -eq "3D") {
    $modelsOut = Join-Path $runtimeAssetsDir "Models"
    New-Item -ItemType Directory -Path $modelsOut -Force | Out-Null
    foreach ($name in @("player_demo_model.raiasset", "pbr_velociraptor_animated.raiasset")) {
        $src = Join-Path $root "assets\Models\$name"
        if (Test-Path $src -PathType Leaf) {
            Copy-Item $src (Join-Path $modelsOut $name) -Force
            Write-Host "==> asset runtime incluido: assets/Models/$name"
        }
    }
    foreach ($name in @("Brick_Wall_BaseColor.jpg", "FootBall_BaseColor.jpg")) {
        $src = Join-Path $root "assets\$name"
        if (Test-Path $src -PathType Leaf) {
            Copy-Item $src (Join-Path $runtimeAssetsDir $name) -Force
            Write-Host "==> asset runtime incluido: assets/$name"
        }
    }
}

$texturePaths = @(
    $payloadFiles | ForEach-Object {
        $extension = [IO.Path]::GetExtension($_.Name).ToLowerInvariant()
        if ($script:TextureExtensions -contains $extension) { $_.Name }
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
    sourceSave         = [IO.Path]::GetFileName($SavePath)
    sourceSaveSha256   = (Get-FileHash $SavePath -Algorithm SHA256).Hash.ToLowerInvariant()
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
        $entries | ForEach-Object {
            [ordered]@{
                path       = $_.Name
                kind       = $script:EntryKindNames[$_.Kind]
                codec      = $script:EntryCodecNames[$_.Codec]
                size       = [long]$_.RawSize
                storedSize = [long]$_.StoredSize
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
    # Insert project right after sourceSaveSha256 for readability.
    $reordered = [ordered]@{}
    foreach ($key in $buildDoc.Keys) {
        $reordered[$key] = $buildDoc[$key]
        if ($key -eq "sourceSaveSha256") { $reordered["project"] = $project }
    }
    $buildDoc = $reordered
}

$buildDoc | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $OutFull "build.json") -Encoding utf8

if ($Installer) {
    $stem = [IO.Path]::GetFileNameWithoutExtension($SavePath)
    $resolvedPackId = if ($PackId) { $PackId } else {
        $sanitized = ($stem -replace '[^A-Za-z0-9 _-]', '-').Trim('-', ' ')
        if ($sanitized) { $sanitized } else { "rai-game" }
    }
    $resolvedPackTitle = if ($PackTitle) { $PackTitle } else { $resolvedPackId }
    $resolvedInstallerOut = if ($InstallerOut) { [IO.Path]::GetFullPath($InstallerOut) } else { Join-Path $OutFull "installer" }
    Invoke-GameInstaller -BuildDir $OutFull -ExeName $exeName -InstallerOutDir $resolvedInstallerOut `
        -ResolvedPackId $resolvedPackId -ResolvedPackTitle $resolvedPackTitle
}

Write-Host "==> build de juego listo en $OutFull"
Write-Host "    ejecutable: $(Join-Path $OutFull $exeName) ($($entries.Count) entradas, compresion de texturas: $compressionProfile)"
Write-Host "    manifiesto: $(Join-Path $OutFull 'build.json')"
