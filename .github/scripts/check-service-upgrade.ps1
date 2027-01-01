# Checks on the $env:TARGET setup from dist\ that setup without a changed service value runs
# "qconvoy service install" over the installed service. It sets the permissions of the service's
# folder and keeps the settings, keys, firewall rule, start type and state, with and without
# /SERVICE. It finishes an installation that was cut short with the key and settings that are there.
# For one without a key, /SERVICE and the pages make the key; without them setup names the command.
# Where the command refuses, setup exits 0, or 6 when a value changes, names the reason, and leaves
# the service and its settings as they were. A service of another folder is left alone and its folder named. Run with pwsh as an administrator from the repository root with no
# QConvoy installed.
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'service-helpers.ps1')
. (Join-Path $PSScriptRoot 'setup-pages.ps1')
$work = Join-Path $env:RUNNER_TEMP 'service-upgrade-run'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null
$err = Join-Path $work 'setup.err'
$toml = Join-Path $data 'qconvoy.toml'
$script:sent = 0
$port = 7760
$landing = Join-Path $work 'Landing Folder'
$receiveKey = Join-Path $data 'receive.key'

# Runs setup over the service; throws unless it exits $Code and writes $Told, or nothing for "".
function Invoke-Upgrade([string[]] $Switches, [int] $Code, [string] $Told) {
  $result = Invoke-Setup (@('/S', '/MACHINE') + $Switches)
  $text = "$($result.Err)".Trim()
  Write-Host "setup $Switches exited $($result.Code): $text"
  if ($result.Code -ne $Code -or ($Told -and -not $text.Contains($Told)) -or (-not $Told -and $text)) { throw "setup $Switches exited $($result.Code), expected $Code with [$Told]: $text" }
  $text
}

# Takes away what service install denies the service's account on its folder.
function Clear-Permissions {
  icacls.exe $data /remove:d 'NT SERVICE\QConvoyReceive' | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
  $now = Get-Permissions $data
  if ($now -ceq $permissions) { throw "icacls left $now" }
  $now
}

