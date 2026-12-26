@echo off
rem Runs the containerized build from cmd or PowerShell with Docker Desktop.
rem compose.yaml holds the configuration; Linux and WSL use scripts/container.sh.
rem
rem   container.bat [--rebuild] [gate^|slow^|repeat^|gui^|fuzz^|coverage^|shots^|build^|shell^|clean]
rem
rem   gate       scripts/check.sh, as CI runs it
rem   slow       scripts/slow-tests.sh, as CI runs it
rem   repeat     scripts/repeat-test.sh with the caller's QCONVOY_REPEAT_* values
rem   gui        scripts/repeat-gui.sh with the caller's QCONVOY_GUI_* values
rem   fuzz       scripts/fuzz.sh, as CI runs it
rem   coverage   scripts/coverage.sh, lcov report to dist\lcov.info
rem   shots      scripts/screenshots.sh, images into docs\images
rem   build      unsigned packages and the SBOM into dist\ (the default)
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
for %%S in (gate slow repeat gui fuzz coverage shots build shell clean) do if /i "%~1"=="%%S" set "SUB=%%S"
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
if "%SUB%"=="repeat" set "CMD=bash scripts/repeat-test.sh"
if "%SUB%"=="gui" set "CMD=bash scripts/repeat-gui.sh"
if "%SUB%"=="fuzz" set "CMD=bash scripts/fuzz.sh"
if "%SUB%"=="coverage" set "CMD=bash scripts/coverage.sh dist/lcov.info"
if "%SUB%"=="shots" set "CMD=bash scripts/screenshots.sh"
rem dist is a mount source: empty it, never remove it.
if "%SUB%"=="clean" set "CMD=find dist -mindepth 1 -delete"
if "%SUB%"=="shell" (
  set "CMD=bash"
  set "TFLAG="
)
rem In a linked worktree .git is a file naming a folder outside the mount:
rem mount the repository's git folder read-only and point git at it.
set "GITMOUNT="
if exist ".git\" goto gitdone
if not exist ".git" goto gitdone
set "GITCOMMON="
set "GITDIR="
for /f "delims=" %%C in ('git rev-parse --path-format^=absolute --git-common-dir') do set "GITCOMMON=%%C"
for /f "delims=" %%G in ('git rev-parse --absolute-git-dir') do set "GITDIR=%%G"
if not defined GITCOMMON goto gitfail
if not defined GITDIR goto gitfail
set "GITDIR=%GITDIR:/=\%"
for %%G in ("%GITDIR%") do set "GITNAME=%%~nxG"
set "GITMOUNT=-v "%GITCOMMON%:/git:ro" -e "GIT_DIR=/git/worktrees/%GITNAME%" -e GIT_WORK_TREE=/work"
:gitdone
set "RUN=docker compose run --rm %TFLAG% %GITMOUNT% build %CMD%"
rem Collapse the spaces an empty flag, mount or command leaves.
set "RUN=%RUN:  = %"
set "RUN=%RUN:  = %"
if "%RUN:~-1%"==" " set "RUN=%RUN:~0,-1%"

if not defined QCONVOY_OUT set "QCONVOY_OUT=dist"
for %%P in ("%QCONVOY_OUT%") do set "QCONVOY_OUT=%%~fP"

rem compose.yaml stamps the image with this label: the SHA-256 of
rem docker\Dockerfile followed by each file its .dockerignore admits, in that
rem file's order. certutil hashes one file, so the inputs are joined in a new
rem directory under TEMP. certutil is named by path so PATH cannot replace it;
rem it prints a heading, the hash (spaced on older Windows) and a status line.
set "LABEL=io.github.ajdailey.qconvoy.dockerfile-sha256"
set "QCONVOY_DOCKERFILE_SHA256="
set "HASHDIR=%TEMP%\qconvoy-inputs-%RANDOM%%RANDOM%"
md "%HASHDIR%" 2>nul || goto hashfail
copy /b /y "docker\Dockerfile" "%HASHDIR%\inputs" >nul || goto hashfail
for /f "usebackq delims=" %%L in ("docker\Dockerfile.dockerignore") do (
  call :addinput "%%L" || goto hashfail
)
for /f "skip=1 delims=" %%H in ('%SystemRoot%\System32\certutil.exe -hashfile "%HASHDIR%\inputs" SHA256') do (
  if not defined QCONVOY_DOCKERFILE_SHA256 set "QCONVOY_DOCKERFILE_SHA256=%%H"
)
rd /s /q "%HASHDIR%"
if not defined QCONVOY_DOCKERFILE_SHA256 goto hashfail
rem Replacement ignores case, so A=a lowers both.
set "QCONVOY_DOCKERFILE_SHA256=%QCONVOY_DOCKERFILE_SHA256: =%"
for %%C in (a b c d e f) do call set "QCONVOY_DOCKERFILE_SHA256=%%QCONVOY_DOCKERFILE_SHA256:%%C=%%C%%"
if not "%QCONVOY_DOCKERFILE_SHA256:~64%"=="" goto hashfail
if "%QCONVOY_DOCKERFILE_SHA256:~63%"=="" goto hashfail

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
if errorlevel 1 goto build
docker image inspect -f "{{range $k, $v := .Config.Labels}}{{println $k $v}}{{end}}" %IMAGE% | findstr /i /b /c:"%LABEL% %QCONVOY_DOCKERFILE_SHA256%" >nul
if errorlevel 1 echo ==^> Note: %IMAGE% was not built from these image inputs; --rebuild refreshes it
goto run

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
echo(QCONVOY_DOCKERFILE_SHA256=!QCONVOY_DOCKERFILE_SHA256!
echo(!RUN!
endlocal & endlocal
exit /b 0

:usage
echo usage: container.bat [--rebuild] [gate^|slow^|repeat^|gui^|fuzz^|coverage^|shots^|build^|shell^|clean]
endlocal
exit /b 0

:badarg
echo container.bat: unknown or extra argument; see --help 1>&2
if defined PAUSE_ON_EXIT pause
endlocal
exit /b 2

:hashfail
if exist "%HASHDIR%" rd /s /q "%HASHDIR%"
echo container.bat: cannot hash the image inputs 1>&2
if defined PAUSE_ON_EXIT pause
endlocal
exit /b 1

rem Appends one .dockerignore line's file to the joined inputs when the line
rem admits it with a leading !.
:addinput
set "INPUT=%~1"
if not "%INPUT:~0,1%"=="!" exit /b 0
set "INPUT=%INPUT:~1%"
set "INPUT=%INPUT:/=\%"
if not exist "%INPUT%" goto badinput
if exist "%INPUT%\" goto badinput
copy /b /y "%HASHDIR%\inputs"+"%INPUT%" "%HASHDIR%\inputs" >nul
exit /b
:badinput
echo container.bat: image input %INPUT% is not a file 1>&2
exit /b 1

:gitfail
echo container.bat: git cannot read this worktree 1>&2
if defined PAUSE_ON_EXIT pause
endlocal
exit /b 1

:fail
set "RC=%ERRORLEVEL%"
if defined PAUSE_ON_EXIT pause
endlocal & exit /b %RC%
