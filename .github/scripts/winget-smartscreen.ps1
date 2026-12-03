# Defines Test-SmartScreenBlock for winget-install-test.ps1; dot-source it.

# Returns true when $Running, every running process, includes CHXSmartScreen.exe and $Started,
# the processes started after winget, has none whose name contains $Setup: winget started no
# setup while SmartScreen runs. SmartScreen can predate winget, since it stays up after an
# earlier scope's timeout.
function Test-SmartScreenBlock([object[]] $Running, [object[]] $Started, [string] $Setup) {
  foreach ($process in $Started) {
    if ($process.Name -like "*$Setup*") { return $false }
  }
  foreach ($process in $Running) {
    if ($process.Name -eq 'CHXSmartScreen.exe') { return $true }
  }
  return $false
}
