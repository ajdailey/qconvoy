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
