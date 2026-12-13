# Shared helper: temporarily set the persisted Vulkan validation check.
#
# The validation layer is chosen when the VkInstance is created from the
# persisted `vulkanValidation` key in settings.json (see
# rai_engine_core::preferences). Diagnostic scripts therefore flip that key
# before launching the standalone engine and restore the original file
# afterwards.
#
# Usage (dot-source from a sibling script):
#   . (Join-Path $PSScriptRoot "vulkan-validation.ps1")
#   $validationState = Set-RaiVulkanValidation -Enabled $false
#   ... run the engine ...
#   Restore-RaiVulkanValidation -State $validationState

function Get-RaiSettingsPath {
    # Mirrors rai_engine_core::platform::user_data_dir (Windows branch).
    $appdata = $env:APPDATA
    if ([string]::IsNullOrEmpty($appdata)) { $appdata = $env:HOME }
    if ([string]::IsNullOrEmpty($appdata)) { $appdata = "." }
    foreach ($name in @("RAI-ENGINE", "rai-engine")) {
        $dir = Join-Path $appdata $name
        if (Test-Path $dir) { return (Join-Path $dir "settings.json") }
    }
    return (Join-Path (Join-Path $appdata "RAI-ENGINE") "settings.json")
}

function Set-RaiVulkanValidation {
    param([Parameter(Mandatory = $true)][bool]$Enabled)

    $path = Get-RaiSettingsPath
    $existed = Test-Path $path
    $content = $null
    if ($existed) { $content = Get-Content -Path $path -Raw }

    $settings = $null
    if ($existed -and -not [string]::IsNullOrWhiteSpace($content)) {
        try { $settings = $content | ConvertFrom-Json } catch { $settings = $null }
    }
    if ($null -eq $settings -or $settings -isnot [System.Management.Automation.PSCustomObject]) {
        $settings = [pscustomobject]@{}
    }
    $settings | Add-Member -NotePropertyName "vulkanValidation" -NotePropertyValue $Enabled -Force

    $parent = Split-Path $path -Parent
    if (-not (Test-Path $parent)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    $settings | ConvertTo-Json -Depth 10 | Set-Content -Path $path -Encoding UTF8

    return [pscustomobject]@{ Path = $path; Existed = $existed; Content = $content }
}

function Restore-RaiVulkanValidation {
    param([Parameter(Mandatory = $true)]$State)

    if ($State.Existed) {
        Set-Content -Path $State.Path -Value $State.Content -Encoding UTF8 -NoNewline
    } else {
        Remove-Item -Path $State.Path -ErrorAction SilentlyContinue
    }
}
