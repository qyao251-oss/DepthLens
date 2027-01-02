@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
if exist "DepthLens.exe" (
  start "" /wait ".\DepthLens.exe" --gl
  exit /b
)
set "WGPU_BACKEND=gl"
call ".\Run-Windows.cmd"
