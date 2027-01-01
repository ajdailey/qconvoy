# Checks on the $env:TARGET setup from dist\ that a setup or an uninstall that refuses, or that the
# user cancels, leaves the receive service as it was: its settings, keys, firewall rule, start type
# and state. A running service then lands a file. The cases:
# - exit 7 and 8, and Cancel in both message boxes, for setup and the uninstaller, each with a
#   running and a stopped service;
# - a folder setup does not take, silent and on its page, and a command line too long for the
#   uninstaller;
# - a service that does not start again, which setup reports;
# - Abort in the box for a file setup cannot write, with a complete and an incomplete qconvoy.exe;
# - an install in another folder whose uninstaller refuses, and one it cannot run;
# - a service that "qconvoy service remove" cannot remove;
# - a current-user install beside the service.
# Run with pwsh as an administrator from the repository root, on a desktop, with no QConvoy
# installed.
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'service-helpers.ps1')
. (Join-Path $PSScriptRoot 'setup-pages.ps1')
$work = Join-Path $env:RUNNER_TEMP 'service-refused-run'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null
$err = Join-Path $work 'setup.err'
$toml = Join-Path $data 'qconvoy.toml'
$port = 7750
$landing = Join-Path $work 'Landing Folder'
$script:sent = 0
$uninstaller = Join-Path $dir 'uninstall.exe'

# Everything a refused run must leave: Get-Installed, the rule's program and service, the installed
# files and the state.
function Get-All {
  $rule = Get-Rule
  $files = Get-ChildItem -LiteralPath $dir -Recurse -Force | ForEach-Object { "$($_.FullName) $($_.Length) $($_.LastWriteTimeUtc.Ticks)" }
  (@(Get-Installed) + "rule $($rule.Enabled) $($rule.Direction) $($rule.Action) $(($rule | Get-NetFirewallApplicationFilter).Program) $(($rule | Get-NetFirewallServiceFilter).Service)" +
    @($files) + "key $(Get-Fingerprint 'receive.key') $(Get-Fingerprint 'sender.key')" + "state $((Get-Service QConvoyReceive).Status)") -join "`n"
}

function Assert-All([string] $Before, [string] $When) {
  $now = Get-All
  if ($now -cne $Before) { throw "$When changed`n$Before`nto`n$now" }
  if ((Get-Service QConvoyReceive).Status -eq 'Running') { Assert-Receives $port $landing }
}

# Runs $File silently with $Arguments; returns its exit code and standard error.
function Invoke-Silent([string] $File, [string[]] $Arguments) {
  $process = Start-Process -FilePath $File -ArgumentList $Arguments -RedirectStandardError $err -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) { throw "$File $Arguments did not exit within 300 s" }
  [pscustomobject]@{ Code = $process.ExitCode; Err = "$(Get-Content -LiteralPath $err -Raw)".Trim() }
}

# The message box beside the window $Hwnd whose text holds $Text, within 120 s. Until it shows,
# presses Next on each page, and Retry in another box.
function Wait-Box([IntPtr] $Hwnd, [string] $Text) {
  $deadline = (Get-Date).AddSeconds(120)
  $last = $pressed = ''
  $since = Get-Date
  while ($true) {
    if ((Get-Date) -gt $deadline) { throw "no box with [$Text] within 120 s; windows:`n$([SetupPages]::Windows())" }
    Start-Sleep -Milliseconds 200
    $box = [SetupPages]::Find($Hwnd)
    if ($box -ne [IntPtr]::Zero) {
      $shown = [SetupPages]::AllTexts($box)
      if ($shown.Contains($Text)) { return $box }
      Write-Host "another box: $shown"
      # IDRETRY
      [SetupPages]::Command($box, 4)
      continue
    }
    $page = [SetupPages]::Texts($Hwnd)
    if ($page -cne $last) {
      $last = $page
      $since = Get-Date
    } elseif ($page -and $page -cne $pressed -and ((Get-Date) - $since).TotalMilliseconds -ge 1500) {
      if ($page.Contains('has been ')) { throw "the run finished without a box with [$Text]: $page" }
      $pressed = $page
      [SetupPages]::Command($Hwnd, 1)
    }
  }
}

function Close-Box([IntPtr] $Box, [int] $Button) {
  [SetupPages]::Command($Box, $Button)
  $deadline = (Get-Date).AddSeconds(30)
  while ([SetupPages]::IsWindow($Box)) {
    if ((Get-Date) -gt $deadline) { throw "button $Button did not close the box" }
    Start-Sleep -Milliseconds 100
  }
}

