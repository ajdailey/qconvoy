# Dot-sourced by check-installer.ps1. Setup with /SERVICE checks the port and the landing folder that
# it reads from the installed service's qconvoy.toml before it changes anything: with other text after
# the port, or a quotation mark in the folder, it exits 2 and names the file, over the install and into another
# folder, and the service page shows the same in a message box. A value with a comment or a trailing
# backslash moves with the install. Without /SERVICE setup does not use the values.
# In a form that setup does not read, over the install qconvoy.toml stays as it is, and into another
# folder setup exits 2 and names the file. An absent value moves as the default.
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

# Throws unless the service page of setup into another folder shows $Text in a message box, and Cancel
# after it leaves everything as it is. The type page is skipped with /ELEVATED.
function Assert-Page([string] $Text) {
  $before = Get-ServiceState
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
  if ($box -eq [IntPtr]::Zero) { throw "the service page showed no message box, expected [$Text]; windows:`n$([SetupPages]::Windows())" }
  $shown = [SetupPages]::AllTexts($box)
  if (-not $shown.Contains("The receive service: $Text")) { throw "the service page showed [$shown], expected [$Text]" }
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
}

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

Assert-Page $cases[2][3]
Write-Output 'PASS: the service page showed the same message, and Cancel changed nothing'

# Forms that qconvoy reads and setup does not. $others is the rest of [receive], $tail what follows it.
$lines = $plain -split '\r?\n'
$first = [Array]::IndexOf($lines, '[receive]')
$next = $first + 1
while ($next -lt $lines.Count -and $lines[$next] -notmatch '^\[') { $next++ }
$others = @($lines[($first + 1)..($next - 1)] | Where-Object { $_ -and $_ -notmatch '^(address|landing_dir) = ' })
$tail = $lines[$next..($lines.Count - 1)] -join "`n"
$port = "setup cannot read the port in $toml. Write it there under [receive] as address = `"0.0.0.0:<port>`", or choose the port, then run setup again."
$folder = "setup cannot read the landing folder in $toml. Write it there under [receive] as landing_dir = '<folder>', or choose the landing folder, then run setup again."
$dotted = (@("receive.address = `"0.0.0.0:7731`"", "receive.landing_dir = '$inbound'") + @($others | ForEach-Object { "receive.$_" }) + $tail) -join "`n"
$forms = @(
  @('dotted keys', $dotted, $port),
  @('quoted keys', ((@('[receive]', '"address" = "0.0.0.0:7731"', "'landing_dir' = '$inbound'") + $others + $tail) -join "`n"), $port),
  @('a port with an escape', ((@('[receive]', 'address = "0.0.0.0:77\u0033\u0031"', "landing_dir = '$inbound'") + $others + $tail) -join "`n"), $port),
  @('a landing folder on a line of its own', ((@('[receive]', 'address = "0.0.0.0:7731"', "landing_dir = '''`n$inbound'''") + $others + $tail) -join "`n"), $folder)
)
foreach ($form in $forms) {
  [IO.File]::WriteAllText($toml, $form[1])
  Assert-Setup @('/SERVICE') 0 ''
  if ([IO.File]::ReadAllText($toml) -cne $form[1] -or (Get-Service QConvoyReceive).Status -ne 'Running') { throw "over the install with $($form[0]), setup /SERVICE left the service $((Get-Service QConvoyReceive).Status) with`n$([IO.File]::ReadAllText($toml))" }
  $before = Get-ServiceState
  Assert-Setup @('/SERVICE', "/D=$moved") 2 "QConvoy setup: $($form[2])"
  if ((Get-ServiceState) -cne $before) { throw "setup /SERVICE /D= with $($form[0]) changed`n$before`nto`n$(Get-ServiceState)" }
  Write-Output "PASS: with $($form[0]) in qconvoy.toml, setup /SERVICE kept the file over the install, and into another folder exited 2, named the file and changed nothing"
}
Assert-Page $folder
Write-Output 'PASS: the service page showed the message for the form too'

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

# Forms that setup reads, absent values, and a form that it does not read with both switches. Each move
# goes to the folder that the one before left.
$quoted = Join-Path $work "O'Mock `u{DC}bung"
$moves = @(
  @('a byte order mark, CRLF, a comment after [receive], a zero before the port and a single quote in the folder', ("`u{FEFF}" + ((@('[ receive ] # mock', 'address = "0.0.0.0:07732"', "landing_dir = '''$quoted''' # mock") + $others + $tail) -join "`r`n").Replace("`r`r", "`r")), @(), 7732, $quoted),
  @('no port and a relative folder', ((@('[receive]', 'address = "0.0.0.0"', "landing_dir = 'mock in'") + $others + $tail) -join "`n"), @(), 7655, (Join-Path $data 'mock in')),
  @('neither value', ((@('[receive]') + $others + $tail) -join "`n"), @(), 7655, (Join-Path $data 'landing')),
  @('dotted keys, /PORT= and /LANDING=', $dotted, @('/PORT=7733', "/LANDING=`"$inbound`""), 7733, $inbound)
)
$to = $machineDir
# The port of the case before stopped the service, and setup keeps a stopped one stopped.
[IO.File]::WriteAllText($toml, $plain)
Start-Service QConvoyReceive
foreach ($move in $moves) {
  [IO.File]::WriteAllText($toml, $move[1])
  Assert-Setup (@('/SERVICE') + $move[2] + "/D=$to") 0 ''
  $now = [IO.File]::ReadAllText($toml)
  if (-not $now.Contains("address = `"0.0.0.0:$($move[3])`"") -or $now -notmatch "(?m)^landing_dir = ('{1,3})$([regex]::Escape($move[4]))\1\r?$") { throw "setup /SERVICE /D= with $($move[0]) wrote`n$now" }
  if ((Get-ItemProperty $serviceKey).ImagePath -notlike "`"$to\qconvoy.exe`"*" -or (Get-Service QConvoyReceive).Status -ne 'Running') { throw "after the move with $($move[0]) the service is $((Get-Service QConvoyReceive).Status), $((Get-ItemProperty $serviceKey).ImagePath)" }
  Write-Output "PASS: with $($move[0]), setup /SERVICE moved the service with port $($move[3]) and the right landing folder"
  $to = if ($to -eq $machineDir) { $moved } else { $machineDir }
}

Invoke-Uninstall $moved 'service values'
if (Test-Path $serviceKey) { throw 'the uninstall left the service' }
Remove-Item -Recurse -Force -LiteralPath $data
