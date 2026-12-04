@echo off
rem Launch the Luma desktop preview on Windows (same UI code as the webOS build).
setlocal
set "ROOT=%~dp0"
set "HOME=%ROOT%.build\preview-home"
set "XDG_CONFIG_HOME=%HOME%\.config"
if not exist "%HOME%" mkdir "%HOME%"
echo Starting Luma desktop preview...
echo   preferences: %HOME%\preferences.json
echo   logs scroll in this window; close the window or press Ctrl+C to stop.
echo.
"%ROOT%.build\desktop-preview\luma.exe" --preferences "%HOME%\preferences.json" %*
set "CODE=%ERRORLEVEL%"
echo.
echo Luma exited with code %CODE%.
pause
exit /b %CODE%
