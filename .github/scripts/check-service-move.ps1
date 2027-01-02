# Checks on the $env:TARGET setup from dist\ that setup into another folder takes the receive service
# along: every setting, its keys, firewall rule, registration, start type and state stay, apart from
# the folder of qconvoy.exe and what a switch or the page changes. Also:
# - with a qconvoy.toml, an address or a service command that refuses, setup exits 6 and everything
#   stays in the old folder;
# - setup that ends early during the change, or before or after the old uninstaller, is finished by the
#   next one without /D=, and setup into the old folder names the folder of the service;
# - an old uninstaller that refuses: setup exits 4 and names the folder that is left;
# - an unfinished installation without a key, also with a qconvoy.toml that is too large, and
#   the service of a third folder, which setup names;
# - release 0.1.0 as the install that moves. Downloads it.
# The cases move one install between two folders. All run, and the script fails when one did.
# Run with pwsh as an administrator from the repository root, on a desktop, with no QConvoy
# installed.
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'service-helpers.ps1')
. (Join-Path $PSScriptRoot 'setup-pages.ps1')
. (Join-Path $PSScriptRoot 'progress-bar.ps1')
Add-Type -Path (Join-Path $PSScriptRoot 'command-lock.cs')
$work = Join-Path $env:RUNNER_TEMP 'service-move-run'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null
$err = Join-Path $work 'setup.err'
$toml = Join-Path $data 'qconvoy.toml'
# In the settings folder, where the service's account reads and writes.
$landing = Join-Path $data 'Mock Folder'
$own = Join-Path $data 'Mock Own'
$ownKey = Join-Path $own 'mock.key'
$first = $dir
$second = Join-Path $env:ProgramFiles 'QConvoy Moved'
$entry = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy'
$port = 7770
$script:sent = 0
$script:failed = @()
if (Test-Path $data) { throw "$data is there before the checks" }

# Every setting that qconvoy.toml has. $Receive is what stands for [receive] and its first two
# values, which qconvoy reads in more than one form.
function Get-Settings([string] $Receive) {
  @("# mock comment", $Receive, "staging_dir = '$landing.staging'", "key_file = '$ownKey'", 'allow = ["127.0.0.1"]', 'max_file_size = 1048576', 'sessions = 3', '',
    '[log]', "file = '$own\mock.log'", 'debug = true', '') -join "`n"
}
$plain = Get-Settings "[receive]`naddress = `"127.0.0.1:$port`"`nlanding_dir = '$landing'"

# The folder of the installed qconvoy.exe.
function Use-Folder([string] $Folder) {
  $script:dir = $Folder
  $script:qconvoy = Join-Path $Folder 'qconvoy.exe'
}
function Get-Other { if ($dir -eq $first) { $second } else { $first } }

function Invoke-Quiet([string[]] $Arguments) {
  $result = Invoke-Setup (@('/S', '/MACHINE') + $Arguments)
  Write-Host "setup $Arguments exited $($result.Code): $($result.Err)"
  if ($result.Code -ne 0 -or $result.Err) { throw "setup $Arguments exited $($result.Code): $($result.Err)" }
}

# Makes the service's own key. Assert-Receives sends with sender.key.
function New-OwnKey {
  New-Item -ItemType Directory -Path $own | Out-Null
  Invoke-QConvoy 0 @('keygen', $ownKey) | Out-Null
  icacls.exe $ownKey /grant 'NT SERVICE\QConvoyReceive:R' | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
  [IO.File]::WriteAllText((Join-Path $data 'sender.key'), [IO.File]::ReadAllText($ownKey))
}

