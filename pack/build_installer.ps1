# Package the built Rust CEF app into the self-extracting YTMusic_Setup.exe.
#
# Layout of the payload and of the produced setup executable:
#   payload.zip: [ YTMusicLauncher.exe ][ app-<version>\... ]
#   setup.exe:   [ YouTubeMusic_Setup.exe ][ payload.zip ][ "YTMZIP01" ][ zip length u64 LE ]
#
# This script only packages existing build artifacts. Use rust\build.ps1 to build
# the app, launcher and installer from source first.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File pack\build_installer.ps1 [-Configuration Release] [-Output YTMusic_Setup.exe]

param(
    [ValidateSet('Debug', 'Release')]
    [string]$Configuration = 'Release',
    [string]$Output
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$configName = $Configuration.ToLowerInvariant()
$targetDir = Join-Path $root "rust\target\$configName"
$installerDir = Join-Path $root "rust\installer\target\$configName"
$staging = Join-Path $PSScriptRoot 'staging'
$payload = Join-Path $PSScriptRoot 'payload.zip'
if (-not $Output) {
    $Output = Join-Path $root 'YTMusic_Setup.exe'
}

if (-not (Test-Path $targetDir)) {
    throw "Build output not found: $targetDir. Run 'rust\build.ps1 -CefDir <cef-dir>' first."
}

$appExe = Join-Path $targetDir 'ytmusic.exe'
$launcherExe = Join-Path $targetDir 'YTMusicLauncher.exe'
$setupExe = Join-Path $installerDir 'YouTubeMusic_Setup.exe'

foreach ($required in @($appExe, $launcherExe, $setupExe)) {
    if (-not (Test-Path $required)) {
        throw "Missing build artifact: $required"
    }
}

$cargoVersion = (Select-String -Path (Join-Path $root 'rust\Cargo.toml') -Pattern '^version = "(.+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value
$versionFile = Join-Path $root 'version.txt'
if (-not (Test-Path $versionFile)) {
    throw "version.txt not found at $versionFile"
}
$versionTxt = (Get-Content $versionFile -TotalCount 1).Trim()
if ($cargoVersion -ne $versionTxt) {
    throw "rust\Cargo.toml version ($cargoVersion) and version.txt ($versionTxt) differ."
}

# CEF runtime files that must ship next to the app executable.
$runtimeFiles = @(
    'libcef.dll',
    'chrome_elf.dll',
    'chrome_100_percent.pak',
    'chrome_200_percent.pak',
    'resources.pak',
    'icudtl.dat',
    'v8_context_snapshot.bin',
    'vk_swiftshader.dll',
    'vk_swiftshader_icd.json',
    'vulkan-1.dll',
    'd3dcompiler_47.dll',
    'dxcompiler.dll'
)

foreach ($name in $runtimeFiles) {
    $path = Join-Path $targetDir $name
    if (-not (Test-Path $path)) {
        throw "Missing CEF runtime file: $path"
    }
}

$locales = Join-Path $targetDir 'locales'
if (-not (Test-Path $locales)) {
    throw "Missing locales directory: $locales"
}

Write-Host "Staging YTMusic $cargoVersion from $targetDir"

if (Test-Path $staging) { Remove-Item $staging -Recurse -Force }
$appDir = Join-Path $staging "app-$cargoVersion"
New-Item -ItemType Directory -Path $appDir -Force | Out-Null

Copy-Item -Path $appExe -Destination (Join-Path $appDir 'YTMusic.exe') -Force
foreach ($name in $runtimeFiles) {
    Copy-Item -Path (Join-Path $targetDir $name) -Destination $appDir -Force
}
Copy-Item -Path $locales -Destination (Join-Path $appDir 'locales') -Recurse -Force
Copy-Item -Path $launcherExe -Destination $staging -Force

Write-Host "Creating payload archive"
& (Join-Path $PSScriptRoot 'compress_payload.ps1') -Source $staging -Destination $payload

$zipLength = (Get-Item $payload).Length
Write-Host ("Payload size: {0:N0} bytes" -f $zipLength)

Write-Host "Writing $Output"
if (Test-Path $Output) { Remove-Item $Output -Force }
Copy-Item -Path $setupExe -Destination $Output -Force

$magic = [System.Text.Encoding]::ASCII.GetBytes('YTMZIP01')
$lengthBytes = [BitConverter]::GetBytes([uint64]$zipLength)  # little-endian on x64

$out = [System.IO.File]::Open($Output, [System.IO.FileMode]::Append, [System.IO.FileAccess]::Write)
try {
    $in = [System.IO.File]::OpenRead($payload)
    try { $in.CopyTo($out) } finally { $in.Dispose() }
    $out.Write($magic, 0, $magic.Length)
    $out.Write($lengthBytes, 0, $lengthBytes.Length)
} finally {
    $out.Dispose()
}

Remove-Item $staging -Recurse -Force
Remove-Item $payload -Force

$final = Get-Item $Output
Write-Host ("Created {0} ({1:N0} bytes)" -f $final.FullName, $final.Length)
