# Checks the receive service of the $env:TARGET setup from dist\. Silent /SERVICE for the
# current user exits 2 with its message and installs nothing; the portable zip's qconvoy.exe
# refuses service install outside Program Files. Silent /MACHINE /SERVICE with /PORT= and a
# /LANDING= holding a space registers QConvoyReceive as NT SERVICE\QConvoyReceive and starts
# it; ProgramData\QConvoy holds qconvoy.toml, receive.key readable by Administrators and the
# service only, which qconvoy fingerprint reads with no warning, and sender.key; the firewall rule allows the port to the service. A file sent
# over loopback with sender.key lands. Setup over the install restarts the stopped service.
# Stop ends the process with exit code 0 and the log's last line. With an unknown setting in
# qconvoy.toml the service stops with error 1610 after two restarts, its log names the setting
# and the event log blames no missing file. With a malformed qconvoy.toml, which names no log,
# qconvoy.log names the file and the line. The uninstaller removes the
# service and the rule and keeps the settings; a reinstall with /SERVICE keeps the key and the
# allow list, sender.key matches the key, and a kept qconvoy.toml with an unknown setting exits 6. service install --new-key replaces the key and names the old
# fingerprint. /KEYFILE= over the kept key writes that key to receive.key and
# sender.key, and a missing /KEYFILE= exits 2. A service install that fails exits 6 with the
# message qconvoy wrote, and so does one whose service stops after the start, with its exit code
# and the log's error line.
# /ALLOW= sets the list of a new service. An unusable one exits 2 before any file is written, and
# one qconvoy refuses exits 6; neither leaves a service.
# Changes to an installed service are in check-service-change.ps1.
# Run with pwsh as an administrator from the repository root with no QConvoy installed.
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'service-helpers.ps1')
$work = Join-Path $env:RUNNER_TEMP 'service-run'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null
$err = Join-Path $work 'setup.err'

$result = Invoke-Setup @('/S', '/USER', '/SERVICE')
if ($result.Code -ne 2) { throw "setup /S /USER /SERVICE exited $($result.Code), expected 2: $($result.Err)" }
if ("$($result.Err)" -notlike '*QConvoy setup: /SERVICE needs an install for all users*') { throw "setup /S /USER /SERVICE wrote [$($result.Err)]" }
if (Test-Path (Join-Path $env:LOCALAPPDATA 'Programs\QConvoy')) { throw 'setup /S /USER /SERVICE installed QConvoy' }
Assert-NoService 'setup /S /USER /SERVICE'
Write-Output 'PASS: setup /S /USER /SERVICE exited 2 with its message and installed nothing'

$unpacked = Join-Path $work 'zip'
Expand-Archive -LiteralPath (Get-Item "dist\qconvoy-*-$env:TARGET-portable.zip").FullName -DestinationPath $unpacked
$text = & (Join-Path $unpacked 'qconvoy\qconvoy.exe') service install --generate-key 2>&1 | Out-String
if ($LASTEXITCODE -ne 1 -or $text -notlike "*is not under $env:ProgramFiles*") { throw "the portable qconvoy.exe service install exited $LASTEXITCODE`: $text" }
Assert-NoService 'the portable service install'
if (Test-Path $data) { throw "the portable service install wrote $data" }
Write-Output 'PASS: qconvoy.exe outside Program Files refused service install and registered nothing'

