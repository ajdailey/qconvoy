# Checks the $env:TARGET setup and portable zip from dist\. With 7-Zip, the setup holds the
# welcome and header bitmaps at every display scale, sized (100% size * scale + 50) / 100. Setup
# requests asInvoker. For all users and then for the current user, silent setup installs the
# three programs and the notices with the Installed apps entry, both Start menu shortcuts, no
# desktop shortcut, no package.txt and no portable marker, starts nothing, and qconvoy.exe
# --version runs from the folder; uninstall.exe and uninstall-worker.exe request asInvoker. An install over it with
# /DESKTOP adds this scope's desktop shortcuts and keeps the per-user settings. With qconvoy-send.exe running from the folder, silent setup and the uninstaller run
# in place (_?=) exit 7, and with LICENSE held open by another program exit 8, each with its
# message and nothing changed. The uninstaller run in place exits 0 and leaves only
# uninstall.exe; shortcuts and the entry are gone, the settings stay and a .cmd
# still runs. With LICENSE undeletable through the delete retry, it exits $leftFilesExit
# naming LICENSE, keeps the entry and queues no restart delete, and a second run after
# LICENSE becomes deletable completes. Every program setup and the uninstaller start inherits
# only its output file, and the uninstaller's temporary copy no file. With uninstall.exe
# undeletable, the uninstaller run not in place exits $leftFilesExit, keeps it and the entry
# and queues no restart delete for it. Run not in place with qconvoy-send.exe running, it exits
# 7 and changes nothing, then exits 0 with the entry gone, and uninstall.exe and the folder
# follow. During an elevated all-users setup and uninstall, a process of the same user without
# administrator rights can neither rename nor write into the folders of their temporary files, and
# PowerShell gets no .NET profiler variable. With a split token (installer-split-token.ps1),
# elevated setup and uninstall start no program of a current-user install with administrator
# rights. After every uninstaller run, %TEMP% and Program
# Files hold no NSIS temporary entry or uninstall-worker.exe the run added and no restart delete of one. A failed uninstall logs the Restart
# Manager holders of each file left. Both scopes side by side give two entries, QConvoy and QConvoy (current
# user), and each uninstaller removes only its own. A standard local user installs for itself at medium
# integrity, is refused /MACHINE with exit 5 and, with its caller's profile variables, a per-user
# install with exit 3. A portable install writes portable.txt, registers nothing, ignores
# /DESKTOP, runs qconvoy.exe --version, and an install over it keeps qconvoy.toml.
# Setup refuses with exit 2 a regular install into a folder holding portable.txt or qconvoy.toml,
# and a portable copy under Program Files or into a folder holding uninstall.exe. It refuses
# /MACHINE outside Program Files, and over an all-users install outside it, with
# $outsideProgramFilesExit and a message, writing nothing, and logs the Program Files folder the
# message names.
# Each regular install adds its folder to its scope's Path once and the uninstaller restores the
# value exactly, a user Path past 1024 characters included. The portable zip
# unpacks to qconvoy\ with portable.txt and runs qconvoy.exe --version. Run with pwsh from the
# repository root with no QConvoy installed.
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
# $Code, writes "<QConvoy setup|QConvoy uninstall>: $Reason" to standard error and leaves
# Get-InstallState $Dir $Paths as it was.
function Assert-Refused([string] $Scope, [string] $Dir, [string] $Switch, [string[]] $Paths, [int] $Code, [string] $Reason, [string] $When) {
  $before = Get-InstallState $Dir $Paths
  $err = Join-Path $work 'refused.err'
  foreach ($run in @(@($setup, @('/S', $Switch), 'QConvoy setup'), @((Join-Path $Dir 'uninstall.exe'), @('/S', "_?=$Dir"), 'QConvoy uninstall'))) {
    $temp = @(Get-TempCopies)
    $process = Start-Wait $run[0] $run[1] $err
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

$level = Get-ExecutionLevel $setup
if ($level -ne 'asInvoker') { throw "setup requests $level, expected asInvoker" }
Write-Output 'PASS: setup requests asInvoker'

$settings = Join-Path $env:APPDATA 'QConvoy'
$settingsFile = Join-Path $settings 'mock-settings.json'

function Test-Scope([string] $Scope) {
  if ($Scope -eq 'machine') {
    $hive = 'HKLM:'
    $dir = Join-Path $env:ProgramFiles 'QConvoy'
    $menu = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'
    $switch = '/MACHINE'
    $key = $uninstallKey
    $name = 'QConvoy'
    $desktop = $commonDesktop
    $otherDesktop = $userDesktop
  } else {
    $hive = 'HKCU:'
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
    $menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
    $switch = '/USER'
    $key = $userUninstallKey
    $name = 'QConvoy (current user)'
    $desktop = $userDesktop
    $otherDesktop = $commonDesktop
  }

  $pathBefore = Get-RawPath $Scope
  $setupErr = Join-Path $work "setup-$Scope.err"
  $code = (Start-Wait $setup @('/S', $switch) $setupErr).ExitCode
  $setupText = Get-Content -LiteralPath $setupErr -Raw -ErrorAction SilentlyContinue
  if ($code -ne 0) { throw "$Scope setup exited $code`: $setupText" }
  Assert-NotRunning $dir "silent $Scope setup"
  $pathAfter = Get-RawPath $Scope
  if ((Get-PathCount $Scope $dir) -ne 1) { throw "$Scope install left $(Get-PathCount $Scope $dir) entries for $dir in the $Scope Path; setup wrote [$setupText]" }
  $expected = if ($pathBefore.Value -eq '') { $dir } elseif ($pathBefore.Value.EndsWith(';')) { $pathBefore.Value + $dir + ';' } else { $pathBefore.Value + ';' + $dir }
  if ($pathAfter.Value -ne $expected) { throw "$Scope install changed the $Scope Path other than appending $dir" }
  if ($pathBefore.Kind -and $pathAfter.Kind -ne $pathBefore.Kind) { throw "$Scope install changed the $Scope Path type from $($pathBefore.Kind) to $($pathAfter.Kind)" }
  $entry = Get-ItemProperty "$hive\$key"
  if ($entry.DisplayName -ne $name) { throw "$Scope DisplayName is $($entry.DisplayName), expected $name" }
  foreach ($other in @("HKLM:\$uninstallKey", "HKLM:\$userUninstallKey", "HKCU:\$uninstallKey", "HKCU:\$userUninstallKey")) {
    if ($other -ne "$hive\$key" -and (Test-Path $other)) { throw "$Scope install wrote $other" }
  }
  if ($entry.InstallLocation -ne $dir) { throw "$Scope InstallLocation is $($entry.InstallLocation), expected $dir" }
  if ($entry.DisplayVersion -ne $version) { throw "$Scope DisplayVersion is $($entry.DisplayVersion), expected $version" }
  if ($entry.Publisher -ne 'QConvoy') { throw "$Scope Publisher is $($entry.Publisher)" }
  if ($entry.DisplayIcon -ne "$dir\qconvoy-send.exe,0") { throw "$Scope DisplayIcon is $($entry.DisplayIcon)" }
  if ($entry.QuietUninstallString -ne "`"$dir\uninstall.exe`" /S") { throw "$Scope QuietUninstallString is $($entry.QuietUninstallString)" }
  foreach ($file in $programs + @('uninstall.exe', 'uninstall-worker.exe', 'LICENSE', 'NOTICE', 'THIRD-PARTY.txt')) {
    if (-not (Test-Path (Join-Path $dir $file))) { throw "$Scope install lacks $file" }
  }
  foreach ($file in @('portable.txt', 'qconvoy.toml', 'package.txt')) {
    if (Test-Path (Join-Path $dir $file)) { throw "$Scope install holds $file" }
  }
  foreach ($link in $links) {
    $target = Get-ShortcutTarget (Join-Path $menu $link)
    if ($target -ne (Join-Path $dir $linkTargets[$link])) { throw "$Scope Start menu $link starts [$target]" }
    foreach ($path in @((Join-Path $commonDesktop $link), (Join-Path $userDesktop $link))) {
      if (Test-Path $path) { throw "$Scope install without /DESKTOP wrote $path" }
    }
  }
  foreach ($file in @('uninstall.exe', 'uninstall-worker.exe')) {
    $level = Get-ExecutionLevel (Join-Path $dir $file)
    if ($level -ne 'asInvoker') { throw "$Scope $file requests $level, expected asInvoker" }
  }
  Assert-Version $dir "$Scope install"
  Assert-CmdRuns "$Scope install"
  Write-Output "PASS: $Scope install into $dir with its Installed apps entry and Start menu shortcuts, no desktop shortcut, package.txt or portable marker, qconvoy.exe --version, a .cmd that still runs, and nothing started"

  # An install over the last one: /DESKTOP adds this scope's desktop shortcuts only, and the
  # per-user settings stay.
  New-Item -ItemType Directory -Path $settings -Force | Out-Null
  Set-Content -LiteralPath $settingsFile -Value '{"mock": true}'
  $code = Invoke-Setup @('/S', $switch, '/DESKTOP')
  if ($code -ne 0) { throw "$Scope setup over the install exited $code" }
  foreach ($link in $links) {
    $target = Get-ShortcutTarget (Join-Path $desktop $link)
    if ($target -ne (Join-Path $dir $linkTargets[$link])) { throw "$Scope /DESKTOP $link starts [$target]" }
    if (Test-Path (Join-Path $otherDesktop $link)) { throw "$Scope /DESKTOP wrote $(Join-Path $otherDesktop $link)" }
  }
  if ((Get-Content -LiteralPath $settingsFile -Raw).Trim() -ne '{"mock": true}') { throw "$Scope upgrade changed $settingsFile" }
  if ((Get-PathCount $Scope $dir) -ne 1) { throw "$Scope install over the last one left $(Get-PathCount $Scope $dir) entries for $dir in the Path" }
  Assert-NotRunning $dir "silent $Scope setup over the install"
  Write-Output "PASS: $Scope install over the last one wrote the desktop shortcuts on $desktop only and kept the settings"

  $paths = @("$hive\$key") + @($links | ForEach-Object { Join-Path $menu $_; Join-Path $desktop $_ })
  # A QConvoy program running from the folder: exit 7.
  Start-Process -FilePath (Join-Path $dir 'qconvoy-send.exe') | Out-Null
  try {
    Wait-Until { Test-Loaded $dir } "$Scope qconvoy-send.exe loaded nothing from $dir"
    Assert-Refused $Scope $dir $switch $paths 7 "QConvoy is running from $dir." 'with qconvoy-send.exe running'
  } finally {
    Stop-QConvoy $dir
  }
  Write-Output "PASS: with qconvoy-send.exe running from $dir, $Scope setup /S and uninstall /S _?= exited 7 with their messages and changed nothing"

  # LICENSE held open without write or delete sharing, as an editor or viewer may: exit 8.
  $held = [IO.File]::Open((Join-Path $dir 'LICENSE'), 'Open', 'Read', 'Read')
  try {
    Assert-Refused $Scope $dir $switch $paths 8 "another program has LICENSE open in $dir." 'with LICENSE held'
  } finally {
    $held.Dispose()
  }
  Write-Output "PASS: with LICENSE in $dir held open, $Scope setup /S and uninstall /S _?= exited 8 with their messages and changed nothing"

  Invoke-Uninstall $dir $Scope
  if (Test-Path "$hive\$key") { throw "$Scope uninstall left the Installed apps entry" }
  foreach ($path in $paths) {
    if (Test-Path -LiteralPath $path) { throw "$Scope uninstall left $path" }
  }
  if ((Get-RawPath $Scope).Value -ne $pathBefore.Value) { throw "$Scope uninstall did not restore the $Scope Path to its value before the install" }
  if (-not (Test-Path $settingsFile)) { throw "$Scope uninstall removed the per-user settings" }
  Remove-Item -Recurse -Force $settings
  Assert-CmdRuns "$Scope uninstall"
  Write-Output "PASS: $Scope uninstall /S _?= exited 0 and removed every file but uninstall.exe, the shortcuts and the entry, kept the settings, and a .cmd still runs"
}

Test-Scope 'machine'
Test-Scope 'user'
Write-Output 'PASS: each scope added its folder to its own Path once, kept one entry over an upgrade, and the uninstaller restored the Path exactly'

# A user Path longer than an NSIS string (1024 characters): setup appends the folder and the
# uninstaller restores the value unchanged.
$longDir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
$saved = Get-RawPath 'user'
$long = (1..60 | ForEach-Object { "%SystemRoot%\qconvoy-path-check-$_" }) -join ';'
$key = Get-PathKey 'user'
try { $key.SetValue('Path', $long, [Microsoft.Win32.RegistryValueKind]::ExpandString) } finally { $key.Close() }
try {
  $code = Invoke-Setup @('/S', '/USER')
  if ($code -ne 0) { throw "setup /S /USER over a $($long.Length)-character Path exited $code" }
  $after = Get-RawPath 'user'
  if ($after.Value -ne "$long;$longDir") { throw "setup changed a $($long.Length)-character user Path other than appending the folder" }
  if ($after.Kind -ne 'ExpandString') { throw "setup changed the user Path type to $($after.Kind)" }
  Invoke-Uninstall $longDir 'per-user over a long Path'
  if ((Get-RawPath 'user').Value -ne $long) { throw 'uninstall did not restore the long user Path' }
} finally {
  $key = Get-PathKey 'user'
  try {
    if ($null -eq $saved.Kind) { $key.DeleteValue('Path', $false) } else { $key.SetValue('Path', $saved.Value, $saved.Kind) }
  } finally { $key.Close() }
}
Write-Output "PASS: a $($long.Length)-character user Path kept every entry and its type through install and uninstall"

# A user Path ending in ";": setup keeps the ";" last and the uninstaller restores the value
# byte for byte.
$saved = Get-RawPath 'user'
$semicolon = '%SystemRoot%\qconvoy-semicolon-check;'
$key = Get-PathKey 'user'
try { $key.SetValue('Path', $semicolon, [Microsoft.Win32.RegistryValueKind]::ExpandString) } finally { $key.Close() }
try {
  $code = Invoke-Setup @('/S', '/USER')
  if ($code -ne 0) { throw "setup /S /USER over a Path ending in ; exited $code" }
  if ((Get-RawPath 'user').Value -ne "$semicolon$longDir;") { throw "setup wrote the user Path [$((Get-RawPath 'user').Value)] over [$semicolon]" }
  Invoke-Uninstall $longDir 'per-user over a Path ending in ;'
  if ((Get-RawPath 'user').Value -ne $semicolon) { throw "uninstall left the user Path [$((Get-RawPath 'user').Value)], expected [$semicolon]" }
} finally {
  $key = Get-PathKey 'user'
  try {
    if ($null -eq $saved.Kind) { $key.DeleteValue('Path', $false) } else { $key.SetValue('Path', $saved.Value, $saved.Kind) }
  } finally { $key.Close() }
}
Write-Output 'PASS: a user Path ending in ; kept the ; through install and was restored byte for byte'


# Both scopes side by side: the two entries have distinct names, and each uninstaller removes
# only its own install and key.
$machineDir = Join-Path $env:ProgramFiles 'QConvoy'
$userDir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
foreach ($switch in @('/MACHINE', '/USER')) {
  $code = Invoke-Setup @('/S', $switch)
  if ($code -ne 0) { throw "setup /S $switch beside the other scope exited $code" }
}
$machineEntry = Get-ItemProperty "HKLM:\$uninstallKey"
$userEntry = Get-ItemProperty "HKCU:\$userUninstallKey"
if ($machineEntry.DisplayName -ne 'QConvoy' -or $machineEntry.InstallLocation -ne $machineDir) { throw "side by side, the all-users entry is [$($machineEntry.DisplayName)] at [$($machineEntry.InstallLocation)]" }
if ($userEntry.DisplayName -ne 'QConvoy (current user)' -or $userEntry.InstallLocation -ne $userDir) { throw "side by side, the per-user entry is [$($userEntry.DisplayName)] at [$($userEntry.InstallLocation)]" }
Invoke-Uninstall $machineDir 'all-users beside per-user'
if (Test-Path "HKLM:\$uninstallKey") { throw 'all-users uninstall beside a per-user install left its entry' }
if (-not (Test-Path (Join-Path $userDir 'qconvoy.exe'))) { throw "all-users uninstall removed the per-user install in $userDir" }
if ((Get-ItemProperty "HKCU:\$userUninstallKey" -ErrorAction SilentlyContinue).InstallLocation -ne $userDir) { throw 'all-users uninstall removed the per-user entry' }
Invoke-Uninstall $userDir 'per-user'
if (Test-Path "HKCU:\$userUninstallKey") { throw 'per-user uninstall left its entry' }
Write-Output 'PASS: side by side, the entries QConvoy and QConvoy (current user) each removed only their own install'

# Inherited handles: each program setup and the uninstaller start holds, at its creation, at most
# one disk file, its output file, and no handle of another type, so not the inheritable marker
# handle this script passes them. A console reference is a File handle without a path and passes.
# Setup starts PowerShell for the Path; uninstall.exe starts its temporary uninstall-worker.exe,
# which holds no disk file, and that starts qconvoy.exe service remove and PowerShell. On arm64,
# each also starts the EndPlugins PowerShell, which holds no disk file. A conhost.exe the console
# subsystem starts is logged only.
$marker = [IO.File]::Open((Join-Path $work 'inherit.marker'), 'Create', 'ReadWrite', 'None')
try {
  if (-not [ChildHandles]::SetHandleInformation($marker.SafeFileHandle.DangerousGetHandle(), 1, 1)) { throw 'could not make the marker handle inheritable' }
  $started = @()
  foreach ($run in @(@("`"$setup`" /S /USER", 'setup /S /USER'), @("`"$userDir\uninstall.exe`" /S _?=$userDir", 'uninstall /S _?='))) {
    $exit = 0
    $children = [ChildHandles]::Run($run[0], 300, [ref]$exit)
    if ($exit -ne 0) { throw "$($run[1]) under the debugger exited $exit" }
    if ($children.Count -eq 0) { throw "$($run[1]) started no program" }
    foreach ($child in $children) {
      $held = $child.Handles -join '; '
      $name = Split-Path -Leaf $child.Image
      Write-Output "$($run[1]) started $($child.Image) holding $held"
      if ($name -eq 'conhost.exe') { continue }
      $disk = @($child.Handles | Where-Object { $_ -match '^[0-9a-f]+ File \S' })
      $other = @($child.Handles | Where-Object { $_ -notmatch '^[0-9a-f]+ File( |$)' })
      if ($name -eq 'uninstall-worker.exe') {
        if ($disk.Count -gt 0 -or $other.Count -gt 0) { throw "$($run[1]) started $($child.Image) holding [$held], expected no file" }
        continue
      }
      if ($disk.Count -gt 1 -or @($disk | Where-Object { $_ -notmatch '\\run\.out$' }).Count -gt 0 -or $other.Count -gt 0) { throw "$($run[1]) started $($child.Image) holding [$held], expected its output file at most" }
      if ($disk.Count -eq 1) { $started += $name }
    }
  }
  if ($started -notcontains 'qconvoy.exe') { throw "setup and the uninstaller started [$($started -join ', ')], no qconvoy.exe" }
} finally {
  $marker.Dispose()
}
$left = @(Get-ChildItem -LiteralPath $userDir -Recurse -Force -Name)
if (($left -join ',') -ne 'uninstall.exe') { throw "uninstall under the debugger left [$($left -join ', ')] in $userDir" }
Remove-Folder $userDir
Write-Output "PASS: every program setup and the uninstaller started ($($started -join ', ')) inherited its output file only"

