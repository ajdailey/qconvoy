# Checks the receive service's folder, %ProgramData%\QConvoy, on the $env:TARGET setup from dist\.
# With a junction or a folder there that a standard user made, "qconvoy service install" exits 1
# and names it, and "qconvoy service remove" removes the service; neither changes what is there.
# The record that an unfinished install leaves is undone by the next command, its folders included.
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

New-Record @{ 'new-install' = "`n"; done = '' } $cut
Invoke-QConvoy 0 @('service', 'install') | Out-Null
if (-not (Test-Path -LiteralPath $cut) -or (Test-Path (Join-Path $data 'service-change'))) { throw 'a complete install lost its folder or kept its record' }
Remove-Item -LiteralPath $cut, "$cut.staging"

New-Record @{ 'new-install' = "`n" } $cut
$landing = Join-Path $work 'Next Folder'
$text = Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--start', '--port', '7740', '--landing', $landing)
if ($text -notlike '*did not finish; its service was removed*installed the receive service on port 7740*') { throw "over an unfinished install, service install wrote $text" }
Assert-Undone $cut 'service install over an unfinished install'
if ((Get-Fingerprint 'receive.key') -ne $key) { throw 'service install over an unfinished install changed the key' }
Assert-Receives 7740 $landing

New-Record @{ 'new-install' = "`n" } $cut
$text = Invoke-QConvoy 0 @('service', 'remove')
if ($text -notlike '*did not finish; its service was removed*') { throw "over an unfinished install, service remove wrote $text" }
Assert-Undone $cut 'service remove over an unfinished install'
Assert-NoService 'service remove over an unfinished install'
Invoke-Uninstall
Remove-Item -Recurse -Force -LiteralPath $data
Write-Output 'PASS: service install and service remove undid an unfinished install and its folders, and a complete one kept them'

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

$landing = Join-Path $work 'Old Folder'
Install-Old $landing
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
Invoke-Uninstall
Assert-NoService 'the uninstaller'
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
