@echo off
rem Run Prepare.ps1 once first. Extra arguments go to the game,
rem such as: Play.cmd --server myserver:25565
"%~dp0Pincel-Horizon.exe" --resources "%~dp0.local\horizon-client\26.4.1" %*
