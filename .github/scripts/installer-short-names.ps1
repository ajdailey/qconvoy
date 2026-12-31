# Dot-sourced by check-installer.ps1. Setup and the uninstaller use the long name of a folder given
# by its 8.3 name. An uninstall started by that name, or given it after _?=, removes the entry, the
# Path entry and the shortcuts, for all users and for the current user; setup writes the long name
# for a /D= below an 8.3 name; and an entry that holds an 8.3 name, as setup 0.1.0 wrote it, is
# upgraded in place and uninstalled whole.

$shortMachineDir = Join-Path $env:ProgramFiles 'QConvoy Mock Short Names'
$shortUserDir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy Mock Short Names'
$shortParent = Join-Path $env:LOCALAPPDATA 'QConvoy Mock Parent'
$fileSystem = New-Object -ComObject Scripting.FileSystemObject

# $Dir by its 8.3 name, or "" with a line saying so where the volume made none for its last part.
function Get-ShortName([string] $Dir) {
  $short = $fileSystem.GetFolder($Dir).ShortPath
  if ((Split-Path -Leaf $short) -ne (Split-Path -Leaf $Dir)) { return $short }
  Write-Host "SKIP: the volume of $Dir makes no 8.3 names, so the cases that start by one are not run there"
  ''
}

function Get-ScopeKey([string] $Scope) {
  if ($Scope -eq 'machine') { "HKLM:\$uninstallKey" } else { "HKCU:\$userUninstallKey" }
}

function Get-ScopeLinks([string] $Scope) {
  $folder = if ($Scope -eq 'machine') { 'CommonPrograms' } else { 'Programs' }
  $links | ForEach-Object { Join-Path ([Environment]::GetFolderPath($folder)) $_ }
}

function Invoke-ShortSetup([string[]] $Arguments) {
  $code = Invoke-Setup $Arguments
  if ($code -ne 0) { throw "setup $Arguments exited $code" }
}

# Throws unless the entry of $Scope names $Dir and its Path, which was $Before, holds $Dir once more.
function Assert-LongNames([string] $Scope, [string] $Dir, $Before, [string] $What) {
  $entry = Get-ItemProperty (Get-ScopeKey $Scope)
  if ($entry.InstallLocation -cne $Dir) { throw "$What`: the entry names [$($entry.InstallLocation)], expected [$Dir]" }
  if ($entry.QuietUninstallString -cne "`"$Dir\uninstall.exe`" /S") { throw "$What`: QuietUninstallString is [$($entry.QuietUninstallString)]" }
  $added = @(Compare-Object ($Before.Value -split ';' | Where-Object { $_ }) ((Get-RawPath $Scope).Value -split ';' | Where-Object { $_ }))
  if ($added.Count -ne 1 -or $added[0].SideIndicator -ne '=>' -or $added[0].InputObject -cne $Dir) { throw "$What`: the $Scope Path changed by [$($added | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" })], expected [$Dir] added" }
  $target = Get-ShortcutTarget (@(Get-ScopeLinks $Scope)[0])
  if ($target -ne (Join-Path $Dir $linkTargets[$links[0]])) { throw "$What`: a shortcut starts $target" }
}

# Runs $Uninstaller with $Arguments; throws unless it exits 0 with nothing on standard error and
# removes the entry, the shortcuts and the files of the install in $Dir, and the Path is $Before.
function Assert-WholeUninstall([string] $Scope, [string] $Dir, [string] $Uninstaller, [string[]] $Arguments, $Before) {
  $what = "$Uninstaller $Arguments"
  $err = Join-Path $work 'short-names.err'
  $temp = @(Get-TempCopies)
  $process = Start-Wait $Uninstaller $Arguments $err
  $text = "$(Get-Content -LiteralPath $err -Raw)".Trim()
  if ($process.ExitCode -ne 0 -or $text) { throw "$what exited $($process.ExitCode) with [$text]" }
  if (Test-Path (Get-ScopeKey $Scope)) { throw "$what left the $Scope entry" }
  foreach ($link in Get-ScopeLinks $Scope) { if (Test-Path -LiteralPath $link) { throw "$what left $link" } }
  $now = Get-RawPath $Scope
  if ($now.Value -cne $Before.Value) { throw "$what left the $Scope Path [$($now.Value)], expected [$($Before.Value)]" }
  if ($Arguments.Count -gt 1) {
    $left = @(Get-ChildItem -LiteralPath $Dir -Recurse -Force -Name)
    if (($left -join ',') -ne 'uninstall.exe') { throw "$what left [$($left -join ', ')] in $Dir" }
    Remove-Folder $Dir
  }
  Wait-Until { -not (Test-Path -LiteralPath $Dir) } "$what left $Dir"
  Assert-NoTempCopy $temp $what
}

