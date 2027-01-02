# Dot-sourced by check-installer.ps1. cmd.exe deletes the uninstaller's copy, the install folder and,
# on arm64, the plugin folders after setup and the uninstaller exit:
#   - with PowerShell blocked, no window shows, and the user's environment and cmd.exe settings
#     change nothing;
#   - also in folders whose names hold characters that cmd.exe reads as commands;
#   - when cmd.exe is blocked or switched off by policy, the uninstall deletes its copy and names the
#     uninstall.exe that stays.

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

# Sets the values $Values (name to value) of the registry key $Key while $Action runs.
function Use-Values([string] $Key, [hashtable] $Values, [scriptblock] $Action) {
  $made = -not (Test-Path $Key)
  if ($made) { New-Item $Key -Force | Out-Null }
  $before = Get-Item $Key
  $old = @{}
  foreach ($name in $Values.Keys) { $old[$name] = $before.GetValue($name) }
  try {
    foreach ($name in $Values.Keys) { Set-ItemProperty $Key -Name $name -Value $Values[$name] }
    & $Action
  } finally {
    foreach ($name in $Values.Keys) {
      if ($null -eq $old[$name]) { Remove-ItemProperty $Key -Name $name } else { Set-ItemProperty $Key -Name $name -Value $old[$name] }
    }
    if ($made) { Remove-Item $Key }
  }
}

# Sets the environment variables $Values while $Action runs.
function Use-Environment([hashtable] $Values, [scriptblock] $Action) {
  $old = @{}
  foreach ($name in $Values.Keys) { $old[$name] = [Environment]::GetEnvironmentVariable($name) }
  try {
    foreach ($name in $Values.Keys) { [Environment]::SetEnvironmentVariable($name, $Values[$name]) }
    & $Action
  } finally {
    foreach ($name in $old.Keys) { [Environment]::SetEnvironmentVariable($name, $old[$name]) }
  }
}

$err = Join-Path $work 'cleanup.err'
$machinePath = Get-RawPath 'machine'
$cmdExe = Join-Path ([Environment]::GetFolderPath('System')) 'cmd.exe'
$marker = Join-Path $work 'autorun.txt'