$null = Invoke-Upgrade @('/SERVICE', "/PORT=$port", "/LANDING=`"$landing`"", '/ALLOW=127.0.0.1') 0 ''
Assert-Receives $port $landing
$permissions = Get-Permissions $data
$installed = Get-Installed

foreach ($state in @('Running', 'Stopped')) {
  if ($state -eq 'Stopped') {
    Stop-Service QConvoyReceive
    sc.exe config QConvoyReceive start= demand | Out-Null
    $installed = Get-Installed
  }
  foreach ($switches in @(@(), @('/SERVICE'), @('/SERVICE', "/PORT=$port"))) {
    $null = Clear-Permissions
    $null = Invoke-Upgrade $switches 0 ''
    $now = Get-Permissions $data
    if ($now -cne $permissions) { throw "setup $switches gave $data $now, expected $permissions" }
    Assert-Same $installed "setup $switches over a service that was $state"
    if ((Get-Service QConvoyReceive).Status -ne $state) { throw "setup $switches left the service $((Get-Service QConvoyReceive).Status), expected $state" }
    if ($state -eq 'Running') { Assert-Receives $port $landing }
  }
  Write-Output "PASS: setup with equal service values set the folder's permissions and kept the settings, keys, rule, start type and the state $state"
}

# The service of another folder's qconvoy.exe.
$other = Join-Path $env:ProgramFiles 'QConvoy Mock Other'
New-Item -ItemType Directory -Path $other | Out-Null
Copy-Item -LiteralPath $qconvoy -Destination $other
function Set-Command([string] $Path) {
  $result = Invoke-CimMethod -InputObject (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'") -MethodName Change -Arguments @{ PathName = $Path }
  if ($result.ReturnValue -ne 0) { throw "the service's command did not change to $Path" }
}
$command = (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").PathName
Set-Command $command.Replace($dir, $other)
$cleared = Clear-Permissions
$null = Invoke-Upgrade @() 0 "the receive service runs from $other, and this setup did not update it"
if ((Get-Permissions $data) -cne $cleared) { throw "setup changed the folder of another folder's service to $(Get-Permissions $data)" }
Set-Command $command
Remove-Item -Recurse -Force -LiteralPath $other
Write-Output "PASS: setup left the service of another folder's qconvoy.exe alone"

# A qconvoy.toml that service install refuses, with the service stopped and running.
$kept = [IO.File]::ReadAllText($toml)
$broken = $kept.Replace('[receive]', "[receive]`nmock_setting = 1")
foreach ($state in @('Stopped', 'Running')) {
  if ($state -eq 'Running') { Start-Service QConvoyReceive }
  [IO.File]::WriteAllText($toml, $broken)
  $installed = Get-Installed
  $text = Invoke-Upgrade @() 0 'the receive service keeps its settings, but its update failed (exit 2): '
  if (-not $text.Contains('mock_setting')) { throw "setup did not name the setting: $text" }
  # This program cannot start with that file, whatever setup does.
  if ($text.Contains('did not start again') -ne ($state -eq 'Running')) { throw "setup over a service that was $state wrote $text" }
  Assert-Same $installed "setup over a bad qconvoy.toml, service $state,"
  [IO.File]::WriteAllText($toml, $kept)
}
# Windows starts it again 5 s after a failure, at most twice. Started here before that, it would start
# once more in a later case that stopped it.
try { (Get-Service QConvoyReceive).WaitForStatus('Running', [TimeSpan]::FromSeconds(30)) } catch {
  sc.exe start QConvoyReceive | Out-Null
  (Get-Service QConvoyReceive).WaitForStatus('Running', [TimeSpan]::FromSeconds(60))
}
Assert-Receives $port $landing
Write-Output 'PASS: over a qconvoy.toml that service install refuses, setup exited 0, named the setting and left the settings, keys and service'

# A service command that runs at the same time: a refusal that leaves the service able to start.
Add-Type -Path (Join-Path $PSScriptRoot 'command-lock.cs')
$installed = Get-Installed
$held = [CommandLock]::new()
try { $null = Invoke-Upgrade @() 0 'another qconvoy service command is running' } finally { $held.Dispose() }
Assert-Same $installed 'setup beside another service command'
Assert-Receives $port $landing
Write-Output 'PASS: when service install refused, setup exited 0 with the reason, and the service runs again with its settings'

# An installation that was cut short after its key was written.
$cut = Join-Path $work 'Cut Folder'
$key = Get-Fingerprint 'receive.key'
foreach ($state in @('Stopped', 'Running')) {
  if ($state -eq 'Stopped') { Stop-Service QConvoyReceive } else { Start-Service QConvoyReceive }
  New-Record @{ 'new-install' = "`n" } $cut
  Set-Unfinished
  Get-Rule | Remove-NetFirewallRule
  $null = Invoke-Upgrade @() 0 ''
  Assert-Undone $cut 'setup over an unfinished install'
  $service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
  if ($service.DisplayName -ne 'QConvoy Receive' -or $service.State -ne $state) { throw "setup over an unfinished install left $($service.DisplayName), $($service.State), expected $state" }
  if ((Get-Fingerprint 'receive.key') -ne $key) { throw 'setup over an unfinished install changed the key' }
  if (-not [IO.File]::ReadAllText($toml).Contains('allow = ["127.0.0.1"]')) { throw "setup over an unfinished install wrote`n$([IO.File]::ReadAllText($toml))" }
}
Assert-Receives $port $landing
Write-Output 'PASS: setup finished an unfinished installation with its key, settings and state'

# One without a key. Each case starts from the same one.
function Clear-Key {
  Stop-Service QConvoyReceive
  New-Record @{ 'new-install' = "`n" } $cut
  Set-Unfinished
  Get-Rule | Remove-NetFirewallRule
  Remove-Item -LiteralPath $receiveKey, (Join-Path $data 'sender.key')
  Get-Unfinished
}
function Get-Unfinished { "$((Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'" | Select-Object DisplayName, State, StartMode, PathName | Out-String).Trim())`n$([IO.File]::ReadAllText($toml))`n$((Get-ChildItem -LiteralPath $data, $cut -Recurse -Name) -join "`n")" }

