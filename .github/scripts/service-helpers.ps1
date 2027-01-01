# What the receive service checks share. Dot-source it, then set $err to the file that takes
# setup's standard error, and for Assert-Receives $work to a folder for its files and
# $script:sent to 0. Run from the repository root as an administrator.
$setup = (Get-Item "dist\qconvoy-*-$env:TARGET-setup.exe").FullName
$dir = Join-Path $env:ProgramFiles 'QConvoy'
$qconvoy = Join-Path $dir 'qconvoy.exe'
$data = Join-Path $env:ProgramData 'QConvoy'

# Runs setup with $Arguments; returns the exit code and standard error.
function Invoke-Setup([string[]] $Arguments) {
  $process = Start-Process -FilePath $setup -ArgumentList $Arguments -RedirectStandardError $err -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) { throw "setup $Arguments did not exit within 300 s" }
  [pscustomobject]@{ Code = $process.ExitCode; Err = (Get-Content -LiteralPath $err -Raw) }
}

function Invoke-Uninstall {
  $process = Start-Process -FilePath (Join-Path $dir 'uninstall.exe') -ArgumentList '/S', "_?=$dir" -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) { throw 'uninstall did not exit within 300 s' }
  if ($process.ExitCode -ne 0) { throw "uninstall exited $($process.ExitCode)" }
  $deadline = (Get-Date).AddSeconds(30)
  while (Test-Path $dir) {
    try { Remove-Item -Recurse -Force -LiteralPath $dir -ErrorAction Stop } catch {
      if ((Get-Date) -gt $deadline) { throw }
      Start-Sleep -Milliseconds 500
    }
  }
}

function Get-Rule {
  Get-NetFirewallRule -DisplayName 'QConvoyReceive' -ErrorAction SilentlyContinue
}

# The errors the service control manager logged for the service since $Since, newest first.
function Get-StopEvent([datetime] $Since) {
  $filter = @{ LogName = 'System'; ProviderName = 'Service Control Manager'; Id = 7023, 7024; StartTime = $Since }
  Get-WinEvent -FilterHashtable $filter -ErrorAction SilentlyContinue | Where-Object { $_.Message -like '*QConvoy Receive*' }
}

function Assert-NoService([string] $When) {
  if (Get-Service QConvoyReceive -ErrorAction SilentlyContinue) { throw "$When left the QConvoyReceive service" }
  if (Get-Rule) { throw "$When left the QConvoyReceive firewall rule" }
}

function Get-Fingerprint([string] $File) { (& $qconvoy fingerprint --key-file (Join-Path $data $File) | Out-String).Trim() }

# The service must run, listen on $Port only for the firewall rule, and land a file in $Landing.
function Assert-Receives([int] $Port, [string] $Landing) {
  if ((Get-Service QConvoyReceive).Status -ne 'Running') { throw "the service is $((Get-Service QConvoyReceive).Status)" }
  $rule = (Get-Rule | Get-NetFirewallPortFilter).LocalPort
  if ($rule -ne "$Port") { throw "the firewall rule allows port $rule, expected $Port" }
  $script:sent++
  $name = "mock-$($script:sent).txt"
  Set-Content -LiteralPath (Join-Path $work $name) -Value "mock $($script:sent)"
  $text = & $qconvoy send --peer "127.0.0.1:$Port" --key-file (Join-Path $data 'sender.key') --outbox (Join-Path $work 'outbox') (Join-Path $work $name) 2>&1 | Out-String
  if ($LASTEXITCODE -ne 0) { throw "send to port $Port exited $LASTEXITCODE`: $text" }
  if (-not (Test-Path -LiteralPath (Join-Path $Landing $name))) { throw "$name did not land in $Landing" }
}