# Leaves one install, the service with the settings $Text and its own key, and $State.
function Set-Service-Up([string] $Text, [string] $State) {
  if (-not (Test-Path -LiteralPath $qconvoy)) { Invoke-Quiet @("/D=$dir") }
  & $qconvoy service remove 2>&1 | Out-Null
  if (Get-Service QConvoyReceive -ErrorAction SilentlyContinue) {
    # Left by a case that failed.
    Stop-Service QConvoyReceive -ErrorAction SilentlyContinue
    sc.exe delete QConvoyReceive | Out-Null
    Get-Rule | Remove-NetFirewallRule
  }
  foreach ($path in @($data, $other, (Get-Other))) { if (Test-Path -LiteralPath $path) { Remove-Item -Recurse -Force -LiteralPath $path } }
  Invoke-QConvoy 0 @('service', 'install', '--generate-key', '--port', "$port", '--landing', $landing) | Out-Null
  New-OwnKey
  [IO.File]::WriteAllText($toml, $Text)
  # A limit that an administrator set on the rule.
  Get-Rule | Set-NetFirewallRule -RemoteAddress '192.0.2.0/24', '127.0.0.1'
  if ($State -eq 'Running') { Start-Service QConvoyReceive } else { sc.exe config QConvoyReceive start= demand | Out-Null }
}
$other = Join-Path $env:ProgramFiles 'QConvoy Mock Other'

