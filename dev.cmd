@echo off
setlocal
cd /d "%~dp0"
call environment.cmd || exit /b 1
%*
exit /b %errorlevel%
