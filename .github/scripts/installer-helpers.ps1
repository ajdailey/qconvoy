# Dot-sourced by check-installer.ps1: the functions its case files share.

# Runs $File with $Arguments, waits up to 300 s and returns the process; standard error goes to
# $Err when given.
function Start-Wait([string] $File, [string[]] $Arguments, [string] $Err) {
  $options = @{ FilePath = $File; ArgumentList = $Arguments; PassThru = $true }
  if ($Err) { $options.RedirectStandardError = $Err }
  $process = Start-Process @options
  # Reading Handle keeps the exit code available after the process exits.
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) { throw "$File $Arguments did not exit within 300 s" }
  $process
}

# The registry key holding the Path of $Scope.
function Get-PathKey([string] $Scope) {
  if ($Scope -eq 'machine') {
    [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $true)
  } else {
    [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
  }
}

# The Path value of $Scope as stored (variables unexpanded) and its type; "" and $null when
# absent.
function Get-RawPath([string] $Scope) {
  $key = Get-PathKey $Scope
  try {
    $kind = $null
    if ($key.GetValueNames() -contains 'Path') { $kind = $key.GetValueKind('Path') }
    [pscustomobject]@{
      Value = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
      Kind = $kind
    }
  } finally {
    $key.Close()
  }
}

# How many entries of the $Scope Path name $Dir.
function Get-PathCount([string] $Scope, [string] $Dir) {
  @((Get-RawPath $Scope).Value -split ';' | Where-Object { $_.TrimEnd('\') -eq $Dir.TrimEnd('\') }).Count
}

function Invoke-Setup([string[]] $Arguments) {
  (Start-Wait $setup $Arguments).ExitCode
}

# Deletes $Dir, retrying for up to 30 s: uninstall.exe stays locked for a moment after its
# process exits (measured on windows-11-arm).
function Remove-Folder([string] $Dir) {
  $deadline = (Get-Date).AddSeconds(30)
  while ($true) {
    try {
      Remove-Item -Recurse -Force -LiteralPath $Dir -ErrorAction Stop
      return
    } catch {
      if ((Get-Date) -gt $deadline) { throw }
      Start-Sleep -Milliseconds 500
    }
  }
}

# Throws when setup left $Dir after it moved the install elsewhere.
function Assert-Moved([string] $Dir, [string] $What) {
  if (-not (Test-Path -LiteralPath $Dir)) { return }
  $left = @(Get-ChildItem -LiteralPath $Dir -Recurse -Force -Name)
  throw "$What left $Dir with [$($left -join ', ')]"
}

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class InstallerHolders {
    [StructLayout(LayoutKind.Sequential)]
    struct RM_UNIQUE_PROCESS { public int dwProcessId; public uint StartLow; public uint StartHigh; }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct RM_PROCESS_INFO {
        public RM_UNIQUE_PROCESS Process;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string strAppName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string strServiceShortName;
        public int ApplicationType;
        public uint AppStatus;
        public uint TSSessionId;
        [MarshalAs(UnmanagedType.Bool)] public bool bRestartable;
    }

    [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
    static extern int RmStartSession(out uint handle, int flags, StringBuilder key);
    [DllImport("rstrtmgr.dll")]
    static extern int RmEndSession(uint handle);
    [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
    static extern int RmRegisterResources(uint handle, uint files, string[] names, uint apps, IntPtr app, uint services, string[] serviceNames);
    [DllImport("rstrtmgr.dll")]
    static extern int RmGetList(uint handle, out uint needed, ref uint count, [In, Out] RM_PROCESS_INFO[] info, ref uint reasons);

    // The processes Restart Manager reports holding the file, as "pid name [service]", or
    // "none", or the failing call and its error.
    public static string RestartManager(string path) {
        uint handle;
        int r = RmStartSession(out handle, 0, new StringBuilder(64));
        if (r != 0) return "RmStartSession error " + r;
        try {
            r = RmRegisterResources(handle, 1, new string[] { path }, 0, IntPtr.Zero, 0, null);
            if (r != 0) return "RmRegisterResources error " + r;
            uint needed = 0, count = 0, reasons = 0;
            r = RmGetList(handle, out needed, ref count, null, ref reasons);
            if (r == 0) return "none";
            // 234 ERROR_MORE_DATA: count is too small for the list.
            if (r != 234) return "RmGetList error " + r;
            RM_PROCESS_INFO[] info = new RM_PROCESS_INFO[needed + 4];
            count = (uint)info.Length;
            r = RmGetList(handle, out needed, ref count, info, ref reasons);
            if (r != 0) return "RmGetList error " + r;
            List<string> parts = new List<string>();
            for (int i = 0; i < count; i++) {
                string service = info[i].strServiceShortName.Length > 0 ? " [" + info[i].strServiceShortName + "]" : "";
                parts.Add(info[i].Process.dwProcessId + " " + info[i].strAppName + service);
            }
            return parts.Count == 0 ? "none" : string.Join("; ", parts.ToArray());
        } finally {
            RmEndSession(handle);
        }
    }
}
'@
Add-Type -TypeDefinition (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'child-handles.cs'))
Add-Type -TypeDefinition (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'limited-user.cs'))
. (Join-Path $PSScriptRoot 'temp-copies.ps1')

# Runs the uninstaller in $Dir in place, whose exit code reaches the caller and which leaves
# uninstall.exe and the folder; throws unless it exits 0, only uninstall.exe stays and %TEMP%
# holds no temporary copy, then deletes both. Before throwing it logs the processes Restart
# Manager reports holding each file left.
function Invoke-Uninstall([string] $Dir, [string] $What) {
  $temp = @(Get-TempCopies)
  $process = Start-Wait (Join-Path $Dir 'uninstall.exe') @('/S', "_?=$Dir")
  $left = @(Get-ChildItem -LiteralPath $Dir -Recurse -Force -Name)
  if ($process.ExitCode -ne 0 -or ($left -join ',') -ne 'uninstall.exe') {
    foreach ($name in ($left | Where-Object { $_ -ne 'uninstall.exe' })) {
      Write-Output "$What uninstall left $name, held by: $([InstallerHolders]::RestartManager((Join-Path $Dir $name)))"
    }
    throw "$What uninstall exited $($process.ExitCode) and left [$($left -join ', ')] in $Dir"
  }
  Assert-NoTempCopy $temp "$What uninstall /S _?="
  Remove-Folder $Dir
}

# Throws unless qconvoy.exe --version in $Dir exits 0 and prints $cliVersion.
function Assert-Version([string] $Dir, [string] $What) {
  $text = (& (Join-Path $Dir 'qconvoy.exe') --version | Out-String).Trim()
  if ($LASTEXITCODE -ne 0) { throw "$What qconvoy.exe --version exited $LASTEXITCODE" }
  if ($text -ne $cliVersion) { throw "$What qconvoy.exe --version printed [$text], expected [$cliVersion]" }
}

# Throws when a process runs an executable under $Dir. Setup has exited, so a launch it
# started shows within the 5 s wait.
function Assert-NotRunning([string] $Dir, [string] $What) {
  Start-Sleep -Seconds 5
  $running = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith("$Dir\", [StringComparison]::OrdinalIgnoreCase) })
  if ($running.Count -gt 0) { throw "$What started $($running[0].ExecutablePath)" }
}

# True while a process has a QConvoy program in $Dir loaded, read as setup reads it: Windows
# refuses write access to a loaded image with a sharing violation. A missing file is not loaded.
function Test-Loaded([string] $Dir) {
  foreach ($file in $programs) {
    if (-not (Test-Path -LiteralPath (Join-Path $Dir $file))) { continue }
    try {
      [IO.File]::Open((Join-Path $Dir $file), 'Open', 'Write', 'ReadWrite, Delete').Dispose()
    } catch {
      $e = $_.Exception
      if ($e.InnerException) { $e = $e.InnerException }
      # 0x80070020 ERROR_SHARING_VIOLATION
      if ($e.HResult -eq -2147024864) { return $true }
      throw
    }
  }
  $false
}

# Stops every process running an executable under $Dir and waits until Windows releases its
# images.
function Stop-QConvoy([string] $Dir) {
  Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith("$Dir\", [StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Wait-Until { -not (Test-Loaded $Dir) } "QConvoy from $Dir still holds its images"
}

# Every file under $Dir with its size and time, then whether each of $Paths exists.
function Get-InstallState([string] $Dir, [string[]] $Paths) {
  $lines = @(Get-ChildItem -LiteralPath $Dir -Recurse -Force | ForEach-Object { "$($_.FullName) $($_.Length) $($_.LastWriteTimeUtc.Ticks)" })
  foreach ($path in $Paths) { $lines += "$path $(Test-Path -LiteralPath $path)" }
  $lines -join "`n"
}

# Runs silent setup with $Switch and the uninstaller in $Dir in place; throws unless each exits
# $Code after checking again for 5 s, writes "<QConvoy setup|QConvoy uninstall>: $Reason" to
# standard error and leaves Get-InstallState $Dir $Paths as it was.
function Assert-Refused([string] $Scope, [string] $Dir, [string] $Switch, [string[]] $Paths, [int] $Code, [string] $Reason, [string] $When) {
  $before = Get-InstallState $Dir $Paths
  $err = Join-Path $work 'refused.err'
  foreach ($run in @(@($setup, @('/S', $Switch), 'QConvoy setup'), @((Join-Path $Dir 'uninstall.exe'), @('/S', "_?=$Dir"), 'QConvoy uninstall'))) {
    $temp = @(Get-TempCopies)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Wait $run[0] $run[1] $err
    $seconds = $clock.Elapsed.TotalSeconds
    Write-Host "$Scope $($run[2]) $When ended after $([Math]::Round($seconds, 1)) s"
    if ($seconds -lt 5) { throw "$Scope $($run[2]) $When ended after $seconds s, before it had checked for 5 s" }
    $text = Get-Content -LiteralPath $err -Raw
    if ($process.ExitCode -ne $Code) { throw "$Scope $($run[2]) $($run[1]) $When exited $($process.ExitCode), expected $Code`: $text" }
    if (-not $text -or -not $text.Contains("$($run[2]): $Reason")) { throw "$Scope $($run[2]) $When wrote [$text] to standard error" }
    if ((Get-InstallState $Dir $Paths) -ne $before) { throw "$Scope $($run[2]) $When changed the install" }
    Assert-NoTempCopy $temp "$Scope $($run[2]) $When"
  }
}

function Get-ShortcutTarget([string] $Path) {
  (New-Object -ComObject WScript.Shell).CreateShortcut($Path).TargetPath
}

# Throws unless ShellExecute runs a batch file.
function Assert-CmdRuns([string] $What) {
  $cmd = Join-Path $work 'ran.cmd'
  $out = Join-Path $work 'ran.txt'
  Set-Content -LiteralPath $cmd -Value "@echo ran>`"%~dp0ran.txt`""
  Remove-Item -LiteralPath $out -ErrorAction SilentlyContinue
  $process = Start-Process -FilePath $cmd -PassThru
  if (-not $process.WaitForExit(30000)) { throw "$What`: ran.cmd did not exit within 30 s" }
  if (-not (Test-Path $out)) { throw "$What`: ShellExecute did not run ran.cmd" }
}

# Runs $Action while the console host, not Windows Terminal, opens the user's console windows. Windows
# starts Terminal outside RunJob (new-windows.cs), so a window of setup in it would not count.
function Use-ConsoleHost([scriptblock] $Action) {
  $key = 'HKCU:\Console\%%Startup'
  $names = @('DelegationConsole', 'DelegationTerminal')
  $made = -not (Test-Path -LiteralPath $key)
  if ($made) { New-Item -Path $key -Force | Out-Null }
  $before = Get-Item -LiteralPath $key
  $old = @{}
  foreach ($name in $names) { $old[$name] = $before.GetValue($name) }
  try {
    foreach ($name in $names) { Set-ItemProperty -LiteralPath $key -Name $name -Value '{B23D10C0-E52E-411E-9D5B-C09FDF709C7D}' }
    & $Action
  } finally {
    foreach ($name in $names) {
      if ($null -eq $old[$name]) { Remove-ItemProperty -LiteralPath $key -Name $name -ErrorAction SilentlyContinue } else { Set-ItemProperty -LiteralPath $key -Name $name -Value $old[$name] }
    }
    if ($made) { Remove-Item -LiteralPath $key }
  }
}

# Waits up to 120 s for $Condition to hold; throws $Message otherwise.
function Wait-Until([scriptblock] $Condition, [string] $Message) {
  $deadline = (Get-Date).AddSeconds(120)
  while (-not (& $Condition)) {
    if ((Get-Date) -gt $deadline) { throw $Message }
    Start-Sleep -Milliseconds 500
  }
}

# The requestedExecutionLevel of the manifest in $Exe.
function Get-ExecutionLevel([string] $Exe) {
  $text = [Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($Exe))
  $found = [regex]::Matches($text, 'requestedExecutionLevel\s+level="(\w+)"')
  if ($found.Count -ne 1) { throw "$Exe holds $($found.Count) requestedExecutionLevel entries" }
  $found[0].Groups[1].Value
}
