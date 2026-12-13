# Allocator A/B harness (generic; originally used for the reverted mimalloc A/B).
#
# Runs the release standalone 3D engine (`rai_engine_3d`) N times under fixed
# conditions: same scene load, RAI_VK_SYNC_FRAMES=0 / validation check off,
# target_fps=1000 by default, warm-up samples dropped, steady-state window =
# the remaining 1 Hz samples. Parses `debug_metrics` from stdout and samples
# the process WorkingSet64 during that window.
#
# Metrics honesty: the verdict basis is derived `1000/fps` (`fps` is a 1 s
# average). Raw `frame_time_ms` is reported only as a secondary metric: it is
# the *instantaneous* last-frame time sampled at 1 Hz, so it is noisy.
#
# Validity guards (a run failing any guard is INVALID, excluded from the
# pooled stats, and makes the script exit 1):
#   - fewer than 3 steady samples;
#   - fps_mean > 0.9 * TargetFps (cap binding: the measurement would just
#     reflect the cap period, not the workload);
#   - combined stdout/stderr log matches 'no parseado|parse error|L.*mite de FPS'
#     (same Select-String style as particles-perf.ps1; '.*' tolerates the
#     console-encoding transcoding of the accented word), except the exact
#     expected confirmation 'Límite de FPS actualizado: <TargetFps>' ('sin
#     límite' when TargetFps=0) that the engine logs on a successful
#     set_target_fps; a missing or different confirmation is also invalid.
#
# Provenance: the engine binary SHA256 is printed at start and in SUMMARY,
# and one CSV row per run (valid or invalid) is appended to
# %TEMP%\rai_allocator_perf.csv (label, sha256, derived p50/p95/min/max,
# secondary frame p50, RSS median, valid flag + reasons, fps_mean, log path).
#
# Config bias: this script runs ONE label/binary per invocation and does NOT
# switch or rebuild the allocator (or any other configuration) itself; the
# caller rebuilds between configurations and passes -Label/-BinaryPath. To
# avoid time/order bias the operator MUST alternate configurations between
# invocations (A B A B ...), not run all runs of A and then all runs of B.
# If the binary is missing it is built in release mode (target-release).
#
# Usage:
#   pwsh -File scripts/allocator-perf.ps1 -Label mimalloc-on
#   pwsh -File scripts/allocator-perf.ps1 -Label mimalloc-off -Runs 3
#   pwsh -File scripts/allocator-perf.ps1 -Label other -BinaryPath <path-to-other-exe>

param(
    [string]$Label = "run",
    [int]$Runs = 3,
    [double]$WarmupSeconds = 5.0,
    [double]$MeasureSeconds = 12.0,
    # 1000 (not 240): at a low cap the frame time is the cap period, which
    # masks any allocator/workload difference. 1000 makes the loop
    # workload-bound so frame time reflects real per-frame cost.
    [int]$TargetFps = 1000,
    [string]$BinaryPath = ""
)

$ErrorActionPreference = "Stop"

