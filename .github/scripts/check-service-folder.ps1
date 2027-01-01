# Checks the receive service's folder, %ProgramData%\QConvoy, on the $env:TARGET setup from dist\.
# With a junction or a folder there that a standard user made, "qconvoy service install" exits 1
# and names it, and "qconvoy service remove" removes the service; neither changes what is there.
# An install ended early is undone by the next command, its folders included, which uses the key and
# settings that are there; a complete service stays, also one that release 0.1.0 installed since
# then. The commands of 0.1.0 and this version run after an install or a change was ended at several
# moments. A landing folder is refused when a junction leads to it, and accepted on a volume that is
# mounted in a folder. A second service command is refused, also in another session. The service's
# account cannot rename its folder or change its permissions.
# The service that release 0.1.0 installed runs on after this setup and after each change, with its
# settings and key, and its folder and files get the permissions of a new install. Setup reports the
# service that the uninstaller of 0.1.0 removed before it refused. Downloads the release.
# Run with pwsh as an administrator from the repository root with no QConvoy installed.
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'service-helpers.ps1')
$work = Join-Path $env:RUNNER_TEMP 'service-folder-run'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null
$err = Join-Path $work 'setup.err'
$toml = Join-Path $data 'qconvoy.toml'
$script:sent = 0
if (Test-Path $data) { throw "$data is there before the checks" }

# Runs qconvoy with $Arguments and returns what it wrote; throws on another exit code than $Code.
function Invoke-QConvoy([int] $Code, [string[]] $Arguments) {
  $text = & $qconvoy @Arguments 2>&1 | Out-String
  if ($LASTEXITCODE -ne $Code) { throw "qconvoy $Arguments exited $LASTEXITCODE, expected $Code`: $text" }
  Write-Host $text.Trim()
  $text
}

# The owner and permissions of $Path; Windows sets the AI flag or not by how it applied them.
function Get-Permissions([string] $Path) {
  $sddl = (Get-Acl -LiteralPath $Path).GetSecurityDescriptorSddlForm('Owner, Access')
  $sddl.Replace('D:PAI', 'D:P')
}

# $Folder, its owner and permissions, and each file in it with its contents.
function Get-Listing([string] $Folder) {
  $files = foreach ($file in Get-ChildItem -LiteralPath $Folder -Recurse -Force) {
    "$($file.FullName) $(Get-Permissions $file.FullName) $((Get-FileHash -LiteralPath $file.FullName).Hash)"
  }
  (@("$Folder $(Get-Permissions $Folder)") + @($files)) -join "`n"
}

# The permissions that service install sets, by name.
function Get-ServicePermissions {
  (@("folder $(Get-Permissions $data)") + @(foreach ($file in @('qconvoy.toml', 'receive.key', 'sender.key')) {
    "$file $(Get-Permissions (Join-Path $data $file))"
  })) -join "`n"
}

$account = 'qconvoyfolder'
# net user asks for confirmation of a password over 14 characters.
$password = 'Qa1!' + [Guid]::NewGuid().ToString('N').Substring(0, 10)
$target = Join-Path $env:SystemDrive 'qconvoy-folder-target'
New-Item -ItemType Directory -Path $target | Out-Null
Set-Content -LiteralPath (Join-Path $target 'service.lock') -Value 'mock'

# Runs the command line $Command of cmd.exe as the standard user.
function Invoke-Standard([string] $Command) {
  $process = Start-Process -FilePath $env:ComSpec -ArgumentList "/d /c $Command" -Credential $credential -WorkingDirectory $env:SystemRoot -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(60000)) { throw "the standard user's $Command did not exit within 60 s" }
  if ($process.ExitCode -ne 0) { throw "the standard user's $Command exited $($process.ExitCode)" }
}

