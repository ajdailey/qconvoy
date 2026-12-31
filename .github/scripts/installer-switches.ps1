# Dot-sourced by check-installer.ps1. Setup exits 2 for a switch it does not know, an argument that
# is none, a switch without its value and a value on a switch that takes none. It names it on
# standard error or, without /S, in a message box, and installs nothing. It takes each spelling of a
# known switch, a /D= folder with a space, and a start whose own path holds a space and is not
# quoted.
$switchErr = Join-Path $work 'switches.err'
$switchData = Join-Path $env:ProgramData 'QConvoy'

function Assert-NothingInstalled([string] $What) {
  foreach ($path in @((Join-Path $env:ProgramFiles 'QConvoy'), (Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'), $switchData, "HKLM:\$uninstallKey", "HKCU:\$userUninstallKey")) {
    if (Test-Path $path) { throw "$What wrote $path" }
  }
  if (Get-Service QConvoyReceive -ErrorAction SilentlyContinue) { throw "$What registered the service" }
}

foreach ($case in @(
    @('/ALOW=192.0.2.1', 'unknown switch /ALOW.'),
    @('"/ALOW=192.0.2.1, 192.0.2.2"', 'unknown switch /ALOW.'),
    @('/DESKTOP/ALOW=192.0.2.1', 'unknown switch /ALOW.'),
    @('/SERVICES', 'unknown switch /SERVICES.'),
    @('/PORT:7729', 'unknown switch /PORT:7729.'),
    @('/?', 'unknown switch /?.'),
    @('/ncrc', 'unknown switch /ncrc.'),
    @('mock', 'mock is not a switch.'),
    @('/LANDING=C:\mock folder', 'folder is not a switch. Put a value that holds a space in double quotation marks'),
    @('/PORT= 7729', '/PORT= needs a number from 1 to 65535.'),
    @('/PORT', '/PORT= needs a number from 1 to 65535.'),
    @('/LANDING=', '/LANDING= needs a folder.'),
    @('/KEYFILE', '/KEYFILE= needs a file.'),
    @('/SERVICE=0', '/SERVICE takes no value.'),
    @('/service=1', '/SERVICE takes no value.'),
    @('/DESKTOP/SERVICE=0', '/SERVICE takes no value.'),
    @('/MACHINE=1', '/MACHINE takes no value.'),
    @('/USER=mock', '/USER takes no value.'),
    @('/PORTABLE=', '/PORTABLE takes no value.'),
    @('/DESKTOP="0"', '/DESKTOP takes no value.'),
    @('/ELEVATED=1', '/ELEVATED takes no value.'),
    @('/LIMITED=1', '/LIMITED takes no value.'),
    @('/LANDING="C:\mock', 'a quotation mark is not closed'),
    @('"/D=C:\mock folder"', 'write /D=<folder> last'),
    @('/d=C:\mock', 'write /D=<folder> last'),
    @("/D=$env:ProgramFiles\QConvoy /ALLOW=192.0.2.0/24", "/D= must be the last switch, and its folder cannot hold a `"/`": $env:ProgramFiles\QConvoy /ALLOW=192.0.2.0/24"),
    @("/D=$env:ProgramFiles\QConvoy/DESKTOP", '/D= must be the last switch'),
    @('/D=C:/mock/folder', '/D= must be the last switch'),
    @("/D=`"$env:ProgramFiles\QConvoy Mock`"", "leave out the quotation marks after /D=, also for a folder with a space: `"$env:ProgramFiles\QConvoy Mock`""),
    @("/D='C:\mock'", 'leave out the quotation marks after /D='),
    @('/D=C:\mock" folder', 'leave out the quotation marks after /D='),
    @('/D="C:\mock" /ALLOW=192.0.2.0/24', 'leave out the quotation marks after /D=, also for a folder with a space: "C:\mock" /ALLOW=192.0.2.0/24'),
    @('/LANDING="C:\mock /D=C:\mock"', 'a quotation mark is not closed'))) {
  $process = Start-Wait $setup @('/S', '/MACHINE', '/SERVICE', $case[0]) $switchErr
  $text = "$(Get-Content -LiteralPath $switchErr -Raw)"
  if ($process.ExitCode -ne 2 -or -not $text.Contains("QConvoy setup: $($case[1])")) { throw "setup $($case[0]) exited $($process.ExitCode): $text" }
  Assert-NothingInstalled "setup $($case[0])"
  $folders = @(Get-ChildItem -LiteralPath $env:ProgramFiles, 'C:\' -Directory | Where-Object { $_.Name -match '^(QConvoy.*(ALLOW|DESKTOP)|mock)' })
  if ($folders) { throw "setup $($case[0]) wrote $folders" }
}
Write-Output 'PASS: an unknown switch, a stray word, a value split at a space, a missing value, a value on a switch that takes none, a misplaced /D=, a switch after /D= and a /D= folder in quotation marks each exited 2, named it and installed nothing'

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class RefusalBox {
  delegate bool EnumProc(IntPtr hwnd, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr hwnd, EnumProc proc, IntPtr data);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int max);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

  // The visible texts of process pid's window, closed when they hold expected; "" without one.
  public static string Close(int process, string expected) {
    StringBuilder all = new StringBuilder();
    EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
      int pid;
      GetWindowThreadProcessId(hwnd, out pid);
      if (pid != process || !IsWindowVisible(hwnd)) { return true; }
      EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr more) {
        StringBuilder text = new StringBuilder(1024);
        GetWindowTextW(child, text, text.Capacity);
        all.Append(text).Append('|');
        return true;
      }, IntPtr.Zero);
      // WM_CLOSE
      if (all.ToString().Contains(expected)) { PostMessageW(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero); return false; }
      return true;
    }, IntPtr.Zero);
    return all.ToString();
  }
}
'@
$process = Start-Process -FilePath $setup -ArgumentList '/MACHINE', '/ELEVATED', '/ALOW=192.0.2.1' -PassThru
$null = $process.Handle
$deadline = (Get-Date).AddSeconds(60)
$expected = 'QConvoy setup: unknown switch /ALOW.'
while (-not ($text = [RefusalBox]::Close($process.Id, $expected)).Contains($expected)) {
  if ($process.HasExited -or (Get-Date) -gt $deadline) { throw "setup /ALOW= without /S showed no message box: $text" }
  Start-Sleep -Milliseconds 200
}
if (-not $process.WaitForExit(60000)) { throw 'setup did not exit after its message box closed' }
if ($process.ExitCode -ne 2) { throw "setup /ALOW= without /S exited $($process.ExitCode)" }
Assert-NothingInstalled 'setup /ALOW= without /S'
Write-Output 'PASS: without /S, setup named the unknown switch in a message box and exited 2'

