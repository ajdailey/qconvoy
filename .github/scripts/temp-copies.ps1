# Get-TempCopies and Assert-NoTempCopy, dot-sourced by installer-helpers.ps1 and
# installer-screenshots.ps1.

# The NSIS temporary entries (~nsu*, ns*.tmp) in %TEMP% and in Program Files, where an elevated
# setup or uninstall keeps them, each uninstall-worker.exe one folder down in %TEMP%, and each
# PendingFileRenameOperations entry naming one of them, sorted.
function Get-TempCopies {
  $temp = [IO.Path]::GetTempPath()
  $found = @(Get-ChildItem -LiteralPath $temp, $env:ProgramFiles -Force -ErrorAction SilentlyContinue |
      Where-Object { $_.Name -like '~nsu*' -or $_.Name -like 'ns*.tmp' } | ForEach-Object { $_.FullName })
  $found += @(Get-ChildItem -LiteralPath $temp -Directory -Force -ErrorAction SilentlyContinue |
      ForEach-Object { Join-Path $_.FullName 'uninstall-worker.exe' } | Where-Object { Test-Path -LiteralPath $_ })
  $pending = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations
  $found += @($pending | Where-Object { $_ -match '\\(~nsu[^\\]*|ns[^\\]*\.tmp|uninstall-worker\.exe)(\\|$)' } | ForEach-Object { "restart delete of $_" })
  $found | Sort-Object -Unique
}

# Polls for up to 120 s until Get-TempCopies holds no entry $Before lacks; throws naming the
# entries left after $What.
function Assert-NoTempCopy([string[]] $Before, [string] $What) {
  $deadline = (Get-Date).AddSeconds(120)
  while ($true) {
    $left = @(Get-TempCopies | Where-Object { $Before -notcontains $_ })
    if ($left.Count -eq 0) { return }
    if ((Get-Date) -gt $deadline) { throw "$What left temporary entries: $($left -join ', ')" }
    Start-Sleep -Milliseconds 500
  }
}
