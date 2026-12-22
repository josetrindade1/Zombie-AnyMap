@echo off
setlocal
title Zombie AnyMap - installer
set "GAME=C:\Program Files (x86)\Steam\steamapps\common\Brick Rigs"
if not "%~1"=="" set "GAME=%~1"

if not exist "%~dp0game\" goto notextracted

:check
set "GAME=%GAME:"=%"
if exist "%GAME%\BrickRigs\Binaries\Win64\" goto found
echo.
echo Could not find Brick Rigs at:
echo %GAME%
echo.
echo Paste the path of the game folder below (the folder that contains the "BrickRigs" folder).
echo Tip: in Steam, right-click the game - Manage - Browse local files.
set "GAME="
set /p "GAME=Path: "
if "%GAME%"=="" goto fail
goto check

:found
echo.
echo Installing to: %GAME%
xcopy "%~dp0game\*" "%GAME%" /E /I /Y
if errorlevel 1 goto copyfail
echo.
echo DONE. Start the game, join a map and walk around on foot or in a vehicle.
echo If something goes wrong, open zombie_anymap.log in the game folder.
echo.
pause
exit /b 0

:notextracted
echo.
echo Extract the WHOLE zip first (right-click - Extract all) and run this file from the extracted folder.
echo It does not work from inside the zip.
echo.
pause
exit /b 1

:copyfail
echo.
echo Copy failed. Try: right-click install.bat - Run as administrator.
echo Or copy the contents of the "game" folder into the game folder by hand.
echo.
pause
exit /b 1

:fail
echo.
echo Cancelled.
pause
exit /b 1
