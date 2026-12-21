@echo off
cd /d "%~dp0"

set /p VER=<version.txt
echo Version: %VER%

echo === Building portable app ===
if exist publish rmdir /s /q publish
dotnet publish App\App.csproj -c Release -r win-x64 --self-contained true -p:Version=%VER% -p:PublishSingleFile=true -p:PublishReadyToRun=true -p:DebugType=none -p:DebugSymbols=false -o publish
if errorlevel 1 goto :fail

del /q publish\*.xml publish\*.pdb 2>nul
echo.
echo Done: publish\YouTube Music.exe
pause
exit /b 0

:fail
echo An error occurred.
pause
exit /b 1
