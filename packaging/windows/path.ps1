# Adds the QConvoy folder to the user or machine Path, or removes it. Setup
# and the uninstaller run it through Invoke-Expression and pass:
#   QCONVOY_PATH_DIR     the folder
#   QCONVOY_PATH_ACTION  add or remove
#   QCONVOY_PATH_SCOPE   user (HKCU\Environment) or machine (the system Path)
# The value is read and written through the registry API as stored: its type
# (REG_EXPAND_SZ or REG_SZ) is kept, %variables% stay unexpanded, and no length
# limit applies. Add appends the folder unless an entry already names it,
# keeping a trailing ";" last so remove restores the value byte for byte;
# remove drops only the entries that name it; every other entry, empty ones
# included, stays as it was. Entries compare case-insensitively, ignoring a
# trailing backslash.
$ErrorActionPreference = 'Stop'
$dir = $env:QCONVOY_PATH_DIR.TrimEnd('\')
if (-not $dir) { throw 'QCONVOY_PATH_DIR is empty' }
if ($env:QCONVOY_PATH_SCOPE -eq 'machine') {
    $key = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey(
        'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', $true)
} else {
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
}
try {
    $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
    if ($key.GetValueNames() -contains 'Path') { $kind = $key.GetValueKind('Path') }
    $old = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $parts = @()
    if ($old -ne '') { $parts = $old -split ';' }
    $keep = @($parts | Where-Object { $_.TrimEnd('\') -ne $dir })
    if ($env:QCONVOY_PATH_ACTION -eq 'add') {
        if ($keep.Count -ne $parts.Count) { return }
        if ($old -eq '') { $new = $dir }
        elseif ($old.EndsWith(';')) { $new = $old + $dir + ';' }
        else { $new = $old + ';' + $dir }
    } elseif ($env:QCONVOY_PATH_ACTION -eq 'remove') {
        if ($keep.Count -eq $parts.Count) { return }
        $new = $keep -join ';'
    } else {
        throw "QCONVOY_PATH_ACTION is $env:QCONVOY_PATH_ACTION"
    }
    $key.SetValue('Path', $new, $kind)
} finally {
    $key.Close()
}
