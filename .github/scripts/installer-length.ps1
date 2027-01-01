# Dot-sourced by check-installer.ps1. In each scope, in an install folder of 200 characters,
# uninstall.exe names the most characters it takes, exits 2 for one more and changes nothing, and
# uninstalls with exactly as many. It refuses a line that NSIS cuts, whose /S comes last, without a
# message box. Setup upgrades that install in place, and from the folder into another one.

# Runs $Uninstaller with $Line; throws unless it exits 2 with the message, writes nothing and leaves
# $State. Returns the most characters it takes.
function Assert-TooLong([string] $Uninstaller, [string] $Line, [string] $Dir, [string[]] $Paths) {
  $err = Join-Path $work 'length.err'
  $temp = @(Get-TempCopies)
  $before = Get-InstallState $Dir $Paths
  $process = Start-Wait $Uninstaller @($Line) $err
  $text = "$(Get-Content -LiteralPath $err -Raw)".Trim()
  $what = "$Uninstaller with $($Line.Length) characters"
  if ($process.ExitCode -ne 2 -or $text -notmatch '^QConvoy uninstall: the command line is too long\. Give at most (\d+) characters after uninstall\.exe\.$') { throw "$what exited $($process.ExitCode) with [$text]" }
  $most = [int] $Matches[1]
  if ((Get-InstallState $Dir $Paths) -ne $before) { throw "$what changed the install" }
  Assert-NoTempCopy $temp $what
  $most
}

foreach ($case in @(@('machine', '/MACHINE', $env:ProgramFiles, "HKLM:\$uninstallKey"), @('user', '/USER', $env:LOCALAPPDATA, "HKCU:\$userUninstallKey"))) {
  $scope, $switch, $parent, $key = $case
  $path = Get-RawPath $scope
  $folder = (Join-Path $parent 'QConvoy Mock Long Name ').PadRight(200, 'x')
  $other = Join-Path $parent 'QConvoy Mock Other'
  $uninstaller = Join-Path $folder 'uninstall.exe'
  # Setup into the folder, then over it.
  foreach ($arguments in @(@('/S', $switch, "/D=$folder"), @('/S', $switch))) {
    $code = Invoke-Setup $arguments
    if ($code -ne 0) { throw "setup $arguments exited $code" }
    if ((Get-ItemProperty $key).InstallLocation -cne $folder) { throw "setup $arguments registered $((Get-ItemProperty $key).InstallLocation)" }
  }
  $code = Invoke-Setup @('/S', $switch, "/D=$other")
  if ($code -ne 0) { throw "setup $switch out of the long folder exited $code" }
  Assert-Moved $folder "setup $switch out of the long folder"
  $code = Invoke-Setup @('/S', $switch, "/D=$folder")
  if ($code -ne 0) { throw "setup $switch back into the long folder exited $code" }
  Assert-Moved $other "setup $switch back into the long folder"

  $paths = @($key, $folder)
  $most = Assert-TooLong $uninstaller ('/S /MOCK='.PadRight(1500, 'x') + ' /S') $folder $paths
  $again = Assert-TooLong $uninstaller ('/MOCK='.PadRight(1500, 'x') + ' /S') $folder $paths
  if ($again -ne $most) { throw "uninstall.exe named $most, then $again characters" }
  # 1023 characters hold the copy's path, these and the folder.
  if ($most -lt 255 -or $most -gt 800) { throw "uninstall.exe takes $most characters in a folder of 200" }
  $null = Assert-TooLong $uninstaller ('/S /MOCK='.PadRight($most + 1, 'x')) $folder $paths
  $process = Start-Wait $uninstaller @('/S /MOCK='.PadRight($most, 'x')) (Join-Path $work 'length.err')
  if ($process.ExitCode -ne 0) { throw "$uninstaller with $most characters exited $($process.ExitCode): $(Get-Content -LiteralPath (Join-Path $work 'length.err') -Raw)" }
  Wait-Until { -not (Test-Path -LiteralPath $folder) } "the uninstaller with $most characters left $folder"
  if (Test-Path $key) { throw "the uninstaller with $most characters left $key" }
  if ((Get-RawPath $scope).Value -cne $path.Value) { throw "the uninstaller with $most characters left the $scope Path [$((Get-RawPath $scope).Value)]" }
  Write-Output "PASS: $scope setup upgraded an install in a folder of 200 characters and moved it; its uninstaller refused $($most + 1) characters and more with exit 2, changed nothing, and uninstalled with $most"
}
