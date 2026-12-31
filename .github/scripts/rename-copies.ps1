# Run by installer-elevated.ps1 without administrator rights while an elevated setup or uninstall
# runs. Until $Stop exists, tries to rename each ns*.tmp folder in %TEMP% and Program Files and to
# write an uninstall-worker.exe into it. Writes to $Log one line per folder and result:
# "refused <folder>", "renamed <folder>" or "wrote <folder>". The first line is "ready", or
# "elevated" when this process has administrator rights.
param([string] $Log, [string] $Stop)
$ErrorActionPreference = 'Stop'
$programFiles = [Environment]::GetFolderPath('ProgramFiles')
$parents = @([IO.Path]::GetTempPath().TrimEnd('\'), $programFiles)
$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
$first = 'ready'
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { $first = 'elevated' }
$probe = Join-Path $programFiles "rename-copies-$PID"
try { [IO.Directory]::CreateDirectory($probe) | Out-Null; [IO.Directory]::Delete($probe); $first = 'elevated' } catch { }
[IO.File]::AppendAllText($Log, "$first`n")
$seen = @{}
function Write-Once([string] $Line) {
  if (-not $seen.ContainsKey($Line)) {
    $seen[$Line] = $true
    [IO.File]::AppendAllText($Log, "$Line`n")
  }
}
$n = 0
while (-not [IO.File]::Exists($Stop)) {
  foreach ($parent in $parents) {
    foreach ($dir in [IO.Directory]::GetDirectories($parent, 'ns*.tmp')) {
      try {
        [IO.File]::WriteAllText("$dir\uninstall-worker.exe", 'mock')
        Write-Once "wrote $dir"
      } catch { }
      $n++
      try {
        [IO.Directory]::Move($dir, "$parent\renamed-$PID-$n")
        Write-Once "renamed $dir"
      } catch {
        # A folder deleted meanwhile was not refused.
        if ([IO.Directory]::Exists($dir)) { Write-Once "refused $dir" }
      }
    }
  }
}
