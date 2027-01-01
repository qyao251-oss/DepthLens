@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || goto failed
if exist "bin\flowsurface.exe" goto probe
if exist "target\release\flowsurface.exe" goto probe
echo Missing bin\flowsurface.exe - cannot open charts.
if not exist "bin\okx_probe.exe" if not exist "target\release\examples\okx_probe.exe" goto missing
echo The connection checks are still available.
goto menu
:probe
if exist "bin\okx_probe.exe" goto menu
if exist "target\release\examples\okx_probe.exe" goto menu
echo Missing bin\okx_probe.exe - charts are available, but feed checks will not run.
echo Right-click the outer Windows ZIP, choose Extract All, then open the extracted folder.
:menu
echo.
echo   DepthLens   /   OKX US   /   Public spot data
echo.
echo   1   BTC-USDT
echo   2   ETH-USDT
echo   3   SOL-USDT
echo   4   Other spot pair
echo.
"%SystemRoot%\System32\choice.exe" /c 1234Q /n /m "  Select a pair [1-4] or quit [Q]  "
if errorlevel 6 goto failed
if errorlevel 5 exit /b 0
if errorlevel 4 goto custom
if errorlevel 3 goto sol
if errorlevel 2 goto eth
if not errorlevel 1 goto failed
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
if not defined DEPTHLENS_OKX_SPOT goto custom
:mode
echo.
echo   1   Heatmap, trade bubbles and footprint
echo   2   Quick connection check
echo   3   Two-minute continuity check
echo.
"%SystemRoot%\System32\choice.exe" /c 123Q /n /m "  Select a view or check [1-3] or quit [Q]  "
if errorlevel 5 goto failed
if errorlevel 4 exit /b 0
if errorlevel 3 goto soak
if errorlevel 2 goto quick
if not errorlevel 1 goto failed
if not exist "bin\flowsurface.exe" if not exist "target\release\flowsurface.exe" goto missing
if not exist "DepthLens.exe" goto charts
echo Starting DepthLens. Please wait for the chart window.
".\DepthLens.exe" --no-pause
if not "%errorlevel%"=="0" goto failed
exit /b 0
:charts
if not exist "Charts-US.cmd" goto missing
call ".\Charts-US.cmd"
exit /b %errorlevel%
:quick
if not exist "bin\okx_probe.exe" if not exist "target\release\examples\okx_probe.exe" goto missing
if not exist "Check-OKX-US.cmd" goto missing
call ".\Check-OKX-US.cmd"
exit /b %errorlevel%
:soak
if not exist "bin\okx_probe.exe" if not exist "target\release\examples\okx_probe.exe" goto missing
if not exist "Check-OKX-US.cmd" goto missing
call ".\Check-OKX-US.cmd" --soak
exit /b %errorlevel%
:missing
echo Incomplete folder "%CD%"
echo Look for bin\flowsurface.exe and bin\okx_probe.exe beside the menu.
echo Right-click DepthLens-Windows-x64-*.zip and choose Extract All.
echo Open DepthLens.exe from that new folder, not from the ZIP or source archive.
pause
exit /b 1
:failed
echo Could not start DepthLens. Windows exit code %errorlevel%.
echo Try Charts-Compat.cmd or open DepthLens.exe directly.
pause
exit /b 1
