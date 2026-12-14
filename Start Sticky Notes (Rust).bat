@echo off
cd /d "%~dp0"
taskkill /F /IM sticky-notes-rust.exe >nul 2>&1
start "" ".\target\release\sticky-notes-rust.exe"
exit
