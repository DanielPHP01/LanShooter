@echo off
chcp 65001 >nul
cd /d "%~dp0"
where node >nul 2>nul
if errorlevel 1 (
  echo Node.js не найден. Установите LTS-версию с https://nodejs.org и запустите снова.
  pause
  exit /b 1
)
node server\server.js %1
pause
