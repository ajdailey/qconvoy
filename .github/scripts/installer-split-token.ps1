# Dot-sourced by check-installer.ps1. An administrator account with a split token runs elevated:
# setup and uninstall of an install for that user start every program in its folder without
# administrator rights, the uninstaller's exit code and message reach the elevated caller, and an
# all-users install and uninstall keep them. The elevated setup that the type page starts gets the
# switches of the first one, /ALLOW= included. installer-current-user.ps1 runs its cases with the
# same account. The runner's own account has no split token, so the other cases cover an elevated
# run without one.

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

# Dot-sourced by each script the account runs: its functions, its own profile's folders in the
# environment, and $elevationType.
$sharedScript = @'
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

# $Dir by its 8.3 name, or as it is where the volume makes none.
function Get-ShortName([string] $Dir) {
  (New-Object -ComObject Scripting.FileSystemObject).GetFolder($Dir).ShortPath
}

# True once $Dir is gone, within 60 s.
function Test-Gone([string] $Dir) {
  $deadline = (Get-Date).AddSeconds(60)
  while ((Test-Path -LiteralPath $Dir) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
  -not (Test-Path -LiteralPath $Dir)
}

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
$elevationType = [TokenKind]::Query()
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$userHome = (Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid").ProfileImagePath
$env:USERPROFILE = $userHome
$env:APPDATA = Join-Path $userHome 'AppData\Roaming'
$env:LOCALAPPDATA = Join-Path $userHome 'AppData\Local'
$env:TEMP = Join-Path $env:LOCALAPPDATA 'Temp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Path $env:TEMP -Force | Out-Null
$dir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
'@

# Runs with administrator rights and writes result.json beside itself.
$elevatedScript = @'
$ErrorActionPreference = 'Stop'
$result = [ordered]@{}
try {
  . (Join-Path $PSScriptRoot 'shared.ps1')
  $result.elevationType = $elevationType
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
  Copy-Item -LiteralPath $mock -Destination (Join-Path $dir 'qconvoy.exe') -Force
  $result.secondShort = Get-ShortName $dir
  $result.secondUninstall = Invoke-Program (Join-Path $result.secondShort 'uninstall.exe') @('/S')
  $result.secondUninstallLog = Read-Log
  $result.secondGone = Test-Gone $dir
  Remove-Item -Recurse -Force -LiteralPath $first

  $machineDir = Join-Path $env:ProgramFiles 'QConvoy'
  $result.machineSetup = Invoke-Program $setup @('/S', '/MACHINE')
  Copy-Item -LiteralPath $mock -Destination (Join-Path $machineDir 'qconvoy.exe') -Force
  $result.machineShort = Get-ShortName $machineDir
  $result.machineUninstall = Invoke-Program (Join-Path $result.machineShort 'uninstall.exe') @('/S')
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
param([string] $Script)
$process = Start-Process -FilePath (Get-Command pwsh).Source -Verb RunAs -PassThru -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $PSScriptRoot $Script)
$process.WaitForExit()
'@

# Dot-sourced by the scripts that walk the pages of setup or the uninstaller, by window message.
$pagesScript = @'
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class SetupPages {
  delegate bool EnumProc(IntPtr hwnd, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr hwnd, EnumProc proc, IntPtr data);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int max);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int max);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);

  // The visible window, other than not, of setup or the uninstaller. It keeps its handle while
  // its caption changes with the page.
  public static IntPtr Find(IntPtr not) {
    IntPtr found = IntPtr.Zero;
    EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
      StringBuilder cls = new StringBuilder(64);
      GetClassNameW(hwnd, cls, cls.Capacity);
      if (hwnd != not && IsWindowVisible(hwnd) && cls.ToString() == "#32770" && (TextOf(hwnd).StartsWith("QConvoy Setup") || TextOf(hwnd).StartsWith("QConvoy Uninstall"))) { found = hwnd; }
      return found == IntPtr.Zero;
    }, IntPtr.Zero);
    return found;
  }

  // The visible texts of the page, "" while Next is disabled.
  public static string Texts(IntPtr setup) {
    if (!IsWindowEnabled(GetDlgItem(setup, 1))) { return ""; }
    StringBuilder page = new StringBuilder();
    EnumChildWindows(setup, delegate(IntPtr hwnd, IntPtr data) {
      if (IsWindowVisible(hwnd)) { page.Append(TextOf(hwnd)).Append('|'); }
      return true;
    }, IntPtr.Zero);
    return page.ToString();
  }

  public static bool BackEnabled(IntPtr setup) { return IsWindowEnabled(GetDlgItem(setup, 3)); }

  // Clicks the visible control whose text starts with label, if any, then presses Next; true
  // when it was there.
  public static bool Next(IntPtr setup, string label) {
    IntPtr control = IntPtr.Zero;
    EnumChildWindows(setup, delegate(IntPtr hwnd, IntPtr data) {
      if (IsWindowVisible(hwnd) && TextOf(hwnd).StartsWith(label)) { control = hwnd; }
      return true;
    }, IntPtr.Zero);
    // BM_CLICK, then WM_COMMAND of the Next button.
    if (control != IntPtr.Zero) { SendMessageW(control, 0x00F5, IntPtr.Zero, IntPtr.Zero); }
    PostMessageW(setup, 0x0111, new IntPtr(1), IntPtr.Zero);
    return control != IntPtr.Zero;
  }

  static string TextOf(IntPtr hwnd) {
    StringBuilder text = new StringBuilder(4096);
    GetWindowTextW(hwnd, text, text.Capacity);
    return text.ToString();
  }
}
"@

