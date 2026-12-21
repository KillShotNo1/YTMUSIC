param(
    [string]$Destination = (Join-Path $PSScriptRoot "..\ChromiumRuntime")
)

$ErrorActionPreference = "Stop"
$version = "158.0.4370.45"
$url = "https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/4fe269a2-de5a-488b-b6a0-9d9a42d641b8/Microsoft.WebView2.FixedVersionRuntime.$version.x64.cab"
$root = [System.IO.Path]::GetFullPath($Destination)
$exe = Join-Path $root "msedgewebview2.exe"

if (Test-Path -LiteralPath $exe) {
    Write-Host "Bundled Chromium runtime is already available: $root"
    exit 0
}

$downloadDir = Join-Path $PSScriptRoot "..\deps"
$cab = Join-Path $downloadDir "Microsoft.WebView2.FixedVersionRuntime.$version.x64.cab"
New-Item -ItemType Directory -Force -Path $downloadDir, $root | Out-Null

Write-Host "Downloading WebView2 Fixed Version Runtime $version (x64)..."
Invoke-WebRequest -Uri $url -OutFile $cab -UseBasicParsing

Write-Host "Extracting bundled Chromium runtime..."
& expand.exe $cab -F:* $root | Out-Host
if ($LASTEXITCODE -ne 0) {
    throw "The WebView2 Fixed Version Runtime could not be extracted."
}

# The CAB stores everything inside a versioned subfolder, but the app expects
# msedgewebview2.exe directly under WebView2Runtime. Flatten it.
$nested = Join-Path $root "Microsoft.WebView2.FixedVersionRuntime.$version.x64"
if (Test-Path -LiteralPath $nested) {
    Get-ChildItem -LiteralPath $nested -Force | ForEach-Object {
        Move-Item -LiteralPath $_.FullName -Destination $root -Force
    }
    Remove-Item -LiteralPath $nested -Force -Recurse
}

if (!(Test-Path -LiteralPath $exe)) {
    throw "The WebView2 Fixed Version Runtime could not be extracted."
}
