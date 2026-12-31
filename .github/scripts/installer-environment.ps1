# Dot-sourced by check-installer.ps1. The PowerShell of an elevated all-users setup and uninstall
# gets the system's values of the Windows folder and module variables and no .NET runtime variable,
# whatever their own environment holds. While the cases run, Windows starts a program that writes its
# environment to a file in place of PowerShell.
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
$problems = @()
try {
  if ($created) { New-Item $options | Out-Null }
  Set-ItemProperty $options -Name Debugger -Value "`"$envProgram`""
  foreach ($run in @(@($setup, @('/S', '/MACHINE'), 'setup'), @((Join-Path $machineDir 'uninstall.exe'), @('/S', "_?=$machineDir"), 'the uninstall'))) {
    foreach ($name in $given.Keys) { [Environment]::SetEnvironmentVariable($name, $given[$name]) }
    try {
      $process = Start-Wait $run[0] $run[1] $err
    } finally {
      foreach ($name in $given.Keys) { [Environment]::SetEnvironmentVariable($name, $savedEnvironment[$name]) }
    }
    if ($process.ExitCode -ne 0) { throw "$($run[2]) exited $($process.ExitCode): $(Get-Content -LiteralPath $err -Raw)" }
    $files = @(Get-ChildItem -LiteralPath $envDir -Filter '*.txt')
    if ($files.Count -eq 0) { $problems += "no program $($run[2]) started in place of PowerShell wrote its environment: $(Get-Content -LiteralPath $err -Raw)" }
    foreach ($file in $files) {
      $found = @{}
      foreach ($line in (Get-Content -LiteralPath $file.FullName)) { $at = $line.IndexOf('=', 1); $found[$line.Substring(0, $at)] = $line.Substring($at + 1) }
      foreach ($name in $expected.Keys) {
        if ("$($found[$name])" -ne $expected[$name]) { $problems += "PowerShell of $($run[2]) got $name [$($found[$name])], expected [$($expected[$name])]" }
      }
      Remove-Item -LiteralPath $file.FullName
    }
  }
} finally {
  Remove-ItemProperty $options -Name Debugger -ErrorAction SilentlyContinue
  if ($created) { Remove-Item $options }
}
# On arm64 PowerShell deletes the plugin folders, which these runs therefore left.
foreach ($entry in @(Get-TempCopies | Where-Object { $temp -notcontains $_ -and (Test-Path -LiteralPath $_) })) { Remove-Folder $entry }
Remove-Folder $machineDir
if ($problems.Count -gt 0) { throw ($problems -join '. ') }
Assert-NoTempCopy $temp 'setup and the uninstall with another environment'
Write-Output "PASS: PowerShell of an elevated setup and uninstall got the system's $(@($expected.Keys | Where-Object { $expected[$_] }) -join ', '), and no .NET runtime variable, from an environment that held others"
