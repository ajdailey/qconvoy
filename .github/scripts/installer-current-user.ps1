# Dot-sourced by installer-split-token.ps1, whose account, folder and scripts it uses. An elevated
# setup for the current user or portable does the whole installation without administrator rights:
# the account, not Administrators, owns every file, shortcut and registry key; a folder that only
# administrators can write is refused with exit 2; the switches, exit code and message pass between
# the two starts, and a setup file that only administrators can read works. The same holds for a
# scheduled task with no window, and for the type page, whose second start opens on the folder page.
# The Path setup edits is that of the account it runs as. An uninstall by another administrator
# leaves that Path and the Installed apps entry and says so, silent and on its last page, unless its
# caller gave _?=; the uninstalling account's own install elsewhere keeps its entry and shortcuts.

# Runs with administrator rights and writes current-user.json beside itself.
$currentUserScript = @'
$ErrorActionPreference = 'Stop'
$result = [ordered]@{}
try {
  . (Join-Path $PSScriptRoot 'shared.ps1')
  . (Join-Path $PSScriptRoot 'owners.ps1')
  . (Join-Path $PSScriptRoot 'pages.ps1')
  $result.elevationType = $elevationType
  $result.sid = $sid
  $closed = Join-Path $PSScriptRoot 'closed'
  $open = Join-Path $PSScriptRoot 'admins'
  foreach ($folder in @(@($closed, @('*S-1-5-32-544:(OI)(CI)F')), @($open, @('*S-1-5-32-544:(OI)(CI)F', '*S-1-5-32-545:(OI)(CI)RX')))) {
    New-Item -ItemType Directory -Path $folder[0] | Out-Null
    & icacls.exe $folder[0] /inheritance:r /grant:r $folder[1] | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
  }

  $path = Get-UserPath
  $result.setup = Invoke-Program $setup @('/S', '/USER', '/DESKTOP')
  $result.setupPath = Compare-UserPath $path $dir
  $result.setupOwners = Get-OtherOwners (@($dir, $userKey) + $links + $desktopLinks)
  $held = [IO.File]::Open((Join-Path $dir 'LICENSE'), 'Open', 'Read', 'Read')
  try { $result.heldSetup = Invoke-Program $setup @('/S') } finally { $held.Dispose() }
  # A program that Administrators own, as an install made with administrator rights left it.
  $program = Join-Path $dir 'qconvoy.exe'
  Remove-Item -LiteralPath $program
  Copy-Item -LiteralPath $mock -Destination $program
  $result.programOwner = (Get-Acl -LiteralPath $program).GetOwner([Security.Principal.SecurityIdentifier]).Value
  $result.overSetup = Invoke-Program $setup @('/S', '/USER')
  $result.version = (& $program --version | Out-String).Trim()
  $result.adminsUser = Invoke-Program $setup @('/S', '/USER', "/D=$open\QConvoy User")
  $result.adminsPortable = Invoke-Program $setup @('/S', '/PORTABLE', "/D=$open\QConvoy Portable")
  $result.adminsLeft = @(Get-ChildItem -LiteralPath $open -Force -Name) -join ', '
  $result.stillElevated = Invoke-Program $setup @('/S', '/USER', '/LIMITED')
  $result.entry = (Get-ItemProperty $userKey).InstallLocation -eq $dir

  Copy-Item -LiteralPath $setup -Destination $closed
  $spaced = Join-Path $userHome 'QConvoy Mock Folder'
  # Setup's copy for the second start: none for the refused run, one for the run after it.
  $watcher = New-Object IO.FileSystemWatcher $env:ProgramFiles, 'qconvoy-setup.exe'
  $watcher.IncludeSubdirectories = $true
  $watcher.InternalBufferSize = 65536
  Register-ObjectEvent -InputObject $watcher -EventName Created -SourceIdentifier copies
  $watcher.EnableRaisingEvents = $true
  $result.quoted = Invoke-Program $setup @('/S', '/USER', "/D=`"$spaced`"")
  $result.quotedLeft = Test-Path -LiteralPath $spaced
  $result.closedSetup = Invoke-Program (Join-Path $closed 'setup.exe') @('/S', '/USER', "/D=$spaced")
  $null = Wait-Event -SourceIdentifier copies -Timeout 60
  $result.copies = @(Get-Event -SourceIdentifier copies).Count
  $watcher.Dispose()
  $result.closedPath = Compare-UserPath $path $spaced
  $result.closedOwners = Get-OtherOwners (@($spaced, $userKey) + $links)
  $result.closedReplaced = -not (Test-Path -LiteralPath $dir)
  $result.closedUninstall = Invoke-Program (Join-Path $spaced 'uninstall.exe') @('/S')
  $result.closedGone = Test-Gone $spaced
  $result.closedUninstallPath = Compare-UserPath $path ''

  $portable = Join-Path $userHome 'QConvoy Mock Portable'
  $result.portable = Invoke-Program $setup @('/S', '/PORTABLE', "/D=$portable")
  $result.portableOwners = Get-OtherOwners @($portable, (Join-Path $portable 'portable.txt'))
  Remove-Item -Recurse -Force -LiteralPath $portable

  $process = Start-Process -FilePath $setup -ArgumentList '/DESKTOP', "/D=$spaced" -PassThru
  $null = $process.Handle
  $first = Wait-Setup ([IntPtr]::Zero)
  $page = ''
  do { $page = Wait-Page $first $page } until ([SetupPages]::Next($first, 'For &me only'))
  $second = Wait-Setup $first
  $page = Wait-Page $second ''
  $result.folderPage = $page
  $result.folderBack = [SetupPages]::BackEnabled($second)
  $result.firstShown = [SetupPages]::IsWindowVisible($first)
  # On the last page this clears the box that starts QConvoy Send.
  while (-not [SetupPages]::Next($second, '&Run QConvoy Send')) { $page = Wait-Page $second $page }
  if (-not $process.WaitForExit(120000)) { throw 'setup did not end after its last page' }
  $result.pages = "$($process.ExitCode)"
  $result.pagesPath = Compare-UserPath $path $spaced
  $result.pagesOwners = Get-OtherOwners (@($spaced, $userKey) + $links + $desktopLinks)
  $result.pagesUninstall = Invoke-Program (Join-Path $spaced 'uninstall.exe') @('/S')
  $result.pagesGone = Test-Gone $spaced
  $result.pagesUninstallPath = Compare-UserPath $path ''
  # For the uninstall by another account.
  $result.lastSetup = Invoke-Program $setup @('/S', '/USER')
} catch {
  $result.error = "$_"
}
$result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'current-user.json')
'@

# Runs with administrator rights after another account uninstalled from the folder @DIR@, and writes
# after.json beside itself: setup without /D= installs in that folder again, and the uninstaller then
# removes the entry and the Path entry. @NEXT@, if any, is the /D= of a further install.
$afterScript = @'
$ErrorActionPreference = 'Stop'
$result = [ordered]@{}
try {
  . (Join-Path $PSScriptRoot 'shared.ps1')
  . (Join-Path $PSScriptRoot 'owners.ps1')
  $result.elevationType = $elevationType
  $dir = '@DIR@'
  $next = '@NEXT@'
  $result.gone = -not (Test-Path -LiteralPath $dir)
  $result.entryLeft = (Get-ItemProperty $userKey -ErrorAction SilentlyContinue).InstallLocation -eq $dir
  $result.pathLeft = @((Get-UserPath) -split ';') -contains $dir
  $result.setup = Invoke-Program $setup @('/S', '/USER')
  $result.sameFolder = Test-Path -LiteralPath (Join-Path $dir 'qconvoy.exe')
  $result.once = @((Get-UserPath) -split ';' | Where-Object { $_ -eq $dir }).Count -eq 1
  $result.uninstall = Invoke-Program (Join-Path $dir 'uninstall.exe') @('/S')
  $result.uninstallGone = Test-Gone $dir
  $result.pathGone = @((Get-UserPath) -split ';') -notcontains $dir
  $result.entryGone = -not (Test-Path $userKey)
  $result.next = if ($next) { Invoke-Program $setup @('/S', '/USER', "/D=$next") } else { '0' }
} catch {
  $result.error = "$_"
}
$result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'after.json')
'@

# Runs as a scheduled task with administrator rights and writes task.json beside itself.
$taskScript = @'
$ErrorActionPreference = 'Stop'
$result = [ordered]@{}
try {
  . (Join-Path $PSScriptRoot 'shared.ps1')
  . (Join-Path $PSScriptRoot 'owners.ps1')
  $result.elevationType = $elevationType
  $result.setup = Invoke-Program $setup @('/S', '/USER')
  $result.setupOwners = Get-OtherOwners (@($dir, $userKey) + $links)
  $result.uninstall = Invoke-Program (Join-Path $dir 'uninstall.exe') @('/S')
  $result.uninstallGone = Test-Gone $dir
} catch {
  $result.error = "$_"
}
$result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'task.json')
'@

$ownersScript = @'
$links = @('QConvoy Send.lnk', 'QConvoy Receive.lnk') | ForEach-Object { Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$_" }
$desktopLinks = @('QConvoy Send.lnk', 'QConvoy Receive.lnk') | ForEach-Object { Join-Path ([Environment]::GetFolderPath('Desktop')) $_ }

# Each of $Paths, and each file under a folder in it, that is missing or whose owner is not this
# account.
function Get-OtherOwners([string[]] $Paths) {
  $found = @()
  foreach ($path in $Paths) {
    if (-not (Test-Path -LiteralPath $path)) { $found += "$path is missing"; continue }
    $items = @($path)
    if (Test-Path -LiteralPath $path -PathType Container) {
      $under = @(Get-ChildItem -LiteralPath $path -Recurse -Force | ForEach-Object { $_.PSPath })
      if ($under.Count -eq 0 -and $path -notlike 'HKCU:*') { $found += "$path is empty" }
      $items += $under
    }
    foreach ($item in $items) {
      $owner = (Get-Acl -LiteralPath $item).GetOwner([Security.Principal.SecurityIdentifier]).Value
      if ($owner -ne $sid) { $found += "$item belongs to $owner" }
    }
  }
  $found -join '; '
}

# This account's Path as stored.
function Get-UserPath {
  $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
  try { [string] $key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) } finally { $key.Close() }
}

# "" when this account's Path is $Before with $Dir added as setup adds it, or $Before for no $Dir;
# else what it is.
function Compare-UserPath([string] $Before, [string] $Dir) {
  $want = if ($Dir -eq '') { $Before } elseif ($Before -eq '') { $Dir } elseif ($Before.EndsWith(';')) { "$Before$Dir;" } else { "$Before;$Dir" }
  $now = Get-UserPath
  if ($now -cne $want) { "[$now], expected [$want]" }
}
'@

# Throws unless $Result has $Type as its elevation type, "0" for each of $Zero, nothing for each of
# $Empty and true for each of $Yes; $More holds further problems.
function Assert-LimitedResult([string] $Name, $Result, [int] $Type, [string[]] $Zero, [string[]] $Empty, [string[]] $Yes, [string[]] $More) {
  $problems = @($More | Where-Object { $_ })
  if ($Result.error) { $problems += "the script failed: $($Result.error)" }
  if ($Result.elevationType -ne $Type) { $problems += "it ran with elevation type $($Result.elevationType), expected $Type" }
  foreach ($field in $Zero) { if ($Result.$field -ne '0') { $problems += "$field exited [$($Result.$field)], expected 0" } }
  foreach ($field in $Empty) { if ($Result.$field) { $problems += "$field`: $($Result.$field)" } }
  foreach ($field in $Yes) { if ($Result.$field -ne $true) { $problems += "$field is [$($Result.$field)]" } }
  if ($problems.Count -gt 0) { throw "$Name`: $($problems -join '. ')" }
}

Set-Content -LiteralPath (Join-Path $split 'current-user.ps1') -Value $currentUserScript
Set-Content -LiteralPath (Join-Path $split 'task.ps1') -Value $taskScript
Set-Content -LiteralPath (Join-Path $split 'owners.ps1') -Value $ownersScript
$temp = @(Get-TempCopies)
# This account's Path and the system's, which setup of the other account must leave alone.
$ownPaths = @('user', 'machine') | ForEach-Object { $found = Get-RawPath $_; "$($found.Kind) $($found.Value)" }
$process = Start-Process -FilePath (Get-Command pwsh).Source -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $split 'start.ps1'), 'current-user.ps1' -Credential $credential -LoadUserProfile -WorkingDirectory $split -PassThru
if (-not $process.WaitForExit(600000)) { throw 'the current-user script did not exit within 600 s' }
$text = "$(Get-Content -LiteralPath (Join-Path $split 'current-user.json') -Raw -ErrorAction SilentlyContinue)"
Write-Output "elevated setup for the current user: $text"
$result = $text | ConvertFrom-Json
$more = @()
if ($result.version -ne $cliVersion) { $more += "qconvoy.exe --version printed [$($result.version)]" }
if ($result.programOwner -ne 'S-1-5-32-544') { $more += "the replaced qconvoy.exe belonged to $($result.programOwner)" }
if ("$($result.heldSetup)" -notlike '8 QConvoy setup: another program has LICENSE open*') { $more += "setup with LICENSE held gave [$($result.heldSetup)]" }
foreach ($name in @('adminsUser', 'adminsPortable')) {
  if ("$($result.$name)" -notlike '2 QConvoy setup: You cannot write to *') { $more += "$name gave [$($result.$name)], expected exit 2 and its message" }
}
if ("$($result.stillElevated)" -notlike '2 QConvoy setup: could not give up administrator rights.*') { $more += "setup /LIMITED gave [$($result.stillElevated)]" }
if ("$($result.quoted)" -notlike '2 QConvoy setup: leave out the quotation marks after /D=, also for a folder with a space:*') { $more += "setup with a quoted /D= gave [$($result.quoted)]" }
if ($result.copies -ne 1) { $more += "setup was copied $($result.copies) times for a refused run and one that installed, expected 1" }
if ("$($result.folderPage)" -notlike "*Destination Folder*") { $more += "the second start opened on [$($result.folderPage)]" }
Assert-LimitedResult 'the elevated setup for the current user' $result 2 @('setup', 'overSetup', 'closedSetup', 'closedUninstall', 'portable', 'pages', 'pagesUninstall', 'lastSetup') @('setupOwners', 'setupPath', 'closedPath', 'closedUninstallPath', 'pagesPath', 'pagesUninstallPath', 'quotedLeft', 'closedOwners', 'portableOwners', 'pagesOwners', 'adminsLeft', 'folderBack', 'firstShown') @('entry', 'closedReplaced', 'closedGone', 'pagesGone') $more
Assert-NoTempCopy $temp 'the elevated setup for the current user'
Write-Output 'PASS: with the elevated half of a split token, setup for the current user and portable, silent and by its pages, wrote every file, shortcut and registry key without administrator rights, refused a folder only administrators can write, and passed on its switches, exit code and message'
Write-Output "PASS: that setup added its folder, one with a space included, to the Path of the account it ran as and the uninstaller restored it; a quoted /D= was refused before setup's second start"

