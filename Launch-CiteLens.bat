@echo off
setlocal
set "EXE=%~dp0target\release\citelens.exe"
if not exist "%EXE%" (
  echo Building CiteLens release executable...
  set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
  cargo build --release || exit /b 1
)
start "" "%EXE%"
