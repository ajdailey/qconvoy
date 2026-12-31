# Dot-sourced by check-installer.ps1. The PowerShell of an elevated all-users setup and uninstall
# gets the system's values of the Windows folder and module variables and no .NET runtime variable,
# whatever their own environment holds. While the cases run, Windows starts a program that writes its
# command line and environment to a file in place of PowerShell. The number of PowerShells is exact: a
# run that starts none where one belongs fails.
$envDir = Join-Path $work 'environment'
New-Item -ItemType Directory -Path $envDir | Out-Null
$envSource = @'
using System;
using System.Collections;
using System.IO;

public static class WriteEnvironment {
    public static int Main() {
        string name = @"@DIR@\" + Guid.NewGuid().ToString("N");
        using (StreamWriter file = new StreamWriter(name + ".tmp")) {
            file.WriteLine(Environment.CommandLine);
            foreach (DictionaryEntry entry in Environment.GetEnvironmentVariables()) { file.WriteLine(entry.Key + "=" + entry.Value); }
        }
        File.Move(name + ".tmp", name + ".txt");
        return 0;
    }
}
'@
$envProgram = Join-Path $envDir 'write-environment.exe'
Set-Content -LiteralPath (Join-Path $envDir 'environment.cs') -Value $envSource.Replace('@DIR@', $envDir)
& (Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe') /nologo /target:exe "/out:$envProgram" "$envDir\environment.cs"
if ($LASTEXITCODE -ne 0) { throw "csc exited $LASTEXITCODE" }

# What PowerShell must get; "" for a variable it must not.
$expected = [ordered]@{
  SystemRoot = $env:SystemRoot
  windir = $env:windir
  SystemDrive = $env:SystemDrive
  ProgramData = $env:ProgramData
  PSModulePath = "$([Environment]::GetFolderPath('System'))\WindowsPowerShell\v1.0\Modules"
  PSModuleAnalysisCachePath = [string] [Environment]::GetEnvironmentVariable('PSModuleAnalysisCachePath', 'Machine')
  APPDOMAIN_MANAGER_ASM = ''
  APPDOMAIN_MANAGER_TYPE = ''
  COMPLUS_Version = ''
  COR_PROFILER = ''
  CORECLR_PROFILER = ''
}
# What setup and the uninstaller get.
$given = @{
  APPDOMAIN_MANAGER_ASM = 'Mock, Version=1.0.0.0, Culture=neutral, PublicKeyToken=0123456789abcdef'
  APPDOMAIN_MANAGER_TYPE = 'Mock.Manager'
  COMPLUS_Version = 'v4.0.30319'
  COR_PROFILER = '{00000000-0000-0000-0000-000000000000}'
  CORECLR_PROFILER = '{00000000-0000-0000-0000-000000000000}'
}
foreach ($name in @('SystemRoot', 'windir', 'SystemDrive', 'ProgramData', 'PSModulePath', 'PSModuleAnalysisCachePath')) { $given[$name] = Join-Path $work "mock-$name" }

$options = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\powershell.exe'
$created = -not (Test-Path $options)
$err = Join-Path $work 'environment.err'
$temp = @(Get-TempCopies)
$savedEnvironment = @{}
foreach ($name in $given.Keys) { $savedEnvironment[$name] = [Environment]::GetEnvironmentVariable($name) }
# The PowerShells each run starts, sorted: "finish" ends the uninstall, and "plugins" deletes a
# plugin folder, on arm64 only; there the uninstaller and uninstall.exe start one each.
$arm = $env:TARGET -like '*aarch64'
$setupStarts = if ($arm) { 'plugins' } else { '' }
$uninstallStarts = if ($arm) { 'finish, plugins, plugins' } else { 'finish' }
$problems = @()
try {
  if ($created) { New-Item $options | Out-Null }
  Set-ItemProperty $options -Name Debugger -Value "`"$envProgram`""
  foreach ($run in @(@($setup, @('/S', '/MACHINE'), 'setup', $setupStarts), @((Join-Path $machineDir 'uninstall.exe'), @('/S'), 'the uninstall', $uninstallStarts))) {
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
      $command, $lines = @(Get-Content -LiteralPath $file.FullName)
      $starts += if ($command.Contains('$env:QCONVOY_FINISH_COPY')) { 'finish' } elseif ($command.Contains('$env:QCONVOY_PLUGINS_PID')) { 'plugins' } else { $command }
      $found = @{}
      foreach ($line in $lines) { $at = $line.IndexOf('=', 1); $found[$line.Substring(0, $at)] = $line.Substring($at + 1) }
      foreach ($name in $expected.Keys) {
        if ("$($found[$name])" -ne $expected[$name]) { $problems += "PowerShell of $($run[2]) got $name [$($found[$name])], expected [$($expected[$name])]" }
      }
      Remove-Item -LiteralPath $file.FullName
    }
    $starts = @($starts | Sort-Object) -join ', '
    if ($starts -ne $run[3]) { $problems += "$($run[2]) started PowerShell for [$starts], expected [$($run[3])]" }
    Write-Output "$($run[2]) started PowerShell for [$starts]"
  }
} finally {
  Remove-ItemProperty $options -Name Debugger -ErrorAction SilentlyContinue
  if ($created) { Remove-Item $options }
}
# PowerShell deletes the uninstaller's copy, and on arm64 the plugin folders, which these runs
# therefore left.
foreach ($entry in @(Get-TempCopies | Where-Object { $temp -notcontains $_ -and (Test-Path -LiteralPath $_) })) { Remove-Folder $entry }
if (Test-Path -LiteralPath $machineDir) { Remove-Folder $machineDir }
$late = @(Get-ChildItem -LiteralPath $envDir -Filter '*.txt').Count
if ($late -gt 0) { $problems += "$late more PowerShells started" }
if ($problems.Count -gt 0) { throw ($problems -join '. ') }
Assert-NoTempCopy $temp 'setup and the uninstall with another environment'
Write-Output "PASS: PowerShell of an elevated setup and uninstall got the system's $(@($expected.Keys | Where-Object { $expected[$_] }) -join ', '), and no .NET runtime variable, from an environment that held others"