# An administrator of another account, this one, whose token is not split, uninstalls: the files go,
# and the entry and the Path of the account that installed stay until it installs and uninstalls.
$otherHome = (Get-CimInstance Win32_UserProfile | Where-Object { $_.SID -eq $result.sid }).LocalPath
$otherDir = Join-Path $otherHome 'AppData\Local\Programs\QConvoy'
$otherSpaced = Join-Path $otherHome 'QConvoy Mock Folder'
$otherErr = Join-Path $work 'other-account.err'

function Get-EntryNote([string] $Dir) {
  "The files in $Dir are removed. The account that installed QConvoy there keeps its entry in Installed apps and in Path. To clear them, install QConvoy in the same folder from that account, then uninstall it."
}

# Runs the uninstaller in $Dir with $Arguments; throws unless it exits 0 with $Want on standard error.
function Invoke-SilentUninstall([string] $Dir, [string[]] $Arguments, [string] $Want) {
  $process = Start-Wait (Join-Path $Dir 'uninstall.exe') $Arguments $otherErr
  $text = "$(Get-Content -LiteralPath $otherErr -Raw)".Trim()
  if ($process.ExitCode -ne 0 -or $text -cne $Want) { throw "uninstall $Arguments of $Dir by this account exited $($process.ExitCode) with [$text], expected 0 with [$Want]" }
}

