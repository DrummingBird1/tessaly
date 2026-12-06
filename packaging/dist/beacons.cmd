@echo off
rem Starts Beacons with the assets next to this file. Arguments are passed
rem on to the game, for example --language he or --backend d3d12.
"%~dp0tessaly_demo.exe" --assets "%~dp0assets" %*
