@echo off
setlocal
cd /d "%~dp0" || exit /b 1
where cargo >nul 2>&1 || (
  echo Rust 1.95 and Windows build tools are required. See DEPTHLENS.md.
  goto :fail
)
cargo build --release --locked -p flowsurface --bin flowsurface --example depthlens || goto :fail
cargo build --release --locked -p flowsurface-exchange --example okx_probe || goto :fail
echo Build complete. Run Check-OKX.cmd or Run-Windows.cmd.
if /i not "%~1"=="--no-pause" pause
exit /b 0
:fail
if /i not "%~1"=="--no-pause" pause
exit /b 1
