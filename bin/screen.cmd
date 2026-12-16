@echo off
py -3.12 -X utf8 "%~dp0..\screen_tools.py" %*
exit /b %ERRORLEVEL%
