@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
echo.
echo   DepthLens   /   OKX US   /   Public spot data
echo.
echo   1   BTC-USDT
echo   2   ETH-USDT
echo   3   SOL-USDT
echo   4   Other spot pair
echo.
choice /c 1234Q /n /m "  Select a pair [1-4] or quit [Q]  "
if errorlevel 5 exit /b 0
if errorlevel 4 goto custom
if errorlevel 3 goto sol
if errorlevel 2 goto eth
if not errorlevel 1 exit /b 1
set "DEPTHLENS_OKX_SPOT=BTC-USDT"
goto mode
:eth
set "DEPTHLENS_OKX_SPOT=ETH-USDT"
goto mode
:sol
set "DEPTHLENS_OKX_SPOT=SOL-USDT"
goto mode
:custom
set "DEPTHLENS_OKX_SPOT="
set /p "DEPTHLENS_OKX_SPOT=  Spot pair (e.g. BTC-USD)  "
if not defined DEPTHLENS_OKX_SPOT exit /b 1
:mode
echo.
echo   1   Heatmap, trade bubbles and footprint
echo   2   Quick connection check
echo   3   Two-minute continuity check
echo.
choice /c 123Q /n /m "  Select a view or check [1-3] or quit [Q]  "
if errorlevel 4 exit /b 0
if errorlevel 3 goto soak
if errorlevel 2 goto quick
if not errorlevel 1 exit /b 1
call "%~dp0Charts-US.cmd"
exit /b %errorlevel%
:quick
call "%~dp0Check-OKX-US.cmd"
exit /b %errorlevel%
:soak
call "%~dp0Check-OKX-US.cmd" --soak
exit /b %errorlevel%
