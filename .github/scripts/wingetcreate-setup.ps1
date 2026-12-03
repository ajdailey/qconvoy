# Downloads wingetcreate.exe 1.28.1.0, the first release on manifest schema 1.28.0, from its
# GitHub release into $env:RUNNER_TEMP\wingetcreate, checks its SHA-256, writes its settings
# (telemetry off, no browser after a pull request, target microsoft/winget-pkgs) and prints
# its info. Adds the folder to GITHUB_PATH.
$ErrorActionPreference = 'Stop'

$url = 'https://github.com/microsoft/winget-create/releases/download/v1.28.1.0/wingetcreate.exe'
$sha256 = '63D980BA79E97042395BD6EB5992C2DB9E01E9E7A8A22958A95C288F27310413'
$dir = Join-Path $env:RUNNER_TEMP 'wingetcreate'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$exe = Join-Path $dir 'wingetcreate.exe'
Invoke-WebRequest -Uri $url -OutFile $exe
$hash = (Get-FileHash -Algorithm SHA256 $exe).Hash
if ($hash -ne $sha256) { throw "wingetcreate.exe has SHA-256 $hash, expected $sha256" }
Write-Output "wingetcreate.exe SHA-256 $hash"

# Every section is required by the settings schema; an invalid file falls back to the defaults.
$state = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsPackageManagerManifestCreator'
New-Item -ItemType Directory -Force -Path $state | Out-Null
Set-Content -Path (Join-Path $state 'settings.json') -Value @'
{
  "$schema": "https://aka.ms/wingetcreate-settings.schema.0.1.json",
  "Telemetry": { "disable": true },
  "CleanUp": { "intervalInDays": 7, "disable": false },
  "WindowsPackageManagerRepository": { "owner": "microsoft", "name": "winget-pkgs" },
  "Manifest": { "format": "yaml" },
  "Visual": { "anonymizePaths": true },
  "PullRequest": { "openInBrowser": false }
}
'@
& $exe info
if ($LASTEXITCODE -ne 0) { throw "wingetcreate info exited $LASTEXITCODE" }
Add-Content -Path $env:GITHUB_PATH -Value $dir
