# Dot-sourced by check-installer.ps1. An elevated all-users setup and uninstall.exe that cannot
# create a folder in Program Files exit 2 with their message, change nothing and load their plugin
# DLLs from a folder in System32 alone. When System32 refuses a folder too, they exit 2 without
# loading a plugin.
Add-Type -TypeDefinition (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'folder-access.cs'))
$system32 = [Environment]::GetFolderPath('System')

function Get-Dacl([string] $Dir) { (Get-Acl -LiteralPath $Dir).GetSecurityDescriptorSddlForm('Access') }

# Runs $Action while administrators, SYSTEM included, may create no folder in each of $Dirs.
function Invoke-WithoutFolders([string[]] $Dirs, [scriptblock] $Action) {
  $saved = [ordered]@{}
  try {
    foreach ($dir in $Dirs) {
      $saved[$dir] = Get-Dacl $dir
      # FILE_ADD_SUBDIRECTORY, BUILTIN\Administrators
      [FolderAccess]::Set($dir, ($saved[$dir] -replace '^(D:[A-Z]*)', '$1(D;;0x4;;;BA)'))
      $probe = Join-Path $dir "no-folder-$PID"
      $created = $true
      try { [IO.Directory]::CreateDirectory($probe) | Out-Null } catch { $created = $false }
      if ($created) { [IO.Directory]::Delete($probe); throw "the deny ACE on $dir did not refuse a folder" }
    }
    & $Action
  } finally {
    foreach ($dir in $saved.Keys) {
      [FolderAccess]::Set($dir, $saved[$dir])
      if ((Get-Dacl $dir) -ne $saved[$dir]) { throw "the DACL of $dir is $(Get-Dacl $dir), expected $($saved[$dir])" }
    }
  }
}

$code = Invoke-Setup @('/S', '/MACHINE')
if ($code -ne 0) { throw "setup /S /MACHINE before the no-folder cases exited $code" }
$paths = @("HKLM:\$uninstallKey")
$before = Get-InstallState $machineDir $paths
$temp = @(Get-TempCopies)
$err = Join-Path $work 'no-folder.err'
$uninstaller = Join-Path $machineDir 'uninstall.exe'
$runs = @(
  @($setup, @('/S', '/MACHINE'), "QConvoy setup: Setup could not create a folder in $env:ProgramFiles."),
  @($uninstaller, @('/S'), "QConvoy uninstall: could not create a folder in $env:ProgramFiles.")
)
$problems = @()
foreach ($case in @(@('Program Files', @($env:ProgramFiles)), @('Program Files and System32', @($env:ProgramFiles, $system32)))) {
  Invoke-WithoutFolders $case[1] {
    foreach ($run in $runs) {
      $what = "$(Split-Path -Leaf $run[0]) without a folder in $($case[0])"
      $exit = 0
      $null = [ChildHandles]::Run("`"$($run[0])`" $($run[1] -join ' ')", 300, [ref]$exit)
      $plugins = @([ChildHandles]::Dlls | Where-Object { $_ -match '\\ns[^\\]*\.tmp\\' })
      Write-Output "$what exited $exit and loaded [$($plugins -join ', ')] of $([ChildHandles]::Dlls.Count) DLLs"
      if ($exit -ne 2) { $script:problems += "$what exited $exit, expected 2" }
      if ([ChildHandles]::Dlls.Count -eq 0) { $script:problems += "$what`: the debugger saw no DLL" }
      if ($case[1].Count -eq 1) {
        $elsewhere = @($plugins | Where-Object { -not $_.StartsWith("\\?\$system32\ns", [StringComparison]::OrdinalIgnoreCase) })
        if ($elsewhere.Count -gt 0) { $script:problems += "$what loaded $($elsewhere -join ', ')" }
        if ($plugins.Count -eq 0) { $script:problems += "$what loaded no plugin DLL" }
        $process = Start-Wait $run[0] $run[1] $err
        $text = Get-Content -LiteralPath $err -Raw
        if ($process.ExitCode -ne 2 -or -not $text -or -not $text.Contains($run[2])) { $script:problems += "$what exited $($process.ExitCode) and wrote [$text] to standard error" }
      } elseif ($plugins.Count -gt 0) {
        $script:problems += "$what loaded $($plugins -join ', ')"
      }
    }
  }
}
if ($problems.Count -gt 0) { throw ($problems -join '. ') }
if ((Get-InstallState $machineDir $paths) -ne $before) { throw 'setup or uninstall.exe without a temporary folder changed the install' }
Assert-NoTempCopy $temp 'setup and uninstall.exe without a folder in Program Files'
Wait-Until { @(Get-ChildItem -LiteralPath $system32 -Directory -Filter 'ns*.tmp').Count -eq 0 } "a temporary folder stayed in $system32"
Invoke-Uninstall $machineDir 'all-users after the no-folder cases'
Write-Output 'PASS: an elevated setup and uninstall.exe that could not create a folder in Program Files exited 2 with their message, loaded plugin DLLs from System32 alone, and none when System32 refused a folder too'
