@echo off
setlocal
set "SHUTTERPANE_EXE=%LOCALAPPDATA%\Programs\Shutterpane\Shutterpane.exe"
if "%~1"=="" (
  if exist "%SHUTTERPANE_EXE%" (
    start "" "%SHUTTERPANE_EXE%"
  ) else (
    start "" /b pyw -3.12 "%~dp0screen_tools.py" gui
  )
) else if /I "%~1"=="gui" (
  if exist "%SHUTTERPANE_EXE%" (
    start "" "%SHUTTERPANE_EXE%"
  ) else (
    start "" /b pyw -3.12 "%~dp0screen_tools.py" gui
  )
) else (
  py -3.12 "%~dp0screen_tools.py" %*
)
endlocal
