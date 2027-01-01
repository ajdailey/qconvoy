# Dot-sourced by check-installer.ps1. Setup with /SERVICE checks the port and the landing folder that
# it reads from the installed service's qconvoy.toml before it changes anything: with other text after
# the port, or a quotation mark in the folder, it exits 2 and names the file, over the install and into another
# folder, and the service page shows the same in a message box. A value with a comment or a trailing
# backslash moves with the install. Without /SERVICE setup does not use the values.
. (Join-Path $PSScriptRoot 'setup-pages.ps1')

$data = Join-Path $env:ProgramData 'QConvoy'
$toml = Join-Path $data 'qconvoy.toml'
$moved = Join-Path $env:ProgramFiles 'QConvoy Moved'
$inbound = Join-Path $work 'Inbound Folder'
$err = Join-Path $work 'service-values.err'
$serviceKey = 'HKLM:\SYSTEM\CurrentControlSet\Services\QConvoyReceive'

# The registered command, the state and settings of the service and the files of the install.
function Get-ServiceState {
  @((Get-ItemProperty $serviceKey).ImagePath, (Get-Service QConvoyReceive).Status, [IO.File]::ReadAllText($toml),
    (Get-FileHash -LiteralPath (Join-Path $data 'receive.key')).Hash, (Get-InstallState $machineDir @($moved))) -join "`n"
}

# Runs setup silently; throws unless it exits $Code with $Text on standard error.
function Assert-Setup([string[]] $Arguments, [int] $Code, [string] $Text) {
  $process = Start-Wait $setup (@('/S', '/MACHINE') + $Arguments) $err
  $told = "$(Get-Content -LiteralPath $err -Raw)"
  if ($process.ExitCode -ne $Code -or -not $told.Contains($Text)) { throw "setup /S /MACHINE $Arguments exited $($process.ExitCode), expected $Code with [$Text]: $told`n$([IO.File]::ReadAllText($toml))" }
}

# Writes qconvoy.toml with these two values, each as TOML text, and returns it.
function Set-Values([string] $Address, [string] $Landing) {
  $text = $plain -replace '(?m)^address = .*$', "address = $Address".Replace('$', '$$')
  $text = $text -replace '(?m)^landing_dir = .*$', "landing_dir = $Landing".Replace('$', '$$')
  [IO.File]::WriteAllText($toml, $text)
}

Assert-Setup @('/SERVICE', '/PORT=7731', "/LANDING=`"$inbound`"", '/ALLOW=127.0.0.1') 0 ''
$plain = [IO.File]::ReadAllText($toml)
if ($plain -notmatch '(?m)^address = "0\.0\.0\.0:7731"' -or $plain -notmatch '(?m)^landing_dir = ') { throw "setup wrote another qconvoy.toml than these cases change:`n$plain" }

$cases = @(
  @('port', '"0.0.0.0:7731 --landing C:\\Mock --new-key"', "'$inbound'", "the port in $toml is not a number from 1 to 65535. Correct the file, then run setup again."),
  @('port', "'0.0.0.0:7731`" --new-key'", "'$inbound'", "the port in $toml is not a number from 1 to 65535. Correct the file, then run setup again."),
  @('landing folder', '"0.0.0.0:7731"', "'$inbound`" --allow `"0.0.0.0/0'", "the landing folder in $toml holds a quotation mark. Correct the file, then run setup again.")
)
foreach ($case in $cases) {
  Set-Values $case[1] $case[2]
  $before = Get-ServiceState
  foreach ($where in @(@('/SERVICE'), @('/SERVICE', "/D=$moved"))) {
    Assert-Setup $where 2 "QConvoy setup: $($case[3])"
    if ((Get-ServiceState) -cne $before) { throw "setup $where with the $($case[0]) $($case[1]) $($case[2]) changed`n$before`nto`n$(Get-ServiceState)" }
  }
  Write-Output "PASS: with a $($case[0]) in qconvoy.toml that is none, setup /SERVICE exited 2 over the install and into another folder, named the file and changed nothing"
}

# On the pages, the last case's folder. The type page is skipped with /ELEVATED.
$process = Start-Process -FilePath $setup -ArgumentList '/MACHINE', '/ELEVATED', "/D=$moved" -PassThru
$null = $process.Handle
$hwnd = Wait-Setup ([IntPtr]::Zero)
$page = ''
do {
  $page = Wait-Page $hwnd $page
  [SetupPages]::Command($hwnd, 1)
} until ($page.Contains('&Landing folder:'))
Wait-Until { [SetupPages]::Find($hwnd) -ne [IntPtr]::Zero -or -not [SetupPages]::Texts($hwnd).Contains('&Landing folder:') } 'Next on the service page did nothing'
$box = [SetupPages]::Find($hwnd)
if ($box -eq [IntPtr]::Zero) { throw "the service page with $($cases[2][2]) showed no message box; windows:`n$([SetupPages]::Windows())" }
$shown = [SetupPages]::AllTexts($box)
if (-not $shown.Contains("The receive service: $($cases[2][3])")) { throw "the service page with $($cases[2][2]) showed [$shown]" }
# Closes the box, then Cancel and Yes to its question.
$deadline = (Get-Date).AddSeconds(120)
[SetupPages]::Command($box, 2)
while (-not $process.HasExited) {
  if ((Get-Date) -gt $deadline) { throw 'setup did not end after Cancel' }
  Start-Sleep -Milliseconds 500
  $box = [SetupPages]::Find($hwnd)
  if ($box -eq [IntPtr]::Zero) { [SetupPages]::Command($hwnd, 2) } else { [SetupPages]::Command($box, 6) }
}
if ((Get-ServiceState) -cne $before) { throw "setup's pages changed`n$before`nto`n$(Get-ServiceState)" }
Write-Output 'PASS: the service page showed the same message, and Cancel changed nothing'

# The uninstaller that setup runs removes the service, so setup passes both values on.
Set-Values '"0.0.0.0:7731"   # mock' "'$inbound\' # mock"
Assert-Setup @('/SERVICE', "/D=$moved") 0 ''
$now = [IO.File]::ReadAllText($toml)
if ($now -notmatch '(?m)^address = "0\.0\.0\.0:7731"\r?$' -or -not $now.Contains("landing_dir = '$inbound'") -or -not $now.Contains('allow = ["127.0.0.1"]')) { throw "setup /SERVICE /D= wrote`n$now" }
if ((Get-ItemProperty $serviceKey).ImagePath -notlike "`"$moved\qconvoy.exe`"*" -or (Get-Service QConvoyReceive).Status -ne 'Running') { throw "after setup /SERVICE /D= the service is $((Get-Service QConvoyReceive).Status), $((Get-ItemProperty $serviceKey).ImagePath)" }
Write-Output 'PASS: setup /SERVICE moved the install and its service, with the port and the landing folder that had a comment and a trailing backslash'

Set-Values $cases[1][1] $cases[1][2]
Assert-Setup @("/D=$moved") 0 ''
if (Select-String -LiteralPath $toml -SimpleMatch '--new-key' -Quiet) { Write-Output 'PASS: without /SERVICE setup exited 0 and left the port alone' } else { throw "setup without /SERVICE changed the port:`n$([IO.File]::ReadAllText($toml))" }

Invoke-Uninstall $moved 'service values'
if (Test-Path $serviceKey) { throw 'the uninstall left the service' }
Remove-Item -Recurse -Force -LiteralPath $data
