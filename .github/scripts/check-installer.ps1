# Checks the $env:TARGET setup and portable zip from dist\. With 7-Zip, the setup holds the
# welcome and header bitmaps at every display scale, sized (100% size * scale + 50) / 100. Setup
# requests asInvoker. The other cases are in the files dot-sourced below, which run in order, share
# this script's variables and each leave no QConvoy installed.
#
# After every uninstaller run, %TEMP% and Program Files hold no NSIS temporary entry or
# uninstall-worker.exe the run added and no restart delete of one. A failed uninstall logs the
# Restart Manager holders of each file left. Run with pwsh from the repository root with no QConvoy
# installed.
$ErrorActionPreference = 'Stop'

$setup = (Get-Item "dist\qconvoy-*-$env:TARGET-setup.exe").FullName
$version = (Split-Path -Leaf $setup) -replace '^qconvoy-', '' -replace "-$env:TARGET-setup\.exe$", ''
# qconvoy --version prints the package version the setup's name carries.
$cliVersion = "qconvoy $version"
$uninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy'
$userUninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy.User'
# OUTSIDE_PROGRAM_FILES_EXIT and LEFT_FILES_EXIT in qconvoy.nsi.
$outsideProgramFilesExit = 2
$leftFilesExit = 4
$links = @('QConvoy Send.lnk', 'QConvoy Receive.lnk')
$linkTargets = @{ 'QConvoy Send.lnk' = 'qconvoy-send.exe'; 'QConvoy Receive.lnk' = 'qconvoy-receive.exe' }
$programs = @('qconvoy.exe', 'qconvoy-send.exe', 'qconvoy-receive.exe')
$commonDesktop = [Environment]::GetFolderPath('CommonDesktopDirectory')
$userDesktop = [Environment]::GetFolderPath('Desktop')
$work = Join-Path $env:RUNNER_TEMP 'installer-run'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null

$sevenZip = (Get-Command 7z.exe -ErrorAction SilentlyContinue).Source
if (-not $sevenZip) { $sevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe' }
if (-not (Test-Path -LiteralPath $sevenZip)) { throw "no 7-Zip to list $setup" }
$art = Join-Path $work 'art'
& $sevenZip e -y "-o$art" $setup 'welcome-*.bmp' 'header-*.bmp' -r | Out-Null
if ($LASTEXITCODE -ne 0) { throw "7-Zip exited $LASTEXITCODE extracting the bitmaps from $setup" }
$scales = @(100, 125, 150, 175, 200, 250, 300)
foreach ($image in @(@('welcome', 164, 314), @('header', 150, 57))) {
  foreach ($scale in $scales) {
    $file = Join-Path $art "$($image[0])-$scale.bmp"
    if (-not (Test-Path -LiteralPath $file)) { throw "$setup holds no $($image[0])-$scale.bmp" }
    $bytes = [IO.File]::ReadAllBytes($file)
    $size = '{0} x {1}' -f [BitConverter]::ToInt32($bytes, 18), [BitConverter]::ToInt32($bytes, 22)
    $expected = '{0} x {1}' -f [Math]::Floor(($image[1] * $scale + 50) / 100), [Math]::Floor(($image[2] * $scale + 50) / 100)
    if ($size -ne $expected) { throw "$($image[0])-$scale.bmp is $size, expected $expected" }
  }
}
$count = @(Get-ChildItem -LiteralPath $art -Filter '*.bmp').Count
if ($count -ne 2 * $scales.Count) { throw "$setup holds $count welcome and header bitmaps, expected $(2 * $scales.Count)" }
Write-Output "PASS: setup holds the welcome and header bitmaps at $($scales -join ', ')% with the expected sizes"

. (Join-Path $PSScriptRoot 'installer-helpers.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'new-windows.cs')
[RunJob]::Start()

$level = Get-ExecutionLevel $setup
if ($level -ne 'asInvoker') { throw "setup requests $level, expected asInvoker" }
Write-Output 'PASS: setup requests asInvoker'

. (Join-Path $PSScriptRoot 'installer-switches.ps1')
. (Join-Path $PSScriptRoot 'installer-scopes.ps1')
. (Join-Path $PSScriptRoot 'installer-path.ps1')
. (Join-Path $PSScriptRoot 'installer-uninstall.ps1')
. (Join-Path $PSScriptRoot 'installer-recheck.ps1')
. (Join-Path $PSScriptRoot 'installer-short-names.ps1')
. (Join-Path $PSScriptRoot 'installer-length.ps1')
. (Join-Path $PSScriptRoot 'installer-elevated.ps1')
. (Join-Path $PSScriptRoot 'installer-no-folder.ps1')
Use-ConsoleHost { . (Join-Path $PSScriptRoot 'installer-cleanup.ps1') }
. (Join-Path $PSScriptRoot 'installer-environment.ps1')
. (Join-Path $PSScriptRoot 'installer-outside-program-files.ps1')
. (Join-Path $PSScriptRoot 'installer-standard-user.ps1')
. (Join-Path $PSScriptRoot 'installer-split-token.ps1')
. (Join-Path $PSScriptRoot 'installer-portable.ps1')
. (Join-Path $PSScriptRoot 'installer-release.ps1')
. (Join-Path $PSScriptRoot 'installer-folder-name.ps1')