foreach ($case in @(@('machine', '/MACHINE', $shortMachineDir), @('user', '/USER', $shortUserDir))) {
  $scope, $switch, $folder = $case
  $path = Get-RawPath $scope
  Invoke-ShortSetup @('/S', $switch, "/D=$folder")
  Assert-LongNames $scope $folder $path "setup $switch /D=$folder"
  $short = Get-ShortName $folder
  if (-not $short) {
    Assert-WholeUninstall $scope $folder (Join-Path $folder 'uninstall.exe') @('/S') $path
    continue
  }
  Write-Output "$folder is also $short"
  Assert-WholeUninstall $scope $folder (Join-Path $short 'uninstall.exe') @('/S') $path

  Invoke-ShortSetup @('/S', $switch, "/D=$folder")
  Assert-WholeUninstall $scope $folder (Join-Path $short 'uninstall.exe') @('/S', "_?=$short") $path

  # Over the folder by its 8.3 name. A desktop shortcut stays only when setup does not run the
  # uninstaller, which would also remove the service.
  $desktop = Join-Path $(if ($scope -eq 'machine') { $commonDesktop } else { $userDesktop }) $links[0]
  Invoke-ShortSetup @('/S', $switch, '/DESKTOP', "/D=$folder")
  Invoke-ShortSetup @('/S', $switch, "/D=$short")
  Assert-LongNames $scope $folder $path "setup $switch /D=$short"
  if (-not (Test-Path -LiteralPath $desktop)) { throw "setup $switch /D=$short uninstalled $folder first" }

  # The entry and the Path entry as setup 0.1.0 wrote them for /D=$short.
  foreach ($upgrade in @($true, $false)) {
    Set-ItemProperty (Get-ScopeKey $scope) -Name InstallLocation -Value $short
    $key = Get-PathKey $scope
    try {
      $kind = $key.GetValueKind('Path')
      $key.SetValue('Path', (Get-RawPath $scope).Value.Replace($folder, $short), $kind)
    } finally { $key.Close() }
    if (-not $upgrade) { break }
    Invoke-ShortSetup @('/S', $switch)
    Assert-LongNames $scope $folder $path "setup $switch over an entry for $short"
    if (-not (Test-Path -LiteralPath $desktop)) { throw "setup $switch over an entry for $short uninstalled it first" }
  }
  Assert-WholeUninstall $scope $folder (Join-Path $folder 'uninstall.exe') @('/S') $path
  if (Test-Path -LiteralPath $desktop) { throw "the uninstall left $desktop" }
  Write-Output "PASS: $scope uninstall started by $short, with and without _?=$short, removed the entry, the Path entry, the shortcuts and the files; setup over $short, or over an entry that names it, kept the install and wrote the long name"
}

# A new folder below one given by its 8.3 name.
$path = Get-RawPath 'user'
New-Item -ItemType Directory -Path $shortParent | Out-Null
$short = Get-ShortName $shortParent
if ($short) {
  $folder = Join-Path $shortParent 'QConvoy Mock New'
  Invoke-ShortSetup @('/S', '/USER', "/D=$short\QConvoy Mock New")
  Assert-LongNames 'user' $folder $path "setup /USER /D=$short\QConvoy Mock New"
  Invoke-ShortSetup @('/S', '/USER')
  Assert-LongNames 'user' $folder $path 'setup /USER over it'
  Assert-WholeUninstall 'user' $folder (Join-Path $folder 'uninstall.exe') @('/S') $path
  Write-Output "PASS: setup /S /USER /D= a new folder below $short wrote its long name to the entry, the Path and the shortcuts, and an upgrade and the uninstall handled it as one install"
}
Remove-Item -LiteralPath $shortParent -Recurse -Force
