<#
.SYNOPSIS
  Builds YTMusic: the app folder, the update package and the setup program.

.PARAMETER CefDir
  Folder with the CEF runtime files (libcef.dll, *.pak, icudtl.dat, locales\, ...).
  Use the CEF distribution that matches the cef crate version in Cargo.toml.

.OUTPUTS
  dist\YTMusic_App.zip            (not published any more; kept for manual use)
  dist\YouTubeMusic_Setup.exe     (upload this to the GitHub release)
  dist\YTMusicLauncher.exe, dist\app-<version>\  (for testing)
#>
param(
    [Parameter(Mandatory = $true)][string]$CefDir
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'stage'

$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value
$versionTxtPath = Join-Path (Split-Path -Parent $root) 'version.txt'
if (-not (Test-Path $versionTxtPath)) {
    throw "version.txt not found at $versionTxtPath"
}
$versionTxt = (Get-Content $versionTxtPath -TotalCount 1).Trim()
if ($version -ne $versionTxt) {
    throw "Cargo.toml version ($version) and version.txt ($versionTxt) differ."
}
Write-Host "Building YTMusic $version"

Remove-Item -Recurse -Force $dist -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $stage | Out-Null

# 1) App and launcher
Push-Location $root
cargo build --release
Pop-Location

$appDir = Join-Path $stage "app-$version"
New-Item -ItemType Directory -Force -Path $appDir | Out-Null
Copy-Item (Join-Path $root 'target\release\ytmusic.exe') (Join-Path $appDir 'YTMusic.exe')
Copy-Item (Join-Path $CefDir '*') $appDir -Recurse -Force
Copy-Item (Join-Path $root 'target\release\YTMusicLauncher.exe') $stage

# 2) Update package: app files at the top level (kept for manual/alternative use)
Compress-Archive -Path (Join-Path $appDir '*') -DestinationPath (Join-Path $dist 'YTMusic_App.zip') -Force

# 3) Installer payload: launcher + app-<version>\ folder
$payload = Join-Path $dist 'payload.zip'
& (Join-Path (Split-Path -Parent $root) 'pack\compress_payload.ps1') -Source $stage -Destination $payload

# 4) Setup = installer exe + payload appended with the footer the installer reads
Push-Location (Join-Path $root 'installer')
cargo build --release
Pop-Location
$setup = Join-Path $dist 'YouTubeMusic_Setup.exe'
Copy-Item (Join-Path $root 'installer\target\release\YouTubeMusic_Setup.exe') $setup

$magic = [System.Text.Encoding]::ASCII.GetBytes('YTMZIP01')
$zipBytes = [System.IO.File]::ReadAllBytes($payload)
$lenBytes = [BitConverter]::GetBytes([uint64]$zipBytes.Length)  # little-endian on x64
$stream = [System.IO.File]::Open($setup, 'Append')
$stream.Write($zipBytes, 0, $zipBytes.Length)
$stream.Write($magic, 0, $magic.Length)
$stream.Write($lenBytes, 0, $lenBytes.Length)
$stream.Close()
Remove-Item $payload

Write-Host ""
Write-Host "Done:"
Write-Host "  $setup"
Write-Host "  $(Join-Path $dist 'YTMusic_App.zip')"
Write-Host "Upload both to the GitHub release (latest) and set version.txt to $version."
