@echo off
rem The world and settings live in data\, which updates never touch.
rem First time:   Server.cmd init      (it asks you about the Minecraft EULA)
rem Then:         Server.cmd run
if not exist "%~dp0data" mkdir "%~dp0data"
"%~dp0horizon-server.exe" --dir "%~dp0data" %*
