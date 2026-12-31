# Dot-sourced by check-installer.ps1. A portable install writes portable.txt, registers nothing,
# ignores /DESKTOP, runs qconvoy.exe --version, and an install over it keeps qconvoy.toml. Setup
# refuses with exit 2 a regular install into a folder holding portable.txt or qconvoy.toml, and a
# portable copy under Program Files or into a folder holding uninstall.exe. The portable zip
# unpacks to qconvoy\ with portable.txt and runs qconvoy.exe --version.

# Portable: portable.txt, nothing registered, no shortcut, no package.txt.
$portable = Join-Path $work 'QConvoy Portable'
$code = Invoke-Setup @('/S', '/PORTABLE', '/DESKTOP', "/D=$portable")
if ($code -ne 0) { throw "portable setup exited $code" }
Assert-NotRunning $portable 'silent portable setup'
$marker = Join-Path $portable 'portable.txt'
$conf = Join-Path $portable 'qconvoy.toml'
if (-not (Test-Path -PathType Leaf $marker)) { throw 'portable install wrote no portable.txt' }
if (@(Get-Content -LiteralPath $marker).Count -ne 1) { throw 'portable.txt is not one line' }
foreach ($file in @('qconvoy.toml', 'uninstall.exe', 'package.txt')) {
  if (Test-Path (Join-Path $portable $file)) { throw "portable install wrote $file" }
}
foreach ($hive in @('HKLM:', 'HKCU:')) {
  foreach ($key in @($uninstallKey, $userUninstallKey)) {
    if (Test-Path "$hive\$key") { throw "portable install wrote $hive\$key" }
  }
}
foreach ($folder in @((Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'), (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'), $commonDesktop, $userDesktop)) {
  foreach ($link in $links) {
    if (Test-Path (Join-Path $folder $link)) { throw "portable install wrote $(Join-Path $folder $link)" }
  }
}
Assert-Version $portable 'portable install'
Write-Output 'PASS: portable install with /DESKTOP wrote portable.txt and nothing else of its own, registered nothing, wrote no shortcut, and qconvoy.exe --version ran'

Set-Content -LiteralPath $conf -Value 'mock = true'
$code = Invoke-Setup @('/S', '/PORTABLE', "/D=$portable")
if ($code -ne 0) { throw "portable setup over the portable folder exited $code" }
if ((Get-Content -LiteralPath $conf -Raw).Trim() -ne 'mock = true') { throw 'portable upgrade changed qconvoy.toml' }
if (-not (Test-Path $marker)) { throw 'portable upgrade removed portable.txt' }
Write-Output 'PASS: portable install over the folder kept portable.txt and qconvoy.toml'

# A folder holding either marker is portable, so a regular install refuses it; a portable copy
# refuses Program Files and an installed folder.
Remove-Item -LiteralPath $conf
$tomlOnly = Join-Path $work 'QConvoy Toml'
New-Item -ItemType Directory -Path $tomlOnly | Out-Null
New-Item -ItemType File -Path (Join-Path $tomlOnly 'qconvoy.toml') | Out-Null
foreach ($folder in @($portable, $tomlOnly)) {
  $code = Invoke-Setup @('/S', '/USER', "/D=$folder")
  if ($code -ne 2) { throw "a per-user install into $folder exited $code, expected 2" }
  if (Test-Path "HKCU:\$userUninstallKey") { throw "the refused per-user install into $folder wrote its Installed apps entry" }
}
if (Test-Path (Join-Path $tomlOnly 'qconvoy.exe')) { throw "the refused per-user install wrote into $tomlOnly" }
$refused = Join-Path $env:ProgramFiles 'QConvoy Portable'
$code = Invoke-Setup @('/S', '/PORTABLE', "/D=$refused")
if ($code -ne 2) { throw "a portable install under Program Files exited $code, expected 2" }
if (Test-Path $refused) { throw "the refused portable install created $refused" }
$regular = Join-Path $work 'QConvoy Regular'
$code = Invoke-Setup @('/S', '/USER', "/D=$regular")
if ($code -ne 0) { throw "a per-user install into $regular exited $code" }
$code = Invoke-Setup @('/S', '/PORTABLE', "/D=$regular")
if ($code -ne 2) { throw "a portable install into the installed $regular exited $code, expected 2" }
if (Test-Path (Join-Path $regular 'portable.txt')) { throw "the refused portable install wrote portable.txt into $regular" }
Invoke-Uninstall $regular 'per-user into a chosen folder'
Write-Output 'PASS: setup refused a per-user install into a folder holding portable.txt or qconvoy.toml, and a portable copy under Program Files or into an installed folder'
Remove-Item -Recurse -Force $portable, $tomlOnly

# The portable zip.
$unpacked = Join-Path $work 'zip'
Expand-Archive -LiteralPath (Get-Item "dist\qconvoy-*-$env:TARGET-portable.zip").FullName -DestinationPath $unpacked
$tree = Join-Path $unpacked 'qconvoy'
foreach ($file in $programs + @('portable.txt', 'LICENSE', 'NOTICE', 'THIRD-PARTY.txt')) {
  if (-not (Test-Path (Join-Path $tree $file))) { throw "the portable zip lacks qconvoy\$file" }
}
Assert-Version $tree 'portable zip'
Remove-Item -Recurse -Force $unpacked
Write-Output 'PASS: the portable zip unpacks to qconvoy\ with the programs and portable.txt, and qconvoy.exe --version ran'
