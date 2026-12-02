@echo off
cd /d "%~dp0"
cargo build --release
if errorlevel 1 exit /b 1
echo.
echo Release build ready: target\release\cut.exe
