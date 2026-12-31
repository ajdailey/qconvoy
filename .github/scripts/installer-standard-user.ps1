# Dot-sourced by check-installer.ps1. A standard local user installs for itself at medium
# integrity, is refused /MACHINE with exit 5 and, with its caller's profile variables, a per-user
# install with exit 3. Its uninstall of an all-users install, started by the 8.3 name of that
# folder, is refused with exit 5.

# A standard user runs standard.ps1 from a folder it can write: setup /S /USER with its caller's
# profile variables, then with its own, whose token it reads while setup runs; setup /S
# /MACHINE with standard error captured; the uninstaller; the uninstaller of the all-users install
# in the folder @MACHINE@ by its 8.3 name, where it has one. It writes result.json beside itself.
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
  $result.shortName = (New-Object -ComObject Scripting.FileSystemObject).GetFolder('@MACHINE@').ShortPath
  $err = Join-Path $PSScriptRoot 'short.err'
  $process = Start-Process -FilePath (Join-Path $result.shortName 'uninstall.exe') -ArgumentList '/S' -RedirectStandardError $err -PassThru
  $null = $process.Handle
  $process.WaitForExit()
  $result.shortExit = $process.ExitCode
  $result.shortError = (Get-Content -LiteralPath $err -Raw)
} catch {
  $result.error = "$_"
}
$result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'result.json')
'@

$account = 'qconvoystd'
$standardMachine = Join-Path $env:ProgramFiles 'QConvoy Mock All Users'
# net user asks for confirmation of a password over 14 characters.
$password = 'Qa1!' + [Guid]::NewGuid().ToString('N').Substring(0, 10)
$shared = Join-Path $env:SystemDrive 'qconvoy-standard'
if (Test-Path $shared) { Remove-Item -Recurse -Force $shared }
New-Item -ItemType Directory -Path $shared | Out-Null
Copy-Item -LiteralPath $setup -Destination (Join-Path $shared 'setup.exe')
Set-Content -LiteralPath (Join-Path $shared 'standard.ps1') -Value $standardScript.Replace('@MACHINE@', $standardMachine)
# S-1-5-32-545 is BUILTIN\Users.
& icacls.exe $shared /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
& net.exe user $account $password /add /expires:never | Out-Null
if ($LASTEXITCODE -ne 0) { throw "net user /add exited $LASTEXITCODE" }
$code = Invoke-Setup @('/S', '/MACHINE', "/D=$standardMachine")
if ($code -ne 0) { throw "setup /S /MACHINE /D=$standardMachine exited $code" }
$paths = @("HKLM:\$uninstallKey")
$before = Get-InstallState $standardMachine $paths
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
  if ($result.shortExit -ne 5 -or "$($result.shortError)" -notlike '*removing QConvoy for all users needs an elevated caller*') { throw "standard user uninstall of $($result.shortName) exited $($result.shortExit) with [$($result.shortError)], expected 5 and its message" }
  if ((Get-InstallState $standardMachine $paths) -ne $before) { throw "standard user uninstall of $($result.shortName) changed the all-users install" }
} finally {
  & net.exe user $account /delete | Out-Null
  Get-CimInstance Win32_UserProfile | Where-Object { $_.LocalPath -and (Split-Path -Leaf $_.LocalPath) -like "$account*" } |
    Remove-CimInstance -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $shared -ErrorAction SilentlyContinue
}
Invoke-Uninstall $standardMachine 'all-users beside a standard user'
Write-Output "PASS: a standard user's uninstall of the all-users install, started as $($result.shortName), exited 5 with its message and changed nothing"
Write-Output 'PASS: a standard user installed for itself at medium integrity without elevation and uninstalled, and setup /S /USER with no LOCALAPPDATA exited 3 and /S /MACHINE exited 5 with their messages'
