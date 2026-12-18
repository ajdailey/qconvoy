# Makes winget available on the runner and enables LocalManifestFiles, which install --manifest
# needs. With no winget 1.28 or later on PATH (1.28 is the first that reads manifest schema
# 1.28.0), App Installer 1.28 or later already on the image is registered for this account;
# otherwise WinGet 1.29.380 is provisioned from its GitHub release, each file checked against its
# SHA-256. Provisioning an older App Installer than the image's fails with 0xc1570118. Needs an
# elevated caller.
$ErrorActionPreference = 'Stop'

# The winget version on PATH as [version], or $null.
function Get-WingetVersion {
  if (-not (Get-Command winget -ErrorAction SilentlyContinue)) { return $null }
  $text = (& winget --version | Out-String).Trim()
  if ($text -match '^v?(\d+\.\d+(\.\d+)?)') { [version] $Matches[1] } else { $null }
}

$found = Get-WingetVersion
Write-Output "winget on the image: $(if ($found) { $found } else { 'none' })"
$need = -not $found -or $found -lt [version] '1.28'
$present = $null
if ($need) {
  $present = Get-AppxPackage -AllUsers -Name Microsoft.DesktopAppInstaller |
    Where-Object { [version] $_.Version -ge [version] '1.28' }
  Write-Output "App Installer on the image: $(if ($present) { ($present.Version | Sort-Object -Unique) -join ', ' } else { 'none at 1.28 or later' })"
}
if ($need -and -not $present) {
  $release = 'https://github.com/microsoft/winget-cli/releases/download/v1.29.380'
  $files = [ordered] @{
    'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle' = '65dea9c01ce08ee7b763366b27c0e651f97db857c11ca9b9c301826c10092f2e'
    'DesktopAppInstaller_Dependencies.zip' = 'ba875afe9d190f61218985ac0292a99d1db710bf93e13c68944ca9d89f0d82d1'
    'e53e159d00e04f729cc2180cffd1c02e_License1.xml' = 'bcb15118ec47df24e3e6013a7006147c3a15b3a8104ed660fe87c8b4ed01f485'
  }
  $work = Join-Path $env:RUNNER_TEMP 'winget-cli'
  New-Item -ItemType Directory -Force -Path $work | Out-Null
  foreach ($name in $files.Keys) {
    $path = Join-Path $work $name
    Invoke-WebRequest -Uri "$release/$name" -OutFile $path
    $hash = (Get-FileHash -Algorithm SHA256 $path).Hash
    if ($hash -ne $files[$name]) { throw "$name has SHA-256 $hash, expected $($files[$name])" }
  }
  $deps = Join-Path $work 'deps'
  Expand-Archive -Path (Join-Path $work 'DesktopAppInstaller_Dependencies.zip') -DestinationPath $deps
  $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }
  $depFiles = @(Get-ChildItem -Recurse (Join-Path $deps $arch) -Filter '*.appx').FullName
  Add-AppxProvisionedPackage -Online -PackagePath (Join-Path $work 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle') `
    -DependencyPackagePath $depFiles -LicensePath (Join-Path $work 'e53e159d00e04f729cc2180cffd1c02e_License1.xml') | Out-Null
}
if ($need) {
  # Provisioning covers new accounts; this account needs App Installer registered.
  Add-AppxPackage -RegisterByFamilyName -MainPackage Microsoft.DesktopAppInstaller_8wekyb3d8bbwe
  $alias = Join-Path $env:LOCALAPPDATA 'Microsoft\WindowsApps'
  $env:PATH = "$env:PATH;$alias"
  Add-Content -Path $env:GITHUB_PATH -Value $alias
  $deadline = (Get-Date).AddSeconds(60)
  while (-not (Get-WingetVersion) -and (Get-Date) -lt $deadline) { Start-Sleep -Seconds 1 }
  $found = Get-WingetVersion
  if (-not $found -or $found -lt [version] '1.28') { throw "winget on PATH after the install is $found" }
}
& winget --info
if ($LASTEXITCODE -ne 0) { throw "winget --info exited $LASTEXITCODE" }
& winget settings --enable LocalManifestFiles
if ($LASTEXITCODE -ne 0) { throw "winget settings --enable LocalManifestFiles exited $LASTEXITCODE" }