# The installation is complete, with a new key and the settings that were there, and receives.
function Assert-Finished([int] $Port, [string] $When) {
  Assert-Undone $cut $When
  $name = (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").DisplayName
  if ($name -ne 'QConvoy Receive') { throw "$When left the service named $name" }
  if (-not (Test-Path -LiteralPath $receiveKey)) { throw "$When made no key" }
  if ((Get-Fingerprint 'receive.key') -eq $key) { throw "$When left the old key" }
  if (-not [IO.File]::ReadAllText($toml).Contains('allow = ["127.0.0.1"]')) { throw "$When wrote`n$([IO.File]::ReadAllText($toml))" }
  Assert-Receives $Port $landing
}

$before = Clear-Key
$told = "the receive service stays as it was: its installation did not finish, and it has no key. To finish it, run from an administrator command prompt: `"$qconvoy`" service install --generate-key --start"
$null = Invoke-Upgrade @() 0 $told
if ((Get-Unfinished) -cne $before) { throw "setup over an unfinished install without a key changed`n$before`nto`n$(Get-Unfinished)" }
$text = Invoke-Upgrade @('/SERVICE', '/ALLOW=mock-address') 6 'the receive service was not changed (exit 2): '
if (-not $text.Contains('mock-address')) { throw "setup did not name the address: $text" }
if ((Get-Unfinished) -cne $before) { throw "setup with a wrong address over an unfinished install without a key changed`n$before`nto`n$(Get-Unfinished)" }
$text = & $qconvoy service install --generate-key --start 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) { throw "the command that setup named exited $LASTEXITCODE`: $text" }
Assert-Finished $port 'the command that setup named'
Write-Output 'PASS: over an unfinished installation without a key, setup without /SERVICE exited 0, kept it and named the command, which finished it; with a wrong address it exited 6 and kept it'

foreach ($case in @(@(@('/SERVICE'), 7760), @(@('/SERVICE', '/PORT=7761'), 7761), @(@('/SERVICE', '/PORT=7760'), 7760))) {
  $null = Clear-Key
  $null = Invoke-Upgrade $case[0] 0 ''
  Assert-Finished $case[1] "setup $($case[0]) over an unfinished install without a key"
}
Write-Output 'PASS: with /SERVICE, setup made the key of an unfinished installation, finished it with its settings or the port given, and started the service'

# Another folder's, with /SERVICE.
$before = Clear-Key
New-Item -ItemType Directory -Path $other | Out-Null
Copy-Item -LiteralPath $qconvoy -Destination $other
Set-Command $command.Replace($dir, $other)
$null = Invoke-Upgrade @('/SERVICE') 0 "the receive service runs from $other, and this setup did not update it"
Set-Command $command
Remove-Item -Recurse -Force -LiteralPath $other
if ((Get-Unfinished) -cne $before) { throw "setup /SERVICE over another folder's unfinished install changed`n$before`nto`n$(Get-Unfinished)" }
Write-Output "PASS: setup /SERVICE left the unfinished installation of another folder's qconvoy.exe alone"

# The same on the pages, each left as it opens.
$process = Start-Process -FilePath $setup -ArgumentList '/MACHINE', '/ELEVATED' -PassThru
$null = $process.Handle
$hwnd = Wait-Setup ([IntPtr]::Zero)
$deadline = (Get-Date).AddSeconds(300)
$page = $pressed = ''
$since = Get-Date
while ($true) {
  $box = [SetupPages]::Find($hwnd)
  if ($box -ne [IntPtr]::Zero) { throw "setup's pages showed the box [$([SetupPages]::AllTexts($box))]" }
  if ((Get-Date) -gt $deadline) { throw "setup's pages did not end; windows:`n$([SetupPages]::Windows())" }
  Start-Sleep -Milliseconds 200
  $now = [SetupPages]::Texts($hwnd)
  if ($now -cne $page) { $page = $now; $since = Get-Date } elseif ($page -and $page -cne $pressed -and ((Get-Date) - $since).TotalMilliseconds -ge 1500) {
    $pressed = $page
    # The last page would start QConvoy Send: clears that box, then Finish.
    if ($page.Contains('has been installed')) { $null = [SetupPages]::Next($hwnd, '&Run QConvoy Send'); break }
    [SetupPages]::Command($hwnd, 1)
  }
}
if (-not $process.WaitForExit(120000)) { throw 'setup did not end after Finish' }
if ($process.ExitCode -ne 0) { throw "setup's pages exited $($process.ExitCode)" }
Assert-Finished $port "setup's pages over an unfinished install without a key"
Write-Output 'PASS: the pages of setup made the key of an unfinished installation, finished it and started the service'

Invoke-Uninstall
Assert-NoService 'the uninstaller'
Remove-Item -Recurse -Force -LiteralPath $data, $work
