# Dot-sourced by check-installer.ps1. An elevated all-users setup and uninstall start no PowerShell.
# They start cmd.exe by its full path with the switches that set aside the user's settings. It and
# qconvoy.exe get the Windows folders of the system, and setup uses those, whatever the environment of
# setup names. While the cases run, Windows starts a program that writes its command line and environment to a file in
# place of each. The number of starts is exact: a run that starts none where one belongs fails. A
# start outside the job of this script (new-windows.cs) is not one of setup's and does not count.
# Then the command lines of cmd.exe run with a variable for every text in them that cmd.exe could take
# for a variable's name.
$envDir = Join-Path $work 'environment'
New-Item -ItemType Directory -Path $envDir | Out-Null
$envSource = @'
using System;
using System.Collections;
using System.IO;
using System.Runtime.InteropServices;

public static class WriteEnvironment {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr OpenJobObjectW(uint access, bool inherit, string name);
    [DllImport("kernel32.dll")] static extern bool IsProcessInJob(IntPtr process, IntPtr job, out bool inside);

    // True only when Windows says so.
    static bool IsOutside() {
        // JOB_OBJECT_QUERY
        IntPtr job = OpenJobObjectW(4, false, @"@JOB@");
        bool inside;
        return job != IntPtr.Zero && IsProcessInJob(new IntPtr(-1), job, out inside) && !inside;
    }

