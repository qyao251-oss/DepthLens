@echo off
setlocal
set "DEPTHLENS_OKX_US=1"
call "%~dp0Check-OKX.cmd" "%~1"
exit /b %errorlevel%
