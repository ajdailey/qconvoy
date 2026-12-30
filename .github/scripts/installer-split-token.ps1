# Dot-sourced by check-installer.ps1. An administrator account with a split token runs elevated:
# setup and uninstall of an install for that user start every program in its folder without
# administrator rights, the uninstaller's exit code and message reach the elevated caller, and an
# all-users install and uninstall keep them. The runner's own account has no split token, so the
# other cases cover an elevated run without one.

# Replaces a program in the install folder. Appends "<name> admin=<True|False>" to log.txt.
$mockSource = @'
using System;
using System.IO;
using System.Security.Principal;

public static class Mock {
    public static int Main() {
        WindowsPrincipal user = new WindowsPrincipal(WindowsIdentity.GetCurrent());
        string name = Path.GetFileName(typeof(Mock).Assembly.Location);
        File.AppendAllText(@"@LOG@", name + " admin=" + user.IsInRole(WindowsBuiltInRole.Administrator) + "\n");
        return 0;
    }
}
'@

# Runs with administrator rights and writes result.json beside itself.
$elevatedScript = @'
$ErrorActionPreference = 'Stop'
$result = [ordered]@{}
$log = Join-Path $PSScriptRoot 'log.txt'
$setup = Join-Path $PSScriptRoot 'setup.exe'
$mock = Join-Path $PSScriptRoot 'mock.exe'
$userKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy.User'

function Invoke-Program([string] $File, [string[]] $Arguments) {
  $err = Join-Path $PSScriptRoot 'program.err'
  $process = Start-Process -FilePath $File -ArgumentList $Arguments -RedirectStandardError $err -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) { throw "$File $Arguments did not exit within 300 s" }
  "$($process.ExitCode) $(Get-Content -LiteralPath $err -Raw)".Trim()
}

function Read-Log {
  if (Test-Path -LiteralPath $log) { (@(Get-Content -LiteralPath $log) -join '; '); Remove-Item -LiteralPath $log } else { '' }
}

# True once $Dir is gone, within 60 s.
function Test-Gone([string] $Dir) {
  $deadline = (Get-Date).AddSeconds(60)
  while ((Test-Path -LiteralPath $Dir) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
  -not (Test-Path -LiteralPath $Dir)
}

try {
  Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class TokenKind {
  [DllImport("advapi32.dll", SetLastError = true)]
  static extern bool GetTokenInformation(IntPtr token, int cls, out int value, int size, out int needed);

  // TokenElevationType: 1 no split token, 2 its elevated half, 3 its other half.
  public static int Query() {
    int value, needed;
    using (var user = System.Security.Principal.WindowsIdentity.GetCurrent())
      return GetTokenInformation(user.Token, 18, out value, 4, out needed) ? value : -Marshal.GetLastWin32Error();
  }
}
"@
  $result.elevationType = [TokenKind]::Query()
  $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
  $userHome = (Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid").ProfileImagePath
  $env:USERPROFILE = $userHome
  $env:APPDATA = Join-Path $userHome 'AppData\Roaming'
  $env:LOCALAPPDATA = Join-Path $userHome 'AppData\Local'
  $env:TEMP = Join-Path $env:LOCALAPPDATA 'Temp'
  $env:TMP = $env:TEMP
  New-Item -ItemType Directory -Path $env:TEMP -Force | Out-Null
  $dir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'

  $result.setup = Invoke-Program $setup @('/S', '/USER')
  $held = [IO.File]::Open((Join-Path $dir 'LICENSE'), 'Open', 'Read', 'Read')
  try { $result.heldUninstall = Invoke-Program (Join-Path $dir 'uninstall.exe') @('/S') } finally { $held.Dispose() }
  Copy-Item -LiteralPath $mock -Destination (Join-Path $dir 'qconvoy.exe') -Force
  $result.uninstall = Invoke-Program (Join-Path $dir 'uninstall.exe') @('/S')
  $result.uninstallLog = Read-Log
  $result.uninstallGone = Test-Gone $dir
  $result.uninstallEntry = Test-Path $userKey

  $first = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy First'
  $result.firstSetup = Invoke-Program $setup @('/S', '/USER', "/D=$first")
  Copy-Item -LiteralPath $mock -Destination (Join-Path $first 'uninstall.exe') -Force
  $result.secondSetup = Invoke-Program $setup @('/S', '/USER', "/D=$dir")
  $result.secondLog = Read-Log
  $result.secondEntry = (Get-ItemProperty $userKey -ErrorAction SilentlyContinue).InstallLocation -eq $dir
  $result.secondUninstall = Invoke-Program (Join-Path $dir 'uninstall.exe') @('/S')
  $result.secondGone = Test-Gone $dir
  Remove-Item -Recurse -Force -LiteralPath $first

  $machineDir = Join-Path $env:ProgramFiles 'QConvoy'
  $result.machineSetup = Invoke-Program $setup @('/S', '/MACHINE')
  Copy-Item -LiteralPath $mock -Destination (Join-Path $machineDir 'qconvoy.exe') -Force
  $result.machineUninstall = Invoke-Program (Join-Path $machineDir 'uninstall.exe') @('/S')
  $result.machineLog = Read-Log
  $result.machineGone = Test-Gone $machineDir

  $deadline = (Get-Date).AddSeconds(60)
  do {
    $left = @(Get-ChildItem -LiteralPath $env:TEMP -Force | Where-Object { $_.Name -like '~nsu*' -or $_.Name -like 'ns*.tmp' } | ForEach-Object { $_.FullName })
    if ($left.Count -gt 0) { Start-Sleep -Milliseconds 500 }
  } while ($left.Count -gt 0 -and (Get-Date) -lt $deadline)
  $result.tempLeft = $left -join ', '
} catch {
  $result.error = "$_"
}
$result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'result.json')
'@

# Runs without administrator rights: the first sign-in of an administrator account gets the other
# half of its token, and the RunAs verb the elevated half. The runner's policy shows no prompt.
$startScript = @'
$process = Start-Process -FilePath (Get-Command pwsh).Source -Verb RunAs -PassThru -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $PSScriptRoot 'elevated.ps1')
$process.WaitForExit()
'@

