<#
.SYNOPSIS
    Download and extract libmpv-2.dll (x86_64 Windows) into vendor/mpv/.
#>
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$OutDir = Join-Path $RepoRoot "vendor\mpv"
$Archive = Join-Path $OutDir "mpv-dev.7z"

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Write-Host "Querying latest shinchiro/mpv-winbuild-cmake release..."
$Release = Invoke-RestMethod `
    -Uri "https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest" `
    -Headers @{ "User-Agent" = "EasyMV-Setup" }

$Asset = $Release.assets |
    Where-Object { $_.name -like "mpv-dev-x86_64-*" -and $_.name -notlike "*v3*" } |
    Select-Object -First 1

if (-not $Asset) {
    throw "Could not find mpv-dev-x86_64 asset in release $($Release.tag_name)"
}

Write-Host "Downloading $($Asset.name)..."
$ProgressPreference = "SilentlyContinue"
Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $Archive -Headers @{ "User-Agent" = "EasyMV-Setup" }

Write-Host "Extracting to $OutDir..."
tar.exe -xf $Archive -C $OutDir
if ($LASTEXITCODE -ne 0) {
    throw "tar.exe extraction failed with exit code $LASTEXITCODE"
}

Remove-Item -Force $Archive
Write-Host "Done! libmpv-2.dll is ready at $(Join-Path $OutDir 'libmpv-2.dll')"
