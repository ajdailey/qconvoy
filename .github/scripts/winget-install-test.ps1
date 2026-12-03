# Installs the package from the local manifest directory $Manifest with winget for $Scope (user
# or machine) on the runner's architecture, checks the three programs and the Installed apps key
# the manifest names, runs the installed qconvoy.exe --version and checks its version, then
# uninstalls with winget from the same manifest and checks that the folder and the key are gone.
# Needs an elevated caller with LocalManifestFiles enabled and no QConvoy installed.
param(
  [Parameter(Mandatory)] [string] $Manifest,
  [Parameter(Mandatory)] [ValidateSet('user', 'machine')] [string] $Scope
)
$ErrorActionPreference = 'Stop'

$version = (Get-Content (Get-ChildItem $Manifest -Filter '*.installer.yaml').FullName |
  Where-Object { $_ -match '^PackageVersion: ' }) -replace '^PackageVersion: ', ''
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }
if ($Scope -eq 'machine') {
  $dir = Join-Path $env:ProgramFiles 'QConvoy'
  $key = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy'
  $displayName = 'QConvoy'
} else {
  $dir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
  $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\QConvoy.User'
  $displayName = 'QConvoy (current user)'
}
if (Test-Path $dir) { throw "$dir exists before the install" }
if (Test-Path $key) { throw "$key exists before the install" }

. (Join-Path $PSScriptRoot 'winget-smartscreen.ps1')

# Runs winget with $Arguments in this console and throws on a nonzero exit, or after 300 s with
# the processes then running, since a setup blocked on a prompt never exits. An install that
# times out with SmartScreen running and no setup started ends this scope's test with a warning
# and exit 0 instead (signed x64 setups on windows-2025).
function Invoke-Winget([string[]] $Arguments) {
  Write-Output "> winget $Arguments"
  $process = Start-Process -FilePath winget -ArgumentList $Arguments -NoNewWindow -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) {
    $running = @(Get-CimInstance Win32_Process)
    $started = @($running | Where-Object { $_.CreationDate -gt $process.StartTime })
    foreach ($item in $started) { Write-Output "running: $($item.ProcessId) $($item.Name) $($item.CommandLine)" }
    foreach ($item in $running) {
      if ($item.Name -eq 'CHXSmartScreen.exe' -and $item.CreationDate -le $process.StartTime) {
        Write-Output "running before winget: $($item.ProcessId) $($item.Name) $($item.CommandLine)"
      }
    }
    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    if ($Arguments[0] -eq 'install' -and (Test-SmartScreenBlock $running $started 'qconvoy')) {
      Write-Output "::warning::SmartScreen held winget install for $Scope scope past 300 s with no setup started; $Scope install, run and uninstall not tested"
      exit 0
    }
    throw "winget $($Arguments[0]) did not exit within 300 s"
  }
  $code = $process.ExitCode
  if ($code -ne 0) { throw ('winget {0} exited {1} (0x{2:X8})' -f $Arguments[0], $code, $code) }
}

$common = @('--manifest', $Manifest, '--scope', $Scope, '--silent', '--disable-interactivity')
Invoke-Winget (@('install') + $common + @('--architecture', $arch, '--accept-package-agreements'))

foreach ($exe in 'qconvoy.exe', 'qconvoy-send.exe', 'qconvoy-receive.exe') {
  if (-not (Test-Path (Join-Path $dir $exe))) { throw "winget install wrote no $dir\$exe" }
}
# The package marker that tells Check for Updates to name winget.
$marker = (Get-Content -LiteralPath (Join-Path $dir 'package.txt') -ErrorAction SilentlyContinue | Select-Object -First 1)
if ($marker -ne 'winget') { throw "winget install wrote no package.txt naming winget in $dir" }
$entry = Get-ItemProperty $key -ErrorAction SilentlyContinue
if (-not $entry) { throw "winget install wrote no $key" }
if ($entry.DisplayName -ne $displayName) { throw "$key DisplayName is $($entry.DisplayName), expected $displayName" }
if ($entry.DisplayVersion -ne $version) { throw "$key DisplayVersion is $($entry.DisplayVersion), expected $version" }
Write-Output "PASS: $Scope install wrote $dir and $key ($displayName $version)"

# qconvoy --version prints the crate version, without the -rc<N> or +<commit> of the setup's.
$out = (& (Join-Path $dir 'qconvoy.exe') --version | Out-String).Trim()
if ($LASTEXITCODE -ne 0) { throw "the $Scope install's qconvoy --version exited $LASTEXITCODE" }
$base = $version -replace '[-+].*$', ''
if ($out -cne "qconvoy $version" -and $out -cne "qconvoy $base") {
  throw "the $Scope install's qconvoy --version printed '$out', expected 'qconvoy $version' or 'qconvoy $base'"
}
Write-Output "PASS: the $Scope install's qconvoy --version printed '$out'"

Invoke-Winget (@('uninstall') + $common + @('--accept-source-agreements'))
$deadline = (Get-Date).AddSeconds(60)
while ((Get-Date) -lt $deadline -and ((Test-Path $key) -or (Test-Path (Join-Path $dir 'qconvoy.exe')))) {
  Start-Sleep -Milliseconds 500
}
if (Test-Path $key) { throw "winget uninstall left $key" }
if (Test-Path $dir) { throw "winget uninstall left ${dir}: $((Get-ChildItem -Recurse $dir).FullName -join ', ')" }
Write-Output "PASS: winget uninstall removed $dir and $key"