# LICENSE undeletable for the whole delete retry: deny ACEs for Everyone on DELETE of the file
# and on deleting entries of the folder. The held-file check counts only a sharing violation, so
# it passes (the DELETE open fails with access denied), and every delete of LICENSE fails. A
# mapped view does not block the delete: Windows unlinks it (measured on windows-2025). The
# uninstaller exits $leftFilesExit naming LICENSE and keeps the entry; once the ACEs are
# removed, a second uninstall completes.
$code = Invoke-Setup @('/S', '/USER')
if ($code -ne 0) { throw "setup /S /USER before the undeletable-file case exited $code" }
$license = Join-Path $userDir 'LICENSE'
$everyone = New-Object Security.Principal.SecurityIdentifier('S-1-1-0')
$denied = @(
  @($license, (New-Object Security.AccessControl.FileSystemAccessRule($everyone, 'Delete', 'Deny'))),
  @($userDir, (New-Object Security.AccessControl.FileSystemAccessRule($everyone, 'DeleteSubdirectoriesAndFiles', 'Deny')))
)
try {
  foreach ($entry in $denied) {
    $acl = Get-Acl -LiteralPath $entry[0]
    $acl.AddAccessRule($entry[1])
    Set-Acl -LiteralPath $entry[0] -AclObject $acl
  }
  $err = Join-Path $work 'left.err'
  $started = Get-Date
  $temp = @(Get-TempCopies)
  $process = Start-Wait (Join-Path $userDir 'uninstall.exe') @('/S', "_?=$userDir") $err
  $elapsed = ((Get-Date) - $started).TotalSeconds
  $seconds = [int]$elapsed
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne $leftFilesExit) { throw "uninstall with LICENSE undeletable exited $($process.ExitCode) after $seconds s, expected $leftFilesExit`: $text" }
  if (-not $text -or -not $text.Contains("QConvoy uninstall: could not delete LICENSE in $userDir.")) { throw "uninstall with LICENSE undeletable wrote [$text] to standard error" }
  if ($elapsed -lt 10) { throw "uninstall with LICENSE undeletable exited after $seconds s, before the 10 s retry" }
  $left = @(Get-ChildItem -LiteralPath $userDir -Force -Name | Sort-Object)
  $kept = @('LICENSE', 'uninstall-worker.exe', 'uninstall.exe') | Sort-Object
  if (($left -join ',') -ne ($kept -join ',')) { throw "uninstall with LICENSE undeletable left [$($left -join ', ')] in $userDir" }
  if ((Get-ItemProperty "HKCU:\$userUninstallKey" -ErrorAction SilentlyContinue).InstallLocation -ne $userDir) { throw 'uninstall with LICENSE undeletable removed the Installed apps entry' }
  $pending = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations
  if (@($pending | Where-Object { $_ -and $_.EndsWith($license, [StringComparison]::OrdinalIgnoreCase) }).Count -gt 0) { throw 'uninstall with LICENSE undeletable queued it for deletion at restart' }
  Assert-NoTempCopy $temp 'uninstall with LICENSE undeletable'
} finally {
  foreach ($entry in $denied) {
    if (Test-Path -LiteralPath $entry[0]) {
      $acl = Get-Acl -LiteralPath $entry[0]
      $null = $acl.RemoveAccessRule($entry[1])
      Set-Acl -LiteralPath $entry[0] -AclObject $acl
    }
  }
}
Invoke-Uninstall $userDir 'per-user after LICENSE became deletable'
if (Test-Path "HKCU:\$userUninstallKey") { throw 'the second uninstall left the per-user entry' }
Write-Output "PASS: with LICENSE undeletable, uninstall /S _?= exited $leftFilesExit after $seconds s naming LICENSE, kept the uninstaller and the entry, queued no restart delete, and a second uninstall after the ACEs were removed removed the rest"

