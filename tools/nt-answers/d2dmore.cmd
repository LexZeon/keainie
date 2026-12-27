@echo off
setlocal
cd /d "%~dp0"
if exist d2d1.dll exit /b 2
for %%p in (d2dprops d2dcustom coords pos bounds) do (
    if not exist %%p.exe exit /b 3
    echo %%p
    %%p.exe > %%p.tsv
    if errorlevel 1 exit /b 4
    findstr /x "END" %%p.tsv >nul || exit /b 5
)
exit /b 0
