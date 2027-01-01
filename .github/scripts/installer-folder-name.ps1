# Dot-sourced by check-installer.ps1 after installer-release.ps1, whose setup of release 0.1.0 it
# uses. In each scope, setup exits 2 for a folder whose name, or whose parent's, holds a ";" or a
# "%", and writes nothing. An install that 0.1.0 made in such a folder is upgraded in place, moved to
# another folder and uninstalled whole, its Path entry included. A portable copy goes in one.

foreach ($case in @(@('machine', '/MACHINE', $env:ProgramFiles, "HKLM:\$uninstallKey"), @('user', '/USER', $env:LOCALAPPDATA, "HKCU:\$userUninstallKey"))) {
  $scope, $switch, $parent, $key = $case
  $other = Join-Path $parent 'QConvoy Mock Other'
  foreach ($name in @('QConvoy; Mock', 'QConvoy %OS% Mock', 'QConvoy; Mock\Mock Folder')) {
    $folder = Join-Path $parent $name
    $top = Join-Path $parent ($name -split '\\')[0]
    $path = Get-RawPath $scope
    $err = Join-Path $work 'folder-name.err'
    $process = Start-Wait $setup @('/S', $switch, "/D=$folder") $err
    $text = "$(Get-Content -LiteralPath $err -Raw)".Trim()
    if ($process.ExitCode -ne 2 -or $text -cne "QConvoy setup: QConvoy cannot be installed in $folder, because Windows cannot use a folder with a ; or % in Path. Choose a folder without them.") { throw "setup $switch /D=$folder exited $($process.ExitCode) with [$text]" }
    if ((Test-Path -LiteralPath $top) -or (Test-Path $key) -or (Get-RawPath $scope).Value -cne $path.Value) { throw "the refused setup $switch /D=$folder wrote $top, its entry or the Path" }

    foreach ($move in @($false, $true)) {
      $code = (Start-Wait $oldSetup @('/S', $switch, "/D=$folder")).ExitCode
      if ($code -ne 0) { throw "setup $old $switch /D=$folder exited $code" }
      $added = (Get-RawPath $scope).Value
      # By its entry, then by /D=.
      foreach ($arguments in @(@('/S', $switch), @('/S', $switch, "/D=$folder"))) {
        $code = Invoke-Setup $arguments
        if ($code -ne 0) { throw "setup $arguments over $old in $folder exited $code" }
        Assert-Version $folder "$scope upgrade in $folder"
        if ((Get-ItemProperty $key).InstallLocation -cne $folder) { throw "setup $arguments registered $((Get-ItemProperty $key).InstallLocation)" }
        $now = (Get-RawPath $scope).Value
        if ($now -cne $added) { throw "setup $arguments over $old in $folder changed the $scope Path [$added] to [$now]" }
      }
      if ($move) {
        $code = Invoke-Setup @('/S', $switch, "/D=$other")
        if ($code -ne 0) { throw "setup $switch from $folder to $other exited $code" }
        Assert-Moved $folder "setup $switch from $folder to $other"
      }
      $exit = 0
      $null = [ChildHandles]::Run((Get-ItemProperty $key).QuietUninstallString, 300, [ref] $exit)
      if ($exit -ne 0) { throw "the uninstall after $folder exited $exit" }
      Wait-Until { -not (Test-Path -LiteralPath $folder) -and -not (Test-Path -LiteralPath $other) } "the uninstall left $folder or $other"
      if (Test-Path $key) { throw "the uninstall after $folder left its entry" }
      $now = (Get-RawPath $scope).Value
      if ($now -cne $path.Value) { throw "the uninstall after $folder left the $scope Path [$now], expected [$($path.Value)]" }
    }
    if (Test-Path -LiteralPath $top) { Remove-Folder $top }
  }
  Write-Output "PASS: $scope setup refused a folder with a ; or % with exit 2 and wrote nothing; an install of $old in one was upgraded, moved and uninstalled, its Path entry included"
}

# A new folder below such a folder, given by its 8.3 name.
$marked = Join-Path $env:LOCALAPPDATA 'QConvoy; Mock Parent'
New-Item -ItemType Directory -Path $marked | Out-Null
$short = Get-ShortName $marked
if ($short) {
  $process = Start-Wait $setup @('/S', '/USER', "/D=$short\Mock Folder") $err
  $text = "$(Get-Content -LiteralPath $err -Raw)".Trim()
  if ($process.ExitCode -ne 2 -or -not $text.Contains("cannot be installed in $marked,")) { throw "setup /D=$short\Mock Folder exited $($process.ExitCode) with [$text]" }
  if (Get-ChildItem -LiteralPath $marked -Force) { throw "the refused setup wrote in $marked" }
  Write-Output "PASS: setup refused a new folder below $short, the 8.3 name of $marked"
}

$code = Invoke-Setup @('/S', '/PORTABLE', "/D=$marked")
if ($code -ne 0) { throw "setup /PORTABLE /D=$marked exited $code" }
Assert-Version $marked 'portable'
Remove-Folder $marked
Write-Output 'PASS: setup made a portable copy in a folder with a ;'
