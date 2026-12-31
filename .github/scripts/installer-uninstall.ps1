# Dot-sourced by check-installer.ps1. Every program setup and the uninstaller start inherits only
# its output file, and the uninstaller's temporary copy no file. With LICENSE undeletable through
# the delete retry, the uninstaller exits $leftFilesExit naming LICENSE, keeps the entry and
# queues no restart delete, and a second run after LICENSE becomes deletable completes. With
# uninstall.exe undeletable, the uninstaller run not in place exits $leftFilesExit, keeps it and
# the entry and queues no restart delete for it. Run not in place with qconvoy-send.exe running,
# it exits 7 and changes nothing, then exits 0 with the entry gone, and uninstall.exe and the
# folder follow.

# Inherited handles: each program setup and the uninstaller start holds, at its creation, at most
# one disk file, its output file, and no handle of another type, so not the inheritable marker
# handle this script passes them. A console reference is a File handle without a path and passes.
# Setup starts PowerShell for the Path; uninstall.exe starts its temporary uninstall-worker.exe,
# which holds no disk file, and that starts qconvoy.exe service remove and PowerShell. On arm64,
# each also starts the EndPlugins PowerShell, which holds no disk file. A conhost.exe the console
# subsystem starts is logged only.
$marker = [IO.File]::Open((Join-Path $work 'inherit.marker'), 'Create', 'ReadWrite', 'None')
try {
  if (-not [ChildHandles]::SetHandleInformation($marker.SafeFileHandle.DangerousGetHandle(), 1, 1)) { throw 'could not make the marker handle inheritable' }
  $started = @()
  foreach ($run in @(@("`"$setup`" /S /USER", 'setup /S /USER'), @("`"$userDir\uninstall.exe`" /S _?=$userDir", 'uninstall /S _?='))) {
    $exit = 0
    $children = [ChildHandles]::Run($run[0], 300, [ref]$exit)
    if ($exit -ne 0) { throw "$($run[1]) under the debugger exited $exit" }
    if ($children.Count -eq 0) { throw "$($run[1]) started no program" }
    foreach ($child in $children) {
      $held = $child.Handles -join '; '
      $name = Split-Path -Leaf $child.Image
      Write-Output "$($run[1]) started $($child.Image) holding $held"
      if ($name -eq 'conhost.exe') { continue }
      $disk = @($child.Handles | Where-Object { $_ -match '^[0-9a-f]+ File \S' })
      $other = @($child.Handles | Where-Object { $_ -notmatch '^[0-9a-f]+ File( |$)' })
      if ($name -eq 'uninstall-worker.exe') {
        if ($disk.Count -gt 0 -or $other.Count -gt 0) { throw "$($run[1]) started $($child.Image) holding [$held], expected no file" }
        continue
      }
      if ($disk.Count -gt 1 -or @($disk | Where-Object { $_ -notmatch '\\run\.out$' }).Count -gt 0 -or $other.Count -gt 0) { throw "$($run[1]) started $($child.Image) holding [$held], expected its output file at most" }
      if ($disk.Count -eq 1) { $started += $name }
    }
  }
  if ($started -notcontains 'qconvoy.exe') { throw "setup and the uninstaller started [$($started -join ', ')], no qconvoy.exe" }
} finally {
  $marker.Dispose()
}
$left = @(Get-ChildItem -LiteralPath $userDir -Recurse -Force -Name)
if (($left -join ',') -ne 'uninstall.exe') { throw "uninstall under the debugger left [$($left -join ', ')] in $userDir" }
Remove-Folder $userDir
Write-Output "PASS: every program setup and the uninstaller started ($($started -join ', ')) inherited its output file only"

# LICENSE undeletable for the whole delete retry: deny ACEs for Everyone on DELETE of the file
# and on deleting entries of the folder. The held-file check counts only a sharing violation, so
# it passes (the DELETE open fails with access denied), and every delete of LICENSE fails. A
# mapped view does not block the delete: Windows unlinks it (measured on windows-2025). The
# uninstaller exits $leftFilesExit naming LICENSE and keeps the entry; once the ACEs are
# removed, a second uninstall completes.
$code = Invoke-Setup @('/S', '/USER')
if ($code -ne 0) { throw "setup /S /USER before the undeletable-file case exited $code" }
$license = Join-Path $userDir 'LICENSE'
$everyone = New-Object Security.Principal.SecurityIdentifier('S-1-1-0')
$denied = @(
  @($license, (New-Object Security.AccessControl.FileSystemAccessRule($everyone, 'Delete', 'Deny'))),
  @($userDir, (New-Object Security.AccessControl.FileSystemAccessRule($everyone, 'DeleteSubdirectoriesAndFiles', 'Deny')))
)
try {
  foreach ($entry in $denied) {
    $acl = Get-Acl -LiteralPath $entry[0]
    $acl.AddAccessRule($entry[1])
    Set-Acl -LiteralPath $entry[0] -AclObject $acl
  }
  $err = Join-Path $work 'left.err'
  $started = Get-Date
  $temp = @(Get-TempCopies)
  $process = Start-Wait (Join-Path $userDir 'uninstall.exe') @('/S', "_?=$userDir") $err
  $elapsed = ((Get-Date) - $started).TotalSeconds
  $seconds = [int]$elapsed
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne $leftFilesExit) { throw "uninstall with LICENSE undeletable exited $($process.ExitCode) after $seconds s, expected $leftFilesExit`: $text" }
  if (-not $text -or -not $text.Contains("QConvoy uninstall: could not delete LICENSE in $userDir.")) { throw "uninstall with LICENSE undeletable wrote [$text] to standard error" }
  if ($elapsed -lt 10) { throw "uninstall with LICENSE undeletable exited after $seconds s, before the 10 s retry" }
  $left = @(Get-ChildItem -LiteralPath $userDir -Force -Name | Sort-Object)
  $kept = @('LICENSE', 'uninstall-worker.exe', 'uninstall.exe') | Sort-Object
  if (($left -join ',') -ne ($kept -join ',')) { throw "uninstall with LICENSE undeletable left [$($left -join ', ')] in $userDir" }
  if ((Get-ItemProperty "HKCU:\$userUninstallKey" -ErrorAction SilentlyContinue).InstallLocation -ne $userDir) { throw 'uninstall with LICENSE undeletable removed the Installed apps entry' }
  $pending = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations
  if (@($pending | Where-Object { $_ -and $_.EndsWith($license, [StringComparison]::OrdinalIgnoreCase) }).Count -gt 0) { throw 'uninstall with LICENSE undeletable queued it for deletion at restart' }
  Assert-NoTempCopy $temp 'uninstall with LICENSE undeletable'
} finally {
  foreach ($entry in $denied) {
    if (Test-Path -LiteralPath $entry[0]) {
      $acl = Get-Acl -LiteralPath $entry[0]
      $null = $acl.RemoveAccessRule($entry[1])
      Set-Acl -LiteralPath $entry[0] -AclObject $acl
    }
  }
}
Invoke-Uninstall $userDir 'per-user after LICENSE became deletable'
if (Test-Path "HKCU:\$userUninstallKey") { throw 'the second uninstall left the per-user entry' }
Write-Output "PASS: with LICENSE undeletable, uninstall /S _?= exited $leftFilesExit after $seconds s naming LICENSE, kept the uninstaller and the entry, queued no restart delete, and a second uninstall after the ACEs were removed removed the rest"

# uninstall.exe undeletable the same way, the uninstaller run as Installed apps runs it, not in
# place: it exits $leftFilesExit naming uninstall.exe, removes every other installed file, keeps
# uninstall.exe, uninstall-worker.exe and the entry, and queues no restart delete for
# uninstall.exe, which the entry still runs.
$code = Invoke-Setup @('/S', '/USER')
if ($code -ne 0) { throw "setup /S /USER before the undeletable uninstall.exe case exited $code" }
$uninstaller = Join-Path $userDir 'uninstall.exe'
$denied = @(
  @($uninstaller, (New-Object Security.AccessControl.FileSystemAccessRule($everyone, 'Delete', 'Deny'))),
  @($userDir, (New-Object Security.AccessControl.FileSystemAccessRule($everyone, 'DeleteSubdirectoriesAndFiles', 'Deny')))
)
try {
  foreach ($entry in $denied) {
    $acl = Get-Acl -LiteralPath $entry[0]
    $acl.AddAccessRule($entry[1])
    Set-Acl -LiteralPath $entry[0] -AclObject $acl
  }
  $err = Join-Path $work 'left-uninstaller.err'
  $temp = @(Get-TempCopies)
  $process = Start-Wait $uninstaller @('/S') $err
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne $leftFilesExit) { throw "uninstall with uninstall.exe undeletable exited $($process.ExitCode), expected $leftFilesExit`: $text" }
  if (-not $text -or -not $text.Contains("QConvoy uninstall: could not delete uninstall.exe in $userDir.")) { throw "uninstall with uninstall.exe undeletable wrote [$text] to standard error" }
  $left = @(Get-ChildItem -LiteralPath $userDir -Recurse -Force -Name | Sort-Object)
  $kept = @('uninstall-worker.exe', 'uninstall.exe') | Sort-Object
  if (($left -join ',') -ne ($kept -join ',')) { throw "uninstall with uninstall.exe undeletable left [$($left -join ', ')] in $userDir" }
  if ((Get-ItemProperty "HKCU:\$userUninstallKey" -ErrorAction SilentlyContinue).InstallLocation -ne $userDir) { throw 'uninstall with uninstall.exe undeletable removed the Installed apps entry' }
  $pending = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations
  if (@($pending | Where-Object { $_ -and $_.EndsWith('\QConvoy\uninstall.exe', [StringComparison]::OrdinalIgnoreCase) }).Count -gt 0) { throw 'uninstall with uninstall.exe undeletable queued it for deletion at restart' }
  Assert-NoTempCopy $temp 'uninstall with uninstall.exe undeletable'
} finally {
  foreach ($entry in $denied) {
    if (Test-Path -LiteralPath $entry[0]) {
      $acl = Get-Acl -LiteralPath $entry[0]
      $null = $acl.RemoveAccessRule($entry[1])
      Set-Acl -LiteralPath $entry[0] -AclObject $acl
    }
  }
}
Invoke-Uninstall $userDir 'per-user after uninstall.exe became deletable'
if (Test-Path "HKCU:\$userUninstallKey") { throw 'the uninstall after uninstall.exe became deletable left the per-user entry' }
Write-Output "PASS: with uninstall.exe undeletable, the uninstaller run not in place exited $leftFilesExit naming it, removed every other installed file, kept the uninstaller and the entry, queued no restart delete for uninstall.exe, and the kept uninstaller removed the rest"

