@echo off
setlocal DisableDelayedExpansion
rem The installed copy of this file may be removed during uninstall.
(
    cd /d "%SystemRoot%" || exit /b 1
    "%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -File "%~dp0setup.ps1" uninstall
    if errorlevel 1 (
        pause
        exit /b 1
    )
    exit /b 0
)
