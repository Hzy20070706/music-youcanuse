@echo off
rem Runs build.ps1 for this one time only; no system setting is changed.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0build.ps1"
echo.
pause
