# Dot-sourced by check-installer.ps1. A silent setup and uninstaller check a held file again for up
# to 5 s. A program or another installed file that this script holds until 2 s after the run began to
# work does not stop them. A QConvoy started while they wait for another file is still found: they
# exit 7 or 8 and change nothing. Setup into another folder deletes the old one, also when its
# uninstall.exe is held until 2 s after it ended. installer-scopes.ps1 has the cases that hold for good.

$recheckPaths = @("HKCU:\$userUninstallKey")
$recheckErr = Join-Path $work 'recheck.err'

# Starts $File with $Arguments and returns the process once it made its first temporary folder,
# which it does before it checks a file.
function Start-Working([string] $File, [string[]] $Arguments) {
  $before = @(Get-TempCopies)
  $process = Start-Process -FilePath $File -ArgumentList $Arguments -RedirectStandardError $recheckErr -PassThru
  $null = $process.Handle
  Wait-Until { $process.HasExited -or @(Get-TempCopies | Where-Object { $before -notcontains $_ }).Count -gt 0 } "$File $Arguments made no temporary folder"
  if ($process.HasExited) { throw "$File $Arguments exited $($process.ExitCode) with $script:holding held: $(Get-Content -LiteralPath $recheckErr -Raw)" }
  $process
}

function Get-RecheckRuns {
  , @($setup, @('/S', '/USER'))
  , @((Join-Path $userDir 'uninstall.exe'), @('/S', "_?=$userDir"))
}

$code = Invoke-Setup @('/S', '/USER')
if ($code -ne 0) { throw "setup /S /USER before the recheck cases exited $code" }

# While this handle is open, a program file refuses write access as one that runs does.
foreach ($name in @('qconvoy-send.exe', 'LICENSE')) {
  $script:holding = $name
  foreach ($run in Get-RecheckRuns) {
    $what = "$(Split-Path -Leaf $run[0]) $($run[1]) with $name held for 2 s"
    $held = [IO.File]::Open((Join-Path $userDir $name), 'Open', 'Read', 'Read')
    try {
      $process = Start-Working $run[0] $run[1]
      if ($process.WaitForExit(2000)) { throw "$what exited $($process.ExitCode) before the file was free: $(Get-Content -LiteralPath $recheckErr -Raw)" }
    } finally {
      $held.Dispose()
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    if (-not $process.WaitForExit(300000)) { throw "$what did not exit within 300 s" }
    $text = "$(Get-Content -LiteralPath $recheckErr -Raw)".Trim()
    if ($process.ExitCode -ne 0 -or $text) { throw "$what exited $($process.ExitCode) with [$text]" }
    Write-Output "$what exited 0, $($clock.ElapsedMilliseconds) ms after it was free"
  }
  if (Test-Path $recheckPaths[0]) { throw "the uninstall with $name held for 2 s left the entry" }
  Remove-Folder $userDir
  $code = Invoke-Setup @('/S', '/USER')
  if ($code -ne 0) { throw "setup /S /USER after the uninstall with $name held exited $code" }
}
Write-Output 'PASS: with qconvoy-send.exe or LICENSE held until 2 s after they began, setup /S and uninstall /S _?= waited for it, exited 0 and did their work'

$script:holding = 'LICENSE'
$before = Get-InstallState $userDir $recheckPaths
foreach ($run in Get-RecheckRuns) {
  $what = "$(Split-Path -Leaf $run[0]) $($run[1]) with qconvoy-send.exe started while LICENSE was held"
  $held = [IO.File]::Open((Join-Path $userDir 'LICENSE'), 'Open', 'Read', 'Read')
  try {
    $process = Start-Working $run[0] $run[1]
    Start-Process -FilePath (Join-Path $userDir 'qconvoy-send.exe') | Out-Null
    Wait-Until { Test-Loaded $userDir } "qconvoy-send.exe loaded nothing from $userDir"
    $held.Dispose()
    if (-not $process.WaitForExit(300000)) { throw "$what did not exit within 300 s" }
    $text = "$(Get-Content -LiteralPath $recheckErr -Raw)".Trim()
    if (@(7, 8) -notcontains $process.ExitCode) { throw "$what exited $($process.ExitCode) with [$text], expected 7 or 8" }
    if ((Get-InstallState $userDir $recheckPaths) -ne $before) { throw "$what changed the install" }
    Write-Output "$what exited $($process.ExitCode): $text"
  } finally {
    $held.Dispose()
    Stop-QConvoy $userDir
  }
}
Invoke-Uninstall $userDir 'per-user after the recheck cases'
Write-Output 'PASS: setup /S and uninstall /S _?= refused with qconvoy-send.exe started while they waited for LICENSE, and changed nothing'

$code = Invoke-Setup @('/S', '/USER')
if ($code -ne 0) { throw "setup /S /USER before the move exited $code" }
$other = Join-Path $env:LOCALAPPDATA 'QConvoy Mock Other'
$old = Join-Path $userDir 'uninstall.exe'
$what = "setup /S /USER /D=$other with $old held for 2 s"
$process = Start-Process -FilePath $setup -ArgumentList '/S', '/USER', "/D=$other" -RedirectStandardError $recheckErr -PassThru
$null = $process.Handle
while (-not ($uninstall = Get-Process uninstall -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $old })) {
  if ($process.HasExited) { throw "$what exited $($process.ExitCode) without running it: $(Get-Content -LiteralPath $recheckErr -Raw)" }
  Start-Sleep -Milliseconds 20
}
$held = [IO.File]::Open($old, 'Open', 'Read', 'Read')
try {
  if (-not $uninstall.WaitForExit(300000)) { throw "$old did not exit within 300 s" }
  if ($process.WaitForExit(2000)) { throw "$what exited $($process.ExitCode) before the file was free" }
} finally {
  $held.Dispose()
}
if (-not $process.WaitForExit(300000)) { throw "$what did not exit within 300 s" }
$text = "$(Get-Content -LiteralPath $recheckErr -Raw)".Trim()
if ($process.ExitCode -ne 0 -or $text) { throw "$what exited $($process.ExitCode) with [$text]" }
Assert-Moved $userDir $what
Assert-Version $other $what
Invoke-Uninstall $other 'per-user after the move'
Write-Output 'PASS: setup into another folder deleted the old folder, whose uninstall.exe was held until 2 s after it ended'
