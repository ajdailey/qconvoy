# Checks which files and folders the receive service's commands use, on the $env:TARGET setup from
# dist\.
# A qconvoy.toml or receive.key that the service's account wrote is not used: after an interrupted
# change the administrator's come back, after an interrupted installation and over an installed
# service the command names the file and changes nothing, and the documented commands make it usable.
# The folders that an interrupted change recorded stay when the installed service uses them.
# The commands and the netsh.exe that they start use the system's Windows folders, whatever the
# environment names. The commands replace a folder that has the temporary name of a file they write.
# The settings folder, a folder above it, a drive root and every name of the service in the settings
# folder are refused as landing folder. Another folder in the settings folder is accepted with the
# permissions of the default landing folder.
# Each check starts without a service; all run, and the script fails when one did.
# Run with pwsh as an administrator from the repository root with no QConvoy installed.
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'service-helpers.ps1')
$work = Join-Path $env:RUNNER_TEMP 'service-files-run'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null
$err = Join-Path $work 'setup.err'
$toml = Join-Path $data 'qconvoy.toml'
$saved = Join-Path $data 'service-change'
$in = Join-Path $work 'in'
$cut = Join-Path $work 'cut'
$script:sent = 0
$script:failed = @()
if (Test-Path $data) { throw "$data is there before the checks" }

function Invoke-Check([string] $What, [scriptblock] $Check) {
  Write-Host "== $What"
  try {
    & $Check
    Write-Output "PASS: $What"
  } catch {
    $script:failed += $What
    Write-Output "FAIL: $What`: $_"
  }
  & $qconvoy service remove 2>&1 | Out-Null
  foreach ($path in @($data, $in, "$in.staging", $cut, "$cut.staging")) {
    if (Test-Path -LiteralPath $path) { Remove-Item -Recurse -Force -LiteralPath $path }
  }
}

function Install-Service {
  Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--start', '--port', '7750', '--landing', $in, '--allow', '127.0.0.1') | Out-Null
}

