# Dot-sourced by check-installer.ps1.

# An elevated all-users setup, then its uninstall, not in place, each while rename-copies.ps1 runs
# as the same user without administrator rights: that process can neither rename nor write into a
# folder either runs a program or loads a DLL from.
$limited = Join-Path ([IO.Path]::GetTempPath()) 'qconvoy-limited'
if (Test-Path $limited) { Remove-Item -Recurse -Force $limited }
New-Item -ItemType Directory -Path $limited | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'rename-copies.ps1') -Destination $limited
$powershell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'

# Runs $File with $Arguments beside rename-copies.ps1 until it has exited and $Done holds. Returns
# the exit code, standard error, rename-copies.ps1's log lines and the folders that held the
# uninstaller's copy.
function Invoke-BesideLimited([string] $Name, [string] $File, [string[]] $Arguments, [scriptblock] $Done) {
  $log = Join-Path $limited "$Name.log"
  $stop = Join-Path $limited "$Name.stop"
  $err = Join-Path $work "$Name.err"
  $copies = @{}
  $readLog = { if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log } }
  try {
    $started = [LimitedUser]::Start("`"$powershell`" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$limited\rename-copies.ps1`" -Log `"$log`" -Stop `"$stop`"", $limited)
    # Gone already when it failed at its start; then it wrote no log.
    $helper = Get-Process -Id $started -ErrorAction SilentlyContinue
    if ($null -ne $helper) { $null = $helper.Handle }
    Wait-Until { @(& $readLog).Count -gt 0 } 'the process without administrator rights wrote no log'
    $first = @(& $readLog)[0]
    if ($first -ne 'ready') { throw "rename-copies.ps1 logged $first, expected a process without administrator rights" }
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -RedirectStandardError $err -PassThru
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
  # $stop is deleted with its folder, which the process holds until it has read it.
  if ($null -ne $helper -and -not $helper.WaitForExit(60000)) { throw 'rename-copies.ps1 did not end within 60 s' }
  $code = $null
  if ($process.HasExited) { $code = $process.ExitCode }
  $lines = @(& $readLog)
  Write-Host "$Name exited [$code]; copies of the uninstaller in [$($copies.Keys -join ', ')]; without administrator rights: $($lines -join '; ')"
  [pscustomobject]@{ Code = $code; Err = (Get-Content -LiteralPath $err -Raw); Lines = $lines; Copies = @($copies.Keys) }
}

$problems = @()
$temp = @(Get-TempCopies)
$installRun = Invoke-BesideLimited 'elevated-setup' $Setup @('/S', '/MACHINE') { $true }
if ($installRun.Code -ne 0) {
  $problems += "the elevated setup exited $($installRun.Code): $($installRun.Err)"
  $code = Invoke-Setup @('/S', '/MACHINE')
  if ($code -ne 0) { throw "setup /S /MACHINE before the elevated uninstall exited $code" }
}
$uninstallRun = Invoke-BesideLimited 'elevated-uninstall' (Join-Path $machineDir 'uninstall.exe') @('/S') { -not (Test-Path -LiteralPath $machineDir) }
if ($uninstallRun.Code -ne 0) { $problems += "the elevated uninstall exited $($uninstallRun.Code): $($uninstallRun.Err)" }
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
Write-Output 'PASS: during an elevated setup and uninstall a process without administrator rights could neither rename nor write into the folders of their temporary files, and both exited 0 leaving none of them'
