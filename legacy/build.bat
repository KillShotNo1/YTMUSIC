@echo off
cd /d "%~dp0"

set /p VER=<version.txt
echo Version: %VER%

rem The app is self-contained and includes the WebView2 Fixed Version Runtime.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\Get-WebView2Runtime.ps1"
if errorlevel 1 goto :fail

echo === 1/2 Building the self-contained app ===
if exist Setup rmdir /s /q Setup
dotnet publish App\App.csproj -c Release -r win-x64 --self-contained true -p:Version=%VER% -p:PublishSingleFile=false -p:PublishReadyToRun=true -p:DebugType=none -p:DebugSymbols=false -o Setup
if errorlevel 1 goto :fail
del /q Setup\*.xml Setup\*.pdb 2>nul

echo === 2/2 Zipping setup folder ===
if exist Setup.zip del /q Setup.zip
powershell -NoProfile -Command "Compress-Archive -Path 'Setup\*' -DestinationPath 'Setup.zip' -Force"
if errorlevel 1 goto :fail

echo === Building online installer ===
dotnet publish Installer\Installer.csproj -c Release -r win-x64 --self-contained true -p:Version=%VER% -p:PublishSingleFile=true -p:DebugType=none -p:DebugSymbols=false -o InstallerOut
if errorlevel 1 goto :fail

if not exist YouTubeMusic_Setup.exe goto copyexe
del /q YouTubeMusic_Setup.exe
:copyexe
copy /y "InstallerOut\YouTubeMusic_Setup.exe" "YouTubeMusic_Setup.exe" >nul
if errorlevel 1 goto :fail

echo.
echo Done: YouTubeMusic_Setup.exe
pause
exit /b 0

:fail
echo An error occurred.
pause
exit /b 1