$cases = @(
  @{ What = 'junction'; Make = "mklink /J `"$data`" `"$target`""; Look = $target; Why = 'is a link or junction' },
  @{ What = 'folder'; Make = "mkdir `"$data`" && echo mock>`"$data\service.lock`""; Look = $data; Why = 'is not owned by Administrators or SYSTEM' })

$result = Invoke-Setup @('/S', '/MACHINE')
if ($result.Code -ne 0) { throw "setup /S /MACHINE exited $($result.Code): $($result.Err)" }
& net.exe user $account $password /add /expires:never | Out-Null
if ($LASTEXITCODE -ne 0) { throw "net user /add exited $LASTEXITCODE" }
try {
  $credential = New-Object System.Management.Automation.PSCredential($account, (ConvertTo-SecureString $password -AsPlainText -Force))
  foreach ($case in $cases) {
    Invoke-Standard $case.Make
    $before = Get-Listing $case.Look
    $text = Invoke-QConvoy 1 @('service', 'install', '--generate-key', '--port', '7740')
    if (-not $text.Contains("$data $($case.Why)")) { throw "service install over a $($case.What) wrote $text" }
    Assert-NoService "service install over a $($case.What)"
    $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7740')
    if ($result.Code -ne 6 -or -not "$($result.Err)".Contains($case.Why)) { throw "setup /SERVICE over a $($case.What) exited $($result.Code): $($result.Err)" }
    Assert-NoService "setup /SERVICE over a $($case.What)"
    if ((Get-Listing $case.Look) -cne $before) { throw "service install changed the $($case.What) from`n$before`nto`n$(Get-Listing $case.Look)" }
    # Deletes a junction, not its target; throws when nothing is there.
    [IO.Directory]::Delete($data, $true)

    Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--start', '--port', '7740') | Out-Null
    $fresh = Get-ServicePermissions
    $process = Get-Process -Id (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").ProcessId
    Stop-Service QConvoyReceive
    if (-not $process.WaitForExit(30000)) { throw 'the service process still runs 30 s after Stop' }
    Rename-Item -LiteralPath $data -NewName 'QConvoy-kept'
    Invoke-Standard $case.Make
    $before = Get-Listing $case.Look
    $text = Invoke-QConvoy 0 @('service', 'remove')
    if (-not $text.Contains("left the service's folder as it is: $data $($case.Why)") -or -not $text.Contains('removed the QConvoyReceive service')) { throw "service remove over a $($case.What) wrote $text" }
    Assert-NoService "service remove over a $($case.What)"
    if ((Get-Listing $case.Look) -cne $before) { throw "service remove changed the $($case.What) from`n$before`nto`n$(Get-Listing $case.Look)" }
    [IO.Directory]::Delete($data, $true)
    Remove-Item -Recurse -Force -LiteralPath "$data-kept"
    Write-Output "PASS: over a standard user's $($case.What) at $data, service install exited 1, setup exited 6 and service remove removed the service, and none changed it"
  }
} finally {
  & net.exe user $account /delete | Out-Null
}
Remove-Item -Recurse -Force -LiteralPath $target
$version = (& $qconvoy --version | Out-String).Trim()
Invoke-Uninstall

# Writes the record that an install ended early by a crash leaves: $Marks by name, and $Folder,
# which it creates, with its staging folder.
function New-Record([hashtable] $Marks, [string] $Folder) {
  $saved = Join-Path $data 'service-change'
  New-Item -ItemType Directory -Path $saved | Out-Null
  $acl = [System.Security.AccessControl.DirectorySecurity]::new()
  $acl.SetSecurityDescriptorSddlForm('O:BAD:P(A;OICI;FA;;;BA)')
  Set-Acl -LiteralPath $saved -AclObject $acl
  foreach ($mark in $Marks.Keys) { [IO.File]::WriteAllText((Join-Path $saved $mark), $Marks[$mark]) }
  [IO.File]::WriteAllText((Join-Path $saved 'created'), "$Folder`n$Folder.staging`n")
  New-Item -ItemType Directory -Path $Folder, "$Folder.staging" | Out-Null
}

function Assert-Undone([string] $Folder, [string] $When) {
  foreach ($path in @($Folder, "$Folder.staging", (Join-Path $data 'service-change'))) {
    if (Test-Path -LiteralPath $path) { throw "$When left $path" }
  }
}

$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7740')
if ($result.Code -ne 0) { throw "setup /SERVICE exited $($result.Code): $($result.Err)" }
$key = Get-Fingerprint 'receive.key'
$cut = Join-Path $work 'Cut Folder'
$servicePid = (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").ProcessId
New-Record @{ active = '' } $cut
Invoke-QConvoy 0 @('service', 'install') | Out-Null
Assert-Undone $cut 'a change that had not begun'
if ((Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").ProcessId -ne $servicePid) { throw 'the undo of a change that had not begun restarted the service' }

# Gives the service the name that it has until its installation ends.
function Set-Unfinished {
  sc.exe config QConvoyReceive displayname= 'QConvoy Receive (installation not finished)' | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "sc config exited $LASTEXITCODE" }
}

# The record alone does not say that the service is unfinished, and with the firewall rule only the
# name is missing.
foreach ($named in @($false, $true)) {
  New-Record @{ 'new-install' = "`n" } $cut
  if ($named) { Set-Unfinished }
  Invoke-QConvoy 0 @('service', 'install') | Out-Null
  if (-not (Test-Path -LiteralPath $cut) -or (Test-Path (Join-Path $data 'service-change'))) { throw 'a complete install lost its folder or kept its record' }
  $service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
  if ($service.ProcessId -ne $servicePid -or $service.DisplayName -ne 'QConvoy Receive') { throw "a complete install became $($service.DisplayName), process $($service.ProcessId)" }
  Remove-Item -LiteralPath $cut, "$cut.staging"
}

$landing = Join-Path $work 'Next Folder'
Invoke-QConvoy 0 @('service', 'install', '--port', '7744', '--landing', $landing) | Out-Null
New-Record @{ 'new-install' = "`n" } $cut
Set-Unfinished
Get-Rule | Remove-NetFirewallRule
$text = Invoke-QConvoy 0 @('service', 'install', '--start')
if ($text -notlike "*did not finish; its service was removed*installed the receive service on port 7744, landing in $landing*kept the existing key*") { throw "over an unfinished install, service install wrote $text" }
Assert-Undone $cut 'service install over an unfinished install'
if ((Get-Fingerprint 'receive.key') -ne $key) { throw 'service install over an unfinished install changed the key' }
Assert-Receives 7744 $landing

New-Record @{ 'new-install' = "`n" } $cut
Set-Unfinished
Get-Rule | Remove-NetFirewallRule
$text = Invoke-QConvoy 0 @('service', 'remove')
if ($text -notlike '*did not finish; its service was removed*') { throw "over an unfinished install, service remove wrote $text" }
Assert-Undone $cut 'service remove over an unfinished install'
Assert-NoService 'service remove over an unfinished install'
Write-Output 'PASS: service install and service remove undid an unfinished install and its folders, and a complete one kept them'

$real = Join-Path $work 'Real Folder'
$link = Join-Path $work 'Linked Folder'
New-Item -ItemType Directory -Path $real | Out-Null
New-Item -ItemType Junction -Path $link -Target $real | Out-Null
$before = Get-Listing $real
$refusal = "$link is a link or junction; without it, the path of the folder is $real\in"
$text = Invoke-QConvoy 1 @('service', 'install', '--generate-key', '--landing', "$link\in")
if (-not $text.Contains($refusal)) { throw "a new install through a junction wrote $text" }
Assert-NoService 'a new install through a junction'
Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--start', '--port', '7740') | Out-Null
$text = Invoke-QConvoy 2 @('service', 'install', '--landing', "$link\in")
if (-not $text.Contains("$refusal; nothing was changed")) { throw "a change through a junction wrote $text" }
if ((Get-Listing $real) -cne $before) { throw "a refused landing folder changed $real to`n$(Get-Listing $real)" }
Invoke-QConvoy 0 @('service', 'install', '--landing', "$real\in") | Out-Null
Assert-Receives 7740 "$real\in"

# Runs $Script, the lines for cmd.exe, as the account of the service; returns what they wrote.
function Invoke-AsService([string[]] $Script) {
  $probe = Join-Path $env:SystemDrive 'qconvoy-service-probe'
  New-Item -ItemType Directory -Path $probe | Out-Null
  $out = Join-Path $probe 'out.txt'
  Set-Content -LiteralPath (Join-Path $probe 'run.cmd') -Value (@('@echo off') + $Script)
  $service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
  Stop-Service QConvoyReceive
  $change = { param($Path) if ((Invoke-CimMethod -InputObject $service -MethodName Change -Arguments @{ PathName = $Path }).ReturnValue -ne 0) { throw "the service's command did not change to $Path" } }
  & $change "$env:ComSpec /d /c $probe\run.cmd >$out 2>&1"
  # The command is no service: its start fails when it ends.
  Start-Service QConvoyReceive -ErrorAction SilentlyContinue
  & $change $service.PathName
  Start-Service QConvoyReceive
  $text = Get-Content -LiteralPath $out -Raw
  $owner = (Get-Acl -LiteralPath $out).Owner
  if ($owner -ne 'NT SERVICE\QConvoyReceive') { throw "$owner ran the commands: $text" }
  Remove-Item -Recurse -Force -LiteralPath $probe
  Write-Host $text
  $text
}

$probes = @(
  "ren `"$data`" QConvoy-moved && (echo renamed& ren `"$data-moved`" QConvoy) || echo not renamed",
  "icacls `"$data`" /grant *S-1-1-0:F >nul && echo granted || echo not granted",
  "cd /d `"$data`" && echo mock>probe.new&& ren probe.new probe.txt&& del probe.txt&& mkdir probe&& ren probe probe2&& rmdir probe2&& echo changed inside")
function Assert-Kept([string] $When) {
  $text = Invoke-AsService $probes
  if ($text -notlike '*not renamed*not granted*changed inside*') { throw "$When the service's account wrote $text" }
}
Assert-Kept 'in a new folder'
# The same commands report a rename when an administrator allows it, until the next service command.
icacls.exe $data /remove:d 'NT SERVICE\QConvoyReceive' | Out-Null
if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
$text = Invoke-AsService $probes
if ($text -like '*not renamed*' -or $text -notlike '*renamed*changed inside*') { throw "with the right to rename the folder the service's account wrote $text" }
Invoke-QConvoy 0 @('service', 'install') | Out-Null
Assert-Kept 'after a service command'
Assert-Receives 7740 "$real\in"
Write-Output "PASS: a landing folder below a junction was refused with its real path, and the service's account changed what is in its folder and not the folder"

# One service command at a time, for the whole computer: SYSTEM runs one in session 0 while this
# session holds the lock, and after it.
Add-Type -Path (Join-Path $PSScriptRoot 'command-lock.cs')
$task = 'qconvoy-command-lock'
$ran = Join-Path $work 'task.txt'
$code = Join-Path $work 'task.code'
$line = Join-Path $work 'task.cmd'
Set-Content -LiteralPath $line -Value @('@echo off', "`"$qconvoy`" service install >`"$ran`" 2>&1", ">`"$code.new`" echo %ERRORLEVEL%", "ren `"$code.new`" task.code")
Register-ScheduledTask -TaskName $task -User 'NT AUTHORITY\SYSTEM' -Action (New-ScheduledTaskAction -Execute $env:ComSpec -Argument "/d /c `"$line`"") | Out-Null
function Invoke-Task {
  Remove-Item -LiteralPath $code -ErrorAction SilentlyContinue
  Start-ScheduledTask -TaskName $task
  $deadline = (Get-Date).AddSeconds(120)
  while (-not (Test-Path -LiteralPath $code)) {
    if ((Get-Date) -gt $deadline) { throw 'the scheduled task did not end within 120 s' }
    Start-Sleep -Milliseconds 200
  }
  "$((Get-Content -LiteralPath $code -Raw).Trim()) $(Get-Content -LiteralPath $ran -Raw)"
}
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
try {
  $held = [CommandLock]::new()
  try {
    $text = Invoke-QConvoy 1 @('service', 'install')
    if ($text -notlike '*another qconvoy service command is running*') { throw "with the lock held, service install wrote $text" }
    $text = Invoke-Task
    if ($text -notlike '1 *another qconvoy service command is running*') { throw "with the lock held in session $session, service install in session 0 wrote $text" }
  } finally { $held.Dispose() }
  $text = Invoke-Task
  if ($text -notlike '0 *') { throw "without the lock, service install in session 0 wrote $text" }
} finally { Unregister-ScheduledTask -TaskName $task -Confirm:$false }
Write-Output "PASS: while session $session held the lock, a service command in session 0 was refused"

# A volume without a drive letter, mounted in a folder.
$disk = Join-Path $work 'mock.vhdx'
$mount = Join-Path $work 'Mounted Volume'
New-Item -ItemType Directory -Path $mount | Out-Null
$script = Join-Path $work 'disk.txt'
Set-Content -LiteralPath $script -Value @("create vdisk file=`"$disk`" maximum=100 type=expandable", 'attach vdisk', 'create partition primary', 'format fs=ntfs quick', "assign mount=`"$mount`"")
$text = diskpart.exe /s $script | Out-String
if ($LASTEXITCODE -ne 0) { throw "diskpart exited $LASTEXITCODE`: $text" }
try {
  Invoke-QConvoy 0 @('service', 'install', '--landing', "$mount\in") | Out-Null
  Assert-Receives 7740 "$mount\in"
  Invoke-QConvoy 0 @('service', 'remove') | Out-Null
} finally {
  Set-Content -LiteralPath $script -Value @("select vdisk file=`"$disk`"", 'detach vdisk')
  diskpart.exe /s $script | Out-Null
}
Invoke-Uninstall
Remove-Item -Recurse -Force -LiteralPath $data
Write-Output 'PASS: files landed on a volume that is mounted in a folder'

$old = '0.1.0'
$sha = @{
  'windows-x86_64' = '2e0c40c0889008f65022009f6b38e7484714fe8b7330e9468197c2c48e5dfda2'
  'windows-aarch64' = '94e4d185a88c949fddfdfa62763cd4b0ff720edc9205a4fd4060aa3a505f9eac'
}[$env:TARGET]
if (-not $sha) { throw "no release for $env:TARGET" }
$oldSetup = Join-Path $work 'old-setup.exe'
Invoke-WebRequest -Uri "https://github.com/ajdailey/qconvoy/releases/download/v$old/qconvoy-$old-$env:TARGET-setup.exe" -OutFile $oldSetup -MaximumRetryCount 5 -RetryIntervalSec 5
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $oldSetup).Hash
if ($hash -ne $sha) { throw "the $old setup has SHA-256 $hash" }
$newSetup = $setup

# Installs the service of the old release on port 7741.
function Install-Old([string] $Landing) {
  $script:setup = $oldSetup
  try { $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7741', "/LANDING=`"$Landing`"") } finally { $script:setup = $newSetup }
  if ($result.Code -ne 0) { throw "setup $old exited $($result.Code): $($result.Err)" }
  $shown = (& $qconvoy --version | Out-String).Trim()
  if ($shown -ne "qconvoy $old") { throw "setup $old installed $shown" }
}

# qconvoy.toml must hold the lines of $Expected. A change writes them in its own order.
function Assert-Settings([string] $Expected, [string] $When) {
  $now = [IO.File]::ReadAllText($toml)
  if ((($now -split "`n" | Sort-Object) -join "`n") -cne (($Expected -split "`n" | Sort-Object) -join "`n")) { throw "$When left`n$now`nexpected`n$Expected" }
}

function Assert-New([string] $When) {
  $shown = (& $qconvoy --version | Out-String).Trim()
  if ($shown -ne $version) { throw "$When left $shown" }
}

function Assert-Fresh([string] $When) {
  $now = Get-ServicePermissions
  if ($now -cne $fresh) { throw "$When gave`n$now`na new install`n$fresh" }
}

$newExe = Join-Path $work 'new.exe'
$oldExe = Join-Path $work 'old.exe'
# A landing folder below a junction that the service already has stays.
$landing = Join-Path $link 'Old Folder'
Install-Old $landing
Copy-Item -LiteralPath $qconvoy -Destination $oldExe
[IO.File]::WriteAllText($toml, [IO.File]::ReadAllText($toml).Replace('[receive]', "[receive]`nmax_file_size = 4096`nallow = [`"127.0.0.1`"]"))
Restart-Service QConvoyReceive
Assert-Receives 7741 $landing
$before = Get-Listing (Join-Path $data 'receive.key')
$settings = [IO.File]::ReadAllText($toml)
$key = Get-Fingerprint 'receive.key'
Write-Output "the $old service has`n$(Get-ServicePermissions)"

$result = Invoke-Setup @('/S', '/MACHINE')
if ($result.Code -ne 0) { throw "setup over $old exited $($result.Code): $($result.Err)" }
Assert-New 'setup'
if ([IO.File]::ReadAllText($toml) -cne $settings) { throw "setup over $old changed qconvoy.toml to`n$([IO.File]::ReadAllText($toml))" }
if ((Get-Listing (Join-Path $data 'receive.key')) -cne $before) { throw "setup over $old changed receive.key" }
(Get-Service QConvoyReceive).WaitForStatus('Running', [TimeSpan]::FromSeconds(60))
Assert-Receives 7741 $landing
Write-Output "PASS: setup over the service of $old kept its settings and key, and a file landed"

$text = Invoke-QConvoy 0 @('service', 'install', '--port', '7742')
if ($text -notlike '*changed the port from 7741 to 7742*restarted the receive service*') { throw "a port change wrote $text" }
Assert-Settings ($settings.Replace(':7741', ':7742')) 'a port change'
if ((Get-Fingerprint 'receive.key') -ne $key) { throw 'a port change changed the key' }
Assert-Receives 7742 $landing
Assert-Fresh 'a port change'
$landing = Join-Path $data 'New Folder'
Invoke-QConvoy 0 @('service', 'install', '--landing', $landing, '--new-key') | Out-Null
if ((Get-Fingerprint 'receive.key') -eq $key) { throw '--new-key kept the key' }
Assert-Receives 7742 $landing
Assert-Fresh 'a landing folder and key change'
Assert-Kept "in the folder of $old"
Invoke-QConvoy 0 @('service', 'remove') | Out-Null
Assert-NoService 'service remove'
Invoke-Uninstall
Remove-Item -Recurse -Force -LiteralPath $data
Write-Output "PASS: service install changed the port, landing folder and key of the service of $old, and its folder and files have the permissions of a new install"

$landing = Join-Path $work 'Other Folder'
Install-Old $landing
$settings = [IO.File]::ReadAllText($toml)
$key = Get-Fingerprint 'receive.key'
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7743')
if ($result.Code -ne 0) { throw "setup /SERVICE /PORT= over $old exited $($result.Code): $($result.Err)" }
Assert-New 'setup /SERVICE'
Assert-Settings ($settings.Replace(':7741', ':7743')) "setup /PORT= over $old"
if ((Get-Fingerprint 'receive.key') -ne $key) { throw "setup /PORT= over $old changed the key" }
Assert-Receives 7743 $landing
Assert-Fresh "setup /PORT= over $old"
Copy-Item -LiteralPath $qconvoy -Destination $newExe
Invoke-QConvoy 0 @('service', 'remove') | Out-Null

# Runs $Arguments with $Exe in the place of the installed program.
function Invoke-With([string] $Exe, [string[]] $Arguments) {
  Copy-Item -Force -LiteralPath $Exe -Destination $qconvoy
  Invoke-QConvoy 0 $Arguments
}

# Starts service install with $Arguments and ends it after $Milliseconds, when it still runs.
function Invoke-Cut([string[]] $Arguments, [int] $Milliseconds) {
  Copy-Item -Force -LiteralPath $newExe -Destination $qconvoy
  $process = Start-Process -FilePath $qconvoy -ArgumentList (@('service', 'install') + $Arguments) -RedirectStandardError $err -NoNewWindow -PassThru
  $null = $process.Handle
  $ended = $process.WaitForExit($Milliseconds)
  if (-not $ended) { $process.Kill(); $process.WaitForExit() }
  $ended
}

function Get-InstallCommand([string[]] $Arguments) {
  if (Test-Path -LiteralPath (Join-Path $data 'receive.key')) { return $Arguments }
  $Arguments + '--generate-key'
}

$points = 12
$next = Join-Path $work 'next'
$cuts = 0
foreach ($kind in @('install', 'change')) {
  $first = if ($kind -eq 'install') { @('--generate-key', '--port', '7746', '--landing', $next) } else { @('--new-key', '--port', '7746', '--landing', $next) }
  # The time of a whole run places the moments; each result below holds for any moment.
  $whole = 0
  foreach ($point in 0..$points) {
    foreach ($older in @($false, $true)) {
      if ($point -eq 0 -and $older) { continue }
      if (Test-Path -LiteralPath $data) { Remove-Item -Recurse -Force -LiteralPath $data }
      if ($kind -eq 'change') { Invoke-With $newExe @('service', 'install', '--generate-key', '--port', '7745', '--allow', '192.0.2.1') | Out-Null }
      $watch = [Diagnostics.Stopwatch]::StartNew()
      $ended = Invoke-Cut $first $(if ($point) { [int]($whole * $point / ($points + 1)) } else { 60000 })
      if (-not $point) { $whole = $watch.ElapsedMilliseconds }
      if (-not $ended) { $cuts++ }
      $when = "after a $kind cut at $point of $points"
      Write-Host "== $when, older: $older"
      if ($older) {
        Invoke-With $oldExe @('service', 'remove') | Out-Null
        Invoke-With $oldExe @('service', 'install', '--generate-key', '--port', '7747') | Out-Null
        $text = Invoke-With $newExe @('service', 'install')
        if ($text -like '*service was removed*') { throw "$when the service of $old was removed: $text" }
        $port = 7747
      } else {
        $text = Invoke-With $newExe (Get-InstallCommand @('service', 'install'))
        $port = if ([IO.File]::ReadAllText($toml).Contains(':7746')) { 7746 } elseif ($kind -eq 'change') { 7745 } else { 7655 }
      }
      if (Test-Path -LiteralPath (Join-Path $data 'service-change')) { throw "$when the record stayed" }
      $service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
      if ($service.DisplayName -ne 'QConvoy Receive') { throw "$when the service is named $($service.DisplayName)" }
      $rule = (Get-Rule | Get-NetFirewallPortFilter).LocalPort
      if ($rule -ne "$port") { throw "$when the firewall rule allows port $rule, expected $port" }
      Invoke-QConvoy 0 @('service', 'remove') | Out-Null
      if (Test-Path -LiteralPath $next) { Remove-Item -LiteralPath $next, "$next.staging" -ErrorAction SilentlyContinue }
    }
  }
}
if ($cuts -lt $points) { throw "only $cuts commands were ended before they were done" }
Write-Output "PASS: after $cuts service installs and changes that were ended early, service install worked, also after $old removed and installed the service"
Invoke-Uninstall
Assert-NoService 'the uninstaller'
[IO.Directory]::Delete($link)
Remove-Item -Recurse -Force -LiteralPath $data
Write-Output "PASS: setup /SERVICE /PORT= upgraded the service of $old and changed its port in one run"

# The uninstaller of 0.1.0 removes the service before it checks the files.
$landing = Join-Path $work 'Third Folder'
Install-Old $landing
$key = Get-Fingerprint 'receive.key'
$moved = Join-Path $env:ProgramFiles 'QConvoy Moved'
$result = Invoke-MoveHeld $moved
if ($result.Code -ne 8 -or "$($result.Err)" -notlike "*QConvoy in $dir was not removed (exit 8)*the receive service was removed with the old install*port 7741 and landing folder $landing.*") { throw "setup over an uninstaller of $old that refuses exited $($result.Code): $($result.Err)" }
if (Test-Path $moved) { throw "setup over an uninstaller of $old that refuses wrote $moved" }
Assert-NoService "the refused uninstaller of $old"
if ((& $qconvoy --version | Out-String).Trim() -ne "qconvoy $old") { throw "setup over an uninstaller of $old that refuses changed the install" }
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7741', "/LANDING=`"$landing`"")
if ($result.Code -ne 0) { throw "setup /SERVICE after the refusal exited $($result.Code): $($result.Err)" }
if ((Get-Fingerprint 'receive.key') -ne $key) { throw 'setup /SERVICE after the refusal changed the key' }
Assert-Receives 7741 $landing
Invoke-Uninstall
Remove-Item -Recurse -Force -LiteralPath $data, $work
Write-Output "PASS: when the uninstaller of $old refused, setup installed nothing, exited 8 and named the removed service, and the next setup installed it with its key"