# The lines that write a qconvoy.toml with port 7999 and a landing folder in the service's folder.
$plant = @(
  ">`"$toml`" echo [receive]",
  ">>`"$toml`" echo address = `"0.0.0.0:7999`"",
  ">>`"$toml`" echo landing_dir = '$data\mock'",
  ">>`"$toml`" echo key_file = '$data\receive.key'")

function Assert-Planted([string] $Path) {
  $owner = (Get-Acl -LiteralPath $Path).Owner
  if ($owner -ne 'NT SERVICE\QConvoyReceive') { throw "$Path is owned by $owner" }
}

$result = Invoke-Setup @('/S', '/MACHINE')
if ($result.Code -ne 0) { throw "setup /S /MACHINE exited $($result.Code): $($result.Err)" }

foreach ($case in @(
    @{ What = 'a file'; Lines = $plant },
    @{ What = 'a folder'; Lines = @("mkdir `"$toml`"", ">`"$toml\mock.txt`" echo mock") })) {
  Invoke-Check "with $($case.What) of the service's account as qconvoy.toml after an interrupted change, the old settings came back" {
    Install-Service
    $before = Get-Installed
    Stop-Service QConvoyReceive
    New-Record @{ active = '' } $cut
    Move-Item -LiteralPath $toml -Destination $saved
    Invoke-AsService $case.Lines | Out-Null
    Assert-Planted $toml
    $text = Invoke-QConvoy 0 @('service', 'install', '--start')
    if ($text -notlike '*its old settings are back*') { throw "service install wrote $text" }
    Assert-Same $before 'the undo'
    Assert-Undone $cut 'the undo'
    Assert-Receives 7750 $in
  }
}

Invoke-Check "after an interrupted installation, settings and a key of the service's account were not used" {
  $key = Join-Path $work 'mock.key'
  Invoke-QConvoy 0 @('keygen', $key) | Out-Null
  $line = @(Get-Content -LiteralPath $key)[0]
  Install-Service
  Stop-Service QConvoyReceive
  Remove-Item -LiteralPath $toml, (Join-Path $data 'receive.key')
  Invoke-AsService ($plant + ">`"$data\receive.key`" echo $line") | Out-Null
  Assert-Planted $toml
  Assert-Planted (Join-Path $data 'receive.key')
  $theirs = Get-Fingerprint 'receive.key'
  New-Record @{ 'new-install' = "`n" } $cut
  Set-Unfinished
  Get-Rule | Remove-NetFirewallRule
  $text = Invoke-QConvoy 2 @('service', 'install', '--generate-key')
  if (-not $text.Contains("$toml is not owned by Administrators or SYSTEM") -or $text -notlike '*nothing was installed*') { throw "service install wrote $text" }
  Assert-NoService 'the refused install'
  $text = Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--start', '--allow', '127.0.0.1')
  if ($text -notlike '*on port 7655*' -or $text -notlike '*replaced an unusable key*') { throw "service install --allow wrote $text" }
  if ((Get-Fingerprint 'receive.key') -eq $theirs) { throw "service install kept the key of the service's account" }
  Assert-Receives 7655 (Join-Path $data 'landing')
}

Invoke-Check "a change over a qconvoy.toml of the service's account was refused until only administrators could change the file" {
  Install-Service
  $settings = [IO.File]::ReadAllText($toml)
  Stop-Service QConvoyReceive
  Remove-Item -LiteralPath $toml
  Invoke-AsService $plant | Out-Null
  Assert-Planted $toml
  $text = Invoke-QConvoy 2 @('service', 'install', '--port', '7751')
  if (-not $text.Contains("$toml is not owned by Administrators or SYSTEM") -or $text -notlike '*nothing was changed*') { throw "service install wrote $text" }
  # What an editor that replaces the file leaves.
  Remove-Item -LiteralPath $toml
  [IO.File]::WriteAllText($toml, $settings)
  $text = Invoke-QConvoy 2 @('service', 'install', '--port', '7751')
  if (-not $text.Contains("$toml can be changed by accounts other than Administrators and SYSTEM")) { throw "service install over a replaced file wrote $text" }
  icacls.exe $toml /setowner '*S-1-5-32-544' | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "icacls /setowner exited $LASTEXITCODE" }
  icacls.exe $toml /inheritance:r /grant:r '*S-1-5-32-544:F' 'NT SERVICE\QConvoyReceive:R' | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "icacls /grant exited $LASTEXITCODE" }
  Invoke-QConvoy 0 @('service', 'install', '--start', '--port', '7751') | Out-Null
  Assert-Receives 7751 $in
}

Invoke-Check 'service install and remove used the system folders, whatever folders the environment named' {
  $mock = Join-Path $work 'mock-env'
  New-Item -ItemType Directory -Path "$mock\ProgramData" | Out-Null
  $names = @('SystemRoot', 'windir', 'SystemDrive', 'ProgramData', 'ALLUSERSPROFILE', 'PUBLIC', 'ProgramFiles')
  $environment = @{}
  foreach ($name in $names) { $environment[$name] = [Environment]::GetEnvironmentVariable($name) }
  foreach ($arguments in @(@('service', 'install', '--generate-key', '--start', '--port', '7750', '--allow', '127.0.0.1'), @('service', 'remove'))) {
    foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $mock) }
    try { $text = Invoke-QConvoy 0 $arguments } finally { foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $environment[$name]) } }
    if ($text.Contains($mock)) { throw "qconvoy $arguments wrote $text" }
    $left = @(Get-ChildItem -LiteralPath $mock -Recurse -Force -Name)
    if ($left.Count -ne 1) { throw "qconvoy $arguments left [$($left -join ', ')] in $mock" }
    if ($arguments -contains 'install') {
      Assert-Receives 7750 (Join-Path $data 'landing')
      if (-not (Get-Rule)) { throw 'service install added no firewall rule' }
    }
  }
  Assert-NoService 'service remove'
  if (Get-Rule) { throw 'service remove left the firewall rule' }
}

