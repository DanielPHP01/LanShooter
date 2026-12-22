@echo off
cd /d "%~dp0"
if not exist PolarRubezh.exe call .\build.cmd
if not exist PolarRubezh.exe pause & exit /b 1
.\PolarRubezh.exe %*
