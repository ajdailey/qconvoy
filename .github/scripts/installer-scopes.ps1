# Dot-sourced by check-installer.ps1. For all users and then for the current user, silent setup
# installs the three programs and the notices with the Installed apps entry, both Start menu
# shortcuts, no desktop shortcut, no package.txt and no portable marker, starts nothing, and
# qconvoy.exe --version runs from the folder; uninstall.exe and uninstall-worker.exe request
# asInvoker. An install over it with /DESKTOP adds this scope's desktop shortcuts and keeps the
# per-user settings. With qconvoy-send.exe running from the folder, silent setup and the
# uninstaller run in place (_?=) exit 7, and with LICENSE held open by another program exit 8,
# each with its message and nothing changed. The uninstaller run in place exits 0 and leaves only
# uninstall.exe; shortcuts and the entry are gone, the settings stay and a .cmd still runs. Each
# install adds its folder to its scope's Path once and the uninstaller restores the value exactly,
# a user Path past 1024 characters included. Both scopes side by side give two entries, QConvoy
# and QConvoy (current user), and each uninstaller removes only its own.

$settings = Join-Path $env:APPDATA 'QConvoy'
$settingsFile = Join-Path $settings 'mock-settings.json'

function Test-Scope([string] $Scope) {
  if ($Scope -eq 'machine') {
    $hive = 'HKLM:'
    $dir = Join-Path $env:ProgramFiles 'QConvoy'
    $menu = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'
    $switch = '/MACHINE'
    $key = $uninstallKey
    $name = 'QConvoy'
    $desktop = $commonDesktop
    $otherDesktop = $userDesktop
  } else {
    $hive = 'HKCU:'
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
    $menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
    $switch = '/USER'
    $key = $userUninstallKey
    $name = 'QConvoy (current user)'
    $desktop = $userDesktop
    $otherDesktop = $commonDesktop
  }

  $pathBefore = Get-RawPath $Scope
  $setupErr = Join-Path $work "setup-$Scope.err"
  $code = (Start-Wait $setup @('/S', $switch) $setupErr).ExitCode
  $setupText = Get-Content -LiteralPath $setupErr -Raw -ErrorAction SilentlyContinue
  if ($code -ne 0) { throw "$Scope setup exited $code`: $setupText" }
  Assert-NotRunning $dir "silent $Scope setup"
  $pathAfter = Get-RawPath $Scope
  if ((Get-PathCount $Scope $dir) -ne 1) { throw "$Scope install left $(Get-PathCount $Scope $dir) entries for $dir in the $Scope Path; setup wrote [$setupText]" }
  $expected = if ($pathBefore.Value -eq '') { $dir } elseif ($pathBefore.Value.EndsWith(';')) { $pathBefore.Value + $dir + ';' } else { $pathBefore.Value + ';' + $dir }
  if ($pathAfter.Value -ne $expected) { throw "$Scope install changed the $Scope Path other than appending $dir" }
  if ($pathBefore.Kind -and $pathAfter.Kind -ne $pathBefore.Kind) { throw "$Scope install changed the $Scope Path type from $($pathBefore.Kind) to $($pathAfter.Kind)" }
  $entry = Get-ItemProperty "$hive\$key"
  if ($entry.DisplayName -ne $name) { throw "$Scope DisplayName is $($entry.DisplayName), expected $name" }
  foreach ($other in @("HKLM:\$uninstallKey", "HKLM:\$userUninstallKey", "HKCU:\$uninstallKey", "HKCU:\$userUninstallKey")) {
    if ($other -ne "$hive\$key" -and (Test-Path $other)) { throw "$Scope install wrote $other" }
  }
  if ($entry.InstallLocation -ne $dir) { throw "$Scope InstallLocation is $($entry.InstallLocation), expected $dir" }
  if ($entry.DisplayVersion -ne $version) { throw "$Scope DisplayVersion is $($entry.DisplayVersion), expected $version" }
  if ($entry.Publisher -ne 'QConvoy') { throw "$Scope Publisher is $($entry.Publisher)" }
  if ($entry.DisplayIcon -ne "$dir\qconvoy-send.exe,0") { throw "$Scope DisplayIcon is $($entry.DisplayIcon)" }
  if ($entry.QuietUninstallString -ne "`"$dir\uninstall.exe`" /S") { throw "$Scope QuietUninstallString is $($entry.QuietUninstallString)" }
  foreach ($file in $programs + @('uninstall.exe', 'uninstall-worker.exe', 'LICENSE', 'NOTICE', 'THIRD-PARTY.txt')) {
    if (-not (Test-Path (Join-Path $dir $file))) { throw "$Scope install lacks $file" }
  }
  foreach ($file in @('portable.txt', 'qconvoy.toml', 'package.txt')) {
    if (Test-Path (Join-Path $dir $file)) { throw "$Scope install holds $file" }
  }
  foreach ($link in $links) {
    $target = Get-ShortcutTarget (Join-Path $menu $link)
    if ($target -ne (Join-Path $dir $linkTargets[$link])) { throw "$Scope Start menu $link starts [$target]" }
    foreach ($path in @((Join-Path $commonDesktop $link), (Join-Path $userDesktop $link))) {
      if (Test-Path $path) { throw "$Scope install without /DESKTOP wrote $path" }
    }
  }
  foreach ($file in @('uninstall.exe', 'uninstall-worker.exe')) {
    $level = Get-ExecutionLevel (Join-Path $dir $file)
    if ($level -ne 'asInvoker') { throw "$Scope $file requests $level, expected asInvoker" }
  }
  Assert-Version $dir "$Scope install"
  Assert-CmdRuns "$Scope install"
  Write-Output "PASS: $Scope install into $dir with its Installed apps entry and Start menu shortcuts, no desktop shortcut, package.txt or portable marker, qconvoy.exe --version, a .cmd that still runs, and nothing started"

  # An install over the last one: /DESKTOP adds this scope's desktop shortcuts only, and the
  # per-user settings stay.
  New-Item -ItemType Directory -Path $settings -Force | Out-Null
  Set-Content -LiteralPath $settingsFile -Value '{"mock": true}'
  $code = Invoke-Setup @('/S', $switch, '/DESKTOP')
  if ($code -ne 0) { throw "$Scope setup over the install exited $code" }
  foreach ($link in $links) {
    $target = Get-ShortcutTarget (Join-Path $desktop $link)
    if ($target -ne (Join-Path $dir $linkTargets[$link])) { throw "$Scope /DESKTOP $link starts [$target]" }
    if (Test-Path (Join-Path $otherDesktop $link)) { throw "$Scope /DESKTOP wrote $(Join-Path $otherDesktop $link)" }
  }
  if ((Get-Content -LiteralPath $settingsFile -Raw).Trim() -ne '{"mock": true}') { throw "$Scope upgrade changed $settingsFile" }
  if ((Get-PathCount $Scope $dir) -ne 1) { throw "$Scope install over the last one left $(Get-PathCount $Scope $dir) entries for $dir in the Path" }
  Assert-NotRunning $dir "silent $Scope setup over the install"
  Write-Output "PASS: $Scope install over the last one wrote the desktop shortcuts on $desktop only and kept the settings"

  $paths = @("$hive\$key") + @($links | ForEach-Object { Join-Path $menu $_; Join-Path $desktop $_ })
  # A QConvoy program running from the folder: exit 7.
  Start-Process -FilePath (Join-Path $dir 'qconvoy-send.exe') | Out-Null
  try {
    Wait-Until { Test-Loaded $dir } "$Scope qconvoy-send.exe loaded nothing from $dir"
    Assert-Refused $Scope $dir $switch $paths 7 "QConvoy is running from $dir." 'with qconvoy-send.exe running'
  } finally {
    Stop-QConvoy $dir
  }
  Write-Output "PASS: with qconvoy-send.exe running from $dir, $Scope setup /S and uninstall /S _?= exited 7 with their messages and changed nothing"

  # LICENSE held open without write or delete sharing, as an editor or viewer may: exit 8.
  $held = [IO.File]::Open((Join-Path $dir 'LICENSE'), 'Open', 'Read', 'Read')
  try {
    Assert-Refused $Scope $dir $switch $paths 8 "another program has LICENSE open in $dir." 'with LICENSE held'
  } finally {
    $held.Dispose()
  }
  Write-Output "PASS: with LICENSE in $dir held open, $Scope setup /S and uninstall /S _?= exited 8 with their messages and changed nothing"

  Invoke-Uninstall $dir $Scope
  if (Test-Path "$hive\$key") { throw "$Scope uninstall left the Installed apps entry" }
  foreach ($path in $paths) {
    if (Test-Path -LiteralPath $path) { throw "$Scope uninstall left $path" }
  }
  if ((Get-RawPath $Scope).Value -ne $pathBefore.Value) { throw "$Scope uninstall did not restore the $Scope Path to its value before the install" }
  if (-not (Test-Path $settingsFile)) { throw "$Scope uninstall removed the per-user settings" }
  Remove-Item -Recurse -Force $settings
  Assert-CmdRuns "$Scope uninstall"
  Write-Output "PASS: $Scope uninstall /S _?= exited 0 and removed every file but uninstall.exe, the shortcuts and the entry, kept the settings, and a .cmd still runs"
}

Test-Scope 'machine'
Test-Scope 'user'
Write-Output 'PASS: each scope added its folder to its own Path once, kept one entry over an upgrade, and the uninstaller restored the Path exactly'

# A user Path longer than an NSIS string (1024 characters): setup appends the folder and the
# uninstaller restores the value unchanged.
$longDir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
$saved = Get-RawPath 'user'
$long = (1..60 | ForEach-Object { "%SystemRoot%\qconvoy-path-check-$_" }) -join ';'
$key = Get-PathKey 'user'
try { $key.SetValue('Path', $long, [Microsoft.Win32.RegistryValueKind]::ExpandString) } finally { $key.Close() }
try {
  $code = Invoke-Setup @('/S', '/USER')
  if ($code -ne 0) { throw "setup /S /USER over a $($long.Length)-character Path exited $code" }
  $after = Get-RawPath 'user'
  if ($after.Value -ne "$long;$longDir") { throw "setup changed a $($long.Length)-character user Path other than appending the folder" }
  if ($after.Kind -ne 'ExpandString') { throw "setup changed the user Path type to $($after.Kind)" }
  Invoke-Uninstall $longDir 'per-user over a long Path'
  if ((Get-RawPath 'user').Value -ne $long) { throw 'uninstall did not restore the long user Path' }
} finally {
  $key = Get-PathKey 'user'
  try {
    if ($null -eq $saved.Kind) { $key.DeleteValue('Path', $false) } else { $key.SetValue('Path', $saved.Value, $saved.Kind) }
  } finally { $key.Close() }
}
Write-Output "PASS: a $($long.Length)-character user Path kept every entry and its type through install and uninstall"

# A user Path ending in ";": setup keeps the ";" last and the uninstaller restores the value
# byte for byte.
$saved = Get-RawPath 'user'
$semicolon = '%SystemRoot%\qconvoy-semicolon-check;'
$key = Get-PathKey 'user'
try { $key.SetValue('Path', $semicolon, [Microsoft.Win32.RegistryValueKind]::ExpandString) } finally { $key.Close() }
try {
  $code = Invoke-Setup @('/S', '/USER')
  if ($code -ne 0) { throw "setup /S /USER over a Path ending in ; exited $code" }
  if ((Get-RawPath 'user').Value -ne "$semicolon$longDir;") { throw "setup wrote the user Path [$((Get-RawPath 'user').Value)] over [$semicolon]" }
  Invoke-Uninstall $longDir 'per-user over a Path ending in ;'
  if ((Get-RawPath 'user').Value -ne $semicolon) { throw "uninstall left the user Path [$((Get-RawPath 'user').Value)], expected [$semicolon]" }
} finally {
  $key = Get-PathKey 'user'
  try {
    if ($null -eq $saved.Kind) { $key.DeleteValue('Path', $false) } else { $key.SetValue('Path', $saved.Value, $saved.Kind) }
  } finally { $key.Close() }
}
Write-Output 'PASS: a user Path ending in ; kept the ; through install and was restored byte for byte'

# Both scopes side by side: the two entries have distinct names, and each uninstaller removes
# only its own install and key.
$machineDir = Join-Path $env:ProgramFiles 'QConvoy'
$userDir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
foreach ($switch in @('/MACHINE', '/USER')) {
  $code = Invoke-Setup @('/S', $switch)
  if ($code -ne 0) { throw "setup /S $switch beside the other scope exited $code" }
}
$machineEntry = Get-ItemProperty "HKLM:\$uninstallKey"
$userEntry = Get-ItemProperty "HKCU:\$userUninstallKey"
if ($machineEntry.DisplayName -ne 'QConvoy' -or $machineEntry.InstallLocation -ne $machineDir) { throw "side by side, the all-users entry is [$($machineEntry.DisplayName)] at [$($machineEntry.InstallLocation)]" }
if ($userEntry.DisplayName -ne 'QConvoy (current user)' -or $userEntry.InstallLocation -ne $userDir) { throw "side by side, the per-user entry is [$($userEntry.DisplayName)] at [$($userEntry.InstallLocation)]" }
Invoke-Uninstall $machineDir 'all-users beside per-user'
if (Test-Path "HKLM:\$uninstallKey") { throw 'all-users uninstall beside a per-user install left its entry' }
if (-not (Test-Path (Join-Path $userDir 'qconvoy.exe'))) { throw "all-users uninstall removed the per-user install in $userDir" }
if ((Get-ItemProperty "HKCU:\$userUninstallKey" -ErrorAction SilentlyContinue).InstallLocation -ne $userDir) { throw 'all-users uninstall removed the per-user entry' }
Invoke-Uninstall $userDir 'per-user'
if (Test-Path "HKCU:\$userUninstallKey") { throw 'per-user uninstall left its entry' }
Write-Output 'PASS: side by side, the entries QConvoy and QConvoy (current user) each removed only their own install'
