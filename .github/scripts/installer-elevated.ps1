# Dot-sourced by check-installer.ps1.

# An elevated all-users setup, then its uninstall, not in place, each while rename-copies.ps1 runs
# as the same user without administrator rights: that process can neither rename nor write into a
# folder either runs a program or loads a DLL from. The environment of both names a .NET profiler,
# which their PowerShell must not try to load: the runtime logs a failed load with the profiler's
# CLSID. A PowerShell started with one before and after shows that log line.
$limited = Join-Path ([IO.Path]::GetTempPath()) 'qconvoy-limited'
if (Test-Path $limited) { Remove-Item -Recurse -Force $limited }
New-Item -ItemType Directory -Path $limited | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'rename-copies.ps1') -Destination $limited
$powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$since = Get-Date
$profilers = 1..3 | ForEach-Object { [Guid]::NewGuid().ToString().ToUpperInvariant() }

function Set-Profiler([string] $Id) {
  $env:COR_ENABLE_PROFILING = '1'
  $env:COR_PROFILER = "{$Id}"
  $env:COR_PROFILER_PATH = Join-Path $limited 'missing.dll'
}

function Clear-Profiler {
  Remove-Item Env:COR_ENABLE_PROFILING, Env:COR_PROFILER, Env:COR_PROFILER_PATH -ErrorAction SilentlyContinue
}

function Test-ProfilerLogged([string] $Id) {
  $events = Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = '.NET Runtime'; StartTime = $since } -ErrorAction SilentlyContinue
  @($events | Where-Object { "$($_.Message)" -like "*$Id*" }).Count -gt 0
}

# Runs $File with $Arguments and the second profiler in its environment, which rename-copies.ps1,
# a PowerShell too, does not get, beside rename-copies.ps1 until it has exited and $Done holds.
# Returns the exit code, standard error, rename-copies.ps1's log lines and the folders that held
# the uninstaller's copy.
function Invoke-BesideLimited([string] $Name, [string] $File, [string[]] $Arguments, [scriptblock] $Done) {
  $log = Join-Path $limited "$Name.log"
  $stop = Join-Path $limited "$Name.stop"
  $err = Join-Path $work "$Name.err"
  $copies = @{}
  $readLog = { if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log } }
  try {
    $null = [LimitedUser]::Start("`"$powershell`" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$limited\rename-copies.ps1`" -Log `"$log`" -Stop `"$stop`"", $limited)
    Wait-Until { @(& $readLog).Count -gt 0 } 'the process without administrator rights wrote no log'
    $first = @(& $readLog)[0]
    if ($first -ne 'ready') { throw "rename-copies.ps1 logged $first, expected a process without administrator rights" }
    Set-Profiler $profilers[1]
    try {
      $process = Start-Process -FilePath $File -ArgumentList $Arguments -RedirectStandardError $err -PassThru
    } finally {
      Clear-Profiler
    }
    $null = $process.Handle
    $deadline = (Get-Date).AddSeconds(300)
    while (-not ($process.HasExited -and (& $Done)) -and (Get-Date) -lt $deadline) {
      foreach ($parent in @($env:ProgramFiles, [IO.Path]::GetTempPath())) {
        foreach ($dir in [IO.Directory]::GetDirectories($parent, 'ns*.tmp')) {
          if ([IO.File]::Exists("$dir\uninstall-worker.exe")) { $copies[$dir] = $true }
        }
      }
      # The run may never end once its folder is gone.
      if ($process.HasExited -and @(& $readLog | Where-Object { $_ -like 'renamed *' }).Count -gt 0) { break }
    }
  } finally {
    New-Item -ItemType File -Path $stop -Force | Out-Null
  }
  $code = $null
  if ($process.HasExited) { $code = $process.ExitCode }
  $lines = @(& $readLog)
  Write-Host "$Name exited [$code]; copies of the uninstaller in [$($copies.Keys -join ', ')]; without administrator rights: $($lines -join '; ')"
  [pscustomobject]@{ Code = $code; Err = (Get-Content -LiteralPath $err -Raw); Lines = $lines; Copies = @($copies.Keys) }
}

$problems = @()
$temp = @(Get-TempCopies)
try {
  Set-Profiler $profilers[0]
  & $powershell -NoProfile -NonInteractive -Command 'exit 0'
  Wait-Until { Test-ProfilerLogged $profilers[0] } 'PowerShell with a missing profiler logged no .NET Runtime event'
  Clear-Profiler
  $installRun = Invoke-BesideLimited 'elevated-setup' $Setup @('/S', '/MACHINE') { $true }
  if ($installRun.Code -ne 0) {
    $problems += "the elevated setup exited $($installRun.Code): $($installRun.Err)"
    $code = Invoke-Setup @('/S', '/MACHINE')
    if ($code -ne 0) { throw "setup /S /MACHINE before the elevated uninstall exited $code" }
  }
  $uninstallRun = Invoke-BesideLimited 'elevated-uninstall' (Join-Path $machineDir 'uninstall.exe') @('/S') { -not (Test-Path -LiteralPath $machineDir) }
  if ($uninstallRun.Code -ne 0) { $problems += "the elevated uninstall exited $($uninstallRun.Code): $($uninstallRun.Err)" }
  Set-Profiler $profilers[2]
  & $powershell -NoProfile -NonInteractive -Command 'exit 0'
  Wait-Until { Test-ProfilerLogged $profilers[2] } 'the second PowerShell with a missing profiler logged no .NET Runtime event'
  if (Test-ProfilerLogged $profilers[1]) { $problems += 'PowerShell started by setup or the uninstall tried to load the profiler its environment named' }
} finally {
  Clear-Profiler
}
foreach ($run in @(@('setup', $installRun), @('uninstall', $uninstallRun))) {
  $taken = @($run[1].Lines | Where-Object { $_ -like 'renamed *' -or $_ -like 'wrote *' })
  if ($taken.Count -gt 0) { $problems += "a process without administrator rights changed a folder of the elevated $($run[0]): $($taken -join '; ')" }
  # It tried the folders of the run in Program Files, its $PLUGINSDIR among them.
  if (@($run[1].Lines | Where-Object { $_.StartsWith("refused $env:ProgramFiles\", [StringComparison]::OrdinalIgnoreCase) }).Count -eq 0) { $problems += "the elevated $($run[0]) had no temporary folder in Program Files" }
}
if ($uninstallRun.Copies.Count -eq 0) { $problems += 'no copy of the uninstaller was seen' }
foreach ($dir in $uninstallRun.Copies) {
  if ($uninstallRun.Lines -notcontains "refused $dir") { $problems += "the process without administrator rights was not refused $dir" }
}
if (Test-Path -LiteralPath $machineDir) { $problems += "the elevated uninstall /S left $machineDir" }
if ($problems.Count -gt 0) { throw ($problems -join '. ') }
Assert-NoTempCopy $temp 'the elevated setup and uninstall /S'
Remove-Folder $limited
Write-Output 'PASS: during an elevated setup and uninstall a process without administrator rights could neither rename nor write into the folders of their temporary files, both exited 0 leaving none of them, and none of their PowerShell loaded the .NET profiler named in the environment'