# Runs $afterScript as the other account.
function Assert-After([string] $Dir, [string] $Next) {
  Set-Content -LiteralPath (Join-Path $split 'after.ps1') -Value $afterScript.Replace('@DIR@', $Dir).Replace('@NEXT@', $Next)
  Remove-Item -LiteralPath (Join-Path $split 'after.json') -ErrorAction SilentlyContinue
  $process = Start-Process -FilePath (Get-Command pwsh).Source -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $split 'start.ps1'), 'after.ps1' -Credential $credential -LoadUserProfile -WorkingDirectory $split -PassThru
  if (-not $process.WaitForExit(600000)) { throw 'the script after the uninstall by another account did not exit within 600 s' }
  $text = "$(Get-Content -LiteralPath (Join-Path $split 'after.json') -Raw -ErrorAction SilentlyContinue)"
  Write-Output "after the uninstall of $Dir by another account: $text"
  Assert-LimitedResult "the account whose install in $Dir another one removed" ($text | ConvertFrom-Json) 2 @('setup', 'uninstall', 'next') @() @('gone', 'entryLeft', 'pathLeft', 'sameFolder', 'once', 'uninstallGone', 'pathGone', 'entryGone') @()
}

# With an install of this account in another folder.
$ownKey = "HKCU:\$userUninstallKey"
$ownDir = Join-Path $env:LOCALAPPDATA 'QConvoy Own Folder'
$ownLinks = @('QConvoy Send.lnk', 'QConvoy Receive.lnk') | ForEach-Object { Join-Path ([Environment]::GetFolderPath('Programs')) $_ }
$code = Invoke-Setup @('/S', '/USER', "/D=$ownDir")
if ($code -ne 0) { throw "setup /S /USER /D=$ownDir exited $code" }
Invoke-SilentUninstall $otherDir @('/S') "QConvoy uninstall: $(Get-EntryNote $otherDir)"
Wait-Until { -not (Test-Path -LiteralPath $otherDir) } "the uninstall by another account left $otherDir"
if ((Get-ItemProperty $ownKey -ErrorAction SilentlyContinue).InstallLocation -ne $ownDir) { throw 'the uninstall of another account''s install removed the entry of this account''s own' }
foreach ($link in $ownLinks) { if (-not (Test-Path -LiteralPath $link)) { throw "the uninstall of another account's install removed $link" } }
if (@((Get-RawPath 'user').Value -split ';') -notcontains $ownDir) { throw "the uninstall of another account's install removed $ownDir from this account's Path" }
# Its own uninstall says nothing, for another spelling of its folder either: its short name, where
# the volume keeps short names.
$short = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($ownDir).ShortPath
Write-Output "this account's own install: $ownDir, short name $short"
Invoke-SilentUninstall $short @('/S') ''
Wait-Until { -not (Test-Path -LiteralPath $ownDir) } "this account's own uninstall left $ownDir"
if (Test-Path $ownKey) { throw "this account's own uninstall, started as $short, left its entry" }
$code = Invoke-Setup @('/S', '/USER', "/D=$ownDir")
if ($code -ne 0) { throw "the second setup /S /USER /D=$ownDir exited $code" }
Invoke-SilentUninstall $ownDir @('/S') ''
Wait-Until { -not (Test-Path -LiteralPath $ownDir) } "this account's second own uninstall left $ownDir"
if (Test-Path $ownKey) { throw "this account's second own uninstall left its entry" }
Assert-After $otherDir $otherSpaced

