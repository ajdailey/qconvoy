# Get-TempCopies and Assert-NoTempCopy, dot-sourced by check-installer.ps1 and
# installer-screenshots.ps1.

# The NSIS temporary entries in %TEMP% (~nsu*, ns*.tmp), each uninstall-worker.exe one folder
# down, and each PendingFileRenameOperations entry naming one of them, sorted.
function Get-TempCopies {
  $temp = [IO.Path]::GetTempPath()
  $found = @(Get-ChildItem -LiteralPath $temp -Force -ErrorAction SilentlyContinue |
      Where-Object { $_.Name -like '~nsu*' -or $_.Name -like 'ns*.tmp' } | ForEach-Object { $_.FullName })
  $found += @(Get-ChildItem -LiteralPath $temp -Directory -Force -ErrorAction SilentlyContinue |
      ForEach-Object { Join-Path $_.FullName 'uninstall-worker.exe' } | Where-Object { Test-Path -LiteralPath $_ })
  $pending = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations
  $found += @($pending | Where-Object { $_ -match '\\(~nsu[^\\]*|ns[^\\]*\.tmp|uninstall-worker\.exe)(\\|$)' } | ForEach-Object { "restart delete of $_" })
  $found | Sort-Object -Unique
}

# True when $Entry, from Get-TempCopies, is an NSIS plugin folder: a folder holding only .dll
# files, a .dll in one, or a restart delete of either. On windows-11-arm, NSIS's own
# $PLUGINSDIR clean-up at exit fails on its plugin DLLs and queues them for deletion at restart,
# for setup as well as the uninstaller (measured at 043331c).
function Test-PluginFolder([string] $Entry) {
  $path = $Entry -replace '^restart delete of \*?\d*\\\?\?\\', ''
  if ($path -match '\\uninstall-worker\.exe$') { return $false }
  if ($path -match '\.dll$') { return $true }
  if ($Entry.StartsWith('restart delete of ')) { return $true }
  $files = @(Get-ChildItem -LiteralPath $path -Force -ErrorAction SilentlyContinue)
  $files.Count -gt 0 -and @($files | Where-Object { $_.PSIsContainer -or $_.Name -notlike '*.dll' }).Count -eq 0
}

# Polls for up to 120 s until Get-TempCopies holds no entry $Before lacks, an NSIS plugin folder
# (Test-PluginFolder) aside; throws naming the entries left after $What. Logs each plugin folder
# entry left.
function Assert-NoTempCopy([string[]] $Before, [string] $What) {
  $deadline = (Get-Date).AddSeconds(120)
  while ($true) {
    $new = @(Get-TempCopies | Where-Object { $Before -notcontains $_ })
    $left = @($new | Where-Object { -not (Test-PluginFolder $_) })
    if ($left.Count -eq 0) { break }
    if ((Get-Date) -gt $deadline) { throw "$What left in %TEMP%: $($left -join ', ')" }
    Start-Sleep -Milliseconds 500
  }
  foreach ($entry in $new) { Write-Output "NOTE: $What left the NSIS plugin folder entry $entry" }
}
