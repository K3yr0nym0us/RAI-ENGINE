# Generates assets/RAI-ENGINE.ico from assets/RAI-ENGINE-LOGO.png.
# Multi-size (16, 24, 32, 48, 64, 128, 256) Windows icon with PNG-compressed
# frames (supported since Windows Vista). Run manually when the logo changes:
#   pwsh scripts/generate-app-icon.ps1
param(
    [string]$Source = "",
    [string]$Output = ""
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
if (-not $Source) { $Source = Join-Path $root "assets/RAI-ENGINE-LOGO.png" }
if (-not $Output) { $Output = Join-Path $root "assets/RAI-ENGINE.ico" }

$sizes = @(16, 24, 32, 48, 64, 128, 256)
$img = [System.Drawing.Image]::FromFile($Source)
try {
    $frames = [System.Collections.Generic.List[byte[]]]::new()
    foreach ($size in $sizes) {
        $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        try {
            $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
            $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
            $g.Clear([System.Drawing.Color]::Transparent)
            $g.DrawImage($img, 0, 0, $size, $size)
        } finally {
            $g.Dispose()
        }
        $ms = New-Object System.IO.MemoryStream
        try {
            $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
            $frames.Add($ms.ToArray())
        } finally {
            $ms.Dispose()
            $bmp.Dispose()
        }
    }
} finally {
    $img.Dispose()
}

$out = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $out
$w.Write([uint16]0)                  # reserved
$w.Write([uint16]1)                  # type: icon
$w.Write([uint16]$frames.Count)      # image count
$offset = 6 + 16 * $frames.Count
for ($i = 0; $i -lt $frames.Count; $i++) {
    $size = $sizes[$i]
    $dim = if ($size -ge 256) { 0 } else { $size }
    $w.Write([byte]$dim)             # width (0 = 256)
    $w.Write([byte]$dim)             # height (0 = 256)
    $w.Write([byte]0)                # palette colors
    $w.Write([byte]0)                # reserved
    $w.Write([uint16]1)              # color planes
    $w.Write([uint16]32)             # bits per pixel
    $w.Write([uint32]$frames[$i].Length)
    $w.Write([uint32]$offset)
    $offset += $frames[$i].Length
}
foreach ($frame in $frames) { $w.Write($frame) }
$w.Flush()

$dir = Split-Path -Parent $Output
if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
[System.IO.File]::WriteAllBytes($Output, $out.ToArray())
$w.Dispose()
$out.Dispose()
Write-Host "==> icono generado: $Output ($($sizes -join ', ') px)"