# uninstall.exe undeletable the same way, the uninstaller run as Installed apps runs it, not in
# place: it exits $leftFilesExit naming uninstall.exe, removes every other installed file, keeps
# uninstall.exe, uninstall-worker.exe and the entry, and queues no restart delete for
# uninstall.exe, which the entry still runs.
$code = Invoke-Setup @('/S', '/USER')
if ($code -ne 0) { throw "setup /S /USER before the undeletable uninstall.exe case exited $code" }
$uninstaller = Join-Path $userDir 'uninstall.exe'
$denied = @(
  @($uninstaller, (New-Object Security.AccessControl.FileSystemAccessRule($everyone, 'Delete', 'Deny'))),
  @($userDir, (New-Object Security.AccessControl.FileSystemAccessRule($everyone, 'DeleteSubdirectoriesAndFiles', 'Deny')))
)
try {
  foreach ($entry in $denied) {
    $acl = Get-Acl -LiteralPath $entry[0]
    $acl.AddAccessRule($entry[1])
    Set-Acl -LiteralPath $entry[0] -AclObject $acl
  }
  $err = Join-Path $work 'left-uninstaller.err'
  $temp = @(Get-TempCopies)
  $process = Start-Wait $uninstaller @('/S') $err
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne $leftFilesExit) { throw "uninstall with uninstall.exe undeletable exited $($process.ExitCode), expected $leftFilesExit`: $text" }
  if (-not $text -or -not $text.Contains("QConvoy uninstall: could not delete uninstall.exe in $userDir.")) { throw "uninstall with uninstall.exe undeletable wrote [$text] to standard error" }
  $left = @(Get-ChildItem -LiteralPath $userDir -Recurse -Force -Name | Sort-Object)
  $kept = @('uninstall-worker.exe', 'uninstall.exe') | Sort-Object
  if (($left -join ',') -ne ($kept -join ',')) { throw "uninstall with uninstall.exe undeletable left [$($left -join ', ')] in $userDir" }
  if ((Get-ItemProperty "HKCU:\$userUninstallKey" -ErrorAction SilentlyContinue).InstallLocation -ne $userDir) { throw 'uninstall with uninstall.exe undeletable removed the Installed apps entry' }
  $pending = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations
  if (@($pending | Where-Object { $_ -and $_.EndsWith('\QConvoy\uninstall.exe', [StringComparison]::OrdinalIgnoreCase) }).Count -gt 0) { throw 'uninstall with uninstall.exe undeletable queued it for deletion at restart' }
  Assert-NoTempCopy $temp 'uninstall with uninstall.exe undeletable'
} finally {
  foreach ($entry in $denied) {
    if (Test-Path -LiteralPath $entry[0]) {
      $acl = Get-Acl -LiteralPath $entry[0]
      $null = $acl.RemoveAccessRule($entry[1])
      Set-Acl -LiteralPath $entry[0] -AclObject $acl
    }
  }
}
Invoke-Uninstall $userDir 'per-user after uninstall.exe became deletable'
if (Test-Path "HKCU:\$userUninstallKey") { throw 'the uninstall after uninstall.exe became deletable left the per-user entry' }
Write-Output "PASS: with uninstall.exe undeletable, the uninstaller run not in place exited $leftFilesExit naming it, removed every other installed file, kept the uninstaller and the entry, queued no restart delete for uninstall.exe, and the kept uninstaller removed the rest"

