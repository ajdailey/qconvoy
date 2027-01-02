# Changes the receive service in place on the $env:TARGET setup from dist\. "qconvoy service
# install" over the running service changes the port only, the allow list only, the landing
# folder, then the key: every other setting in qconvoy.toml stays, the firewall rule follows the
# port, the restart actions stay, and a file sent afterward lands. The same values, or none, keep
# the service's process, and a rule for another port is named, in the service's log too when it starts. A port in use exits 1 with the old settings, key, rule and service back,
# and a file as the landing folder exits 2 before anything stops. A stopped service stays stopped
# without --start. A change cut short is undone by the next run. Setup with /SERVICE changes the
# switches given (/PORT=, /ALLOW=, /LANDING=, /KEYFILE=) and keeps the rest, and exits 6 with the
# old service running when the change fails. Over a stopped service it says that the changed service
# is stopped.
# Run with pwsh as an administrator from the repository root with no QConvoy installed.
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'service-helpers.ps1')
$work = Join-Path $env:RUNNER_TEMP 'service-change-run'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null
$err = Join-Path $work 'setup.err'
$toml = Join-Path $data 'qconvoy.toml'
$saved = Join-Path $data 'service-change'
$script:sent = 0

# Runs qconvoy service install with $Arguments and returns what it wrote; throws on another exit code than $Code.
function Invoke-Change([int] $Code, [string[]] $Arguments) {
  $text = & $qconvoy service install @Arguments 2>&1 | Out-String
  if ($LASTEXITCODE -ne $Code) { throw "service install $Arguments exited $LASTEXITCODE, expected $Code`: $text" }
  if (Test-Path $saved) { throw "service install $Arguments left $saved`: $text" }
  if ((Get-Content -LiteralPath (Join-Path $data 'receive.key') -Raw).Trim() -and $text.Contains((Get-Content -LiteralPath (Join-Path $data 'receive.key') -Raw).Trim())) { throw 'service install printed the key' }
  Write-Host $text.Trim()
  $text
}

# Holds $Port while $Action runs.
function Use-Port([int] $Port, [scriptblock] $Action) {
  $busy = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Any, $Port)
  $busy.Start()
  try { & $Action } finally { $busy.Stop() }
}

$landing = Join-Path $work 'First Folder'
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7720', "/LANDING=`"$landing`"")
if ($result.Code -ne 0) { throw "setup /S /MACHINE /SERVICE exited $($result.Code): $($result.Err)" }
[IO.File]::WriteAllText($toml, [IO.File]::ReadAllText($toml).Replace('[receive]', "[receive]`nmax_file_size = 4096"))
Invoke-Change 0 @('--allow', '127.0.0.1') | Out-Null
$key = Get-Fingerprint 'receive.key'
$actions = (sc.exe qfailure QConvoyReceive) -join "`n"
if ($actions -notlike '*RESTART*RESTART*') { throw "the service has no restart actions after a change:`n$actions" }

$before = [IO.File]::ReadAllText($toml)
$text = Invoke-Change 0 @('--port', '7721')
if ($text -notlike '*changed the port from 7720 to 7721*restarted the receive service*') { throw "a port change wrote $text" }
if ([IO.File]::ReadAllText($toml) -cne $before.Replace(':7720', ':7721')) { throw "a port change changed another setting:`n$([IO.File]::ReadAllText($toml))" }
Assert-Receives 7721 $landing

$before = [IO.File]::ReadAllText($toml)
$text = Invoke-Change 0 @('--allow', '127.0.0.1,192.0.2.1')
if ($text -notlike '*changed the allow list from 127.0.0.1 to 127.0.0.1, 192.0.2.1*') { throw "an allow list change wrote $text" }
$now = [IO.File]::ReadAllText($toml)
if ($now -notlike '*192.0.2.1*' -or $now -notlike '*max_file_size = 4096*' -or $now -notlike '*:7721*') { throw "an allow list change left`n$now" }
Assert-Receives 7721 $landing