# Setup's visible window other than $Not, within 120 s.
function Wait-Setup([IntPtr] $Not) {
  $deadline = (Get-Date).AddSeconds(120)
  while (($hwnd = [SetupPages]::Find($Not)) -eq [IntPtr]::Zero) {
    if ((Get-Date) -gt $deadline) { throw 'setup showed no window within 120 s' }
    Start-Sleep -Milliseconds 200
  }
  $hwnd
}

# The texts of the page after the one with the texts $Old, within 300 s. A page is complete when
# its texts stay the same for 1.5 s, as in installer-screenshots.ps1.
function Wait-Page([IntPtr] $Hwnd, [string] $Old) {
  $last = ''
  $since = Get-Date
  $deadline = $since.AddSeconds(300)
  while ($true) {
    if ((Get-Date) -gt $deadline) { throw "setup showed no other page within 300 s; last page: $last" }
    Start-Sleep -Milliseconds 200
    $page = [SetupPages]::Texts($Hwnd)
    if ($page -cne $last) {
      $last = $page
      $since = Get-Date
    } elseif ($page -cne '' -and $page -cne $Old -and ((Get-Date) - $since).TotalMilliseconds -ge 1500) {
      return $page
    }
  }
}
'@

# Runs without administrator rights: opens setup with service switches and chooses all users on
# the type page, which starts the elevated setup. Writes relay.txt beside itself.
$relayScript = @'
$ErrorActionPreference = 'Stop'
$out = Join-Path $PSScriptRoot 'relay.txt'
try {
  . (Join-Path $PSScriptRoot 'shared.ps1')
  . (Join-Path $PSScriptRoot 'pages.ps1')
  $process = Start-Process -FilePath (Join-Path $PSScriptRoot 'setup.exe') -ArgumentList '/PORT=7728', '/LANDING="@LANDING@"', '/ALLOW=192.0.2.0/24,2001:db8::/32' -PassThru
  $hwnd = Wait-Setup ([IntPtr]::Zero)
  $page = ''
  do { $page = Wait-Page $hwnd $page } until ([SetupPages]::Next($hwnd, 'For &all users'))
  if (-not $process.WaitForExit(120000)) { throw 'setup did not end after all users was chosen' }
  Set-Content -LiteralPath $out -Value 'chosen'
} catch {
  Set-Content -LiteralPath $out -Value "$_"
}
'@

