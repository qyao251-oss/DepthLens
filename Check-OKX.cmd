@echo off
setlocal DisableDelayedExpansion
chcp 65001 >nul
cd /d "%~dp0" || goto missing
set "PROBE=target\release\examples\okx_probe.exe"
if exist "bin\okx_probe.exe" set "PROBE=bin\okx_probe.exe"
if not exist "%PROBE%" goto missing
echo Checking OKX public feeds. No API key or login required.
set "LOG=%LOCALAPPDATA%\DepthLensDesktop"
if "%DEPTHLENS_OKX_US%"=="1" set "LOG=%LOCALAPPDATA%\DepthLensDesktop-US"
if defined DEPTHLENS_TEST_DATA set "LOG=%DEPTHLENS_TEST_DATA%"
if not exist "%LOG%\" mkdir "%LOG%" || exit /b 1
set "MODE="
if /i "%~1"=="--soak" (
  set "MODE=--soak"
  echo Checking 120 seconds of continuous data. Allow up to four minutes.
)
"%PROBE%" %MODE% > "%LOG%\okx-check.log" 2>&1
set "RESULT=%ERRORLEVEL%"
type "%LOG%\okx-check.log"
echo Log saved to "%LOG%\okx-check.log"
if /i not "%~1"=="--no-pause" pause
exit /b %RESULT%
:missing
echo Missing bin\okx_probe.exe. No network check was started.
echo Current folder "%CD%"
if exist "bin\flowsurface.exe" echo The chart program is present. You can open Charts-US.cmd.
if not exist "bin\flowsurface.exe" echo The chart program bin\flowsurface.exe is also missing here.
echo Right-click DepthLens-Windows-x64-*.zip and choose Extract All.
echo Run Check-OKX-US.cmd from that folder, not from the ZIP or source archive.
if /i not "%~1"=="--no-pause" pause
exit /b 1
