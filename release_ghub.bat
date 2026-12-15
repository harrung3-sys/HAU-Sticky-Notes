@echo off
setlocal
chcp 65001 >nul
echo ============================================================
echo   HAU Sticky Notes - Phat hanh len GHub
echo ============================================================
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\release_ghub.ps1" %*
set "EXIT_CODE=%errorlevel%"
if not "%EXIT_CODE%"=="0" (
  echo.
  echo [LOI] Phat hanh that bai. Vui long kiem tra thong bao o tren.
)
pause
endlocal & exit /b %EXIT_CODE%
