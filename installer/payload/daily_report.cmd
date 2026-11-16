@echo off
setlocal
echo Generating daily report, please wait...
"%~dp0Shisui.exe" --report
if errorlevel 1 (
  echo.
  echo Failed. Details: %APPDATA%\ashare-quant\reports\last_error.txt
) else (
  echo.
  echo Done. Report: %APPDATA%\ashare-quant\reports\latest.md
)
echo.
pause
