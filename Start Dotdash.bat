@echo off
if not exist "%~dp0app\start.ps1" (
  echo Please unzip the whole folder first, then run this file again.
  pause
  exit /b
)
rem Dotdash lives by the clock, so this window closes straight away.
start "" /min powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "%~dp0app\start.ps1"