# With no install of this account, by the pages, for a folder given with /D=.
. (Join-Path $split 'pages.ps1')
$process = Start-Process -FilePath (Join-Path $otherSpaced 'uninstall.exe') -PassThru
$null = $process.Handle
$hwnd = Wait-Setup ([IntPtr]::Zero)
$page = ''
do {
  $page = Wait-Page $hwnd $page
  $null = [SetupPages]::Next($hwnd, 'no such control')
} until ($page.Contains('QConvoy has been uninstalled'))
if (-not $process.WaitForExit(120000)) { throw 'the uninstaller did not end after its last page' }
Write-Output "the uninstaller's last page: $page"
if ($process.ExitCode -ne 0) { throw "the uninstall by another account's pages exited $($process.ExitCode)" }
if (-not $page.Contains((Get-EntryNote $otherSpaced))) { throw 'the last page does not say which entries stay' }
Wait-Until { -not (Test-Path -LiteralPath $otherSpaced) } "the uninstall by another account's pages left $otherSpaced"
Assert-After $otherSpaced $otherDir

# As setup calls it.
Invoke-SilentUninstall $otherDir @('/S', "_?=$otherDir") ''
Remove-Folder $otherDir
Assert-After $otherDir ''
$now = @('user', 'machine') | ForEach-Object { $found = Get-RawPath $_; "$($found.Kind) $($found.Value)" }
if (($now -join '|') -cne ($ownPaths -join '|')) { throw "setup or the uninstall of another account changed this account's Path or the system's to [$($now -join '|')], from [$($ownPaths -join '|')]" }
Assert-NoTempCopy $temp 'the uninstall by another account'
Write-Output "PASS: an uninstall by another administrator removed the files, exited 0 and named the entries that stay on standard error and on its last page, and nothing with _?=; setup without /D= from the account that installed, then its uninstall, cleared both, after a /D= install too"
Write-Output "PASS: that uninstall kept the entry, shortcuts and Path entry of the uninstalling account's own install in another folder, whose own uninstall wrote nothing"