# In place of netsh.exe, Windows starts a cmd.exe that writes its variables to a file.
Invoke-Check 'netsh.exe got the Windows folder of the system and no variable of the caller' {
  $mock = Join-Path $work 'mock-caller'
  $file = Join-Path $work 'netsh.txt'
  $windows = [Environment]::GetFolderPath('Windows')
  $options = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\netsh.exe'
  if (Test-Path $options) { throw "$options is there before the check" }
  $names = @('SystemRoot', 'windir', 'SystemDrive', 'ProgramData', 'ALLUSERSPROFILE', 'PUBLIC', 'Path', 'QCONVOY_MOCK')
  $environment = @{}
  foreach ($name in $names) { $environment[$name] = [Environment]::GetEnvironmentVariable($name) }
  New-Item $options | Out-Null
  try {
    Set-ItemProperty $options -Name Debugger -Value "`"$([Environment]::GetFolderPath('System'))\cmd.exe`" /d /c set >`"$file`" & rem"
    foreach ($arguments in @(@('service', 'install', '--generate-key', '--start', '--port', '7750', '--allow', '127.0.0.1'), @('service', 'install', '--port', '7751'), @('service', 'remove'))) {
      foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $mock) }
      try { Invoke-QConvoy 0 $arguments | Out-Null } finally { foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $environment[$name]) } }
      if (-not (Test-Path -LiteralPath $file)) { throw "qconvoy $arguments did not start netsh.exe" }
      $lines = @(Get-Content -LiteralPath $file)
      Remove-Item -LiteralPath $file
      Write-Host "netsh.exe got $(@($lines | ForEach-Object { ($_ -split '=')[0] }) -join ', ')"
      $theirs = @($lines | Where-Object { $_.Contains($mock) })
      if ($theirs) { throw "qconvoy $arguments gave netsh.exe $($theirs -join '; ')" }
      foreach ($name in @('SystemRoot', 'windir')) {
        if ($lines -notcontains "$name=$windows") { throw "qconvoy $arguments did not give netsh.exe $name=$windows" }
      }
    }
  } finally { Remove-Item $options }
}