# The uninstaller run not in place, as Installed apps and a deployment tool run it, exits with
# its temporary copy's exit code: 7 with qconvoy-send.exe running, changing nothing, then 0 with
# the entry gone, and uninstall.exe and the folder gone after it exits.
$code = Invoke-Setup @('/S', '/USER')
if ($code -ne 0) { throw "setup /S /USER before the not-in-place uninstall exited $code" }
$uninstaller = Join-Path $userDir 'uninstall.exe'
$paths = @("HKCU:\$userUninstallKey")
$err = Join-Path $work 'plain.err'
Start-Process -FilePath (Join-Path $userDir 'qconvoy-send.exe') | Out-Null
try {
  Wait-Until { Test-Loaded $userDir } "qconvoy-send.exe loaded nothing from $userDir"
  $before = Get-InstallState $userDir $paths
  $temp = @(Get-TempCopies)
  $process = Start-Wait $uninstaller @('/S') $err
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne 7) { throw "uninstall /S with qconvoy-send.exe running exited $($process.ExitCode), expected 7`: $text" }
  if (-not $text -or -not $text.Contains("QConvoy uninstall: QConvoy is running from $userDir.")) { throw "uninstall /S with qconvoy-send.exe running wrote [$text] to standard error" }
  if ((Get-InstallState $userDir $paths) -ne $before) { throw 'uninstall /S with qconvoy-send.exe running changed the install' }
  Assert-NoTempCopy $temp 'uninstall /S with qconvoy-send.exe running'
} finally {
  Stop-QConvoy $userDir
}
$temp = @(Get-TempCopies)
$process = Start-Wait $uninstaller @('/S') $err
$text = Get-Content -LiteralPath $err -Raw
if ($process.ExitCode -ne 0) { throw "uninstall /S after qconvoy-send.exe exited $($process.ExitCode)`: $text" }
if (Test-Path "HKCU:\$userUninstallKey") { throw 'uninstall /S exited 0 and left the per-user entry' }
Wait-Until { -not (Test-Path -LiteralPath $userDir) } "uninstall /S exited 0 and left $userDir"
$pending = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations
if (@($pending | Where-Object { $_ -and $_.EndsWith('\QConvoy\uninstall.exe', [StringComparison]::OrdinalIgnoreCase) }).Count -gt 0) { throw 'uninstall /S queued uninstall.exe for deletion at restart' }
Assert-NoTempCopy $temp 'uninstall /S after qconvoy-send.exe'
Write-Output 'PASS: run not in place, uninstall /S exited 7 with qconvoy-send.exe running and changed nothing, then exited 0 with the entry gone, removed uninstall.exe, the folder and its temporary copy, and queued no restart delete'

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