    public static int Main() {
        string name = @"@DIR@\" + Guid.NewGuid().ToString("N");
        using (StreamWriter file = new StreamWriter(name + ".tmp")) {
            file.WriteLine(Environment.CommandLine);
            foreach (DictionaryEntry entry in Environment.GetEnvironmentVariables()) { file.WriteLine(entry.Key + "=" + entry.Value); }
        }
        File.Move(name + ".tmp", name + (IsOutside() ? ".other" : ".txt"));
        return 0;
    }
}
'@
$envProgram = Join-Path $envDir 'write-environment.exe'
Set-Content -LiteralPath (Join-Path $envDir 'environment.cs') -Value $envSource.Replace('@DIR@', $envDir).Replace('@JOB@', [RunJob]::Name)
& (Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') /nologo /target:exe "/out:$envProgram" "$envDir\environment.cs"
if ($LASTEXITCODE -ne 0) { throw "csc exited $LASTEXITCODE" }

# What setup and the uninstaller get.
$given = @{}
$folders = @('SystemRoot', 'windir', 'SystemDrive', 'ProgramData', 'ALLUSERSPROFILE', 'PUBLIC')
foreach ($name in $folders + @('ProgramFiles', 'ProgramFiles(x86)', 'ProgramW6432', 'CommonProgramFiles', 'COMSPEC', 'PATHEXT', 'Path')) { $given[$name] = Join-Path $work "mock-$name" }
$cmdLine = "`"$([Environment]::GetFolderPath('System'))\cmd.exe`" /d /e:on /v:on /s /c "

$options = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options'
$replaced = @('cmd.exe', 'powershell.exe', 'qconvoy.exe')
$created = @($replaced | Where-Object { -not (Test-Path "$options\$_") })
$err = Join-Path $work 'environment.err'
$temp = @(Get-TempCopies)
$savedEnvironment = @{}
foreach ($name in $given.Keys) { $savedEnvironment[$name] = [Environment]::GetEnvironmentVariable($name) }
$shortcuts = @($links | ForEach-Object { Join-Path ([Environment]::GetFolderPath('CommonPrograms')) $_; Join-Path $commonDesktop $_ })
# The starts of each run, sorted: "install" and "remove" are qconvoy.exe, "finish" ends the uninstall,
# and "plugins" deletes a plugin folder, on arm64 only; there the uninstaller and uninstall.exe start
# one each.
$arm = $env:TARGET -like '*aarch64'
$setupStarts = if ($arm) { 'install, plugins' } else { 'install' }
$uninstallStarts = if ($arm) { 'finish, plugins, plugins, remove' } else { 'finish, remove' }
$install = "`"$machineDir\qconvoy.exe`" service install --port 7655 --landing `"$env:ProgramData\QConvoy\landing`" --generate-key --start"
$problems = @()
$lines = @()
try {
  foreach ($name in $created) { New-Item "$options\$name" | Out-Null }
  foreach ($name in $replaced) { Set-ItemProperty "$options\$name" -Name Debugger -Value "`"$envProgram`"" }
  # One that the WMI service starts does not count.
  $null = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = 'cmd.exe /d /c mock' }
  Wait-Until { Test-Path -Path "$envDir\*.other" } 'the unrelated cmd.exe was not set apart'
  foreach ($run in @(@($setup, @('/S', '/MACHINE', '/SERVICE', '/DESKTOP'), 'setup', $setupStarts), @((Join-Path $machineDir 'uninstall.exe'), @('/S'), 'the uninstall', $uninstallStarts))) {
    foreach ($name in $given.Keys) { [Environment]::SetEnvironmentVariable($name, $given[$name]) }
    try {
      $process = Start-Wait $run[0] $run[1] $err
    } finally {
      foreach ($name in $given.Keys) { [Environment]::SetEnvironmentVariable($name, $savedEnvironment[$name]) }
    }
    if ($process.ExitCode -ne 0) { throw "$($run[2]) exited $($process.ExitCode): $(Get-Content -LiteralPath $err -Raw)" }
    # They run on after setup and the uninstaller exit. One that comes later than this wait counts for
    # the next run or fails the last check.
    $count = @($run[3] -split ', ' | Where-Object { $_ }).Count
    $deadline = (Get-Date).AddSeconds(120)
    while (($files = @(Get-ChildItem -LiteralPath $envDir -Filter '*.txt')).Count -lt $count -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
    $starts = @()
    foreach ($file in $files) {
      $command, $variables = @(Get-Content -LiteralPath $file.FullName)
      if ($command.Contains($cmdLine)) { $lines += $command }
      $starts += if ($command.EndsWith('\qconvoy.exe" service remove')) { 'remove' } elseif ($command.EndsWith($install)) { 'install' } elseif (-not $command.Contains($cmdLine)) { $command } elseif ($command.Contains('!QCONVOY_FINISH_COPY!')) { 'finish' } elseif ($command.Contains('!QCONVOY_DELETE_DIR!')) { 'plugins' } else { $command }
      foreach ($name in $folders) {
        $got = @($variables | Where-Object { $_ -like "$name=*" }) -join ', '
        if ($got -ne "$name=$([Environment]::GetEnvironmentVariable($name))") { $problems += "$command of $($run[2]) got [$got]" }
      }
      Remove-Item -LiteralPath $file.FullName
    }
    $starts = @($starts | Sort-Object) -join ', '
    if ($starts -ne $run[3]) { $problems += "$($run[2]) started [$starts], expected [$($run[3])]" }
    Write-Output "$($run[2]) started [$starts] and no PowerShell"
    $there = @($shortcuts | Where-Object { Test-Path -LiteralPath $_ })
    $expected = if ($run[2] -eq 'setup') { $shortcuts } else { @() }
    if ($there.Count -ne @($expected).Count) { $problems += "after $($run[2]) there are the shortcuts [$($there -join ', ')], expected [$($expected -join ', ')]" }
  }
} finally {
  foreach ($name in $replaced) { Remove-ItemProperty "$options\$name" -Name Debugger -ErrorAction SilentlyContinue }
  foreach ($name in $created) { Remove-Item "$options\$name" }
}
# cmd.exe deletes the uninstaller's copy, and on arm64 the plugin folders, which these runs
# therefore left.
foreach ($entry in @(Get-TempCopies | Where-Object { $temp -notcontains $_ -and (Test-Path -LiteralPath $_) })) { Remove-Folder $entry }
if (Test-Path -LiteralPath $machineDir) { Remove-Folder $machineDir }
foreach ($file in @(Get-ChildItem -LiteralPath $envDir -Filter '*.other')) { Write-Output "started by another program: $(Get-Content -LiteralPath $file.FullName -TotalCount 1)" }
$late = @(Get-ChildItem -LiteralPath $envDir -Filter '*.txt').Count
if ($late -gt 0) { $problems += "$late more programs started" }
Assert-NoTempCopy $temp 'setup and the uninstall with another environment'

# cmd.exe replaces %name% and !name!, and the part before a colon is then the name.
$names = @()
foreach ($line in $lines | Sort-Object -Unique) {
  if (@($line.ToCharArray() -eq '%').Count -gt 1) { $problems += "more than one percent sign in $line" }
  foreach ($mark in '%', '!') {
    $names += @($line -split $mark | Select-Object -Skip 1 | ForEach-Object { ($_ -split ':')[0] } | Where-Object { $_ -and $_ -notmatch '^QCONVOY_\w+$' -and $_ -notlike '*=*' })
  }
}
$names = @($names | Sort-Object -Unique)
Write-Output "variables named like a part of the command lines: [$($names -join '], [')]"
if ($names.Count -eq 0) { $problems += 'the command lines gave no name' }
foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, 'mock') }
try {
  foreach ($run in @(@($setup, @('/S', '/MACHINE')), @((Join-Path $machineDir 'uninstall.exe'), @('/S')))) {
    $process = Start-Wait $run[0] $run[1] $err
    if ($process.ExitCode -ne 0) { throw "$($run[0]) with these variables exited $($process.ExitCode): $(Get-Content -LiteralPath $err -Raw)" }
  }
} finally {
  foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $null) }
}
try {
  Wait-Until { -not (Test-Path -LiteralPath $machineDir) } "uninstall /S with these variables left $machineDir"
  Assert-NoTempCopy $temp 'setup and uninstall /S with these variables'
} catch {
  $problems += "$_"
}
if ($problems.Count -gt 0) { throw ($problems -join '. ') }
Write-Output "PASS: an elevated setup and uninstall started no PowerShell, and cmd.exe by its full path, and it and qconvoy.exe got the system's $($folders -join ', ') from an environment that held others"
Write-Output "PASS: setup installed in $machineDir with the landing folder and the shortcuts in the system's folders, and variables named like a part of the cmd.exe command lines changed nothing"