# Starts $File with its pages and returns the process and its window.
function Open-Pages([string] $File, [string[]] $Arguments) {
  $options = @{ FilePath = $File; PassThru = $true }
  if ($Arguments) { $options.ArgumentList = $Arguments }
  $process = Start-Process @options
  $null = $process.Handle
  [pscustomobject]@{ Process = $process; Hwnd = (Wait-Setup ([IntPtr]::Zero)) }
}

$result = Invoke-Setup @('/S', '/MACHINE', '/SERVICE', "/PORT=$port", "/LANDING=`"$landing`"")
if ($result.Code -ne 0) { throw "setup /SERVICE exited $($result.Code): $($result.Err)" }
[IO.File]::WriteAllText($toml, [IO.File]::ReadAllText($toml).Replace('[receive]', "[receive]`nmax_file_size = 4096`nallow = [`"127.0.0.1`"]"))
Restart-Service QConvoyReceive
Assert-Receives $port $landing

# While this script holds a program file, setup and the uninstaller read it as one that runs.
$boxText = @{ 7 = 'QConvoy is running from '; 8 = 'Another program has LICENSE open' }
$errText = @{ 7 = 'QConvoy is running from '; 8 = 'another program has LICENSE open' }
foreach ($state in @('Running', 'Stopped')) {
  if ($state -eq 'Stopped') { Stop-Service QConvoyReceive }
  $before = Get-All
  foreach ($code in @(7, 8)) {
    $name = if ($code -eq 7) { 'qconvoy-send.exe' } else { 'LICENSE' }
    foreach ($program in @($setup, $uninstaller)) {
      $leaf = if ($program -eq $setup) { 'setup' } else { 'the uninstaller' }
      $silent = if ($program -eq $setup) { @('/S', '/MACHINE') } else { @('/S') }
      $pages = if ($program -eq $setup) { @('/MACHINE', '/ELEVATED') } else { @() }
      $held = Open-Held (Join-Path $dir $name)
      try {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $result = Invoke-Silent $program $silent
        $seconds = [Math]::Round($clock.Elapsed.TotalSeconds, 1)
        if ($result.Code -ne $code -or -not $result.Err.Contains($errText[$code])) { throw "$leaf with $name held exited $($result.Code), expected $code`: $($result.Err)" }
        if ($result.Err.Contains('receive service')) { throw "$leaf wrote about the service: $($result.Err)" }
        Assert-All $before "$leaf, exit $code, service $state,"
        $run = Open-Pages $program $pages
        # IDCANCEL
        Close-Box (Wait-Box $run.Hwnd $boxText[$code]) 2
        if (-not $run.Process.WaitForExit(120000)) { throw "$leaf did not end after Cancel" }
        if ($run.Process.ExitCode -ne 1) { throw "$leaf exited $($run.Process.ExitCode) after Cancel, expected 1" }
        Assert-All $before "$leaf, Cancel with $name held, service $state,"
      } finally {
        $held.Dispose()
      }
      Write-Output "PASS: $leaf with $name held exited $code after $seconds s, and 1 after Cancel; the service stayed $state with its settings, keys, rule and start type"
    }
  }
}
Start-Service QConvoyReceive

# A folder that setup does not take, silent and on the folder page, and a command line too long for
# the uninstaller.
$before = Get-All
$servicePid = Get-ServicePid
foreach ($mark in @(';', '%')) {
  $marked = Join-Path $env:ProgramFiles "QConvoy$mark Mock"
  $told = "QConvoy cannot be installed in $marked, because"
  $result = Invoke-Silent $setup @('/S', '/MACHINE', '/SERVICE', '/PORT=7751', "/D=$marked")
  if ($result.Code -ne 2 -or -not $result.Err.Contains($told)) { throw "setup /D=$marked exited $($result.Code): $($result.Err)" }
  $run = Open-Pages $setup @('/MACHINE', '/ELEVATED', "/D=$marked")
  $page = Wait-Page $run.Hwnd ''
  [SetupPages]::Command($run.Hwnd, 1)
  $deadline = (Get-Date).AddSeconds(60)
  while (($box = [SetupPages]::Find($run.Hwnd)) -eq [IntPtr]::Zero) {
    if ((Get-Date) -gt $deadline) { throw "Next on the folder page with $marked showed no box; windows:`n$([SetupPages]::Windows())" }
    Start-Sleep -Milliseconds 200
  }
  $shown = [SetupPages]::AllTexts($box)
  if (-not $shown.Contains($told)) { throw "the folder page with $marked showed [$shown]" }
  Close-Box $box 2
  $still = Wait-Page $run.Hwnd ''
  if ($still -cne $page) { throw "after its box setup left the folder page [$page] for [$still]" }
  # Cancel, then Yes to its question.
  while (-not $run.Process.HasExited) {
    if ((Get-Date) -gt $deadline.AddSeconds(120)) { throw 'setup did not end after Cancel' }
    $box = [SetupPages]::Find($run.Hwnd)
    if ($box -eq [IntPtr]::Zero) { [SetupPages]::Command($run.Hwnd, 2) } else { [SetupPages]::Command($box, 6) }
    Start-Sleep -Milliseconds 500
  }
  if (Test-Path -LiteralPath $marked) { throw "the refused setup wrote $marked" }
}
$result = Invoke-Silent $uninstaller @('/S', '/MOCK='.PadRight(1100, 'x'))
if ($result.Code -ne 2 -or -not $result.Err.Contains('the command line is too long')) { throw "the uninstaller with 1100 characters exited $($result.Code): $($result.Err)" }
Assert-All $before 'a refused folder or command line'
if ((Get-ServicePid) -ne $servicePid) { throw 'a refused folder or command line restarted the service' }
Write-Output "PASS: setup refused a folder with a ; or % with exit 2 and on the folder page, the uninstaller a long command line with exit 2, and service process $servicePid ran on"