# Runs silent setup with $Arguments and throws unless it exits $outsideProgramFilesExit with
# $Expected on standard error, $Absent does not exist, and no Installed apps key exists. Returns
# the standard error text.
function Assert-OutsideProgramFiles([string[]] $Arguments, [string] $Expected, [string] $Absent) {
  $err = Join-Path $work 'outside.err'
  $process = Start-Process -FilePath $setup -ArgumentList $Arguments -RedirectStandardError $err -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) { throw "setup $Arguments did not exit within 300 s" }
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne $outsideProgramFilesExit) { throw "setup $Arguments exited $($process.ExitCode), expected $outsideProgramFilesExit`: $text" }
  if (-not $text -or -not $text.Contains($Expected)) { throw "setup $Arguments wrote [$text] to standard error" }
  if (Test-Path -LiteralPath $Absent) { throw "setup $Arguments created $Absent" }
  foreach ($hive in @('HKLM:', 'HKCU:')) {
    foreach ($key in @($uninstallKey, $userUninstallKey)) {
      if (Test-Path "$hive\$key") { throw "setup $Arguments wrote $hive\$key" }
    }
  }
  if ((Get-PathCount 'machine' $Absent) -ne 0) { throw "setup $Arguments changed the system Path" }
  $text
}

$underExpected = 'An installation for all users must be in a folder under'
$outside = Join-Path $work 'QConvoy Outside'
$text = Assert-OutsideProgramFiles @('/S', '/MACHINE', "/D=$outside") $underExpected $outside
if ($text -notmatch 'must be in a folder under (.+?); use') { throw "the refusal names no Program Files folder: $text" }
Write-Output "setup's `$PROGRAMFILES64 on $env:TARGET`: $($Matches[1])"
if ($Matches[1] -ne $env:ProgramFiles) { throw "setup's `$PROGRAMFILES64 is $($Matches[1]), expected $env:ProgramFiles" }
$name = "qconvoy-outside-$PID"
$null = Assert-OutsideProgramFiles @('/S', '/MACHINE', "/D=$env:ProgramFiles\..\$name") $underExpected (Join-Path ([IO.Path]::GetPathRoot($env:ProgramFiles)) $name)
$sibling = "$($env:ProgramFiles)2"
$null = Assert-OutsideProgramFiles @('/S', '/MACHINE', "/D=$sibling\QConvoy") $underExpected $sibling
$null = Assert-OutsideProgramFiles @('/S', '/MACHINE', "/D=$env:ProgramFiles") $underExpected (Join-Path $env:ProgramFiles 'uninstall.exe')
if (Test-Path (Join-Path $env:ProgramFiles 'qconvoy.exe')) { throw 'the refused install into the Program Files root wrote qconvoy.exe' }

