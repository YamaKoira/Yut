@echo off
cd /d "%~dp0"
cargo build
if errorlevel 1 exit /b 1
echo.
echo Dev build ready: target\debug\yut.exe