# The service and everything that it uses, with <folder> for the folder of its qconvoy.exe.
function Get-Service-State {
  $service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
  if (-not $service) { return 'no service' }
  $rule = Get-Rule
  $folder = Split-Path -Parent ($service.PathName -split '"')[1]
  $text = (@($service.DisplayName, $service.StartMode, $service.State, $service.StartName, (Get-Installed)) + (sc.exe sdshow QConvoyReceive) + (sc.exe qsidtype QConvoyReceive) +
    "rule $($rule.Enabled) $($rule.Direction) $($rule.Action) $($rule.Profile) $(($rule | Get-NetFirewallApplicationFilter).Program) $(($rule | Get-NetFirewallServiceFilter).Service) $(($rule | Get-NetFirewallAddressFilter).RemoteAddress -join ',')" +
    "key $((Get-FileHash -LiteralPath $ownKey -ErrorAction SilentlyContinue).Hash)" + "landing $(Get-Permissions $landing)" + [IO.File]::ReadAllText($toml)) -join "`n"
  # Windows sets the AI flag or not by how it applied the permissions.
  $text.Replace("$folder\", '<folder>\').Replace('D:PAI', 'D:P')
}

# The install and its service must be in $Folder alone, the service as $Before says.
function Assert-Moved([string] $Folder, [string] $Before, [string] $When) {
  $now = Get-Service-State
  if ($now -cne $Before) { throw "$When changed the service from`n$Before`nto`n$now" }
  $command = (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").PathName
  if (-not $command.StartsWith("`"$Folder\qconvoy.exe`" ")) { throw "$When left the service running $command" }
  $location = (Get-ItemProperty $entry).InstallLocation
  if ($location -ne $Folder) { throw "$When registered $location" }
  foreach ($path in @((Join-Path $data 'service-change'), $(if ($Folder -eq $first) { $second } else { $first }))) {
    if (Test-Path -LiteralPath $path) { throw "$When left $path" }
  }
}

function Invoke-Check([string] $What, [scriptblock] $Check) {
  Write-Host "== $What"
  $clock = [Diagnostics.Stopwatch]::StartNew()
  try {
    & $Check
    Write-Output "PASS: $What ($([int] $clock.Elapsed.TotalSeconds) s)"
  } catch {
    $script:failed += $What
    Write-Output "FAIL: $What`: $_"
  }
  $location = (Get-ItemProperty $entry -ErrorAction SilentlyContinue).InstallLocation
  if ($location) { Use-Folder $location }
}

Invoke-Quiet @()

foreach ($case in @(
    @{ What = 'a running service'; State = 'Running'; Text = $plain; Switches = @() },
    @{ What = 'a stopped service, with /SERVICE and dotted keys'; State = 'Stopped'; Switches = @('/SERVICE')
      Text = (Get-Settings "receive.address = `"127.0.0.1:$port`"`nreceive.landing_dir = '$landing'") -replace '(?m)^(staging_dir|key_file|allow|max_file_size|sessions) ', 'receive.$1 ' },
    @{ What = 'a running service, with /SERVICE, escapes and comments'; State = 'Running'; Switches = @('/SERVICE')
      Text = Get-Settings "[ receive ] # mock`n`"address`" = `"127.0.0.1:77\u0037\u0030`" # mock`nlanding_dir = '''`n$landing'''" })) {
  Invoke-Check "setup into another folder kept every setting of $($case.What)" {
    Set-Service-Up $case.Text $case.State
    if ($case.State -eq 'Running') { Assert-Receives $port $landing }
    $before = Get-Service-State
    $to = Get-Other
    Invoke-Quiet ($case.Switches + "/D=$to")
    Use-Folder $to
    Assert-Moved $to $before 'setup'
    # Then over the install: setup passes no value on that it does not read.
    Invoke-Quiet ($case.Switches + "/D=$to")
    Assert-Moved $to $before 'setup over the install'
    if ($case.State -eq 'Running') { Assert-Receives $port $landing }
  }
}

Invoke-Check 'setup /PORT= into another folder changed the port and kept the other settings' {
  Set-Service-Up $plain 'Running'
  # A change writes the file in qconvoy's own form.
  Invoke-QConvoy 0 @('service', 'install', '--port', '7771') | Out-Null
  $before = Get-Service-State
  $to = Get-Other
  Invoke-Quiet @('/SERVICE', '/PORT=7772', "/D=$to")
  Use-Folder $to
  # The file's hash is in the state too.
  $drop = { param($Text) ($Text -split "`n" | Where-Object { $_ -notmatch '^qconvoy\.toml ' }) -join "`n" }
  $now = & $drop (Get-Service-State)
  if ($now -cne (& $drop $before).Replace('7771', '7772')) { throw "setup /PORT=7772 changed the service from`n$before`nto`n$now" }
  Assert-Moved $to (Get-Service-State) 'setup /PORT='
  Assert-Receives 7772 $landing
}

Invoke-Check 'setup /PORT= into another folder left a stopped service stopped and said so' {
  Set-Service-Up $plain 'Stopped'
  $to = Get-Other
  $result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7773', "/D=$to")
  if ($result.Code -ne 0 -or "$($result.Err)".Trim() -cne 'QConvoy setup: the receive service was changed and is still stopped. Start it with: sc.exe start QConvoyReceive') { throw "setup /PORT= exited $($result.Code): $($result.Err)" }
  Use-Folder $to
  if ((Get-Service QConvoyReceive).Status -ne 'Stopped') { throw 'setup /PORT= started the stopped service' }
  Assert-Moved $to (Get-Service-State) 'setup /PORT='
  sc.exe start QConvoyReceive | Out-Null
  (Get-Service QConvoyReceive).WaitForStatus('Running', [TimeSpan]::FromSeconds(60))
  Assert-Receives 7773 $landing
}

# Runs setup, which must exit 6 with $Told and leave the install and the service where they are.
function Assert-Stays([string[]] $Switches, [string] $Told) {
  $before = Get-Service-State
  $to = Get-Other
  $result = Invoke-Setup (@('/S', '/MACHINE') + $Switches + "/D=$to")
  $text = "$($result.Err)"
  Write-Host "setup $Switches exited $($result.Code): $text"
  if ($result.Code -ne 6 -or -not $text.Contains($Told) -or -not $text.Contains("QConvoy stays in $dir")) { throw "setup $Switches exited $($result.Code), expected 6 with [$Told]: $text" }
  Assert-Moved $dir $before "setup $Switches"
  if ((Get-Service QConvoyReceive).Status -eq 'Running') { Assert-Receives $port $landing }
}

Invoke-Check 'with a qconvoy.toml that qconvoy refuses, setup into another folder exited 6 and changed nothing' {
  Set-Service-Up $plain.Replace('[receive]', "[receive]`nmock_setting = 1") 'Stopped'
  Assert-Stays @() 'mock_setting'
  Assert-Stays @('/SERVICE', "/PORT=$port", "/LANDING=`"$landing`"") 'mock_setting'
}

Invoke-Check 'when service install refused, setup into another folder exited 6 and the running service stayed' {
  Set-Service-Up $plain 'Running'
  Assert-Stays @('/SERVICE', '/ALLOW=mock-address') 'mock-address'
  $held = [CommandLock]::new()
  try { Assert-Stays @() 'another qconvoy service command is running' } finally { $held.Dispose() }
}

# Starts setup into the other folder and ends it once $Until returns true.
function Invoke-Ended([scriptblock] $Until) {
  $to = Get-Other
  $process = Start-Process -FilePath $setup -ArgumentList '/S', '/MACHINE', "/D=$to" -RedirectStandardError $err -PassThru
  $null = $process.Handle
  while (-not (& $Until)) {
    if ($process.HasExited) { throw "setup /D=$to exited $($process.ExitCode) before it could be ended: $(Get-Content -LiteralPath $err -Raw)" }
    Start-Sleep -Milliseconds 5
  }
  $process.Kill()
  Get-Process qconvoy -ErrorAction SilentlyContinue | Where-Object { $_.Id -ne (Get-ServicePid) } | Stop-Process -Force -ErrorAction SilentlyContinue
  $process.WaitForExit()
  Write-Host "after setup was ended the service is`n$((Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'" | Select-Object PathName, State | Out-String).Trim())"
  $to
}

# Ends setup into the other folder after the service moved and before the old uninstaller runs: while
# uninstall.exe is replaced, Windows starts a wait in its place.
function Invoke-EndedBeforeUninstall {
  $options = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\uninstall.exe'
  New-Item -Path $options -Force | Out-Null
  Set-ItemProperty $options -Name Debugger -Value "`"$env:SystemRoot\System32\cmd.exe`" /d /c ping.exe -n 600 127.0.0.1 & rem"
  try {
    Invoke-Ended { Get-Process PING -ErrorAction SilentlyContinue }
  } finally {
    Remove-Item -LiteralPath $options
    Stop-Process -Name PING -Force -ErrorAction SilentlyContinue
  }
}

# Fails unless the service, in its state $Before, runs from $To while the entry names $From.
function Assert-Between([string] $From, [string] $To, [string] $Before, [string] $When) {
  $now = Get-Service-State
  if ($now -cne $Before) { throw "$When changed the service from`n$Before`nto`n$now" }
  $command = (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").PathName
  $location = (Get-ItemProperty $entry).InstallLocation
  if (-not $command.StartsWith("`"$To\qconvoy.exe`" ") -or $location -ne $From) { throw "$When left the service running $command and registered $location" }
}

foreach ($again in $false, $true) {
  $what = if ($again) { 'after setup into the old folder, which named the folder of the service' } else { 'without /D=' }
  Invoke-Check "a move that ended before the old uninstaller was finished by the next setup $what" {
    Set-Service-Up $plain 'Running'
    $before = Get-Service-State
    $from = $dir
    $to = Invoke-EndedBeforeUninstall
    if ((Get-Service QConvoyReceive).Status -ne 'Running') { Start-Service QConvoyReceive }
    Assert-Between $from $to $before 'setup that ended early'
    if ($again) {
      $result = Invoke-Setup @('/S', '/MACHINE', "/D=$from")
      Write-Host "setup exited $($result.Code): $($result.Err)"
      if ($result.Code -ne 0 -or -not "$($result.Err)".Contains("the receive service runs from $to, and this setup did not update it") -or -not "$($result.Err)".Contains("/D=$to")) { throw "setup into the old folder exited $($result.Code): $($result.Err)" }
      Assert-Between $from $to $before 'setup into the old folder'
    }
    Invoke-Quiet @()
    Use-Folder $to
    Assert-Moved $to $before 'the next setup'
    Assert-Receives $port $landing
  }
}

Invoke-Check 'setup that ended early after the old uninstaller left the service complete, and the next setup finished the move' {
  Set-Service-Up $plain 'Running'
  $before = Get-Service-State
  $old = Join-Path $dir 'uninstall.exe'
  $script:uninstall = $null
  $to = Invoke-Ended {
    if (-not $script:uninstall) { $script:uninstall = Get-Process uninstall -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $old } }
    $script:uninstall -and $script:uninstall.HasExited
  }
  $now = Get-Service-State
  if ($now -cne $before) { throw "setup that ended early changed the service from`n$before`nto`n$now" }
  # Without /MACHINE too: the Installed apps entry is gone.
  $result = Invoke-Setup @('/S')
  if ($result.Code -ne 0 -or $result.Err) { throw "the next setup exited $($result.Code): $($result.Err)" }
  Use-Folder $to
  # The ended setup had no time to delete the old uninstaller.
  $from = Get-Other
  if (Test-Path -LiteralPath $from) { Remove-Item -Recurse -Force -LiteralPath $from }
  Assert-Moved $to $before 'the next setup'
  Assert-Receives $port $landing
}

Invoke-Check 'setup that ended early during the change of the service was finished by the next one' {
  Set-Service-Up $plain 'Running'
  $before = Get-Service-State
  $to = Invoke-Ended { Test-Path -LiteralPath (Join-Path $data 'service-change\qconvoy.toml') }
  Invoke-Quiet @()
  # The service can have been in either folder; the install must be in the same one.
  $location = (Get-ItemProperty $entry).InstallLocation
  $command = (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").PathName
  if (-not $command.StartsWith("`"$location\qconvoy.exe`" ")) { throw "the next setup registered $location and left the service running $command" }
  Invoke-Quiet @("/D=$to")
  Use-Folder $to
  if ((Get-Service QConvoyReceive).Status -ne 'Running') { Start-Service QConvoyReceive }
  Assert-Moved $to $before 'the next setup'
  Assert-Receives $port $landing
}

Invoke-Check 'when the old uninstaller refused, the install and its service were in the new folder and setup exited 4 and named the old one' {
  Set-Service-Up $plain 'Running'
  $before = Get-Service-State
  $from = $dir
  $to = Get-Other
  $result = Invoke-MoveHeld $to
  Write-Host "setup exited $($result.Code): $($result.Err)"
  if ($result.Code -ne 4 -or -not "$($result.Err)".Contains("the old install in $from was not removed completely (exit 8)")) { throw "setup exited $($result.Code): $($result.Err)" }
  $path = [Environment]::GetEnvironmentVariable('Path', 'Machine') -split ';'
  if ($path -contains $from -or $path -notcontains $to) { throw "the system Path is $($path -join ';')" }
  Use-Folder $to
  Remove-Item -Recurse -Force -LiteralPath $from
  Assert-Moved $to $before 'setup over an uninstaller that refuses'
  Assert-Receives $port $landing
}

# An installation that was cut short before its key was written.
function Clear-Key {
  Set-Service-Up $plain.Replace($ownKey, (Join-Path $data 'receive.key')) 'Running'
  Stop-Service QConvoyReceive
  New-Record @{ 'new-install' = "`n" } (Join-Path $work 'cut')
  Set-Unfinished
  Get-Rule | Remove-NetFirewallRule
  Remove-Item -LiteralPath (Join-Path $data 'receive.key'), (Join-Path $data 'sender.key')
}

Invoke-Check 'setup into another folder removed an unfinished service without a key and named the command that installs it; with /SERVICE it finished it' {
  Clear-Key
  $to = Get-Other
  $result = Invoke-Setup @('/S', '/MACHINE', "/D=$to")
  Write-Host "setup exited $($result.Code): $($result.Err)"
  Use-Folder $to
  $told = "`"$qconvoy`" service install --port $port --landing `"$landing`" --generate-key --start"
  if ($result.Code -ne 0 -or -not "$($result.Err)".Contains($told)) { throw "setup exited $($result.Code), expected 0 with [$told]: $($result.Err)" }
  Assert-NoService 'setup over an unfinished service'

  Clear-Key
  $to = Get-Other
  Invoke-Quiet @('/SERVICE', "/D=$to")
  Use-Folder $to
  if ((Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").DisplayName -ne 'QConvoy Receive') { throw 'setup /SERVICE left an unfinished service' }
  Assert-Receives $port $landing
}

Invoke-Check 'setup read no value from a qconvoy.toml that is too large, has a very long line or a port in a comment' {
  # Over 1 MiB, over 2000 lines, a comment that FileRead reads in two parts, the second one in the
  # form of a setting, and a file whose only port is in a comment.
  foreach ($more in (('#' * 1100000) + "`n"), ("`n" * 2500), ("`n[receive]`n" + ('#' * 1023) + "address = `"0.0.0.0:99`"`n"), "[receive]`naddress = `"0.0.0.0`" # :99`"`n") {
    Clear-Key
    if ($more.StartsWith('[')) { [IO.File]::WriteAllText($toml, $more) } else { [IO.File]::AppendAllText($toml, $more) }
    $to = Get-Other
    $result = Invoke-Setup @('/S', '/MACHINE', "/D=$to")
    Write-Host "setup exited $($result.Code): $($result.Err)"
    Use-Folder $to
    if ($result.Code -ne 0 -or -not "$($result.Err)".Contains("`"$qconvoy`" service install --generate-key --start")) { throw "setup exited $($result.Code): $($result.Err)" }
    Assert-NoService 'setup over an unfinished service'
  }
}

Invoke-Check "setup into another folder left the service of a third folder's qconvoy.exe alone and named that folder; setup into it took the service along" {
  Set-Service-Up $plain 'Stopped'
  New-Item -ItemType Directory -Path $other | Out-Null
  Copy-Item -LiteralPath $qconvoy -Destination $other
  $service = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
  $command = $service.PathName.Replace("$dir\", "$other\")
  if ((Invoke-CimMethod -InputObject $service -MethodName Change -Arguments @{ PathName = $command }).ReturnValue -ne 0) { throw "the service's command did not change" }
  Get-Rule | Set-NetFirewallRule -Program (Join-Path $other 'qconvoy.exe')
  $before = Get-Service-State
  $to = Get-Other
  $result = Invoke-Setup @('/S', '/MACHINE', "/D=$to")
  Write-Host "setup exited $($result.Code): $($result.Err)"
  if ($result.Code -ne 0 -or -not "$($result.Err)".Contains("the receive service runs from $other, and this setup did not update it")) { throw "setup exited $($result.Code): $($result.Err)" }
  Use-Folder $to
  $now = Get-Service-State
  if ($now -cne $before -or (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").PathName -cne $command) { throw "setup changed the service from`n$before`nto`n$now" }
  Invoke-Quiet @("/D=$other")
  Use-Folder $other
  Assert-Moved $other $before 'setup into the third folder'
  # The next case starts from one of the two folders.
  Invoke-Quiet @("/D=$first")
  Use-Folder $first
  Assert-Moved $first $before 'setup back into the first folder'
}

# The page shows no value that setup does not read, and a field left as it is keeps the value.
Invoke-Check 'the pages of setup into another folder showed an unread port and landing folder blank and kept them' {
  Set-Service-Up (Get-Settings "[receive]`naddress = `"127.0.0.1:77\u0037\u0030`"`nlanding_dir = '''`n$landing'''") 'Running'
  $before = Get-Service-State
  $to = Get-Other
  $process = Start-Process -FilePath $setup -ArgumentList '/MACHINE', '/ELEVATED', "/D=$to" -PassThru
  $null = $process.Handle
  try {
    $hwnd = Wait-Setup ([IntPtr]::Zero)
    $page = ''
    $seen = $false
    $full = $false
    while ($true) {
      $page = Wait-Page $hwnd $page
      if (Test-ProgressFull $hwnd) { $full = $true }
      $box = [SetupPages]::Find($hwnd)
      if ($box -ne [IntPtr]::Zero) { throw "setup's pages showed the box [$([SetupPages]::AllTexts($box))]" }
      if ($page.Contains('&Landing folder:')) {
        $seen = $true
        # The port, the landing folder and the key file.
        $fields = [SetupPages]::Fields($hwnd)
        if ($fields -cne '|||') { throw "the service page shows [$fields]" }
      }
      # The last page would start QConvoy Send: clears that box, then Finish.
      if ($page.Contains('has been installed')) { $null = [SetupPages]::Next($hwnd, '&Run QConvoy Send'); break }
      [SetupPages]::Command($hwnd, 1)
    }
    if (-not $process.WaitForExit(120000)) { throw 'setup did not end after Finish' }
  } finally {
    if (-not $process.HasExited) { $process.Kill() }
  }
  if (-not $seen) { throw 'setup showed no service page' }
  if (-not $full) { throw 'setup showed no progress bar' }
  Use-Folder $to
  Assert-Moved $to $before "setup's pages"
  Assert-Receives $port $landing
}

& $qconvoy service remove 2>&1 | Out-Null
Invoke-Uninstall
Remove-Item -Recurse -Force -LiteralPath $data
$newSetup = $setup
$oldSetup = Get-OldSetup
Use-Folder $first

# Installs the service of the old release with settings that it knows.
function Install-Old {
  if (Test-Path -LiteralPath (Join-Path $dir 'uninstall.exe')) { Invoke-Uninstall }
  foreach ($path in @($data, $second)) { if (Test-Path -LiteralPath $path) { Remove-Item -Recurse -Force -LiteralPath $path } }
  $script:setup = $oldSetup
  try { Invoke-Quiet @('/SERVICE', "/PORT=$port", "/LANDING=`"$landing`"", "/D=$first") } finally { $script:setup = $newSetup }
  Use-Folder $first
  $shown = (& $qconvoy --version | Out-String).Trim()
  if ($shown -ne "qconvoy $old") { throw "setup $old installed $shown" }
  New-OwnKey
  [IO.File]::WriteAllText($toml, $plain.Replace("allow = [`"127.0.0.1`"]`n", ''))
  Restart-Service QConvoyReceive
  Assert-Receives $port $landing
  Get-Service-State
}

Invoke-Check "setup into another folder kept every setting of the service of $old" {
  $before = Install-Old
  Invoke-Quiet @("/D=$second")
  Use-Folder $second
  Assert-Moved $second $before "setup over $old"
  Assert-Receives $port $landing
}

Invoke-Check "when the uninstaller of $old refused, its service was in the new folder with every setting" {
  $before = Install-Old
  $result = Invoke-MoveHeld $second
  Write-Host "setup exited $($result.Code): $($result.Err)"
  if ($result.Code -ne 4 -or -not "$($result.Err)".Contains("the old install in $first was not removed completely (exit 8)")) { throw "setup over an uninstaller of $old that refuses exited $($result.Code): $($result.Err)" }
  Use-Folder $second
  Remove-Item -Recurse -Force -LiteralPath $first
  Assert-Moved $second $before "setup over an uninstaller of $old that refuses"
  Assert-Receives $port $landing
}

if (Test-Path -LiteralPath (Join-Path $dir 'uninstall.exe')) { Invoke-Uninstall }
Assert-NoService 'the uninstaller'
Remove-Item -Recurse -Force -LiteralPath $data, $work
if ($script:failed) { throw "$($script:failed.Count) checks failed: $($script:failed -join '; ')" }