# An all-users install outside Program Files, as an earlier setup with /D= left it, stays and
# blocks every all-users install.
New-Item -ItemType Directory -Path $outside | Out-Null
$oldUninstaller = Join-Path $outside 'uninstall.exe'
Set-Content -LiteralPath $oldUninstaller -Value 'mock uninstaller'
New-Item -Path "HKLM:\$uninstallKey" -Force | Out-Null
New-ItemProperty -Path "HKLM:\$uninstallKey" -Name 'InstallLocation' -Value $outside | Out-Null
try {
  foreach ($arguments in @(@('/S', '/MACHINE'), @('/S', '/MACHINE', "/D=$machineDir"))) {
    $err = Join-Path $work 'outside.err'
    $process = Start-Process -FilePath $setup -ArgumentList $arguments -RedirectStandardError $err -PassThru
    $null = $process.Handle
    if (-not $process.WaitForExit(300000)) { throw "setup $arguments did not exit within 300 s" }
    $text = Get-Content -LiteralPath $err -Raw
    if ($process.ExitCode -ne $outsideProgramFilesExit) { throw "setup $arguments over an install in $outside exited $($process.ExitCode), expected $outsideProgramFilesExit`: $text" }
    if (-not $text -or -not $text.Contains("QConvoy is installed for all users in $outside")) { throw "setup $arguments over an install in $outside wrote [$text] to standard error" }
    if (Test-Path $machineDir) { throw "setup $arguments over an install in $outside created $machineDir" }
    if ((Get-Content -LiteralPath $oldUninstaller -Raw).Trim() -ne 'mock uninstaller') { throw "setup $arguments changed $oldUninstaller" }
    if ((Get-ChildItem -LiteralPath $outside).Count -ne 1) { throw "setup $arguments wrote into $outside" }
    if ((Get-ItemProperty "HKLM:\$uninstallKey").InstallLocation -ne $outside) { throw "setup $arguments changed the all-users entry" }
  }
} finally {
  Remove-Item -Path "HKLM:\$uninstallKey" -Recurse -Force
  Remove-Item -LiteralPath $outside -Recurse -Force
}
Write-Output "PASS: setup /S /MACHINE refused $outside, $env:ProgramFiles\..\$name, $sibling\QConvoy and $env:ProgramFiles, and an all-users install in $outside with and without /D=, each with exit $outsideProgramFilesExit and a message, writing nothing"

