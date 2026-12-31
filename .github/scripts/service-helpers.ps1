# What the receive service checks share. Dot-source it, then set $err to the file that takes
# setup's standard error. Run from the repository root as an administrator.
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
