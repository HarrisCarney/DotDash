@echo off
if not exist "%~dp0app\start.ps1" (
  echo Please unzip the whole folder first, then run this file again.
  pause
  exit /b
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0app\start.ps1"
echo.
echo Side Panel has stopped.
pause