# The settings change while the service runs, so its next start fails.
$kept = [IO.File]::ReadAllText($toml)
[IO.File]::WriteAllText($toml, $kept.Replace('[receive]', "[receive]`nmock_setting = 1"))
$held = Open-Held (Join-Path $dir 'LICENSE')
try { $result = Invoke-Silent $setup @('/S', '/MACHINE') } finally { $held.Dispose() }
if ($result.Code -ne 8 -or $result.Err -notlike '*another program has LICENSE open*QConvoy setup: the receive service did not start again (error 1610)*sc.exe start QConvoyReceive*') { throw "setup over a service that does not start exited $($result.Code): $($result.Err)" }
[IO.File]::WriteAllText($toml, $kept)
# Windows may be starting it again already.
sc.exe start QConvoyReceive | Out-Null
(Get-Service QConvoyReceive).WaitForStatus('Running', [TimeSpan]::FromSeconds(60))
Assert-Receives $port $landing
Write-Output "PASS: setup exited 8 and reported that the service did not start again: $($result.Err)"

# Abort (IDABORT) in NSIS's box for a file it cannot write.
$license = Join-Path $dir 'LICENSE'
$acl = Get-Acl -LiteralPath $license
$denied = Get-Acl -LiteralPath $license
$denied.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new([Security.Principal.SecurityIdentifier]::new('S-1-1-0'), 'WriteData', 'Deny'))
$before = Get-All
foreach ($complete in @($true, $false)) {
  Set-Acl -LiteralPath $license -AclObject $denied
  $copy = Join-Path $work 'qconvoy-copy.exe'
  Copy-Item -LiteralPath $qconvoy -Destination $copy -Force
  try {
    $run = Open-Pages $setup @('/MACHINE', '/ELEVATED')
    $box = Wait-Box $run.Hwnd 'LICENSE'
    if ((Get-Service QConvoyReceive).Status -ne 'Stopped') { throw 'the service runs while setup writes files' }
    if (-not $complete) {
      $stream = [IO.File]::Open($qconvoy, 'Open', 'Write', 'None')
      try { $stream.SetLength([int64] ($stream.Length / 2)) } finally { $stream.Dispose() }
    }
    Close-Box $box 3
    $deadline = (Get-Date).AddSeconds(120)
    $told = $false
    # The page's Cancel ends setup once the section has, after its question, if any (IDYES).
    while (-not $run.Process.HasExited) {
      if ((Get-Date) -gt $deadline) { throw 'setup did not end after Abort' }
      $box = [SetupPages]::Find($run.Hwnd)
      if ($box -eq [IntPtr]::Zero) {
        [SetupPages]::Command($run.Hwnd, 2)
      } elseif ([SetupPages]::AllTexts($box).Contains('the receive service is stopped, because')) {
        $told = $true
        # The OK of a box with that button alone.
        Close-Box $box 2
      } else {
        [SetupPages]::Command($box, 6)
      }
      Start-Sleep -Milliseconds 500
    }
    $state = (Get-Service QConvoyReceive).Status
    if ($state -ne $(if ($complete) { 'Running' } else { 'Stopped' })) { throw "after Abort with qconvoy.exe complete $complete the service is $state" }
    if ($told -eq $complete) { throw "after Abort with qconvoy.exe complete $complete setup's message about the service: $told" }
  } finally {
    Set-Acl -LiteralPath $license -AclObject $acl
  }
  if (-not $complete) {
    Copy-Item -LiteralPath $copy -Destination $qconvoy -Force
    Start-Service QConvoyReceive
  }
  Assert-Receives $port $landing
  Write-Output "PASS: after Abort with qconvoy.exe complete $complete the service was $state, and setup exited $($run.Process.ExitCode)"
}
$result = Invoke-Setup @('/S', '/MACHINE')
if ($result.Code -ne 0) { throw "setup after Abort exited $($result.Code): $($result.Err)" }
Assert-Receives $port $landing