# A standard user runs standard.ps1 from a folder it can write: setup /S /USER with its caller's
# profile variables, then with its own, whose token it reads while setup runs; setup /S
# /MACHINE with standard error captured; the uninstaller. It writes result.json beside itself.
$standardScript = @'
$ErrorActionPreference = 'Stop'
$result = [ordered]@{}
try {
  Add-Type -TypeDefinition @"
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class TokenInfo {
  [DllImport("advapi32.dll", SetLastError = true)]
  static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
  [DllImport("advapi32.dll", SetLastError = true)]
  static extern bool GetTokenInformation(IntPtr token, int infoClass, IntPtr info, int length, out int returned);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid, int index);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

  // Class 25 TokenIntegrityLevel: the level's RID (0x2000 medium, 0x3000 high).
  // Class 20 TokenElevation: 1 elevated, 0 not.
  public static int Query(IntPtr process, int infoClass) {
    IntPtr token;
    if (!OpenProcessToken(process, 0x0008, out token)) { throw new Win32Exception(); }
    IntPtr buffer = Marshal.AllocHGlobal(256);
    try {
      int returned;
      // TokenElevation takes exactly its DWORD's length.
      if (!GetTokenInformation(token, infoClass, buffer, infoClass == 25 ? 256 : 4, out returned)) { throw new Win32Exception(); }
      if (infoClass != 25) { return Marshal.ReadInt32(buffer); }
      IntPtr sid = Marshal.ReadIntPtr(buffer);
      int count = Marshal.ReadByte(GetSidSubAuthorityCount(sid));
      return Marshal.ReadInt32(GetSidSubAuthority(sid, count - 1));
    } finally {
      Marshal.FreeHGlobal(buffer);
      CloseHandle(token);
    }
  }
}
"@
  $setup = Join-Path $PSScriptRoot 'setup.exe'
  $uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy.User'
  # Start-Process -Credential passes the caller's environment. With the caller's profile
  # variables Windows gives setup no LOCALAPPDATA, which a per-user install refuses.
  $err = Join-Path $PSScriptRoot 'noappdata.err'
  $process = Start-Process -FilePath $setup -ArgumentList '/S', '/USER' -RedirectStandardError $err -PassThru
  $null = $process.Handle
  $process.WaitForExit()
  $result.noAppDataExit = $process.ExitCode
  $result.noAppDataError = (Get-Content -LiteralPath $err -Raw)
  $result.noAppDataEntry = Test-Path $uninstallKey
  # Point the profile variables at this user's profile so setup and the checks use its folders.
  $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
  $userHome = (Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid").ProfileImagePath
  $env:USERPROFILE = $userHome
  $env:HOMEPATH = $userHome.Substring(2)
  $env:USERNAME = [Environment]::UserName
  $env:APPDATA = Join-Path $userHome 'AppData\Roaming'
  $env:LOCALAPPDATA = Join-Path $userHome 'AppData\Local'
  $env:TEMP = Join-Path $env:LOCALAPPDATA 'Temp'
  $env:TMP = $env:TEMP
  New-Item -ItemType Directory -Path $env:TEMP -Force | Out-Null
  $installed = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
  $result.localAppData = $env:LOCALAPPDATA
  $result.callerLevel = [TokenInfo]::Query([Diagnostics.Process]::GetCurrentProcess().Handle, 25)
  $process = Start-Process -FilePath $setup -ArgumentList '/S', '/USER' -PassThru
  $result.setupLevel = [TokenInfo]::Query($process.Handle, 25)
  $result.setupElevation = [TokenInfo]::Query($process.Handle, 20)
  $process.WaitForExit()
  $result.userExit = $process.ExitCode
  $result.installed = Test-Path (Join-Path $installed 'qconvoy.exe')
  $result.entry = (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).InstallLocation
  $err = Join-Path $PSScriptRoot 'machine.err'
  $process = Start-Process -FilePath $setup -ArgumentList '/S', '/MACHINE' -RedirectStandardError $err -PassThru
  $null = $process.Handle
  $process.WaitForExit()
  $result.machineExit = $process.ExitCode
  $result.machineError = (Get-Content -LiteralPath $err -Raw)
  $result.programFiles = Test-Path (Join-Path $env:ProgramFiles 'QConvoy')
  $process = Start-Process -FilePath (Join-Path $installed 'uninstall.exe') -ArgumentList '/S', "_?=$installed" -PassThru
  $null = $process.Handle
  $process.WaitForExit()
  $result.uninstallExit = $process.ExitCode
  $result.left = @(Get-ChildItem -LiteralPath $installed -Recurse -Force -Name -ErrorAction SilentlyContinue)
  $result.entryAfter = Test-Path $uninstallKey
  Remove-Item -Recurse -Force $installed -ErrorAction SilentlyContinue
} catch {
  $result.error = "$_"
}
$result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'result.json')
'@

$account = 'qconvoystd'
# net user asks for confirmation of a password over 14 characters.
$password = 'Qa1!' + [Guid]::NewGuid().ToString('N').Substring(0, 10)
$shared = Join-Path $env:SystemDrive 'qconvoy-standard'
if (Test-Path $shared) { Remove-Item -Recurse -Force $shared }
New-Item -ItemType Directory -Path $shared | Out-Null
Copy-Item -LiteralPath $setup -Destination (Join-Path $shared 'setup.exe')
Set-Content -LiteralPath (Join-Path $shared 'standard.ps1') -Value $standardScript
# S-1-5-32-545 is BUILTIN\Users.
& icacls.exe $shared /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
& net.exe user $account $password /add /expires:never | Out-Null
if ($LASTEXITCODE -ne 0) { throw "net user /add exited $LASTEXITCODE" }
try {
  $credential = New-Object System.Management.Automation.PSCredential($account, (ConvertTo-SecureString $password -AsPlainText -Force))
  $process = Start-Process -FilePath (Get-Command pwsh).Source -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $shared 'standard.ps1') -Credential $credential -LoadUserProfile -WorkingDirectory $shared -PassThru
  if (-not $process.WaitForExit(600000)) { throw 'the standard user script did not exit within 600 s' }
  $resultFile = Join-Path $shared 'result.json'
  if (-not (Test-Path $resultFile)) { throw 'the standard user script wrote no result.json' }
  Write-Output "standard user result: $(Get-Content -LiteralPath $resultFile -Raw)"
  $result = Get-Content -LiteralPath $resultFile -Raw | ConvertFrom-Json
  if ($result.error) { throw "the standard user script failed: $($result.error)" }
  if ($result.noAppDataExit -ne 3) { throw "standard user setup /S /USER without LOCALAPPDATA exited $($result.noAppDataExit), expected 3" }
  if ("$($result.noAppDataError)" -notlike '*no local application data folder*') { throw "standard user setup /S /USER without LOCALAPPDATA wrote [$($result.noAppDataError)] to standard error" }
  if ($result.noAppDataEntry) { throw 'standard user setup /S /USER without LOCALAPPDATA wrote its entry' }
  if ($result.callerLevel -ne 0x2000) { throw "the standard user's shell runs at integrity $($result.callerLevel), expected 0x2000" }
  if ($result.setupLevel -ne 0x2000 -or $result.setupElevation -ne 0) { throw "standard user setup ran at integrity $($result.setupLevel), elevation $($result.setupElevation)" }
  if ($result.userExit -ne 0) { throw "standard user setup /S /USER exited $($result.userExit)" }
  if (-not $result.installed) { throw 'standard user setup /S /USER installed no qconvoy.exe' }
  if ($result.entry -ne (Join-Path $result.localAppData 'Programs\QConvoy')) { throw "standard user setup /S /USER wrote InstallLocation [$($result.entry)]" }
  if ($result.machineExit -ne 5) { throw "standard user setup /S /MACHINE exited $($result.machineExit), expected 5" }
  if ("$($result.machineError)" -notlike '*/MACHINE needs an elevated caller*') { throw "standard user setup /S /MACHINE wrote [$($result.machineError)] to standard error" }
  if ($result.programFiles) { throw 'standard user setup /S /MACHINE wrote into Program Files' }
  if ($result.uninstallExit -ne 0) { throw "standard user uninstall /S _?= exited $($result.uninstallExit)" }
  if ((@($result.left) -join ',') -ne 'uninstall.exe') { throw "standard user uninstall left [$(@($result.left) -join ', ')]" }
  if ($result.entryAfter) { throw 'standard user uninstall left the Installed apps entry' }
} finally {
  & net.exe user $account /delete | Out-Null
  Get-CimInstance Win32_UserProfile | Where-Object { $_.LocalPath -and (Split-Path -Leaf $_.LocalPath) -like "$account*" } |
    Remove-CimInstance -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $shared -ErrorAction SilentlyContinue
}
Write-Output 'PASS: a standard user installed for itself at medium integrity without elevation and uninstalled, and setup /S /USER with no LOCALAPPDATA exited 3 and /S /MACHINE exited 5 with their messages'

