@echo off
rem Runs the containerized build from cmd or PowerShell with Docker Desktop.
rem compose.yaml holds the configuration; Linux and WSL use scripts/container.sh.
rem
rem   container.bat [--rebuild] [gate^|slow^|fuzz^|coverage^|build^|shell^|clean]
rem
rem   gate       scripts/check.sh, as CI runs it
rem   slow       scripts/slow-tests.sh, as CI runs it
rem   fuzz       scripts/fuzz.sh, as CI runs it
rem   coverage   scripts/coverage.sh, lcov report to dist\lcov.info
rem   build      release binaries into dist\ (the default)
rem   shell      an interactive shell in the build image
rem   clean      empty dist\
rem   --rebuild  rebuild the build image first
rem
rem QCONVOY_OUT names the output directory (default dist). QCONVOY_CONTAINER_DRYRUN=1
rem prints the output directory and the docker compose run line, and runs nothing.
rem The exit code is the container's.

setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0.."

set "IMAGE=qconvoy-build:local"
set "REBUILD="
set "SUB="

rem A double-clicked window closes on exit and takes the output with it, so it
rem pauses. Explorer runs cmd /c ""<path>" ", with no arguments and a final
rem quote-space-quote; PowerShell and cmd /c also name the script, without it.
set "PAUSE_ON_EXIT="
if not "%~1"=="" goto pausechecked
setlocal EnableDelayedExpansion
set "LINE=!cmdcmdline!"
set "END=!LINE:~-3!"
set "END=!END:"=Q!"
set "P="
if "!END!"=="Q Q" if /i not "!LINE:%~nx0=!"=="!LINE!" set "P=1"
endlocal & set "PAUSE_ON_EXIT=%P%"
:pausechecked

:parse
if "%~1"=="" goto parsed
if /i "%~1"=="--rebuild" (
  set "REBUILD=1"
  shift
  goto parse
)
if /i "%~1"=="-h" goto usage
if /i "%~1"=="--help" goto usage
if defined SUB goto badarg
for %%S in (gate slow fuzz coverage build shell clean) do if /i "%~1"=="%%S" set "SUB=%%S"
if not defined SUB goto badarg
shift
goto parse

:parsed
if not defined SUB set "SUB=build"

rem -T: no TTY, so output redirected from cmd or PowerShell still works.
set "TFLAG=-T"
set "CMD="
if "%SUB%"=="gate" set "CMD=bash scripts/check.sh"
if "%SUB%"=="slow" set "CMD=bash scripts/slow-tests.sh"
if "%SUB%"=="fuzz" set "CMD=bash scripts/fuzz.sh"
if "%SUB%"=="coverage" set "CMD=bash scripts/coverage.sh dist/lcov.info"
rem dist is a mount source: empty it, never remove it.
if "%SUB%"=="clean" set "CMD=find dist -mindepth 1 -delete"
if "%SUB%"=="shell" (
  set "CMD=bash"
  set "TFLAG="
)
set "RUN=docker compose run --rm %TFLAG% build %CMD%"
rem Collapse the double space an empty flag or command leaves.
set "RUN=%RUN:  = %"
if "%RUN:~-1%"==" " set "RUN=%RUN:~0,-1%"

if not defined QCONVOY_OUT set "QCONVOY_OUT=dist"
for %%P in ("%QCONVOY_OUT%") do set "QCONVOY_OUT=%%~fP"

if "%QCONVOY_CONTAINER_DRYRUN%"=="1" goto dryrun

where docker >nul 2>&1
if errorlevel 1 (
  echo Docker is required. Install Docker Desktop, or use scripts/container.sh in WSL.
  if defined PAUSE_ON_EXIT pause
  endlocal
  exit /b 1
)

rem A mount source must exist before the engine mounts it.
if not exist "dist" md "dist"
if not exist "%QCONVOY_OUT%" md "%QCONVOY_OUT%"

if defined REBUILD goto build
docker image inspect %IMAGE% >nul 2>&1
if not errorlevel 1 goto run

:build
echo ==^> Building %IMAGE%
docker compose build build
if errorlevel 1 goto fail

:run
if not "%SUB%"=="build" goto exec
setlocal EnableDelayedExpansion
echo(==^> Binaries: !QCONVOY_OUT!
endlocal
:exec
%RUN%
set "RC=%ERRORLEVEL%"
if defined PAUSE_ON_EXIT pause
endlocal & exit /b %RC%

:dryrun
setlocal EnableDelayedExpansion
echo(QCONVOY_OUT=!QCONVOY_OUT!
echo(!RUN!
endlocal & endlocal
exit /b 0

:usage
echo usage: container.bat [--rebuild] [gate^|slow^|fuzz^|coverage^|build^|shell^|clean]
endlocal
exit /b 0

:badarg
echo container.bat: unknown or extra argument; see --help 1>&2
if defined PAUSE_ON_EXIT pause
endlocal
exit /b 2

:fail
set "RC=%ERRORLEVEL%"
if defined PAUSE_ON_EXIT pause
endlocal & exit /b %RC%
