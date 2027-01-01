@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || goto :fail
set "APP=target\release\flowsurface.exe"
if exist "bin\flowsurface.exe" set "APP=bin\flowsurface.exe"
if not exist "%APP%" (
  echo No executable found. Extract the complete Windows package or run Build-Windows.cmd.
  goto :fail
)
if not defined FLOWSURFACE_LOG_LEVEL set "FLOWSURFACE_LOG_LEVEL=info"
set "FLOWSURFACE_DATA_PATH=%LOCALAPPDATA%\DepthLensDesktop"
if "%DEPTHLENS_OKX_US%"=="1" set "FLOWSURFACE_DATA_PATH=%LOCALAPPDATA%\DepthLensDesktop-US"
if defined DEPTHLENS_TEST_DATA set "FLOWSURFACE_DATA_PATH=%DEPTHLENS_TEST_DATA%"
if not exist "%FLOWSURFACE_DATA_PATH%\" mkdir "%FLOWSURFACE_DATA_PATH%" || goto :fail
set "MODE="
if /i "%~2"=="--check-charts" set "MODE=--check-charts"
if /i "%~2"=="--fixture-charts" set "MODE=--fixture-charts"
echo Opening DepthLens %MODE% ...
echo If no chart window appears, try Charts-Compat.cmd after closing the current process.
"%APP%" %MODE%
set "RESULT=%errorlevel%"
if "%RESULT%"=="0" exit /b 0
echo Desktop exit code %RESULT%.
:fail
echo Launch failed. Check that the complete ZIP was extracted to a local folder.
if defined FLOWSURFACE_DATA_PATH echo Application log "%FLOWSURFACE_DATA_PATH%\logs\flowsurface-current.log"
if /i not "%~1"=="--no-pause" pause
exit /b 1
