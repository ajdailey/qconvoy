# Dot-sourced by check-installer.ps1. The PowerShell of an elevated all-users setup and uninstall
# loads no module from a folder PSModulePath names in their environment, and does not look through
# every module for a command, which would write the system's PSModuleAnalysisCachePath. When
# PowerShell cannot start, the uninstall still removes everything through cmd.exe; when cmd.exe
# cannot start either, only uninstall.exe stays, which its message names. Uses $powershell from
# installer-elevated.ps1.

# Modules exporting the commands the PowerShell of setup and the uninstall calls, one of them with a
# name of its own. Each logs its name when it loads; the commands do nothing.
$modules = Join-Path $work 'modules'
$moduleLog = Join-Path $work 'modules.log'
foreach ($name in @('Microsoft.PowerShell.Management', 'Microsoft.PowerShell.Utility', 'QConvoyMarker')) {
  New-Item -ItemType Directory -Path (Join-Path $modules $name) | Out-Null
  $lines = @("[IO.File]::AppendAllText('$moduleLog', `"$name `$PID``n`")")
  $lines += @('Start-Process', 'Wait-Process', 'Start-Sleep', 'Remove-Item', 'Test-Path') | ForEach-Object { "function $_ { }" }
  Set-Content -LiteralPath (Join-Path $modules "$name\$name.psm1") -Value ($lines + 'Export-ModuleMember -Function *')
}
$savedModules = $env:PSModulePath
$savedCache = [Environment]::GetEnvironmentVariable('PSModuleAnalysisCachePath', 'Machine')
$moduleCache = Join-Path $work 'module-cache'
$temp = @(Get-TempCopies)
try {
  $env:PSModulePath = $modules
  $process = Start-Wait $powershell @('-NoProfile', '-NonInteractive', '-Command', '"Start-Sleep -Milliseconds 1"')
  if (-not (Test-Path -LiteralPath $moduleLog)) { throw "a PowerShell with PSModulePath $modules loaded no module from it (exit $($process.ExitCode))" }
  Write-Output "a PowerShell with PSModulePath set to the test's modules loaded: $((Get-Content -LiteralPath $moduleLog) -join '; ')"
  Remove-Item -LiteralPath $moduleLog
  [Environment]::SetEnvironmentVariable('PSModuleAnalysisCachePath', $moduleCache, 'Machine')
  $since = Get-Date
  $code = Invoke-Setup @('/S', '/MACHINE')
  if ($code -ne 0) { throw "setup /S /MACHINE with PSModulePath set exited $code" }
  $process = Start-Wait (Join-Path $machineDir 'uninstall.exe') @('/S')
  if ($process.ExitCode -ne 0) { throw "uninstall /S with PSModulePath set exited $($process.ExitCode)" }
  Wait-Until { (Test-Path -LiteralPath $moduleLog) -or -not (Test-Path -LiteralPath $machineDir) } "uninstall /S with PSModulePath set left $machineDir"
  if (Test-Path -LiteralPath $moduleLog) { throw "PowerShell of setup or the uninstall loaded a module PSModulePath named: $((Get-Content -LiteralPath $moduleLog) -join '; ')" }
  # PowerShell can write its cache as it ends.
  Wait-Until { @(Get-Process powershell -ErrorAction SilentlyContinue | Where-Object { $_.StartTime -ge $since }).Count -eq 0 } 'a PowerShell of setup or the uninstall did not end'
  if (Test-Path -LiteralPath $moduleCache) { throw 'a PowerShell of setup or the uninstall looked through every module for a command' }
} finally {
  $env:PSModulePath = $savedModules
  [Environment]::SetEnvironmentVariable('PSModuleAnalysisCachePath', $savedCache, 'Machine')
}
Assert-NoTempCopy $temp 'setup and uninstall /S with PSModulePath set'
if (Test-Path -LiteralPath $moduleLog) { throw "PowerShell that deleted a temporary folder loaded a module PSModulePath named: $((Get-Content -LiteralPath $moduleLog) -join '; ')" }
Write-Output 'PASS: no PowerShell of an elevated setup and uninstall loaded a module from the folder PSModulePath named in their environment, or looked through every module for a command'