Invoke-Check "folders of the service's account with the temporary names of the service's files did not stop an install or a change" {
  $files = @('qconvoy.toml', 'receive.key', 'sender.key')
  $folders = @($files | ForEach-Object { Join-Path $data "$_.new" })
  foreach ($arguments in @(@('service', 'install', '--port', '7751', '--new-key'), @('service', 'install', '--generate-key', '--start', '--port', '7751', '--landing', $in, '--allow', '127.0.0.1'))) {
    Install-Service
    Stop-Service QConvoyReceive
    Invoke-AsService @($folders | ForEach-Object { "mkdir `"$_`""; ">`"$_\mock.txt`" echo mock" }) | Out-Null
    $folders | ForEach-Object { Assert-Planted $_ }
    if ($arguments -contains '--start') { Invoke-QConvoy 0 @('service', 'remove') | Out-Null }
    Invoke-QConvoy 0 $arguments | Out-Null
    foreach ($folder in $folders) { if (Test-Path -LiteralPath $folder) { throw "qconvoy $arguments left $folder" } }
    if ((Get-Service QConvoyReceive).Status -ne 'Running') { Start-Service QConvoyReceive }
    Assert-Receives 7751 $in
  }
}

Invoke-Check "a folder with such a name that denies Administrators was named, and the documented commands deleted it" {
  Install-Service
  Stop-Service QConvoyReceive
  $folder = "$toml.new"
  Invoke-AsService @("mkdir `"$folder`"", ">`"$folder\mock.txt`" echo mock", "icacls `"$folder`" /inheritance:r /grant `"NT SERVICE\QConvoyReceive:(OI)(CI)F`" /deny *S-1-5-32-544:(OI)(CI)F") | Out-Null
  $text = Invoke-QConvoy 1 @('service', 'install', '--port', '7751')
  Write-Host $text
  if (-not $text.Contains($folder)) { throw "service install wrote $text" }
  sc.exe stop QConvoyReceive | Out-Null
  $commands = "takeown /a /f $folder && icacls $folder /reset && rd /s /q $folder"
  cmd.exe /d /c $commands | Write-Host
  if ($LASTEXITCODE -ne 0 -or (Test-Path -LiteralPath $folder)) { throw "the commands exited $LASTEXITCODE and left $folder" }
  Invoke-QConvoy 0 @('service', 'install', '--start', '--port', '7751') | Out-Null
  Assert-Receives 7751 $in
}

foreach ($mark in @('created', 'granted')) {
  Invoke-Check "the folders that an interrupted change $mark stayed as they were when the installed service used them" {
    Install-Service
    $before = Get-Permissions $in
    if ($mark -eq 'created') {
      New-Record @{ active = '' } $in.ToUpperInvariant()
    } else {
      New-Record @{ active = ''; granted = "$($in.ToUpperInvariant())`n" } $cut
    }
    Invoke-QConvoy 0 @('service', 'install') | Out-Null
    if (Test-Path -LiteralPath $saved) { throw 'the record stayed' }
    if (Test-Path -LiteralPath $cut) { throw "$cut stayed" }
    foreach ($path in @($in, "$in.staging")) {
      if (-not (Test-Path -LiteralPath $path)) { throw "$path is gone" }
    }
    if ((Get-Permissions $in) -cne $before) { throw "the permissions of $in changed from $before to $(Get-Permissions $in)" }
    Assert-Receives 7750 $in
  }
}

$refused = [ordered]@{
  'the settings folder in other case' = $data.ToUpperInvariant()
  'the settings folder by its 8.3 name' = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($env:ProgramData).ShortPath + '\QConvoy'
  'the name of a settings file' = (Join-Path $data.ToLowerInvariant() 'SENDER.KEY.new')
  'a folder in the saved folder of a change' = (Join-Path $data 'Service-Change\new')
  'a folder in the default landing folder' = (Join-Path $data 'landing\new')
  'the default staging folder' = (Join-Path $data 'landing.staging')
  'the folder above the settings folder' = $env:ProgramData.ToUpperInvariant()
  'a drive root' = "$env:SystemDrive\"
}
Write-Host ($refused | Out-String)
foreach ($place in $refused.Keys) {
  Invoke-Check "$place was refused as landing folder" {
    $words = switch -Wildcard ($place) {
      'a drive root' { 'is the root of a drive' }
      'the default staging folder' { 'is a staging folder or in one' }
      'the folder above*' { "is the service's folder $data, or is above it" }
      'the settings folder*' { "is the service's folder $data, or is above it" }
      default { "has the name of a file or folder of the service in $data, or is in it" }
    }
    $text = Invoke-QConvoy 1 @('service', 'install', '--generate-key', '--landing', $refused[$place])
    if (-not $text.Contains($words)) { throw "a new install wrote $text" }
    Assert-NoService 'the refused install'
    Install-Service
    $before = Get-Installed
    $servicePid = Get-ServicePid
    $text = Invoke-QConvoy 2 @('service', 'install', '--landing', $refused[$place])
    if (-not $text.Contains("$words; give another folder; nothing was changed") -and -not $text.Contains("$words; give a folder on it; nothing was changed")) { throw "a change wrote $text" }
    Assert-Same $before 'the refused change'
    if ((Get-ServicePid) -ne $servicePid) { throw 'the refused change restarted the service' }
  }
}

Invoke-Check 'the default landing folder was accepted in other case' {
  Install-Service
  $landing = Join-Path $data.ToUpperInvariant() 'LANDING'
  Invoke-QConvoy 0 @('service', 'install', '--landing', $landing) | Out-Null
  Assert-Receives 7750 $landing
}

Invoke-Check 'every file and folder that the service made in its settings folder was refused as landing folder' {
  Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--start', '--port', '7750', '--allow', '127.0.0.1') | Out-Null
  Assert-Receives 7750 (Join-Path $data 'landing')
  Invoke-QConvoy 0 @('service', 'install', '--landing', $in, '--new-key') | Out-Null
  Assert-Receives 7750 $in
  $before = Get-Installed
  $names = @(Get-ChildItem -Force -LiteralPath $data | ForEach-Object { $_.Name })
  Write-Host "$names"
  if ($names.Count -lt 6) { throw "only $names" }
  foreach ($name in $names | Where-Object { $_ -ne 'landing' }) {
    $text = Invoke-QConvoy 2 @('service', 'install', '--landing', (Join-Path $data $name))
    if (-not $text.Contains('has the name of a file or folder of the service') -and -not $text.Contains('is a staging folder')) { throw "$name`: $text" }
  }
  Assert-Same $before 'the refused changes'
}

# Writes a file for the sender and sends it under the name $Name.
function Send-Named([string] $Name) {
  $folder = Join-Path $work 'named'
  New-Item -ItemType Directory -Force -Path $folder | Out-Null
  Set-Content -LiteralPath (Join-Path $folder $Name) -Value 'mock'
  Invoke-QConvoy 0 @('send', '--peer', '127.0.0.1:7750', '--key-file', (Join-Path $data 'sender.key'), '--outbox', (Join-Path $work 'outbox'), (Join-Path $folder $Name)) | Out-Null
}

Invoke-Check 'a folder in the settings folder was accepted with the permissions of the default landing folder' {
  Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--start', '--port', '7750', '--allow', '127.0.0.1') | Out-Null
  $paths = @($data, $toml, (Join-Path $data 'receive.key'), (Join-Path $data 'sender.key'))
  $before = @($paths | ForEach-Object { Get-Permissions $_ }) -join "`n"
  $landing = Get-Permissions (Join-Path $data 'landing')
  Invoke-QConvoy 0 @('service', 'remove') | Out-Null
  Remove-Item -Recurse -Force -LiteralPath $data
  $plain = Join-Path $data 'Plain Folder'
  $install = @('service', 'install', '--generate-key', '--start', '--port', '7750', '--landing', $plain, '--allow', '127.0.0.1')
  Invoke-QConvoy 0 $install | Out-Null
  Assert-Receives 7750 $plain
  $now = @($paths | ForEach-Object { Get-Permissions $_ }) -join "`n"
  if ($now -cne $before) { throw "the permissions changed from`n$before`nto`n$now" }
  foreach ($path in @($plain, "$plain.staging")) {
    if ((Get-Permissions $path) -cne $landing) { throw "$path has $(Get-Permissions $path), the default landing folder $landing" }
  }

  # A sender chooses the name of a file that lands: it does not stop the next installation.
  Send-Named 'receive.key'
  if (-not (Test-Path -LiteralPath (Join-Path $plain 'receive.key'))) { throw 'receive.key did not land' }
  Invoke-QConvoy 0 @('service', 'remove') | Out-Null
  Invoke-QConvoy 0 $install | Out-Null
  Assert-Receives 7750 $plain

  # An administrator's file of that name does.
  Invoke-QConvoy 0 @('service', 'remove') | Out-Null
  icacls.exe (Join-Path $plain 'receive.key') /setowner '*S-1-5-32-544' | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "icacls /setowner exited $LASTEXITCODE" }
  $text = Invoke-QConvoy 1 $install
  if (-not $text.Contains('holds the settings or key file receive.key')) { throw "service install wrote $text" }
  Assert-NoService 'the refused install'
}