$old = $landing
$landing = Join-Path $work 'Second Folder'
$text = Invoke-Change 0 @('--landing', $landing)
if ($text -notlike "*changed the landing folder from $old to $landing*the record of landed files starts over*") { throw "a landing folder change wrote $text" }
Assert-Receives 7721 $landing
if (-not (Test-Path -LiteralPath (Join-Path $old 'mock-1.txt'))) { throw "a landing folder change deleted a file in $old" }
if ((Get-Fingerprint 'receive.key') -ne $key) { throw 'a change without a key option changed the key' }

$text = Invoke-Change 0 @('--new-key')
if ($text -notlike "*replaced the key in $data\receive.key, fingerprint $key; senders need the new key in $data\sender.key*") { throw "--new-key wrote $text" }
$newKey = Get-Fingerprint 'receive.key'
if ($newKey -eq $key -or (Get-Fingerprint 'sender.key') -ne $newKey) { throw 'receive.key and sender.key do not hold one new key' }
Assert-Receives 7721 $landing
if ((sc.exe qfailure QConvoyReceive) -join "`n" -cne $actions) { throw "the changes left other restart actions:`n$((sc.exe qfailure QConvoyReceive) -join "`n")" }
Write-Output 'PASS: service install changed the port, the allow list, the landing folder and the key of the running service one at a time and kept the rest; a file landed after each'

$servicePid = Get-ServicePid
$before = Get-Installed
foreach ($same in @(@(), @('--port', '7721', '--landing', $landing, '--generate-key', '--start'))) {
  $text = Invoke-Change 0 $same
  if ($text -notlike '*nothing was changed*') { throw "service install with the same values wrote $text" }
}
if ((Get-ServicePid) -ne $servicePid) { throw 'service install with the same values restarted the service' }
Assert-Same $before 'service install with the same values'
Write-Output "PASS: service install with the same values kept process $servicePid"

foreach ($case in @(@('7799', $true), @('7700-7730', $false), @('80,7721', $false), @('7721', $false))) {
  netsh.exe advfirewall firewall set rule name=QConvoyReceive new localport=$($case[0]) | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "netsh could not set the rule to $($case[0])" }
  $text = Invoke-Change 0 @()
  $noted = $text -like '*uses TCP port 7721, but the firewall rule QConvoyReceive allows 7799*set rule name=QConvoyReceive new localport=7721*'
  if ($noted -ne $case[1] -or $text.Contains('firewall') -ne $case[1]) { throw "with the rule for $($case[0]), service install wrote $text" }
}
Assert-Same $before 'service install with another port in the rule'

# The lines the service logs from one start to its stop, whose shutdown waits for its workers.
# With $Until, stops the service once a line holds it.
function Get-StartLog([string] $Until) {
  $log = Join-Path $data 'qconvoy.log'
  $seen = @(Get-Content -LiteralPath $log).Count
  Start-Service QConvoyReceive
  $deadline = (Get-Date).AddSeconds(60)
  while (-not (Get-Content -LiteralPath $log | Select-Object -Skip $seen | Select-String -SimpleMatch $Until)) {
    if ((Get-Date) -gt $deadline) { throw "60 s after its start the service has not logged [$Until]:`n$((Get-Content -LiteralPath $log | Select-Object -Skip $seen) -join "`n")" }
    Start-Sleep -Milliseconds 250
  }
  Stop-Service QConvoyReceive
  @(Get-Content -LiteralPath $log | Select-Object -Skip $seen)
}

