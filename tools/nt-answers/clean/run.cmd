@echo off
setlocal
cd /d "%~dp0" || exit /b 2
if exist answers exit /b 2
mkdir answers || exit /b 2
set "failed=0"
for %%A in (x86_64 i686) do (
    for %%T in (core fixed zero exception text dispatch messages graphics system objects devices) do call :one %%T-%%A
    call :one messages-%%A child
    call :one devices-%%A names
    call :one devices-%%A queue
    call :one devices-%%A net
    call :one devices-%%A redirected
)
call :one large-i686
exit /b %failed%

:one
set "dest=answers\%1%2.txt"
if "%2"=="redirected" (
    "%1.exe" <nul >"%dest%"
) else (
    "%1.exe" %2 >"%dest%"
)
set "rc=%errorlevel%"
>>"%dest%" echo exit %rc%
if not "%rc%"=="0" set "failed=1"
exit /b 0