# The cmd.exe of a hidden one that ends at once, as the uninstall starts it, is seen.
[NewWindows]::Start()
try {
  Start-Process -FilePath $cmdExe -ArgumentList '/d', '/c', "start `"mock child`" `"$cmdExe`" /d /c ping.exe -n 10 127.0.0.1" -WindowStyle Hidden
  Wait-Until { [NewWindows]::Found().Count -gt 0 } 'the window of a cmd.exe was not seen'
} finally {
  [NewWindows]::Stop()
}
Write-Output "the window of a cmd.exe was seen: $([NewWindows]::Found() -join '; ')"
# One that the WMI service starts is ignored.
[NewWindows]::Start()
try {
  $created = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$cmdExe`" /d /c ping.exe -n 5 127.0.0.1" }
  if ($created.ReturnValue -ne 0) { throw "WMI started no cmd.exe: $($created.ReturnValue)" }
  Wait-Until { @([NewWindows]::Others() | Where-Object { $_ -like "* $($created.ProcessId) *" }).Count -gt 0 } "the window of the unrelated cmd.exe $($created.ProcessId) was not ignored; seen: $([NewWindows]::Found() -join '; ')"
} finally {
  [NewWindows]::Stop()
}
if ([NewWindows]::Found().Count -gt 0) { throw "windows of unrelated programs counted: $([NewWindows]::Found() -join '; ')" }
Write-Output "the window of an unrelated cmd.exe was ignored: $([NewWindows]::Others() -join '; ')"

# A folder with a ping.exe, a start.exe and a cmd.exe that are no programs, first in Path.
$mock = Join-Path $work 'mock-path'
New-Item -ItemType Directory -Path $mock | Out-Null
foreach ($name in @('cmd', 'ping', 'start', 'rd', 'uninstall-worker')) { Set-Content -LiteralPath (Join-Path $mock "$name.bat") -Value "@echo mock>>`"$marker`"" }
$environment = @{ COMSPEC = (Join-Path $mock 'cmd.bat'); PATHEXT = '.BAT'; Path = $mock; SystemRoot = (Join-Path $work 'mock-root') }
$settings = @{ AutoRun = "echo autorun>>`"$marker`""; EnableExtensions = 0; DelayedExpansion = 0 }
try {
  Use-Values 'HKLM:\SOFTWARE\Microsoft\Command Processor' $settings {
    Use-Values 'HKCU:\Software\Microsoft\Command Processor' $settings {
      $null = Start-Wait $cmdExe @('/c', 'exit')
      if (-not (Test-Path -LiteralPath $marker)) { throw 'cmd.exe without /d did not run its AutoRun command' }
      Remove-Item -LiteralPath $marker
      Invoke-Blocked @('powershell.exe') {
        $temp = @(Get-TempCopies)
        [NewWindows]::Start()
        try {
          foreach ($run in @(@($setup, @('/S', '/MACHINE')), @((Join-Path $machineDir 'uninstall.exe'), @('/S')))) {
            Use-Environment $environment { $script:process = Start-Wait $run[0] $run[1] $err }
            if ($process.ExitCode -ne 0) { throw "$($run[0]) without PowerShell exited $($process.ExitCode): $(Get-Content -LiteralPath $err -Raw)" }
          }
          $clock = [Diagnostics.Stopwatch]::StartNew()
          Wait-Until { -not (Test-Path -LiteralPath $machineDir) } "uninstall /S without PowerShell left $machineDir"
          Assert-NoTempCopy $temp 'setup and uninstall /S without PowerShell'
          if ($clock.Elapsed.TotalSeconds -gt 60) { throw "the folders went only after $($clock.Elapsed.TotalSeconds) s" }
        } finally {
          [NewWindows]::Stop()
        }
      }
    }
  }
  if (Test-Path -LiteralPath $marker) { throw "the cmd.exe of setup or the uninstall ran [$((Get-Content -LiteralPath $marker) -join ', ')]" }
  if ([NewWindows]::Others().Count -gt 0) { Write-Output "windows of other programs: $([NewWindows]::Others() -join '; ')" }
  if ([NewWindows]::Found().Count -gt 0) { throw "setup and uninstall /S showed $([NewWindows]::Found() -join '; ')" }
  Write-Output 'PASS: with PowerShell blocked, another COMSPEC, PATHEXT, Path and SystemRoot, an AutoRun command and the cmd.exe extensions off, an elevated setup and uninstall /S exited 0, removed every folder, showed no window and queued no restart delete'

  # Without administrator rights, so that %TEMP% and the install folder both have the name.
  $odd = Join-Path $env:LOCALAPPDATA "qconvoy a  b!c^d&e (f), 'g' = @h~[i]{j}+``"
  foreach ($name in @('temp', 'work')) { New-Item -ItemType Directory -Path "$odd\$name" | Out-Null }
  $oddDir = "$odd\!QCONVOY_DELETE_DIR! & x"
  Use-Environment @{ TMP = "$odd\temp"; TEMP = "$odd\temp" } {
    foreach ($command in @("`"$setup`" /S /USER /D=$oddDir", "`"$oddDir\uninstall.exe`" /S")) {
      $started = Get-Process -Id ([LimitedUser]::Start($command, $odd))
      $null = $started.Handle
      if (-not $started.WaitForExit(300000)) { throw "$command did not exit within 300 s" }
      if ($started.ExitCode -ne 0) { throw "$command exited $($started.ExitCode)" }
    }
  }
  Wait-Until { -not (Test-Path -LiteralPath $oddDir) } "uninstall /S left $oddDir"
  Wait-Until { @(Get-ChildItem -LiteralPath "$odd\temp" -Force).Count -eq 0 } "setup and uninstall /S left files in $odd\temp"
  Remove-Folder $odd
  Write-Output "PASS: setup and uninstall /S without administrator rights removed every folder with $odd as the install folder and %TEMP%"

  $copies = { @(Get-ChildItem -LiteralPath $env:ProgramFiles -Directory -Force -Filter 'ns*.tmp' | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'uninstall-worker.exe') } | ForEach-Object { $_.FullName }) }
  $uninstallAlone = {
    $process = Start-Wait (Join-Path $machineDir 'uninstall.exe') @('/S') $err
    $text = Get-Content -LiteralPath $err -Raw
    if ($process.ExitCode -ne 0) { throw "uninstall /S without cmd.exe exited $($process.ExitCode): $text" }
    $expected = "QConvoy uninstall: QConvoy is removed, but $machineDir\uninstall.exe could not be deleted"
    if (-not $text -or -not $text.Contains($expected)) { throw "uninstall /S without cmd.exe wrote [$text] to standard error" }
    $left = @(& $copies)
    if ($left.Count -gt 0) { throw "uninstall /S without cmd.exe left its copy in $($left -join ', ')" }
    $files = @(Get-ChildItem -LiteralPath $machineDir -Recurse -Force -Name)
    if (($files -join ',') -ne 'uninstall.exe') { throw "uninstall /S without cmd.exe left [$($files -join ', ')] in $machineDir" }
  }
  $running = { @(Get-CimInstance Win32_Process -Filter "Name='cmd.exe'" | Where-Object { $_.CommandLine -like '*QCONVOY_*' }) }
  foreach ($way in @('blocked', 'switched off by policy')) {
    $code = Invoke-Setup @('/S', '/MACHINE')
    if ($code -ne 0) { throw "setup /S /MACHINE before the uninstall without cmd.exe exited $code" }
    Wait-Until { @(& $running).Count -eq 0 } 'the cmd.exe of setup did not end'
    if ($way -eq 'blocked') {
      Invoke-Blocked @('cmd.exe') $uninstallAlone
    } else {
      Use-Values 'HKCU:\Software\Policies\Microsoft\Windows\System' @{ DisableCMD = 1 } $uninstallAlone
      $waiting = @(& $running)
      if ($waiting.Count -gt 0) { throw "a cmd.exe of the uninstall waits: $($waiting[0].CommandLine)" }
    }
    Remove-Folder $machineDir
    Write-Output "PASS: with cmd.exe $way, an elevated uninstall /S exited 0, deleted its temporary copy and named the uninstall.exe that stayed"
  }
  $after = Get-RawPath 'machine'
  if ($after.Value -cne $machinePath.Value -or $after.Kind -ne $machinePath.Kind) { throw 'the uninstalls did not restore the system Path' }
} finally {
  $key = Get-PathKey 'machine'
  $key.SetValue('Path', $machinePath.Value, $machinePath.Kind)
  $key.Close()
}