function Get-ServicePid { (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'").ProcessId }

# Everything a failed change puts back, as text.
function Get-Installed {
  $files = foreach ($file in @('qconvoy.toml', 'receive.key', 'sender.key')) {
    $path = Join-Path $data $file
    "$file $((Get-FileHash -LiteralPath $path).Hash) $((Get-Acl -LiteralPath $path).Sddl)"
  }
  $filter = Get-Rule | Get-NetFirewallPortFilter
  (@($files) + "rule $($filter.Protocol) $($filter.LocalPort)" + (sc.exe qfailure QConvoyReceive) + (sc.exe qc QConvoyReceive)) -join "`n"
}

function Assert-Same([string] $Before, [string] $When) {
  $now = Get-Installed
  if ($now -cne $Before) { throw "$When changed the installed service from`n$Before`nto`n$now" }
}

# Holds $File open as a program that does not share writing or deleting does; retries for up to
# 30 s while another program has it open.
function Open-Held([string] $File) {
  $deadline = (Get-Date).AddSeconds(30)
  while ($true) {
    try { return [IO.File]::Open($File, 'Open', 'Read', 'Read') } catch {
      if ((Get-Date) -gt $deadline) { throw }
      Start-Sleep -Milliseconds 20
    }
  }
}

# Runs setup into $Moved over the install in $dir and holds that install's LICENSE from the start of
# its uninstaller, so setup's own check passes and the uninstaller refuses. Returns what
# Invoke-Setup does.
function Invoke-MoveHeld([string] $Moved) {
  $process = Start-Process -FilePath $setup -ArgumentList '/S', '/MACHINE', "/D=$Moved" -RedirectStandardError $err -PassThru
  $null = $process.Handle
  $old = Join-Path $dir 'uninstall.exe'
  while (-not (Get-Process uninstall -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $old })) {
    if ($process.HasExited) { throw "setup /D=$Moved exited $($process.ExitCode) without $old`: $(Get-Content -LiteralPath $err -Raw)" }
    Start-Sleep -Milliseconds 20
  }
  $held = Open-Held (Join-Path $dir 'LICENSE')
  try {
    if (-not $process.WaitForExit(300000)) { throw "setup /D=$Moved did not exit within 300 s" }
  } finally {
    $held.Dispose()
  }
  [pscustomobject]@{ Code = $process.ExitCode; Err = (Get-Content -LiteralPath $err -Raw) }
}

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

# Writes the record that an install ended early by a crash leaves: $Marks by name, and $Folder with
# its staging folder, which it creates when they are missing.
function New-Record([hashtable] $Marks, [string] $Folder) {
  $saved = Join-Path $data 'service-change'
  New-Item -ItemType Directory -Path $saved | Out-Null
  $acl = [System.Security.AccessControl.DirectorySecurity]::new()
  $acl.SetSecurityDescriptorSddlForm('O:BAD:P(A;OICI;FA;;;BA)')
  Set-Acl -LiteralPath $saved -AclObject $acl
  foreach ($mark in $Marks.Keys) { [IO.File]::WriteAllText((Join-Path $saved $mark), $Marks[$mark]) }
  [IO.File]::WriteAllText((Join-Path $saved 'created'), "$Folder`n$Folder.staging`n")
  New-Item -ItemType Directory -Force -Path $Folder, "$Folder.staging" | Out-Null
}

function Assert-Undone([string] $Folder, [string] $When) {
  foreach ($path in @($Folder, "$Folder.staging", (Join-Path $data 'service-change'))) {
    if (Test-Path -LiteralPath $path) { throw "$When left $path" }
  }
}

# Gives the service the name that it has until its installation ends.
function Set-Unfinished {
  sc.exe config QConvoyReceive displayname= 'QConvoy Receive (installation not finished)' | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "sc config exited $LASTEXITCODE" }
}

# Stops the service, runs $Script, the lines for cmd.exe, as its account, and starts the service, which
# settings in $Script can prevent. Returns what the lines wrote.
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
  Start-Service QConvoyReceive -ErrorAction SilentlyContinue
  $text = Get-Content -LiteralPath $out -Raw
  $owner = (Get-Acl -LiteralPath $out).Owner
  if ($owner -ne 'NT SERVICE\QConvoyReceive') { throw "$owner ran the commands: $text" }
  Remove-Item -Recurse -Force -LiteralPath $probe
  Write-Host $text
  $text
}

$old = '0.1.0'

# Downloads the setup of release $old into $work and returns its path.
function Get-OldSetup {
  $sha = @{
    'windows-x86_64' = '2e0c40c0889008f65022009f6b38e7484714fe8b7330e9468197c2c48e5dfda2'
    'windows-aarch64' = '94e4d185a88c949fddfdfa62763cd4b0ff720edc9205a4fd4060aa3a505f9eac'
  }[$env:TARGET]
  if (-not $sha) { throw "no release for $env:TARGET" }
  $file = Join-Path $work 'old-setup.exe'
  Invoke-WebRequest -Uri "https://github.com/ajdailey/qconvoy/releases/download/v$old/qconvoy-$old-$env:TARGET-setup.exe" -OutFile $file -MaximumRetryCount 5 -RetryIntervalSec 5
  $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash
  if ($hash -ne $sha) { throw "the $old setup has SHA-256 $hash" }
  $file
}
