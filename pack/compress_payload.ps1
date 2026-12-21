# Compress the installer payload (launcher + app-<version>\ folder).
#
# Uses bzip2 through Python when it is available: it produces a noticeably
# smaller setup than Deflate. Without Python the .NET Deflate writer is used,
# which the installer reads just as well.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File pack\compress_payload.ps1 -Source <staging dir> -Destination <zip path>

param(
    [Parameter(Mandatory = $true)][string]$Source,
    [Parameter(Mandatory = $true)][string]$Destination
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path $Source)) {
    throw "Payload source not found: $Source"
}
if (Test-Path $Destination) { Remove-Item $Destination -Force }

$python = Get-Command python -ErrorAction SilentlyContinue
if ($python) {
    $py = @'
import os, sys, zipfile
src, dst = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(dst, 'w', zipfile.ZIP_BZIP2, compresslevel=9) as archive:
    for root, _dirs, files in os.walk(src):
        for name in files:
            path = os.path.join(root, name)
            archive.write(path, os.path.relpath(path, src))
'@
    & $python.Source -c $py $Source $Destination
    if ($LASTEXITCODE -ne 0) { throw "Python failed to create the payload archive" }
    return
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $Source,
    $Destination,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false
)
