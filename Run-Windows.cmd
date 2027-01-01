@echo off
setlocal
cd /d "%~dp0" || exit /b 1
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
"%APP%" %MODE%
if errorlevel 1 goto :fail
exit /b 0
:fail
echo Launch failed. Check the application log in the DepthLensDesktop data directory.
if /i not "%~1"=="--no-pause" pause
exit /b 1