$engineRoot = Join-Path $PSScriptRoot ".."
$env:CARGO_TARGET_DIR = Join-Path $engineRoot "target-release"
if (-not $BinaryPath) {
    $BinaryPath = Join-Path $engineRoot "target-release\release\rai_engine_3d.exe"
}
if (-not (Test-Path $BinaryPath)) {
    Write-Host "[alloc-perf] binary missing, building release: $BinaryPath"
    Push-Location $engineRoot
    cargo build -p rai-engine-3d --bin rai_engine_3d --release
    $code = $LASTEXITCODE
    Pop-Location
    if ($code -ne 0) { Write-Error "Release build failed (exit $code)." }
}
$binItem = Get-Item $BinaryPath
$binarySha256 = (Get-FileHash -Path $BinaryPath -Algorithm SHA256).Hash
$csvPath = Join-Path $env:TEMP "rai_allocator_perf.csv"
Write-Host ("[alloc-perf] label={0} binary={1} built={2:yyyy-MM-dd HH:mm:ss} sha256={3} runs={4} warmup={5}s measure={6}s target_fps={7} csv={8}" -f `
    $Label, $BinaryPath, $binItem.LastWriteTime, $binarySha256, $Runs, $WarmupSeconds, $MeasureSeconds, $TargetFps, $csvPath)

function Get-Percentile {
    param([double[]]$Values, [double]$Percent)
    if (-not $Values -or $Values.Count -eq 0) { return $null }
    $sorted = @($Values | Sort-Object)
    if ($sorted.Count -eq 1) { return [double]$sorted[0] }
    $rank = ($Percent / 100.0) * ($sorted.Count - 1)
    $lo = [math]::Floor($rank)
    $hi = [math]::Ceiling($rank)
    if ($lo -eq $hi) { return [double]$sorted[$lo] }
    $frac = $rank - $lo
    return [double]$sorted[$lo] + $frac * ([double]$sorted[$hi] - [double]$sorted[$lo])
}

function Get-Median {
    param([double[]]$Values)
    return Get-Percentile -Values $Values -Percent 50
}

function Invoke-OneRun {
    param([int]$Index)

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $BinaryPath
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardError = $true
    $psi.RedirectStandardOutput = $true
    $psi.UseShellExecute = $false
    $psi.WorkingDirectory = $engineRoot
    # Realistic profile, same as particles-perf.ps1.
    $env:RAI_VK_SYNC_FRAMES = "0"
    . (Join-Path $PSScriptRoot "vulkan-validation.ps1")
    $validationState = Set-RaiVulkanValidation -Enabled $false

    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $proc = [System.Diagnostics.Process]::Start($psi)
    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()

    try {
        # Fixed scene load for every run/configuration.
        $proc.StandardInput.WriteLine('{"cmd":"set_target_fps","fps":' + $TargetFps + '}')
        $proc.StandardInput.WriteLine('{"cmd":"set_particle_environment","kind":"rain","intensity":1.0}')
        $proc.StandardInput.Flush()
        Start-Sleep -Seconds 1
        $proc.StandardInput.WriteLine('{"cmd":"add_particle_emitter","material":"fire","position":[0,0.4,0]}')
        $proc.StandardInput.WriteLine('{"cmd":"add_particle_emitter","material":"smoke","position":[2,0.4,0]}')
        $proc.StandardInput.WriteLine('{"cmd":"add_particle_emitter","material":"sand","position":[-2,2,0]}')
        $proc.StandardInput.WriteLine('{"cmd":"add_particle_emitter","material":"water","position":[3,2,0]}')
        $proc.StandardInput.Flush()

        # Warm-up: template load + shader compilation; not measured.
        $remaining = $WarmupSeconds - $watch.Elapsed.TotalSeconds
        if ($remaining -gt 0) { Start-Sleep -Seconds $remaining }

        # Steady-state window: sample WorkingSet64 every 500 ms.
        $rssSamples = @()
        $measureWatch = [System.Diagnostics.Stopwatch]::StartNew()
        while ($measureWatch.Elapsed.TotalSeconds -lt $MeasureSeconds) {
            if ($proc.HasExited) { break }
            try {
                $proc.Refresh()
                $rssSamples += [double]$proc.WorkingSet64
            } catch {
                # Process may exit between HasExited and Refresh; stop sampling.
                break
            }
            Start-Sleep -Milliseconds 500
        }

        if (-not $proc.HasExited) {
            $proc.StandardInput.WriteLine('{"cmd":"shutdown"}')
            $proc.StandardInput.Flush()
        }
    } finally {
        if (-not $proc.WaitForExit(20000)) {
            Write-Host "[alloc-perf] run $Index did not answer shutdown; killing."
            $proc.Kill()
        }
    }
    Restore-RaiVulkanValidation -State $validationState

    $stdout = $stdoutTask.Result
    $stderr = $stderrTask.Result
    $logPath = Join-Path $env:TEMP ("rai_allocator_perf_{0}_run{1}.log" -f $Label, $Index)
    Set-Content -Path $logPath -Value ($stdout + "`n=== STDERR ===`n" + $stderr)

    # Parse debug_metrics (1 Hz). Steady window = drop the warm-up samples.
    $all = @()
    foreach ($line in ($stdout -split "`n")) {
        if ($line -match '"frame_time_ms":([0-9.\-]+)') {
            $frameMs = [double]::Parse($Matches[1], [System.Globalization.CultureInfo]::InvariantCulture)
            $fps = $null
            if ($line -match '"fps":([0-9.\-]+)') {
                $fps = [double]::Parse($Matches[1], [System.Globalization.CultureInfo]::InvariantCulture)
            }
            $all += @{ frame_ms = $frameMs; fps = $fps }
        }
    }
    $drop = [int][math]::Ceiling($WarmupSeconds)
    $steady = @()
    if ($all.Count -gt $drop) { $steady = @($all | Select-Object -Skip $drop) }

    # Validity grep on the combined log (same style as particles-perf.ps1).
    # The engine logs 'Límite de FPS actualizado: <fps>' on every successful
    # set_target_fps, so only that exact expected line is allowed; parse
    # errors or any other FPS-limit line (missing/different/clamped) fail.
    # 'L.*mite' instead of the accented word: engine output is transcoded
    # through the console encoding, so a literal 'í' may not match the log.
    $expectedFpsLimit = if ($TargetFps -eq 0) { 'L.*mite de FPS actualizado: sin' } else { "L.*mite de FPS actualizado:\s*$TargetFps\b" }
    $logHits = @(Select-String -Path $logPath -Pattern "no parseado|parse error|L.*mite de FPS" | ForEach-Object { $_.Line.Trim() })
    $badLogHits = @($logHits | Where-Object { $_ -notmatch $expectedFpsLimit })
    $fpsLimitConfirmed = @($logHits | Where-Object { $_ -match $expectedFpsLimit }).Count -gt 0

    return @{
        index = $Index
        exit_code = $proc.ExitCode
        all_count = $all.Count
        steady = $steady
        rss = @($rssSamples)
        log = $logPath
        invalid_log_hits = @($badLogHits)
        fps_limit_confirmed = $fpsLimitConfirmed
    }
}