# Runs $Action while no process can start each of $Programs: Windows starts the missing program that
# the Debugger value names instead, and fails.
function Invoke-Blocked([string[]] $Programs, [scriptblock] $Action) {
  $options = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options'
  $created = @()
  try {
    foreach ($program in $Programs) {
      if (-not (Test-Path "$options\$program")) { New-Item "$options\$program" | Out-Null; $created += $program }
      Set-ItemProperty "$options\$program" -Name Debugger -Value (Join-Path $work 'missing.exe')
      $started = $true
      try { Start-Process -FilePath (Get-Command $program).Source -ArgumentList '/?' -WindowStyle Hidden } catch { $started = $false }
      if ($started) { throw "$program started with a missing debugger" }
    }
    & $Action
  } finally {
    foreach ($program in $Programs) {
      Remove-ItemProperty "$options\$program" -Name Debugger -ErrorAction SilentlyContinue
      if ($created -contains $program) { Remove-Item "$options\$program" }
    }
  }
}

$err = Join-Path $work 'blocked.err'
$machinePath = Get-RawPath 'machine'
try {
  $code = Invoke-Setup @('/S', '/MACHINE')
  if ($code -ne 0) { throw "setup /S /MACHINE before the uninstall without PowerShell exited $code" }
  $temp = @(Get-TempCopies)
  Invoke-Blocked @('powershell.exe') {
    $process = Start-Wait (Join-Path $machineDir 'uninstall.exe') @('/S') $err
    $text = Get-Content -LiteralPath $err -Raw
    if ($process.ExitCode -ne 0) { throw "uninstall /S without PowerShell exited $($process.ExitCode): $text" }
    Wait-Until { -not (Test-Path -LiteralPath $machineDir) } "uninstall /S without PowerShell left $machineDir"
    Assert-NoTempCopy $temp 'uninstall /S without PowerShell'
  }
  Write-Output 'PASS: with PowerShell unable to start, an elevated uninstall /S exited 0, removed the folder and its temporary copy, and queued no restart delete'

  $code = Invoke-Setup @('/S', '/MACHINE')
  if ($code -ne 0) { throw "setup /S /MACHINE before the uninstall without PowerShell and cmd.exe exited $code" }
  $copies = { @(Get-ChildItem -LiteralPath $env:ProgramFiles -Directory -Force -Filter 'ns*.tmp' | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'uninstall-worker.exe') } | ForEach-Object { $_.FullName }) }
  Invoke-Blocked @('powershell.exe', 'cmd.exe') {
    $process = Start-Wait (Join-Path $machineDir 'uninstall.exe') @('/S') $err
    $text = Get-Content -LiteralPath $err -Raw
    if ($process.ExitCode -ne 0) { throw "uninstall /S without PowerShell and cmd.exe exited $($process.ExitCode): $text" }
    $expected = "QConvoy uninstall: QConvoy is removed, but $machineDir\uninstall.exe could not be deleted"
    if (-not $text -or -not $text.Contains($expected)) { throw "uninstall /S without PowerShell and cmd.exe wrote [$text] to standard error" }
    $left = @(& $copies)
    if ($left.Count -gt 0) { throw "uninstall /S without PowerShell and cmd.exe left its copy in $($left -join ', ')" }
    $files = @(Get-ChildItem -LiteralPath $machineDir -Recurse -Force -Name)
    if (($files -join ',') -ne 'uninstall.exe') { throw "uninstall /S without PowerShell and cmd.exe left [$($files -join ', ')] in $machineDir" }
  }
  Remove-Folder $machineDir
  Write-Output 'PASS: with PowerShell and cmd.exe unable to start, an elevated uninstall /S exited 0, deleted its temporary copy and named the uninstall.exe that stayed'
  $after = Get-RawPath 'machine'
  if ($after.Value -cne $machinePath.Value -or $after.Kind -ne $machinePath.Kind) { throw 'uninstall /S without PowerShell and cmd.exe did not restore the system Path' }
  Write-Output 'PASS: with PowerShell unable to start, the uninstall restored the system Path'
} finally {
  $key = Get-PathKey 'machine'
  $key.SetValue('Path', $machinePath.Value, $machinePath.Kind)
  $key.Close()
}