# The install moves to another folder: its uninstaller refuses, then has no worker to run.
$moved = Join-Path $env:ProgramFiles 'QConvoy Moved'
foreach ($state in @('Running', 'Stopped')) {
  if ($state -eq 'Stopped') { Stop-Service QConvoyReceive }
  $before = Get-All
  $result = Invoke-MoveHeld $moved
  if ($result.Code -ne 8 -or "$($result.Err)" -notlike "*QConvoy in $dir was not removed (exit 8), and nothing was installed in $moved.*" -or "$($result.Err)".Contains('receive service')) { throw "setup over an uninstaller that refuses exited $($result.Code): $($result.Err)" }
  if (Test-Path $moved) { throw "setup over an uninstaller that refuses wrote $moved" }
  Assert-All $before "setup over an uninstaller that refuses, service $state,"
}
Start-Service QConvoyReceive
$before = Get-All
$worker = Join-Path $dir 'uninstall-worker.exe'
Move-Item -LiteralPath $worker -Destination $work
$result = Invoke-Setup @('/S', '/MACHINE', "/D=$moved")
Move-Item -LiteralPath (Join-Path $work 'uninstall-worker.exe') -Destination $worker
if ($result.Code -ne 2 -or "$($result.Err)" -notlike '*was not removed (exit 2)*' -or (Test-Path $moved)) { throw "setup over an uninstaller that cannot run exited $($result.Code): $($result.Err)" }
Assert-All $before 'setup over an uninstaller that cannot run'
Write-Output 'PASS: setup into another folder installed nothing and exited 8 or 2 when the uninstaller of the old folder refused or could not run, and the service stayed as it was'

# Without the right to delete the service, "service remove" stops it and fails.
$sddl = (sc.exe sdshow QConvoyReceive | Where-Object { $_ }).Trim()
sc.exe sdset QConvoyReceive 'D:(A;;CCDCLCSWRPWPDTLOCRRCWDWO;;;BA)(A;;CCLCSWRPWPDTLOCRRC;;;SY)' | Out-Null
if ($LASTEXITCODE -ne 0) { throw "sc.exe sdset exited $LASTEXITCODE" }
$result = Invoke-Silent $uninstaller @('/S')
sc.exe sdset QConvoyReceive $sddl | Out-Null
if ($LASTEXITCODE -ne 0) { throw "sc.exe sdset exited $LASTEXITCODE" }
if ($result.Code -ne 7 -or $result.Err -notlike '*qconvoy service remove exited 1*QConvoy is running from *') { throw "the uninstaller over a service it cannot remove exited $($result.Code): $($result.Err)" }
Assert-All $before 'an uninstall that could not remove the service'
Write-Output 'PASS: the uninstaller exited 7 when it could not remove the running service, which ran on'

$servicePid = Get-ServicePid
$userDir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
$result = Invoke-Setup @('/S', '/USER')
if ($result.Code -ne 0) { throw "setup /S /USER exited $($result.Code): $($result.Err)" }
$held = Open-Held (Join-Path $userDir 'LICENSE')
try {
  $refused = @((Invoke-Silent $setup @('/S', '/USER')), (Invoke-Silent (Join-Path $userDir 'uninstall.exe') @('/S')))
} finally {
  $held.Dispose()
}
foreach ($result in $refused) {
  if ($result.Code -ne 8) { throw "a current-user run with LICENSE held exited $($result.Code): $($result.Err)" }
}
$result = Invoke-Silent (Join-Path $userDir 'uninstall.exe') @('/S')
if ($result.Code -ne 0) { throw "the current-user uninstall exited $($result.Code): $($result.Err)" }
if ((Get-ServicePid) -ne $servicePid) { throw 'a current-user setup or uninstall restarted the service' }
Assert-All $before 'a current-user setup and uninstall'
Write-Output "PASS: a current-user setup and uninstall, refused or not, kept service process $servicePid"

Invoke-Uninstall
Assert-NoService 'the uninstaller'
Remove-Item -Recurse -Force -LiteralPath $data, $work
Write-Output 'PASS: the uninstaller removed the service once its checks passed'