. (Join-Path $PSScriptRoot 'installer-split-token.ps1')

# Portable: portable.txt, nothing registered, no shortcut, no package.txt.
$portable = Join-Path $work 'QConvoy Portable'
$code = Invoke-Setup @('/S', '/PORTABLE', '/DESKTOP', "/D=$portable")
if ($code -ne 0) { throw "portable setup exited $code" }
Assert-NotRunning $portable 'silent portable setup'
$marker = Join-Path $portable 'portable.txt'
$conf = Join-Path $portable 'qconvoy.toml'
if (-not (Test-Path -PathType Leaf $marker)) { throw 'portable install wrote no portable.txt' }
if (@(Get-Content -LiteralPath $marker).Count -ne 1) { throw 'portable.txt is not one line' }
foreach ($file in @('qconvoy.toml', 'uninstall.exe', 'package.txt')) {
  if (Test-Path (Join-Path $portable $file)) { throw "portable install wrote $file" }
}
foreach ($hive in @('HKLM:', 'HKCU:')) {
  foreach ($key in @($uninstallKey, $userUninstallKey)) {
    if (Test-Path "$hive\$key") { throw "portable install wrote $hive\$key" }
  }
}
foreach ($folder in @((Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'), (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'), $commonDesktop, $userDesktop)) {
  foreach ($link in $links) {
    if (Test-Path (Join-Path $folder $link)) { throw "portable install wrote $(Join-Path $folder $link)" }
  }
}
Assert-Version $portable 'portable install'
Write-Output 'PASS: portable install with /DESKTOP wrote portable.txt and nothing else of its own, registered nothing, wrote no shortcut, and qconvoy.exe --version ran'

Set-Content -LiteralPath $conf -Value 'mock = true'
$code = Invoke-Setup @('/S', '/PORTABLE', "/D=$portable")
if ($code -ne 0) { throw "portable setup over the portable folder exited $code" }
if ((Get-Content -LiteralPath $conf -Raw).Trim() -ne 'mock = true') { throw 'portable upgrade changed qconvoy.toml' }
if (-not (Test-Path $marker)) { throw 'portable upgrade removed portable.txt' }
Write-Output 'PASS: portable install over the folder kept portable.txt and qconvoy.toml'

# A folder holding either marker is portable, so a regular install refuses it; a portable copy
# refuses Program Files and an installed folder.
Remove-Item -LiteralPath $conf
$tomlOnly = Join-Path $work 'QConvoy Toml'
New-Item -ItemType Directory -Path $tomlOnly | Out-Null
New-Item -ItemType File -Path (Join-Path $tomlOnly 'qconvoy.toml') | Out-Null
foreach ($folder in @($portable, $tomlOnly)) {
  $code = Invoke-Setup @('/S', '/USER', "/D=$folder")
  if ($code -ne 2) { throw "a per-user install into $folder exited $code, expected 2" }
  if (Test-Path "HKCU:\$userUninstallKey") { throw "the refused per-user install into $folder wrote its Installed apps entry" }
}
if (Test-Path (Join-Path $tomlOnly 'qconvoy.exe')) { throw "the refused per-user install wrote into $tomlOnly" }
$refused = Join-Path $env:ProgramFiles 'QConvoy Portable'
$code = Invoke-Setup @('/S', '/PORTABLE', "/D=$refused")
if ($code -ne 2) { throw "a portable install under Program Files exited $code, expected 2" }
if (Test-Path $refused) { throw "the refused portable install created $refused" }
$regular = Join-Path $work 'QConvoy Regular'
$code = Invoke-Setup @('/S', '/USER', "/D=$regular")
if ($code -ne 0) { throw "a per-user install into $regular exited $code" }
$code = Invoke-Setup @('/S', '/PORTABLE', "/D=$regular")
if ($code -ne 2) { throw "a portable install into the installed $regular exited $code, expected 2" }
if (Test-Path (Join-Path $regular 'portable.txt')) { throw "the refused portable install wrote portable.txt into $regular" }
Invoke-Uninstall $regular 'per-user into a chosen folder'
Write-Output 'PASS: setup refused a per-user install into a folder holding portable.txt or qconvoy.toml, and a portable copy under Program Files or into an installed folder'
Remove-Item -Recurse -Force $portable, $tomlOnly

# The portable zip.
$unpacked = Join-Path $work 'zip'
Expand-Archive -LiteralPath (Get-Item "dist\qconvoy-*-$env:TARGET-portable.zip").FullName -DestinationPath $unpacked
$tree = Join-Path $unpacked 'qconvoy'
foreach ($file in $programs + @('portable.txt', 'LICENSE', 'NOTICE', 'THIRD-PARTY.txt')) {
  if (-not (Test-Path (Join-Path $tree $file))) { throw "the portable zip lacks qconvoy\$file" }
}
Assert-Version $tree 'portable zip'
Remove-Item -Recurse -Force $unpacked
Write-Output 'PASS: the portable zip unpacks to qconvoy\ with the programs and portable.txt, and qconvoy.exe --version ran'