Stop-Service QConvoyReceive
$note = 'uses TCP port 7721, but the firewall rule QConvoyReceive allows 7799; to change the rule, run as administrator: netsh advfirewall firewall set rule name=QConvoyReceive new localport=7721'
netsh.exe advfirewall firewall set rule name=QConvoyReceive new localport=7799 | Out-Null
$noted = @(Get-StartLog $note | Select-String -SimpleMatch 'firewall')
if ($noted.Count -ne 1 -or "$($noted[0])" -notlike '* WARN *') { throw "the service logged $($noted -join "`n")" }
netsh.exe advfirewall firewall set rule name=QConvoyReceive new localport=7721 | Out-Null
$lines = Get-StartLog 'receiving on'
if ($lines | Select-String -SimpleMatch 'firewall') { throw "with the right rule the service logged`n$($lines -join "`n")" }
Start-Service QConvoyReceive
$servicePid = Get-ServicePid
Assert-Same $before 'two starts of the service'
Write-Output "PASS: the service named a firewall rule for another port in its log once: $($noted[0])"
Write-Output 'PASS: service install names a firewall rule that does not cover the port of qconvoy.toml'

$file = Join-Path $work 'not-a-folder'
Set-Content -LiteralPath $file -Value 'mock'
$text = Invoke-Change 2 @('--port', '7722', '--landing', $file)
if ($text -notlike '*is not a folder; nothing was changed*') { throw "a file as the landing folder wrote $text" }
if ((Get-ServicePid) -ne $servicePid) { throw 'a refused landing folder restarted the service' }
Assert-Same $before 'a refused landing folder'
Use-Port 7722 {
  $third = Join-Path $work 'Third Folder'
  $text = Invoke-Change 1 @('--port', '7722', '--landing', $third, '--new-key', '--allow', '::/0')
  if ($text -notlike '*the changed service is not running*the old settings are back and the service runs*bind 0.0.0.0:7722*') { throw "a port in use wrote $text" }
  if (Test-Path -LiteralPath $third) { throw "the undone change left $third" }
}
Assert-Same $before 'a change to a port in use'
Assert-Receives 7721 $landing
Write-Output 'PASS: a change to a port in use exited 1 and put the old settings, key, firewall rule and service back; a refused landing folder exited 2 and stopped nothing'

Stop-Service QConvoyReceive
$text = Invoke-Change 0 @('--port', '7723')
if ($text -notlike '*is stopped, as before*' -or (Get-Service QConvoyReceive).Status -ne 'Stopped') { throw "a change started the stopped service: $text" }
Invoke-Change 0 @('--start') | Out-Null
Assert-Receives 7723 $landing
Write-Output 'PASS: a change kept a stopped service stopped, and --start started it'

# What a change leaves when its process ends after it stopped the service.
$before = Get-Installed
Stop-Service QConvoyReceive
New-Item -ItemType Directory -Path $saved | Out-Null
$acl = [System.Security.AccessControl.DirectorySecurity]::new()
$acl.SetSecurityDescriptorSddlForm('O:BAD:P(A;OICI;FA;;;BA)')
Set-Acl -LiteralPath $saved -AclObject $acl
New-Item -ItemType File -Path (Join-Path $saved 'active') | Out-Null
Move-Item -LiteralPath $toml -Destination $saved
$text = Invoke-Change 0 @()
if ($text -notlike '*did not finish; its old settings are back, and the service was started*') { throw "after a change cut short, service install wrote $text" }
Assert-Same $before 'a change cut short'
Assert-Receives 7723 $landing
Write-Output 'PASS: service install undid a change that was cut short and started the service'

$before = [IO.File]::ReadAllText($toml)
$key = Get-Fingerprint 'receive.key'
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE')
if ($result.Code -ne 0) { throw "setup /S /MACHINE /SERVICE over the service exited $($result.Code): $($result.Err)" }
if ([IO.File]::ReadAllText($toml) -cne $before) { throw 'setup /SERVICE without another switch changed qconvoy.toml' }
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7724')
if ($result.Code -ne 0) { throw "setup /SERVICE /PORT= over the service exited $($result.Code): $($result.Err)" }
if ([IO.File]::ReadAllText($toml) -cne $before.Replace(':7723', ':7724')) { throw "setup /PORT= changed another setting:`n$([IO.File]::ReadAllText($toml))" }
if ((Get-Fingerprint 'receive.key') -ne $key) { throw 'setup /PORT= changed the key' }
Assert-Receives 7724 $landing
$before = Get-Installed
Use-Port 7725 {
  $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7725')
  if ($result.Code -ne 6 -or "$($result.Err)" -notlike '*was not changed (exit 1): *the old settings are back and the service runs*') { throw "setup with a port in use exited $($result.Code): $($result.Err)" }
}
Assert-Same $before 'setup with a port in use'
Assert-Receives 7724 $landing
Write-Output 'PASS: setup /SERVICE /PORT= changed only the port, no other switch changed nothing, and a port in use exited 6 with the old service running'

$before = [IO.File]::ReadAllText($toml)
$list = 'allow = ["127.0.0.1", "192.0.2.0/24"]'
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/ALLOW=127.0.0.1,192.0.2.0/24')
if ($result.Code -ne 0) { throw "setup /ALLOW= over the service exited $($result.Code): $($result.Err)" }
$now = [IO.File]::ReadAllText($toml)
if ($now -cne ($before -replace '(?m)^allow = \[.*\]', $list)) { throw "setup /ALLOW= changed another setting:`n$now" }
Assert-Receives 7724 $landing
$before = Get-Installed
foreach ($case in @(@('/ALLOW=mock.example.test', 6, 'was not changed (exit 2): '), @('/ALLOW=', 2, 'needs an address or a prefix'))) {
  $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', $case[0])
  if ($result.Code -ne $case[1] -or -not "$($result.Err)".Contains($case[2])) { throw "setup $($case[0]) over the service exited $($result.Code): $($result.Err)" }
  Assert-Same $before "setup $($case[0])"
  Assert-Receives 7724 $landing
}
$landing = Join-Path $work 'Fourth Folder'
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/LANDING=`"$landing`"")
if ($result.Code -ne 0) { throw "setup /LANDING= over the service exited $($result.Code): $($result.Err)" }
if ((Get-Fingerprint 'receive.key') -ne $key) { throw 'setup /LANDING= changed the key' }
Assert-Receives 7724 $landing
$mockKey = Join-Path $work 'mock.key'
& $qconvoy keygen $mockKey | Out-Null
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/KEYFILE=`"$mockKey`"")
if ($result.Code -ne 0) { throw "setup /KEYFILE= over the service exited $($result.Code): $($result.Err)" }
$newKey = (& $qconvoy fingerprint --key-file $mockKey | Out-String).Trim()
if ((Get-Fingerprint 'receive.key') -ne $newKey -or (Get-Fingerprint 'sender.key') -ne $newKey) { throw 'setup /KEYFILE= over the service did not install the key' }
Assert-Receives 7724 $landing
if (-not [IO.File]::ReadAllText($toml).Contains($list)) { throw "setup without /ALLOW= changed the allow list:`n$([IO.File]::ReadAllText($toml))" }
Write-Output 'PASS: setup /ALLOW=, /LANDING= and /KEYFILE= each changed that setting of the service and kept the rest, and an unusable /ALLOW= changed nothing'

Stop-Service QConvoyReceive
foreach ($case in @(@('/PORT=7727', $true), @('/PORT=7727', $false), @('/ALLOW=192.0.2.0/24,127.0.0.1', $false), @('/ALLOW=127.0.0.1', $true))) {
  $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', $case[0])
  $told = if ($case[1]) { 'QConvoy setup: the receive service was changed and is still stopped. Start it with: sc.exe start QConvoyReceive' } else { '' }
  if ($result.Code -ne 0 -or "$($result.Err)".Trim() -cne $told) { throw "setup $($case[0]) over the stopped service exited $($result.Code), expected 0 with [$told]: $($result.Err)" }
  if ((Get-Service QConvoyReceive).Status -ne 'Stopped') { throw "setup $($case[0]) started the stopped service" }
}
sc.exe start QConvoyReceive | Out-Null
(Get-Service QConvoyReceive).WaitForStatus('Running', [TimeSpan]::FromSeconds(60))
Assert-Receives 7727 $landing
Write-Output 'PASS: setup that changed the stopped service said so and how to start it, and setup with the installed values wrote nothing'

Invoke-Uninstall
Assert-NoService 'the uninstaller after the changes'
Remove-Item -Recurse -Force -LiteralPath $data, $work