$account = 'qconvoysplit'
# net user asks for confirmation of a password over 14 characters.
$password = 'Qa1!' + [Guid]::NewGuid().ToString('N').Substring(0, 10)
$split = Join-Path $env:SystemDrive 'qconvoy-split'
if (Test-Path $split) { Remove-Item -Recurse -Force $split }
New-Item -ItemType Directory -Path $split | Out-Null
Copy-Item -LiteralPath $setup -Destination (Join-Path $split 'setup.exe')
Set-Content -LiteralPath (Join-Path $split 'elevated.ps1') -Value $elevatedScript
Set-Content -LiteralPath (Join-Path $split 'start.ps1') -Value $startScript
Set-Content -LiteralPath (Join-Path $split 'mock.cs') -Value $mockSource.Replace('@LOG@', (Join-Path $split 'log.txt'))
$csc = Join-Path $env:SystemRoot 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $csc /nologo /target:exe "/out:$split\mock.exe" "$split\mock.cs"
if ($LASTEXITCODE -ne 0) { throw "csc exited $LASTEXITCODE" }
# S-1-5-32-545 is BUILTIN\Users, S-1-5-32-544 BUILTIN\Administrators.
& icacls.exe $split /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
& net.exe user $account $password /add /expires:never | Out-Null
if ($LASTEXITCODE -ne 0) { throw "net user /add exited $LASTEXITCODE" }
$temp = @(Get-TempCopies)
try {
  Add-LocalGroupMember -SID 'S-1-5-32-544' -Member $account
  $credential = New-Object System.Management.Automation.PSCredential($account, (ConvertTo-SecureString $password -AsPlainText -Force))
  $process = Start-Process -FilePath (Get-Command pwsh).Source -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $split 'start.ps1') -Credential $credential -LoadUserProfile -WorkingDirectory $split -PassThru
  if (-not $process.WaitForExit(600000)) { throw 'the split-token script did not exit within 600 s' }
  $resultFile = Join-Path $split 'result.json'
  if (-not (Test-Path $resultFile)) { throw 'the split-token script wrote no result.json' }
  $text = Get-Content -LiteralPath $resultFile -Raw
  Write-Output "split token result: $text"
  $result = $text | ConvertFrom-Json
  $problems = @()
  if ($result.error) { $problems += "the split-token script failed: $($result.error)" }
  if ($result.elevationType -ne 2) { $problems += "the split-token script ran with elevation type $($result.elevationType), expected 2" }
  foreach ($name in @('setup', 'uninstall', 'firstSetup', 'secondSetup', 'secondUninstall', 'machineSetup', 'machineUninstall')) {
    if ($result.$name -ne '0') { $problems += "$name exited $($result.$name), expected 0" }
  }
  if ("$($result.heldUninstall)" -notlike '8 QConvoy uninstall: another program has LICENSE open*') { $problems += "the uninstall with LICENSE held gave [$($result.heldUninstall)], expected exit 8 and its message" }
  if ($result.uninstallLog -ne 'qconvoy.exe admin=False') { $problems += "the current-user uninstall logged [$($result.uninstallLog)], expected qconvoy.exe without administrator rights" }
  if ($result.secondLog -ne 'uninstall.exe admin=False') { $problems += "setup replacing a current-user install logged [$($result.secondLog)], expected uninstall.exe without administrator rights" }
  if ($result.machineLog -ne 'qconvoy.exe admin=True') { $problems += "the all-users uninstall logged [$($result.machineLog)], expected qconvoy.exe with administrator rights" }
  foreach ($name in @('uninstallGone', 'secondGone', 'machineGone', 'secondEntry')) {
    if (-not $result.$name) { $problems += "$name is false" }
  }
  if ($result.uninstallEntry) { $problems += 'the current-user uninstall left its entry' }
  if ($result.tempLeft) { $problems += "%TEMP% of the account holds $($result.tempLeft)" }
  if ($problems.Count -gt 0) { throw ($problems -join '. ') }
  Assert-NoTempCopy $temp 'setup and uninstall with a split token'
} finally {
  & net.exe user $account /delete | Out-Null
  Get-CimInstance Win32_UserProfile | Where-Object { $_.LocalPath -and (Split-Path -Leaf $_.LocalPath) -like "$account*" } |
    Remove-CimInstance -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $split -ErrorAction SilentlyContinue
}
Write-Output 'PASS: with the elevated half of a split token, setup and uninstall of a current-user install started every program in its folder without administrator rights, the uninstall exited 0, or 8 with its message with LICENSE held, and an all-users uninstall kept administrator rights'
