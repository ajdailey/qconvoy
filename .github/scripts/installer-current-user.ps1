# Dot-sourced by installer-split-token.ps1, whose account, folder and scripts it uses. An elevated
# setup for the current user or portable does the whole installation without administrator rights:
# the account, not Administrators, owns every file, shortcut and registry key; a folder that only
# administrators can write is refused with exit 2; the switches, exit code and message pass between
# the two starts, and a setup file that only administrators can read works. The same holds for a
# scheduled task with no window, and for the type page, whose second start opens on the folder page.

# Runs with administrator rights and writes current-user.json beside itself.
$currentUserScript = @'
$ErrorActionPreference = 'Stop'
$result = [ordered]@{}
try {
  . (Join-Path $PSScriptRoot 'shared.ps1')
  . (Join-Path $PSScriptRoot 'owners.ps1')
  . (Join-Path $PSScriptRoot 'pages.ps1')
  $result.elevationType = $elevationType
  $closed = Join-Path $PSScriptRoot 'closed'
  $open = Join-Path $PSScriptRoot 'admins'
  foreach ($folder in @(@($closed, @('*S-1-5-32-544:(OI)(CI)F')), @($open, @('*S-1-5-32-544:(OI)(CI)F', '*S-1-5-32-545:(OI)(CI)RX')))) {
    New-Item -ItemType Directory -Path $folder[0] | Out-Null
    & icacls.exe $folder[0] /inheritance:r /grant:r $folder[1] | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
  }

  $result.setup = Invoke-Program $setup @('/S', '/USER', '/DESKTOP')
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
  $result.closedSetup = Invoke-Program (Join-Path $closed 'setup.exe') @('/S', '/USER', "/D=$spaced")
  $result.closedOwners = Get-OtherOwners (@($spaced, $userKey) + $links)
  $result.closedReplaced = -not (Test-Path -LiteralPath $dir)
  $result.closedUninstall = Invoke-Program (Join-Path $spaced 'uninstall.exe') @('/S')
  $result.closedGone = Test-Gone $spaced

  $portable = Join-Path $userHome 'QConvoy Mock Portable'
  $result.portable = Invoke-Program $setup @('/S', '/PORTABLE', "/D=$portable")
  $result.portableOwners = Get-OtherOwners @($portable, (Join-Path $portable 'portable.txt'))
  Remove-Item -Recurse -Force -LiteralPath $portable

  $process = Start-Process -FilePath $setup -ArgumentList '/DESKTOP' -PassThru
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
  $result.pagesOwners = Get-OtherOwners (@($dir, $userKey) + $links + $desktopLinks)
  $result.pagesUninstall = Invoke-Program (Join-Path $dir 'uninstall.exe') @('/S')
  $result.pagesGone = Test-Gone $dir
} catch {
  $result.error = "$_"
}
$result | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'current-user.json')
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
if ("$($result.folderPage)" -notlike "*Destination Folder*") { $more += "the second start opened on [$($result.folderPage)]" }
Assert-LimitedResult 'the elevated setup for the current user' $result 2 @('setup', 'overSetup', 'closedSetup', 'closedUninstall', 'portable', 'pages', 'pagesUninstall') @('setupOwners', 'closedOwners', 'portableOwners', 'pagesOwners', 'adminsLeft', 'folderBack', 'firstShown') @('entry', 'closedReplaced', 'closedGone', 'pagesGone') $more
Assert-NoTempCopy $temp 'the elevated setup for the current user'
Write-Output 'PASS: with the elevated half of a split token, setup for the current user and portable, silent and by its pages, wrote every file, shortcut and registry key without administrator rights, refused a folder only administrators can write, and passed on its switches, exit code and message'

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