# Names in any case, two switches run together, ' as the quotation mark, a \ before the
# closing one, a second /PORT= and an empty /KEYFILE=.
$spaced = Join-Path $env:ProgramFiles 'QConvoy Mock Folder'
$inbound = Join-Path $work 'Mock Inbound'
$process = Start-Wait $setup @('/S', '/NCRC', '/machine/Service', '/ELEVATED', '/Port=7729', '/PORT=7730', "/LANDING=`"$inbound\`"", "/ALLOW='192.0.2.1, 198.51.100.0/24'", '/KEYFILE=', "/D=$spaced") $switchErr
if ($process.ExitCode -ne 0) { throw "setup with every spelling exited $($process.ExitCode): $(Get-Content -LiteralPath $switchErr -Raw)" }
if (-not (Test-Path (Join-Path $spaced 'qconvoy.exe'))) { throw "setup /D=$spaced installed no qconvoy.exe there" }
$toml = [IO.File]::ReadAllText((Join-Path $switchData 'qconvoy.toml'))
foreach ($part in @(':7729', 'Mock Inbound', 'allow = ["192.0.2.1", "198.51.100.0/24"]')) {
  if (-not $toml.Contains($part)) { throw "setup with every spelling wrote no ${part}:`n$toml" }
}
Invoke-Uninstall $spaced 'the /D= folder with a space'
Remove-Folder $switchData
Assert-NothingInstalled 'the uninstall after every spelling'
Write-Output 'PASS: setup took each spelling of its switches and a /D= folder with a space'

$spacedSetup = Join-Path $work 'Mock Setup'
New-Item -ItemType Directory -Path $spacedSetup | Out-Null
Copy-Item -LiteralPath $setup -Destination (Join-Path $spacedSetup 'setup.exe')
$exit = 0
$null = [ChildHandles]::Run("$spacedSetup\setup.exe /S /USER", 300, [ref] $exit)
if ($exit -ne 0) { throw "setup started from an unquoted path with a space exited $exit" }
Invoke-Uninstall (Join-Path $env:LOCALAPPDATA 'Programs\QConvoy') 'per-user after the unquoted path'
Remove-Folder $spacedSetup
Write-Output 'PASS: setup started from an unquoted path with a space installed'
