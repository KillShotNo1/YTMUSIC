# Load required .NET assembly
$compAssembly = [System.Reflection.Assembly]::LoadWithPartialName("System.IO.Compression")

# Create temporary directory with files
$tempDir = "C:\Users\Ali Emir\Desktop\YtMusic_fixed\pack\temp_package"
Remove-Item $tempDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $tempDir | Out-Null

# Copy files to temp directory
Copy-Item -Path "C:\Users\Ali Emir\Desktop\YtMusic_fixed\packaging\YouTube Music.exe" -Destination $tempDir\YouTube\Music.exe
Copy-Item -Path "C:\Users\Ali Emir\Desktop\YtMusic_fixed\packaging\libcef.dll" -Destination $tempDir
Copy-Item -Path "C:\Users\Ali Emir\Desktop\YtMusic_fixed\packaging\v8_context_snapshot.bin" -Destination $tempDir
Copy-Item -Path "C:\Users\Ali Emir\Desktop\YtMusic_fixed\packaging\chrome_100_percent.pak" -Destination $tempDir
Copy-Item -Path "C:\Users\Ali Emir\Desktop\YtMusic_fixed\packaging\chrome_200_percent.pak" -Destination $tempDir
Copy-Item -Path "C:\Users\Ali Emir\Desktop\YtMusic_fixed\packaging\resources.pak" -Destination $tempDir
Copy-Item -Path "C:\Users\Ali Emir\Desktop\YtMusic_fixed\packaging\d3dcompiler_47.dll" -Destination $tempDir
Copy-Item -Path "C:\Users\Ali Emir\Desktop\YtMusic_fixed\packaging\icudtl.dat" -Destination $tempDir

# Create zip using .NET ZipArchive
$zipPath = "C:\Users\Ali Emir\Desktop\YtMusic_fixed\YTMusic_CEF_Package.zip"
$zipFile = [System.IO.Compression.ZipFile]::Open($zipPath, [System.IO.Compression.ZipArchiveMode]::Create, [System.IO.Compression.ZipArchiveFormat]::Zip)

# Add files to zip
Get-ChildItem $tempDir -Recurse | ForEach-Object {
    $relativePath = $_.FullName.Substring($tempDir.Length).TrimStart('\')
    $entry = $zipFile.CreateEntry($relativePath)
    $entry.Open().WriteFile($_.FullName)
}

$zipFile.Dispose()
Remove-Item $tempDir -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "Zip created: $zipPath"