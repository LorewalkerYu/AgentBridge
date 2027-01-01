@echo off
setlocal
cd /d "%~dp0"
where link.exe >nul 2>nul && goto run
set "VSROOT=%VSINSTALLDIR%"
if not defined VSROOT set "VSROOT=%ProgramFiles%\Microsoft Visual Studio\2022\Community"
if not exist "%VSROOT%\Common7\Tools\VsDevCmd.bat" (
  echo Run this script from an x64 Visual Studio Developer Command Prompt.
  exit /b 1
)
call "%VSROOT%\Common7\Tools\VsDevCmd.bat" -arch=x64 -host_arch=x64
if errorlevel 1 exit /b 1
:run
if /i "%~1"=="check" goto check
call npm.cmd run tauri -- dev
exit /b %errorlevel%
:check
call npm.cmd run build
if errorlevel 1 exit /b 1
cargo test --workspace --locked
if errorlevel 1 exit /b 1
cargo fmt --all --check
exit /b %errorlevel%
