@echo off
setlocal
title Zombie AnyMap - uninstaller
set "GAME=C:\Program Files (x86)\Steam\steamapps\common\Brick Rigs"
if not "%~1"=="" set "GAME=%~1"
set "GAME=%GAME:"=%"
if not exist "%GAME%\BrickRigs\Binaries\Win64\" goto nogame
del "%GAME%\brickworks\zombie_anymap.dll"
echo.
echo Zombie AnyMap removed. The BrickWorks loader (xinput1_3.dll / brickworks.dll) was left in place because
echo other mods may use it. Delete BrickRigs\Binaries\Win64\xinput1_3.dll and brickworks.dll to remove it too.
echo Your settings file zombie_anymap.ini and the log zombie_anymap.log were kept.
pause
exit /b 0

:nogame
echo.
echo Could not find the game at: %GAME%
echo Drag the game folder onto this file, or edit the GAME= line inside it.
pause
exit /b 1