foreach ($kind in @('change', 'installation')) {
  Invoke-Check "the clean-up of an interrupted $kind deleted the folder that it created in the settings folder and nothing else there" {
    Install-Service
    $mine = Join-Path $data 'Mine'
    $others = Join-Path $data 'Others'
    New-Item -ItemType Directory -Path $others | Out-Null
    $marks = if ($kind -eq 'change') { @{ active = '' } } else { @{ 'new-install' = "`n" } }
    New-Record $marks $mine
    if ($kind -eq 'installation') {
      Stop-Service QConvoyReceive
      Set-Unfinished
      Get-Rule | Remove-NetFirewallRule
    }
    $paths = @($data, $others, $toml, (Join-Path $data 'receive.key'), (Join-Path $data 'sender.key'))
    $before = @($paths | ForEach-Object { Get-Permissions $_ }) -join "`n"
    Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--start') | Out-Null
    Assert-Undone $mine "the clean-up of the $kind"
    $now = @($paths | ForEach-Object { Get-Permissions $_ }) -join "`n"
    if ($now -cne $before) { throw "the permissions changed from`n$before`nto`n$now" }
    Assert-Receives 7750 $in
  }
}

# Gives the installed service a landing folder in its settings folder as version 0.1.0 does, which
# accepts every one. Returns the folder.
function Set-OldFolder {
  $old = Join-Path $data 'Old Folder'
  $text = [IO.File]::ReadAllText($toml) -replace '(?m)^landing_dir = .*$', "landing_dir = '$old'" -replace '(?m)^staging_dir = .*$', "staging_dir = '$old.staging'"
  [IO.File]::WriteAllText($toml, $text)
  New-Item -ItemType Directory -Path $old, "$old.staging" | Out-Null
  Restart-Service QConvoyReceive
  Assert-Receives 7750 $old
  $old
}

Invoke-Check 'a service with a landing folder in its settings folder ran on, and its port and landing folder changed' {
  Install-Service
  $old = Set-OldFolder
  Invoke-QConvoy 0 @('service', 'install', '--port', '7751') | Out-Null
  Assert-Receives 7751 $old
  $text = Invoke-QConvoy 0 @('service', 'install', '--landing', $old)
  if ($text -notlike '*already has these settings*') { throw "the same landing folder wrote $text" }
  Invoke-QConvoy 0 @('service', 'install', '--landing', $in) | Out-Null
  Assert-Receives 7751 $in
}

Invoke-Uninstall
Remove-Item -Recurse -Force -LiteralPath $work
if ($script:failed) { throw "$($script:failed.Count) checks failed: $($script:failed -join '; ')" }
