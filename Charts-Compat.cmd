@echo off
setlocal DisableDelayedExpansion
set "DEPTHLENS_OKX_US=1"
set "WGPU_BACKEND=gl"
echo Trying the OpenGL backend for this chart only.
cd /d "%~dp0" || goto missing
if not exist "Run-Windows.cmd" goto missing
call ".\Run-Windows.cmd" "%~1" --check-charts
exit /b %errorlevel%
:missing
echo Please extract the whole ZIP before launching DepthLens.
if /i not "%~1"=="--no-pause" pause
exit /b 1