# The uninstaller run not in place, as Installed apps and a deployment tool run it, exits with
# its temporary copy's exit code: 7 with qconvoy-send.exe running, changing nothing, then 0 with
# the entry gone, and uninstall.exe and the folder gone after it exits.
$code = Invoke-Setup @('/S', '/USER')
if ($code -ne 0) { throw "setup /S /USER before the not-in-place uninstall exited $code" }
$uninstaller = Join-Path $userDir 'uninstall.exe'
$paths = @("HKCU:\$userUninstallKey")
$err = Join-Path $work 'plain.err'
Start-Process -FilePath (Join-Path $userDir 'qconvoy-send.exe') | Out-Null
try {
  Wait-Until { Test-Loaded $userDir } "qconvoy-send.exe loaded nothing from $userDir"
  $before = Get-InstallState $userDir $paths
  $temp = @(Get-TempCopies)
  $process = Start-Wait $uninstaller @('/S') $err
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne 7) { throw "uninstall /S with qconvoy-send.exe running exited $($process.ExitCode), expected 7`: $text" }
  if (-not $text -or -not $text.Contains("QConvoy uninstall: QConvoy is running from $userDir.")) { throw "uninstall /S with qconvoy-send.exe running wrote [$text] to standard error" }
  if ((Get-InstallState $userDir $paths) -ne $before) { throw 'uninstall /S with qconvoy-send.exe running changed the install' }
  Assert-NoTempCopy $temp 'uninstall /S with qconvoy-send.exe running'
} finally {
  Stop-QConvoy $userDir
}
$temp = @(Get-TempCopies)
$process = Start-Wait $uninstaller @('/S') $err
$text = Get-Content -LiteralPath $err -Raw
if ($process.ExitCode -ne 0) { throw "uninstall /S after qconvoy-send.exe exited $($process.ExitCode)`: $text" }
if (Test-Path "HKCU:\$userUninstallKey") { throw 'uninstall /S exited 0 and left the per-user entry' }
Wait-Until { -not (Test-Path -LiteralPath $userDir) } "uninstall /S exited 0 and left $userDir"
$pending = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations
if (@($pending | Where-Object { $_ -and $_.EndsWith('\QConvoy\uninstall.exe', [StringComparison]::OrdinalIgnoreCase) }).Count -gt 0) { throw 'uninstall /S queued uninstall.exe for deletion at restart' }
Assert-NoTempCopy $temp 'uninstall /S after qconvoy-send.exe'
Write-Output 'PASS: run not in place, uninstall /S exited 7 with qconvoy-send.exe running and changed nothing, then exited 0 with the entry gone, removed uninstall.exe, the folder and its temporary copy, and queued no restart delete'