$long = (1..90 | ForEach-Object { "192.0.2.$_" }) -join ','
foreach ($case in @(
    @('/ALLOW=', 'needs an address or a prefix'),
    @('/ALLOW=""', 'needs an address or a prefix'),
    @('"/ALLOW="', 'needs an address or a prefix'),
    @('/ALLOW', 'needs an address or a prefix'),
    @('/ALLOW=192.0.2.1 /ALLOW=', 'needs an address or a prefix'),
    @('/ALLOW=192.0.2.1, 192.0.2.2', 'quote the /ALLOW= addresses'),
    @('/ALLOW="192.0.2.1\" --allow ::/0"', 'separated by commas'),
    @('/ALLOW=192.0.2.1\', 'separated by commas'),
    @("/ALLOW=$long", 'longer than 880 characters'),
    @('/LANDING="C:\mock\" /ALLOW=192.0.2.1', 'it hides /ALLOW='),
    @('/PORT="7713 --allow ::/0"', 'from 1 to 65535'),
    @('/LANDING="C:\mock\" --allow ::"', 'holds a quotation mark'),
    @('/KEYFILE="C:\mock.key\" --allow ::"', 'holds a quotation mark'),
    @('/KEYFILE="C:\Windows\"', 'is a folder'))) {
  $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', $case[0])
  if ($result.Code -ne 2 -or "$($result.Err)" -notlike "*QConvoy setup: *$($case[1])*") { throw "setup /SERVICE $($case[0]) exited $($result.Code): $($result.Err)" }
  if (Test-Path $dir) { throw "setup /SERVICE $($case[0]) installed QConvoy" }
  Assert-NoService "setup /SERVICE $($case[0])"
}
$result = Invoke-Setup @('/S', '/MACHINE', '/ALLOW=192.0.2.1')
if ($result.Code -ne 2 -or "$($result.Err)" -notlike '*/ALLOW= needs /SERVICE*' -or (Test-Path $dir)) { throw "setup /ALLOW= without /SERVICE exited $($result.Code): $($result.Err)" }
Write-Output 'PASS: an empty, unquoted, quoted-out or too long /ALLOW=, /LANDING= or /KEYFILE= exited 2 and installed nothing'

$port = 7713
$landing = Join-Path $work 'Landing Folder'
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/PORT=$port", "/LANDING=`"$landing`"")
if ($result.Code -ne 0) { throw "setup /S /MACHINE /SERVICE exited $($result.Code): $($result.Err)" }
$service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
if (-not $service -or $service.State -ne 'Running') {
  $log = Get-Content -LiteralPath (Join-Path $data 'qconvoy.log') -ErrorAction SilentlyContinue
  throw "the service is [$($service.State)] after setup /SERVICE, exit $($service.ExitCode)/$($service.ServiceSpecificExitCode): $($result.Err)`n$($log -join "`n")"
}
if ($service.StartName -ne 'NT SERVICE\QConvoyReceive') { throw "the service runs as $($service.StartName)" }
if ($service.StartMode -ne 'Auto') { throw "the service starts $($service.StartMode)" }
foreach ($file in @('qconvoy.toml', 'receive.key', 'sender.key')) {
  if (-not (Test-Path (Join-Path $data $file))) { throw "the service install wrote no $data\$file" }
}
$acl = Get-Acl -LiteralPath (Join-Path $data 'receive.key')
$who = @($acl.Access | ForEach-Object { "$($_.IdentityReference)" } | Sort-Object -Unique)
if (-not $acl.AreAccessRulesProtected -or ($who -join ',') -ne 'BUILTIN\Administrators,NT SERVICE\QConvoyReceive') { throw "receive.key grants [$($who -join ', ')], inherited $(-not $acl.AreAccessRulesProtected)" }
$rule = Get-Rule
if (-not $rule -or $rule.Direction -ne 'Inbound' -or $rule.Action -ne 'Allow') { throw 'no inbound allow rule QConvoyReceive' }
if (($rule | Get-NetFirewallServiceFilter).Service -ne 'QConvoyReceive') { throw 'the firewall rule is not scoped to the service' }
if (($rule | Get-NetFirewallPortFilter).LocalPort -ne "$port") { throw "the firewall rule allows port $(($rule | Get-NetFirewallPortFilter).LocalPort)" }
$text = & $qconvoy fingerprint --key-file (Join-Path $data 'receive.key') 2>&1 | Out-String
if ($LASTEXITCODE -ne 0 -or $text -like '*readable by other users*') { throw "qconvoy fingerprint on the service key exited $LASTEXITCODE`: $text" }
Write-Output "PASS: setup /S /MACHINE /SERVICE registered and started the service as NT SERVICE\QConvoyReceive, wrote its key readable by it and Administrators only, and a firewall rule for port $port"

$key = Join-Path $work 'sender.key'
Copy-Item -LiteralPath (Join-Path $data 'sender.key') -Destination $key
$file = Join-Path $work 'mock-report.txt'
Set-Content -LiteralPath $file -Value 'mock report'
$text = & $qconvoy send --peer "127.0.0.1:$port" --key-file $key --outbox (Join-Path $work 'outbox') $file 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) { throw "send over loopback exited $LASTEXITCODE`: $text" }
$landed = Join-Path $landing 'mock-report.txt'
if (-not (Test-Path $landed) -or (Get-Content -LiteralPath $landed -Raw).Trim() -ne 'mock report') { throw "no mock-report.txt landed in $landing" }
Write-Output 'PASS: a file sent over loopback with sender.key landed in the landing folder'