$account = 'qconvoysplit'
# net user asks for confirmation of a password over 14 characters.
$password = 'Qa1!' + [Guid]::NewGuid().ToString('N').Substring(0, 10)
$split = Join-Path $env:SystemDrive 'qconvoy-split'
if (Test-Path $split) { Remove-Item -Recurse -Force $split }
New-Item -ItemType Directory -Path $split | Out-Null
Copy-Item -LiteralPath $setup -Destination (Join-Path $split 'setup.exe')
Set-Content -LiteralPath (Join-Path $split 'shared.ps1') -Value $sharedScript
Set-Content -LiteralPath (Join-Path $split 'pages.ps1') -Value $pagesScript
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
  $process = Start-Process -FilePath (Get-Command pwsh).Source -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $split 'start.ps1'), 'elevated.ps1' -Credential $credential -LoadUserProfile -WorkingDirectory $split -PassThru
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
  if ($result.secondUninstallLog -ne 'qconvoy.exe admin=False') { $problems += "the current-user uninstall by the short name logged [$($result.secondUninstallLog)], expected qconvoy.exe without administrator rights" }
  if ($result.machineLog -ne 'qconvoy.exe admin=True') { $problems += "the all-users uninstall logged [$($result.machineLog)], expected qconvoy.exe with administrator rights" }
  foreach ($name in @('uninstallGone', 'secondGone', 'machineGone', 'secondEntry')) {
    if (-not $result.$name) { $problems += "$name is false" }
  }
  if ($result.uninstallEntry) { $problems += 'the current-user uninstall left its entry' }
  if ($result.tempLeft) { $problems += "%TEMP% of the account holds $($result.tempLeft)" }
  if ($problems.Count -gt 0) { throw ($problems -join '. ') }
  Assert-NoTempCopy $temp 'setup and uninstall with a split token'

  $landing = Join-Path $split 'Mock Landing'
  Set-Content -LiteralPath (Join-Path $split 'relay.ps1') -Value $relayScript.Replace('@LANDING@', $landing)
  $folders = @(Get-ChildItem -LiteralPath $env:ProgramFiles -Directory -Force -Name)
  $process = Start-Process -FilePath (Get-Command pwsh).Source -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $split 'relay.ps1') -Credential $credential -LoadUserProfile -WorkingDirectory $split -PassThru
  if (-not $process.WaitForExit(300000)) { throw 'the type page script did not exit within 300 s' }
  $text = "$(Get-Content -LiteralPath (Join-Path $split 'relay.txt') -Raw -ErrorAction SilentlyContinue)".Trim()
  $deadline = (Get-Date).AddSeconds(60)
  while (-not ($elevated = @(Get-CimInstance Win32_Process -Filter "Name='setup.exe'" | Where-Object { $_.CommandLine -like '*/ELEVATED*' }))) {
    if ($text -ne 'chosen' -or (Get-Date) -gt $deadline) { throw "the type page started no elevated setup: $text" }
    Start-Sleep -Milliseconds 500
  }
  $line = $elevated[0].CommandLine
  $elevated | ForEach-Object { Stop-Process -Id $_.ProcessId -Force; Wait-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }
  Get-ChildItem -LiteralPath $env:ProgramFiles -Directory -Force | Where-Object { $folders -notcontains $_.Name } | ForEach-Object { Remove-Folder $_.FullName }
  $switches = $line.Substring($line.IndexOf('/MACHINE'))
  Write-Output "the type page started setup $switches"
  if (-not $switches.Contains(' /ALLOW="192.0.2.0/24,2001:db8::/32"')) { throw 'the elevated setup did not get /ALLOW=' }
  # The same switches, silent and with the service.
  $code = Invoke-Setup @('/S', '/SERVICE', $switches, '/PORT=7728', "/LANDING=`"$landing`"")
  if ($code -ne 0) { throw "setup /S /SERVICE $switches exited $code" }
  $toml = [IO.File]::ReadAllText((Join-Path $env:ProgramData 'QConvoy\qconvoy.toml'))
  if (-not $toml.Contains('allow = ["192.0.2.0/24", "2001:db8::/32"]')) { throw "setup $switches wrote`n$toml" }
  Invoke-Uninstall (Join-Path $env:ProgramFiles 'QConvoy') 'the relayed'
  Remove-Item -Recurse -Force -LiteralPath (Join-Path $env:ProgramData 'QConvoy')
  Write-Output 'PASS: the elevated setup that the type page starts got /ALLOW= whole, and the service got its list'

  . (Join-Path $PSScriptRoot 'installer-current-user.ps1')
} finally {
  & net.exe user $account /delete | Out-Null
  Get-CimInstance Win32_UserProfile | Where-Object { $_.LocalPath -and (Split-Path -Leaf $_.LocalPath) -like "$account*" } |
    Remove-CimInstance -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $split -ErrorAction SilentlyContinue
}
Write-Output 'PASS: with the elevated half of a split token, setup and uninstall of a current-user install started every program in its folder without administrator rights, the uninstall exited 0, or 8 with its message with LICENSE held, and an all-users uninstall kept administrator rights'
