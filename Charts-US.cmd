@echo off
setlocal
set "DEPTHLENS_OKX_US=1"
call "%~dp0Run-Windows.cmd" "%~1" --check-charts
exit /b %errorlevel%