# Windows gives a task that logs on with a password a token with administrator rights that is not split.
$task = 'QConvoy setup check'
$action = New-ScheduledTaskAction -Execute (Get-Command pwsh).Source -Argument "-NoProfile -NonInteractive -File `"$split\task.ps1`""
Register-ScheduledTask -TaskName $task -Action $action -User "$env:COMPUTERNAME\$account" -Password $password -RunLevel Highest -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries) | Out-Null
try {
  Start-ScheduledTask -TaskName $task
  $file = Join-Path $split 'task.json'
  $deadline = (Get-Date).AddSeconds(600)
  while (-not (Test-Path -LiteralPath $file) -or (Get-ScheduledTask -TaskName $task).State -eq 'Running') {
    if ((Get-Date) -gt $deadline) { throw "the scheduled task did not end within 600 s: $((Get-ScheduledTaskInfo -TaskName $task).LastTaskResult)" }
    Start-Sleep -Milliseconds 500
  }
} finally {
  Stop-ScheduledTask -TaskName $task
  Unregister-ScheduledTask -TaskName $task -Confirm:$false
}
$text = Get-Content -LiteralPath $file -Raw
Write-Output "setup from a scheduled task: $text"
$result = $text | ConvertFrom-Json
$more = @()
if ("$($result.setupOwners)" -match ' is (missing|empty)') { $more += "setupOwners: $($result.setupOwners)" }
if ("$($result.setupOwners)" -notlike '*\qconvoy.exe belongs to S-1-5-32-544;*') { $more += "qconvoy.exe does not belong to Administrators: [$($result.setupOwners)]" }
Assert-LimitedResult 'setup from a scheduled task' $result 1 @('setup', 'uninstall') @() @('uninstallGone') $more
Assert-NoTempCopy $temp 'setup from a scheduled task'
Write-Output 'PASS: from a scheduled task whose administrator token is not split, setup /S /USER installed for the task account with that token, and the uninstaller removed the install'
