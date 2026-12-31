# Dot-sourced by check-installer.ps1. Setup refuses /MACHINE outside Program Files, and over an
# all-users install outside it, with $outsideProgramFilesExit and a message, writing nothing, and
# logs the Program Files folder the message names.

# Runs silent setup with $Arguments and throws unless it exits $outsideProgramFilesExit with
# $Expected on standard error, $Absent does not exist, and no Installed apps key exists. Returns
# the standard error text.
function Assert-OutsideProgramFiles([string[]] $Arguments, [string] $Expected, [string] $Absent) {
  $err = Join-Path $work 'outside.err'
  $process = Start-Process -FilePath $setup -ArgumentList $Arguments -RedirectStandardError $err -PassThru
  $null = $process.Handle
  if (-not $process.WaitForExit(300000)) { throw "setup $Arguments did not exit within 300 s" }
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne $outsideProgramFilesExit) { throw "setup $Arguments exited $($process.ExitCode), expected $outsideProgramFilesExit`: $text" }
  if (-not $text -or -not $text.Contains($Expected)) { throw "setup $Arguments wrote [$text] to standard error" }
  if (Test-Path -LiteralPath $Absent) { throw "setup $Arguments created $Absent" }
  foreach ($hive in @('HKLM:', 'HKCU:')) {
    foreach ($key in @($uninstallKey, $userUninstallKey)) {
      if (Test-Path "$hive\$key") { throw "setup $Arguments wrote $hive\$key" }
    }
  }
  if ((Get-PathCount 'machine' $Absent) -ne 0) { throw "setup $Arguments changed the system Path" }
  $text
}

$underExpected = 'An installation for all users must be in a folder under'
$outside = Join-Path $work 'QConvoy Outside'
$text = Assert-OutsideProgramFiles @('/S', '/MACHINE', "/D=$outside") $underExpected $outside
if ($text -notmatch 'must be in a folder under (.+?); use') { throw "the refusal names no Program Files folder: $text" }
Write-Output "setup's `$PROGRAMFILES64 on $env:TARGET`: $($Matches[1])"
if ($Matches[1] -ne $env:ProgramFiles) { throw "setup's `$PROGRAMFILES64 is $($Matches[1]), expected $env:ProgramFiles" }
$name = "qconvoy-outside-$PID"
$null = Assert-OutsideProgramFiles @('/S', '/MACHINE', "/D=$env:ProgramFiles\..\$name") $underExpected (Join-Path ([IO.Path]::GetPathRoot($env:ProgramFiles)) $name)
$sibling = "$($env:ProgramFiles)2"
$null = Assert-OutsideProgramFiles @('/S', '/MACHINE', "/D=$sibling\QConvoy") $underExpected $sibling
$null = Assert-OutsideProgramFiles @('/S', '/MACHINE', "/D=$env:ProgramFiles") $underExpected (Join-Path $env:ProgramFiles 'uninstall.exe')
if (Test-Path (Join-Path $env:ProgramFiles 'qconvoy.exe')) { throw 'the refused install into the Program Files root wrote qconvoy.exe' }

# An all-users install outside Program Files, as an earlier setup with /D= left it, stays and
# blocks every all-users install.
New-Item -ItemType Directory -Path $outside | Out-Null
$oldUninstaller = Join-Path $outside 'uninstall.exe'
Set-Content -LiteralPath $oldUninstaller -Value 'mock uninstaller'
New-Item -Path "HKLM:\$uninstallKey" -Force | Out-Null
New-ItemProperty -Path "HKLM:\$uninstallKey" -Name 'InstallLocation' -Value $outside | Out-Null
try {
  foreach ($arguments in @(@('/S', '/MACHINE'), @('/S', '/MACHINE', "/D=$machineDir"))) {
    $err = Join-Path $work 'outside.err'
    $process = Start-Process -FilePath $setup -ArgumentList $arguments -RedirectStandardError $err -PassThru
    $null = $process.Handle
    if (-not $process.WaitForExit(300000)) { throw "setup $arguments did not exit within 300 s" }
    $text = Get-Content -LiteralPath $err -Raw
    if ($process.ExitCode -ne $outsideProgramFilesExit) { throw "setup $arguments over an install in $outside exited $($process.ExitCode), expected $outsideProgramFilesExit`: $text" }
    if (-not $text -or -not $text.Contains("QConvoy is installed for all users in $outside")) { throw "setup $arguments over an install in $outside wrote [$text] to standard error" }
    if (Test-Path $machineDir) { throw "setup $arguments over an install in $outside created $machineDir" }
    if ((Get-Content -LiteralPath $oldUninstaller -Raw).Trim() -ne 'mock uninstaller') { throw "setup $arguments changed $oldUninstaller" }
    if ((Get-ChildItem -LiteralPath $outside).Count -ne 1) { throw "setup $arguments wrote into $outside" }
    if ((Get-ItemProperty "HKLM:\$uninstallKey").InstallLocation -ne $outside) { throw "setup $arguments changed the all-users entry" }
  }
} finally {
  Remove-Item -Path "HKLM:\$uninstallKey" -Recurse -Force
  Remove-Item -LiteralPath $outside -Recurse -Force
}
Write-Output "PASS: setup /S /MACHINE refused $outside, $env:ProgramFiles\..\$name, $sibling\QConvoy and $env:ProgramFiles, and an all-users install in $outside with and without /D=, each with exit $outsideProgramFilesExit and a message, writing nothing"
