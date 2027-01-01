# Dot-sourced by check-installer.ps1. In each scope, this setup and the one of release 0.1.0 replace
# each other's install, in another folder, whose uninstaller they run, and in the same one, and the
# command in Installed apps uninstalls. The folders' names hold spaces. Downloads the release.
# Runs after the other checks: on arm64 the programs of 0.1.0 leave their ns*.tmp folders in %TEMP%,
# where those allow none. installer-folder-name.ps1 uses the same setup.
$old = '0.1.0'
$sha = @{
  'windows-x86_64' = '2e0c40c0889008f65022009f6b38e7484714fe8b7330e9468197c2c48e5dfda2'
  'windows-aarch64' = '94e4d185a88c949fddfdfa62763cd4b0ff720edc9205a4fd4060aa3a505f9eac'
}[$env:TARGET]
if (-not $sha) { throw "no release for $env:TARGET" }
$oldSetup = Join-Path $work 'old-setup.exe'
Invoke-WebRequest -Uri "https://github.com/ajdailey/qconvoy/releases/download/v$old/qconvoy-$old-$env:TARGET-setup.exe" -OutFile $oldSetup -MaximumRetryCount 5 -RetryIntervalSec 5
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $oldSetup).Hash
if ($hash -ne $sha) { throw "the $old setup has SHA-256 $hash" }

foreach ($scope in @(
    @('/USER', $work, "HKCU:\$userUninstallKey"),
    @('/MACHINE', $env:ProgramFiles, "HKLM:\$uninstallKey"))) {
  $first = Join-Path $scope[1] 'QConvoy First Folder'
  $second = Join-Path $scope[1] 'QConvoy Second Folder'
  foreach ($step in @(
      @($oldSetup, $first, $second, $old),
      @($setup, $second, $first, $version),
      @($oldSetup, $first, $second, $old),
      @($setup, $first, $second, $version),
      @($oldSetup, $first, $second, $old),
      @($setup, $first, $second, $version))) {
    $what = "$($scope[0]) setup $($step[3]) into $($step[1])"
    $code = (Start-Wait $step[0] @('/S', $scope[0], "/D=$($step[1])")).ExitCode
    if ($code -ne 0) { throw "$what exited $code" }
    $entry = Get-ItemProperty $scope[2]
    if ($entry.InstallLocation -ne $step[1]) { throw "$what registered $($entry.InstallLocation)" }
    if (Test-Path (Join-Path $step[2] 'qconvoy.exe')) { throw "$what left the install in $($step[2])" }
    if ($step[1] -eq $second) { Assert-Moved $first $what }
    $shown = (& (Join-Path $step[1] 'qconvoy.exe') --version | Out-String).Trim()
    if ($shown -ne "qconvoy $($step[3])") { throw "$what installed $shown" }
  }
  $exit = 0
  $null = [ChildHandles]::Run($entry.QuietUninstallString, 300, [ref] $exit)
  if ($exit -ne 0) { throw "$($entry.QuietUninstallString) exited $exit" }
  if (Test-Path $scope[2]) { throw "$($entry.QuietUninstallString) left its entry" }
  $deadline = (Get-Date).AddSeconds(60)
  while (Test-Path -LiteralPath $first) {
    if ((Get-Date) -gt $deadline) { throw "$($entry.QuietUninstallString) left $first" }
    Start-Sleep -Milliseconds 500
  }
  Write-Output "PASS: $($scope[0]) setups $old and $version replaced each other's install in another folder and in the same one, and the Installed apps command uninstalled"
}
