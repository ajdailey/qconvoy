# Checks which files and folders the receive service's commands use, on the $env:TARGET setup from
# dist\.
# A qconvoy.toml or receive.key that the service's account wrote is not used: after an interrupted
# change the administrator's come back, after an interrupted installation and over an installed
# service the command names the file and changes nothing, and the documented commands make it usable.
# The folders that an interrupted change recorded stay when the installed service uses them.
# The settings folder, a folder in it or above it, and a drive root are refused as landing folder in
# every spelling; a service that has such a folder runs on, and its other settings can change.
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
  'a folder in the settings folder' = (Join-Path $data.ToLowerInvariant() 'new')
  'a folder in the default landing folder' = (Join-Path $data 'landing\new')
  'the folder above the settings folder' = $env:ProgramData.ToUpperInvariant()
  'a drive root' = "$env:SystemDrive\"
}
Write-Host ($refused | Out-String)
foreach ($place in $refused.Keys) {
  Invoke-Check "$place was refused as landing folder" {
    $words = if ($place -eq 'a drive root') { 'is the root of a drive' } else { "is the service's folder $data, or is in it or above it" }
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

Invoke-Check 'a service with a landing folder in its settings folder ran on, and its port and landing folder changed' {
  Install-Service
  $old = Join-Path $data 'Old Folder'
  $text = [IO.File]::ReadAllText($toml) -replace '(?m)^landing_dir = .*$', "landing_dir = '$old'" -replace '(?m)^staging_dir = .*$', "staging_dir = '$old.staging'"
  [IO.File]::WriteAllText($toml, $text)
  New-Item -ItemType Directory -Path $old, "$old.staging" | Out-Null
  Restart-Service QConvoyReceive
  Assert-Receives 7750 $old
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