$runResults = @()
$pooledFrame = @()
$pooledDerived = @()
$runRssMedians = @()
$runDerivedP50s = @()
$failed = $false

for ($i = 1; $i -le $Runs; $i++) {
    $r = Invoke-OneRun -Index $i
    $frames = @($r.steady | ForEach-Object { [double]$_.frame_ms })
    $derived = @($r.steady | Where-Object { $_.fps -gt 0 } | ForEach-Object { 1000.0 / [double]$_.fps })
    $fpsVals = @($r.steady | Where-Object { $_.fps -ne $null } | ForEach-Object { [double]$_.fps })
    $fpsMean = if ($fpsVals.Count -gt 0) { ($fpsVals | Measure-Object -Average).Average } else { $null }
    $rssMedian = Get-Median -Values ([double[]]$r.rss)
    $rssMedianMb = if ($null -ne $rssMedian) { $rssMedian / 1MB } else { $null }
    $derivedP50 = Get-Percentile -Values ([double[]]$derived) -Percent 50
    $derivedP95 = Get-Percentile -Values ([double[]]$derived) -Percent 95
    $derivedMin = if ($derived.Count -gt 0) { ($derived | Measure-Object -Minimum).Minimum } else { $null }
    $derivedMax = if ($derived.Count -gt 0) { ($derived | Measure-Object -Maximum).Maximum } else { $null }

    $reasons = @()
    if ($r.steady.Count -lt 3) { $reasons += "steady_samples<3" }
    if ($fpsVals.Count -eq 0) {
        $reasons += "no_fps_samples"
    } elseif ($TargetFps -gt 0 -and $fpsMean -gt 0.9 * $TargetFps) {
        $reasons += ("fps_mean>{0:N1}>0.9*target_fps({1})" -f $fpsMean, $TargetFps)
    }
    if ($r.invalid_log_hits.Count -gt 0) { $reasons += "log_pattern_match" }
    if (-not $r.fps_limit_confirmed) { $reasons += "fps_limit_not_confirmed" }
    if ($r.exit_code -ne 0) { $reasons += "exit_code_nonzero" }
    $valid = $reasons.Count -eq 0

    # One CSV row per run, valid or invalid (append; header on first row).
    $row = [pscustomobject][ordered]@{
        timestamp_utc = (Get-Date).ToUniversalTime().ToString("o")
        label = $Label
        run = $i
        binary_sha256 = $binarySha256
        valid = $valid
        reasons = ($reasons -join ";")
        steady_samples = $r.steady.Count
        all_samples = $r.all_count
        target_fps = $TargetFps
        fps_mean = $fpsMean
        derived_p50_ms = $derivedP50
        derived_p95_ms = $derivedP95
        derived_min_ms = $derivedMin
        derived_max_ms = $derivedMax
        frame_p50_ms_secondary = (Get-Percentile -Values ([double[]]$frames) -Percent 50)
        rss_median_mb = $rssMedianMb
        exit_code = $r.exit_code
        log = $r.log
    }
    if (Test-Path $csvPath) {
        $row | Export-Csv -Path $csvPath -Append
    } else {
        $row | Export-Csv -Path $csvPath
    }

    if (-not $valid) {
        Write-Host ("[alloc-perf] run {0}/{1}: INVALID reasons={2} steady_samples={3} all_samples={4} fps_mean={5:N1} exit={6} log={7}" -f `
            $i, $Runs, ($reasons -join ";"), $r.steady.Count, $r.all_count, $fpsMean, $r.exit_code, $r.log)
        $r.invalid_log_hits | Select-Object -First 3 | ForEach-Object { Write-Host ("[alloc-perf]   invalid log line: {0}" -f $_) }
        $failed = $true
        continue
    }

    $pooledFrame += $frames
    $pooledDerived += $derived
    $runDerivedP50s += $derivedP50
    if ($null -ne $rssMedian) { $runRssMedians += $rssMedian }

    Write-Host ("[alloc-perf] run {0}/{1}: VALID steady={2} derived_p50={3:N3}ms derived_min={4:N3}ms derived_max={5:N3}ms derived_p95={6:N3}ms fps_mean={7:N1} rss_median_mb={8:N1} rss_samples={9} exit={10} frame_p50_secondary={11:N3}ms frame_p95_secondary={12:N3}ms (frame_time_ms = instantaneous 1Hz sample)" -f `
        $i, $Runs, $r.steady.Count,
        $derivedP50, $derivedMin, $derivedMax, $derivedP95,
        $fpsMean, $rssMedianMb, $r.rss.Count, $r.exit_code,
        (Get-Percentile -Values ([double[]]$frames) -Percent 50),
        (Get-Percentile -Values ([double[]]$frames) -Percent 95))
    $runResults += $r
}

if ($failed -or $runResults.Count -eq 0) {
    Write-Host "[alloc-perf] FAILED: at least one run was INVALID (see reasons above). CSV: $csvPath"
    exit 1
}

$rssMedianOfRuns = Get-Median -Values ([double[]]$runRssMedians)
$derivedPooledMin = ($pooledDerived | Measure-Object -Minimum).Minimum
$derivedPooledMax = ($pooledDerived | Measure-Object -Maximum).Maximum
$derivedP50AcrossRunsMin = ($runDerivedP50s | Measure-Object -Minimum).Minimum
$derivedP50AcrossRunsMax = ($runDerivedP50s | Measure-Object -Maximum).Maximum
Write-Host ("[alloc-perf] SUMMARY label={0} sha256={1} runs_ok={2}/{3} pooled_n={4} basis=derived_1000/fps derived_p50_ms={5:N3} derived_p95_ms={6:N3} derived_min_ms={7:N3} derived_max_ms={8:N3} derived_p50_across_runs_min_ms={9:N3} derived_p50_across_runs_max_ms={10:N3} rss_median_of_runs_mb={11:N1} rss_run_medians_mb={12} frame_p50_ms_secondary={13:N3} frame_p95_ms_secondary={14:N3}" -f `
    $Label, $binarySha256, $runResults.Count, $Runs, $pooledDerived.Count,
    (Get-Percentile ([double[]]$pooledDerived) 50), (Get-Percentile ([double[]]$pooledDerived) 95),
    $derivedPooledMin, $derivedPooledMax, $derivedP50AcrossRunsMin, $derivedP50AcrossRunsMax,
    $(if ($null -ne $rssMedianOfRuns) { $rssMedianOfRuns / 1MB } else { "n/a" }),
    (($runRssMedians | ForEach-Object { "{0:N1}" -f ($_ / 1MB) }) -join ","),
    (Get-Percentile ([double[]]$pooledFrame) 50), (Get-Percentile ([double[]]$pooledFrame) 95))
Write-Host "[alloc-perf] Note: judge A/B on derived_* (1000/fps, 1s average); frame_*_secondary are instantaneous 1Hz last-frame samples. CSV: $csvPath"
Write-Host "[alloc-perf] Reminder: alternate configurations between invocations (A B A B ...), do not batch all runs of one config."
exit 0