Stop-Service QConvoyReceive
$result = Invoke-Setup @('/S', '/MACHINE')
if ($result.Code -ne 0) { throw "setup /S /MACHINE over the service exited $($result.Code): $($result.Err)" }
if ((Get-Service QConvoyReceive).Status -ne 'Stopped') { throw 'setup over a stopped service started it' }
Start-Service QConvoyReceive
$result = Invoke-Setup @('/S', '/MACHINE')
if ($result.Code -ne 0) { throw "setup /S /MACHINE over the running service exited $($result.Code): $($result.Err)" }
$deadline = (Get-Date).AddSeconds(60)
while ((Get-Service QConvoyReceive).Status -ne 'Running') {
  if ((Get-Date) -gt $deadline) { throw 'setup over the running service did not start it again' }
  Start-Sleep -Milliseconds 500
}
Write-Output 'PASS: setup over the install kept a stopped service stopped and started a running one again'

$service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
$servicePid = $service.ProcessId
Stop-Service QConvoyReceive
$deadline = (Get-Date).AddSeconds(30)
while (Get-Process -Id $servicePid -ErrorAction SilentlyContinue) {
  if ((Get-Date) -gt $deadline) { throw "service process $servicePid still runs 30 s after Stop" }
  Start-Sleep -Milliseconds 250
}
$service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
if ($service.ExitCode -ne 0 -or $service.ServiceSpecificExitCode -ne 0) { throw "the service stopped with exit code $($service.ExitCode)/$($service.ServiceSpecificExitCode)" }
$log = Get-Content -LiteralPath (Join-Path $data 'qconvoy.log')
if (-not ($log | Select-String -SimpleMatch 'stop requested: SERVICE_CONTROL_STOP')) { throw "the log shows no stop request:`n$($log -join "`n")" }
if ($log[-1] -notlike '*stopped, exit code 0') { throw "the log ends [$($log[-1])]" }
Write-Output "PASS: Stop ended service process $servicePid with exit code 0 through the ordered shutdown"

$toml = Join-Path $data 'qconvoy.toml'
$kept = [IO.File]::ReadAllText($toml)
$wrong = $kept.Replace('[receive]', "[receive]`nalow = [`"192.0.2.1`"]")
[IO.File]::WriteAllText($toml, $wrong)
$lines = @(Get-Content -LiteralPath (Join-Path $data 'qconvoy.log')).Count
$since = Get-Date
sc.exe start QConvoyReceive | Out-Null
if ($LASTEXITCODE -ne 0) { throw "sc.exe start exited $LASTEXITCODE" }
# One stop for the start and one for each of the two restarts, 5 s apart.
$deadline = (Get-Date).AddSeconds(90)
while (@(Get-StopEvent $since).Count -lt 3) {
  if ((Get-Date) -gt $deadline) { throw "$(@(Get-StopEvent $since).Count) stops in the event log 90 s after a start with an unknown setting, expected 3" }
  Start-Sleep -Milliseconds 500
}
$service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
if ($service.State -ne 'Stopped' -or $service.ExitCode -ne 1610) { throw "with an unknown setting the service is [$($service.State)], exit code $($service.ExitCode)/$($service.ServiceSpecificExitCode)" }
$log = @(Get-Content -LiteralPath (Join-Path $data 'qconvoy.log') | Select-Object -Skip $lines)
if (-not ($log | Select-String -SimpleMatch 'unknown setting alow in [receive]')) { throw "the log does not name the unknown setting:`n$($log -join "`n")" }
if ([IO.File]::ReadAllText($toml) -cne $wrong) { throw "the service changed $toml" }
$stop = @(Get-StopEvent $since)[0]
if ($stop.Message -like '*cannot find*') { throw "event $($stop.Id) names a missing file: $($stop.Message)" }
[IO.File]::WriteAllText($toml, $kept)
Start-Service QConvoyReceive
if ((Get-Service QConvoyReceive).Status -ne 'Running') { throw 'the service does not run on the corrected qconvoy.toml' }
Write-Output "PASS: an unknown setting stopped the service after two restarts, qconvoy.log named it and the file is unchanged; event $($stop.Id): $($stop.Message)"

Stop-Service QConvoyReceive
[IO.File]::WriteAllText($toml, "$($kept.TrimEnd())`nmock`n")
$line = $kept.TrimEnd().Split("`n").Count + 1
$lines = @(Get-Content -LiteralPath (Join-Path $data 'qconvoy.log')).Count
sc.exe start QConvoyReceive | Out-Null
if ($LASTEXITCODE -ne 0) { throw "sc.exe start over a malformed qconvoy.toml exited $LASTEXITCODE" }
$deadline = (Get-Date).AddSeconds(60)
while (-not ($reason = Get-Content -LiteralPath (Join-Path $data 'qconvoy.log') | Select-Object -Skip $lines | Select-String -SimpleMatch "$toml is malformed (line ${line}: ")) {
  if ((Get-Date) -gt $deadline) { throw "60 s after a start with a malformed qconvoy.toml the log does not name line $line" }
  Start-Sleep -Milliseconds 500
}
(Get-Service QConvoyReceive).WaitForStatus('Stopped', [TimeSpan]::FromSeconds(60))
[IO.File]::WriteAllText($toml, $kept)
Start-Service QConvoyReceive
if ((Get-Service QConvoyReceive).Status -ne 'Running') { throw 'the service does not run after the malformed qconvoy.toml was corrected' }
Write-Output "PASS: a malformed qconvoy.toml stopped the service and qconvoy.log named it: $($reason[0])"

$keptKey = (& $qconvoy fingerprint --key-file (Join-Path $data 'receive.key') | Out-String).Trim()
Invoke-Uninstall
Assert-NoService 'the uninstaller'
foreach ($file in @('qconvoy.toml', 'receive.key')) {
  if (-not (Test-Path (Join-Path $data $file))) { throw "the uninstaller removed $data\$file" }
}
Write-Output 'PASS: the uninstaller removed the service and its firewall rule and kept the settings and key'

[IO.File]::WriteAllText($toml, $wrong)
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/PORT=$port", "/LANDING=`"$landing`"")
if ($result.Code -ne 6 -or "$($result.Err)" -notlike "*was not installed (exit 2): *$toml*unknown setting alow in ?receive?*") { throw "setup /SERVICE over a qconvoy.toml with an unknown setting exited $($result.Code): $($result.Err)" }
Assert-NoService 'a service install over an unknown setting'
Write-Output 'PASS: a service install over a kept qconvoy.toml with an unknown setting exited 6, named the file and registered nothing'

[IO.File]::WriteAllText($toml, $kept.Replace('[receive]', "[receive]`nallow = [`"192.0.2.1`"]"))
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/PORT=$port", "/LANDING=`"$landing`"")
if ($result.Code -ne 0) { throw "setup /S /MACHINE /SERVICE over the kept key exited $($result.Code): $($result.Err)" }
foreach ($file in @('receive.key', 'sender.key')) {
  $fingerprint = (& $qconvoy fingerprint --key-file (Join-Path $data $file) | Out-String).Trim()
  if ($fingerprint -ne $keptKey) { throw "after the reinstall $file has fingerprint $fingerprint, the kept key $keptKey" }
}
if ([IO.File]::ReadAllText($toml) -notlike '*allow = ?"192.0.2.1"?*') { throw "the reinstall dropped the allow list from $toml" }
Write-Output 'PASS: a reinstall with /SERVICE kept the existing key, which sender.key still matches, and the allow list'

& $qconvoy service remove | Out-Null
$text = & $qconvoy service install --new-key --port $port --landing $landing 2>&1 | Out-String
$replaced = "replaced the key in $data\receive.key, fingerprint $keptKey; senders need the new key in $data\sender.key"
if ($LASTEXITCODE -ne 0 -or $text -notlike "*$replaced*" -or $text -notlike "*kept the existing allow list in $toml*") { throw "service install --new-key over the kept key exited $LASTEXITCODE`: $text" }
$newKey = (& $qconvoy fingerprint --key-file (Join-Path $data 'receive.key') | Out-String).Trim()
$exported = (& $qconvoy fingerprint --key-file (Join-Path $data 'sender.key') | Out-String).Trim()
if ($newKey -eq $keptKey -or $exported -ne $newKey) { throw "after --new-key receive.key has $newKey and sender.key $exported; the old key was $keptKey" }
Invoke-Uninstall
Assert-NoService 'the uninstaller after --new-key'
Write-Output 'PASS: service install --new-key replaced the kept key, named its fingerprint, and sender.key matches the new key'

$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/KEYFILE=$(Join-Path $work 'missing.key')")
if ($result.Code -ne 2 -or "$($result.Err)" -notlike '*does not exist*') { throw "setup /SERVICE with a missing key file exited $($result.Code): $($result.Err)" }
$mockKey = Join-Path $work 'mock.key'
$result = Invoke-Setup @('/S', '/MACHINE')
if ($result.Code -ne 0) { throw "setup /S /MACHINE exited $($result.Code)" }
& $qconvoy keygen $mockKey | Out-Null
$fingerprint = (& $qconvoy fingerprint --key-file $mockKey | Out-String).Trim()
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/KEYFILE=$mockKey")
if ($result.Code -ne 0) { throw "setup /S /MACHINE /SERVICE /KEYFILE= exited $($result.Code): $($result.Err)" }
foreach ($file in @('receive.key', 'sender.key')) {
  $installedKey = (& $qconvoy fingerprint --key-file (Join-Path $data $file) | Out-String).Trim()
  if ($installedKey -ne $fingerprint) { throw "$file has fingerprint $installedKey, the imported key $fingerprint" }
}
if ((Get-Service QConvoyReceive).Status -ne 'Running') { throw 'the service with an imported key is not running' }
Invoke-Uninstall
Assert-NoService 'the uninstaller after /KEYFILE='
Remove-Item -Recurse -Force -LiteralPath $data
Write-Output 'PASS: /KEYFILE= over the kept key replaced receive.key and sender.key with that key, and a missing key file exited 2'

$blocked = Join-Path $work 'not-a-folder'
Set-Content -LiteralPath $blocked -Value 'mock'
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/LANDING=$blocked")
if ($result.Code -ne 6 -or "$($result.Err)" -notlike '*was not installed (exit 1): qconvoy: service install: *') { throw "setup /SERVICE with a file as the landing folder exited $($result.Code): $($result.Err)" }
Assert-NoService 'a failed service install'
Write-Output 'PASS: a failed service install exited 6 with the message qconvoy service install wrote'

Remove-Item -Recurse -Force -LiteralPath $data -ErrorAction SilentlyContinue
foreach ($bad in @('192.0.2.0/33', 'mock.example.test', '192.0.2.1,mock', ',')) {
  $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/ALLOW=$bad")
  if ($result.Code -ne 6 -or "$($result.Err)" -notlike '*was not installed (exit 2): qconvoy: *') { throw "setup /ALLOW=$bad exited $($result.Code): $($result.Err)" }
  Assert-NoService "setup /ALLOW=$bad"
}
# Prefixes hold the / that starts a switch, and a whole switch can be quoted, though not after an
# unquoted /PORT=: NSIS reads the quotation mark into the port.
$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7727', '/ALLOW=192.0.2.0/24,2001:db8::/32', '"/ALLOW=198.51.100.7, 203.0.113.0/28"')
if ($result.Code -ne 0) { throw "setup /SERVICE /ALLOW= exited $($result.Code): $($result.Err)" }
$text = [IO.File]::ReadAllText((Join-Path $data 'qconvoy.toml'))
if (-not $text.Contains('allow = ["192.0.2.0/24", "2001:db8::/32", "198.51.100.7", "203.0.113.0/28"]') -or -not $text.Contains(':7727')) { throw "setup /ALLOW= wrote`n$text" }
Invoke-Uninstall
Assert-NoService 'the uninstaller after /ALLOW='
Write-Output 'PASS: /ALLOW= set the allow list of a new service, and an address qconvoy refuses exited 6 with no service'

Remove-Item -Recurse -Force -LiteralPath $data -ErrorAction SilentlyContinue
$busy = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Any, 7714)
$busy.Start()
$since = Get-Date
try { $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7714') } finally { $busy.Stop() }
if ($result.Code -ne 6 -or "$($result.Err)" -notlike '*installed but not running (exit 1): *receive service is not running: *bind 0.0.0.0:7714*' -or $result.Err -notmatch 'exit code 1\b') { throw "setup /SERVICE with its port in use exited $($result.Code): $($result.Err)" }
if (-not (Get-Service QConvoyReceive -ErrorAction SilentlyContinue)) { throw 'setup /SERVICE with its port in use left no service' }
$deadline = (Get-Date).AddSeconds(30)
while (-not ($stop = @(Get-StopEvent $since)[0])) {
  if ((Get-Date) -gt $deadline) { throw 'no service stop in the event log 30 s after a start with the port in use' }
  Start-Sleep -Milliseconds 500
}
if ($stop.Message -like '*function*') { throw "event $($stop.Id) names a wrong cause: $($stop.Message)" }
& $qconvoy service remove | Out-Null
Assert-NoService 'service remove after the port in use'
Invoke-Uninstall
Remove-Item -Recurse -Force -LiteralPath $data, $work -ErrorAction SilentlyContinue
Write-Output "PASS: --start with the port in use exited 6 with the service state and the bind error, and the service stayed registered; event $($stop.Id): $($stop.Message)"
