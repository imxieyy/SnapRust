@echo off
setlocal DisableDelayedExpansion
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -File "%~dp0setup.ps1" install
if errorlevel 1 (
    pause
    exit /b 1
)
exit /b 0
