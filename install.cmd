@echo off
setlocal
if not exist "%~dp0install.ps1" (
  echo Missing install.ps1. Download it from the same NightOwl release into this folder. 1>&2
  exit /b 1
)
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
exit /b %errorlevel%
