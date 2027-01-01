# Dot-sourced by installer-split-token.ps1, whose account, folder and scripts it uses. Setup and the
# uninstaller of a current-user install, and setup of a portable copy, start again without
# administrator rights. What that start writes reaches the caller of the first one once, on the same
# stream, with the exit code, on a console and through pipes. The second start holds two pipes and no
# other handle and is never attached to the caller's console.
#
# A mock uninstall-worker.exe stands for what the second start runs. It writes nothing, more than the
# 16384 bytes of a stream that the first start keeps (OUTPUT_MAX in output.nsh), or control
# characters, or it leaves a program running that holds the pipe, silent or writing without end.

# The mock. uninstall.exe passes /PROBE=<what to do> on to it, and it starts itself with /HOLD=<handle>.
$probeSource = @'
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Threading;

public static class Probe {
    const string Folder = @"@FOLDER@";
    [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int id);
    [DllImport("kernel32.dll")] static extern int GetFileType(IntPtr h);
    [DllImport("kernel32.dll")] static extern bool WriteFile(IntPtr h, byte[] data, int size, out int written, IntPtr overlapped);

    static bool Write(IntPtr h, string text) {
        // One byte for each character.
        byte[] data = Encoding.GetEncoding(28591).GetBytes(text);
        int written;
        return WriteFile(h, data, data.Length, out written, IntPtr.Zero);
    }

    static void Log(string name, string text) {
        string file = Path.Combine(Folder, name);
        File.WriteAllText(file + ".new", text);
        File.Move(file + ".new", file);
    }

    static bool WaitFor(string name) {
        for (int i = 0; i < 1200; i++) {
            if (File.Exists(Path.Combine(Folder, name))) return true;
            Thread.Sleep(100);
        }
        return false;
    }

    static int Hold(IntPtr h, bool flood) {
        Write(h, "held\r\n");
        Log("holder.txt", Process.GetCurrentProcess().Id.ToString());
        string block = new string('h', 4096);
        while (flood && Write(h, block)) { }
        WaitFor("stop.txt");
        return 0;
    }

    public static int Main(string[] args) {
        string mode = "";
        foreach (string arg in args) {
            if (arg.StartsWith("/PROBE=")) mode = arg.Substring(7);
            if (arg.StartsWith("/HOLD=")) return Hold(new IntPtr(long.Parse(arg.Substring(6))), args.Length > 1);
        }
        IntPtr output = GetStdHandle(-11), error = GetStdHandle(-12);
        if (mode == "report") {
            bool admin = new WindowsPrincipal(WindowsIdentity.GetCurrent()).IsInRole(WindowsBuiltInRole.Administrator);
            Log("report.txt", "admin=" + admin + " console=" + GetConsoleWindow() + " input=" + GetStdHandle(-10) + " output=" + GetFileType(output) + " error=" + GetFileType(error));
            Write(output, "mock output\r\n");
            Write(error, "mock error\r\n");
            return 21;
        }
        if (mode == "flood") {
            Write(output, new string('o', 200000));
            Write(error, new string('e', 200000));
            return 22;
        }
        if (mode == "control") {
            Write(error, "mock\x001b[31m red\x0007\x0009end\x007f\x0000 caf\x00e9\x0081\r\nsecond\rline\n");
            return 23;
        }
        if (mode.StartsWith("hold")) {
            ProcessStartInfo start = new ProcessStartInfo(Path.Combine(Folder, "probe.exe"), "/HOLD=" + error + (mode == "holdflood" ? " /FLOOD" : ""));
            // The program inherits the handle.
            start.UseShellExecute = false;
            Process.Start(start);
            return WaitFor("holder.txt") ? 24 : 1;
        }
        return 25;
    }
}
'@

# Runs with administrator rights and writes output.json beside itself: the problems found, and a log.
$outputScript = @'
$ErrorActionPreference = 'Stop'
$problems = New-Object Collections.Generic.List[string]
$notes = New-Object Collections.Generic.List[string]
$latin1 = [Text.Encoding]::GetEncoding(28591)

# Runs $File with its output and error in pipes of this process; standard output and error one
# character for each byte.
function Invoke-Piped([string] $File, [string] $Arguments) {
  $start = New-Object Diagnostics.ProcessStartInfo $File, $Arguments
  $start.UseShellExecute = $false
  $start.RedirectStandardOutput = $true
  $start.RedirectStandardError = $true
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $process = [Diagnostics.Process]::Start($start)
  $buffers = @((New-Object IO.MemoryStream), (New-Object IO.MemoryStream))
  $tasks = [Threading.Tasks.Task[]] @($process.StandardOutput.BaseStream.CopyToAsync($buffers[0]), $process.StandardError.BaseStream.CopyToAsync($buffers[1]))
  if (-not $process.WaitForExit(120000)) { throw "$File $Arguments did not exit within 120 s" }
  if (-not [Threading.Tasks.Task]::WaitAll($tasks, 30000)) { throw "$File $Arguments left its output open" }
  $notes.Add("$Arguments exited $($process.ExitCode) after $([Math]::Round($clock.Elapsed.TotalSeconds, 1)) s")
  [pscustomobject]@{ Code = $process.ExitCode; Out = $latin1.GetString($buffers[0].ToArray()); Err = $latin1.GetString($buffers[1].ToArray()) }
}

function Assert-Piped([string] $What, [string] $File, [string] $Arguments, [int] $Code, [string] $Out, [string] $Err) {
  $run = Invoke-Piped $File $Arguments
  if ($run.Code -ne $Code) { $problems.Add("$What exited $($run.Code), expected $Code") }
  foreach ($stream in @(@('output', $run.Out, $Out), @('error', $run.Err, $Err))) {
    if ($stream[1] -cne $stream[2]) { $problems.Add("$What wrote $($stream[1].Length) characters to standard $($stream[0]), expected $($stream[2].Length): $($stream[1].Substring(0, [Math]::Min(300, $stream[1].Length)))") }
  }
}

# Runs $File on this console, which must then show each of $Lines once, or nothing for none.
function Assert-Console([string] $What, [string] $File, [string] $Arguments, [int] $Code, [string[]] $Lines) {
  [Console]::Clear()
  $exit = 0
  $children = [ChildHandles]::Run("`"$File`" $Arguments", 300, [ref] $exit)
  $text = [ConsoleText]::Read()
  if ($exit -ne $Code) { $problems.Add("$What on a console exited $exit, expected $Code") }
  foreach ($line in $Lines) {
    $count = ($text.Length - $text.Replace($line, '').Length) / $line.Length
    if ($count -ne 1) { $problems.Add("$What showed [$line] $count times on the console: $($text.Trim())") }
    $text = $text.Replace($line, '')
  }
  if ($text.Trim()) { $problems.Add("$What showed more on the console: $($text.Trim())") }
  $seen = 0
  foreach ($child in $children) {
    $name = Split-Path -Leaf $child.Image
    $notes.Add("$What started $name holding [$($child.Handles -join '; ')] of types [$($child.Types -join ' ')], attached to the console: $($child.Attached)")
    if (@('qconvoy-setup.exe', 'uninstall.exe', 'uninstall-worker.exe') -notcontains $name) { continue }
    $seen++
    if ($child.Handles.Count -ne 2 -or ($child.Types -join ' ') -ne '3 3') { $problems.Add("$What started $name holding [$($child.Handles -join '; ')] of types [$($child.Types -join ' ')], expected two pipes") }
    if ($child.Attached) { $problems.Add("$What attached $name to the console of its caller") }
  }
  if ($seen -eq 0) { $problems.Add("$What started no second program") }
}

try {
  . (Join-Path $PSScriptRoot 'shared.ps1')
  Add-Type -TypeDefinition (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'child-handles.cs'))
  Add-Type -TypeDefinition @"
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

public static class ConsoleText {
  [StructLayout(LayoutKind.Sequential)]
  struct INFO { public short Width, Height, X, Y; public ushort Attributes; public short Left, Top, Right, Bottom, MaxWidth, MaxHeight; }
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern IntPtr CreateFileW(string name, uint access, int share, IntPtr security, int disposition, int flags, IntPtr template);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetConsoleScreenBufferInfo(IntPtr h, out INFO info);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool ReadConsoleOutputCharacterW(IntPtr h, [Out] char[] text, int size, int at, out int read);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] public static extern int GetACP();

  // The first 50 rows of this process's console, one after the other at their full width.
  public static string Read() {
    IntPtr h = CreateFileW("CONOUT`$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
    if (h == new IntPtr(-1)) throw new Win32Exception();
    try {
      INFO info;
      if (!GetConsoleScreenBufferInfo(h, out info)) throw new Win32Exception();
      char[] text = new char[info.Width * Math.Min((int) info.Height, 50)];
      int read;
      if (!ReadConsoleOutputCharacterW(h, text, text.Length, 0, out read)) throw new Win32Exception();
      return new string(text, 0, read);
    } finally { CloseHandle(h); }
  }
}
"@
  $notes.Add("ANSI code page $([ConsoleText]::GetACP()), elevation type $elevationType")
  if ($elevationType -ne 2) { $problems.Add("the script ran with elevation type $elevationType, expected 2") }
  $e = [string][char] 0xE9
  $closed = Join-Path $PSScriptRoot "mock caf$e"
  New-Item -ItemType Directory -Path $closed | Out-Null
  & icacls.exe $closed /inheritance:r /grant:r '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-32-545:(OI)(CI)RX' | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "icacls exited $LASTEXITCODE" }
  $refusal = "QConvoy setup: You cannot write to $closed\QConvoy. Choose a folder you can write to."
  foreach ($scope in @('/USER', '/PORTABLE')) {
    Assert-Piped "setup $scope" $setup "/S $scope /D=$closed\QConvoy" 2 '' "$refusal`r`n"
    Assert-Console "setup $scope" $setup "/S $scope /D=$closed\QConvoy" 2 @($refusal)
  }
  Assert-Console 'the installing setup' $setup '/S /USER' 0 @()

  $uninstaller = Join-Path $dir 'uninstall.exe'
  $held = [IO.File]::Open((Join-Path $dir 'LICENSE'), 'Open', 'Read', 'Read')
  try {
    $reason = "QConvoy uninstall: another program has LICENSE open in $dir. Close that program and run the uninstaller again."
    Assert-Piped 'the uninstall with LICENSE held' $uninstaller '/S' 8 '' "$reason`r`n"
    Assert-Console 'the uninstall with LICENSE held' $uninstaller '/S' 8 @($reason)
  } finally { $held.Dispose() }

  $worker = Join-Path $dir 'uninstall-worker.exe'
  $kept = Join-Path $PSScriptRoot 'worker.exe'
  Copy-Item -LiteralPath $worker -Destination $kept
  Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'probe.exe') -Destination $worker -Force
  Assert-Piped 'the mock that reports' $uninstaller "/S /PROBE=report _?=$dir" 21 "mock output`r`n" "mock error`r`n"
  $report = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'report.txt')
  $notes.Add("the mock reported $report")
  if ($report -ne 'admin=False console=0 input=0 output=3 error=3') { $problems.Add("the mock reported $report, expected no console, no input and two pipes") }
  Assert-Piped 'the mock that writes nothing' $uninstaller "/S /PROBE=nothing _?=$dir" 25 '' ''
  Assert-Piped 'the mock that writes 200000 bytes to each stream' $uninstaller "/S /PROBE=flood _?=$dir" 22 ('o' * 16384) ('e' * 16384)
  Assert-Piped 'the mock that writes control characters' $uninstaller "/S /PROBE=control _?=$dir" 23 '' "mock[31m redend caf$e`r`nsecondline`n"
  Assert-Console 'the mock that writes control characters' $uninstaller "/S /PROBE=control _?=$dir" 23 @("mock[31m redend caf$e", 'secondline')
  foreach ($mode in @('hold', 'holdflood')) {
    $holder = Join-Path $PSScriptRoot 'holder.txt'
    $stop = Join-Path $PSScriptRoot 'stop.txt'
    Remove-Item -LiteralPath $holder, $stop -ErrorAction SilentlyContinue
    try {
      $run = Invoke-Piped $uninstaller "/S /PROBE=$mode _?=$dir"
      $left = Get-Process -Id ([int](Get-Content -Raw -LiteralPath $holder)) -ErrorAction SilentlyContinue
      if (-not $left) { $problems.Add("$mode`: the program that holds the pipe had ended") }
    } finally {
      Set-Content -LiteralPath $stop -Value ''
    }
    if ($left -and -not $left.WaitForExit(60000)) { $problems.Add("$mode`: the program that holds the pipe did not end") }
    $notes.Add("$mode wrote $($run.Err.Length) characters")
    if ($run.Code -ne 24 -or $run.Out -ne '') { $problems.Add("$mode exited $($run.Code) with [$($run.Out)] on standard output") }
    if ($mode -eq 'hold' -and $run.Err -cne "held`r`n" -or -not $run.Err.StartsWith("held`r`n") -or $run.Err.Length -gt 16384) { $problems.Add("$mode wrote $($run.Err.Length) characters to standard error") }
  }

  Copy-Item -LiteralPath $kept -Destination $worker -Force
  Assert-Console 'the uninstall' $uninstaller '/S' 0 @()
  if (-not (Test-Gone $dir)) { $problems.Add("the uninstall left $dir") }
  if (Test-Path $userKey) { $problems.Add('the uninstall left its entry') }
} catch {
  $problems.Add("the script failed: $_ $($_.ScriptStackTrace)")
}
[ordered]@{ problems = $problems; notes = $notes } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $PSScriptRoot 'output.json')
'@

Set-Content -LiteralPath (Join-Path $split 'output.ps1') -Value $outputScript
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'child-handles.cs') -Destination $split
Set-Content -LiteralPath (Join-Path $split 'probe.cs') -Value $probeSource.Replace('@FOLDER@', $split)
& $csc /nologo /target:winexe "/out:$split\probe.exe" "$split\probe.cs"
if ($LASTEXITCODE -ne 0) { throw "csc exited $LASTEXITCODE" }
$temp = @(Get-TempCopies)
$process = Start-Process -FilePath (Get-Command pwsh).Source -ArgumentList '-NoProfile', '-NonInteractive', '-File', (Join-Path $split 'start.ps1'), 'output.ps1' -Credential $credential -LoadUserProfile -WorkingDirectory $split -PassThru
if (-not $process.WaitForExit(600000)) { throw 'the output script did not exit within 600 s' }
$text = "$(Get-Content -LiteralPath (Join-Path $split 'output.json') -Raw -ErrorAction SilentlyContinue)"
if (-not $text) { throw 'the output script wrote no output.json' }
$result = $text | ConvertFrom-Json
$result.notes | ForEach-Object { Write-Output $_ }
if ($result.problems.Count -gt 0) { throw ($result.problems -join '. ') }
Assert-NoTempCopy $temp 'setup and uninstall with their output checked'
Write-Output 'PASS: what setup for the current user and portable and the uninstaller wrote without administrator rights reached their elevated caller once, through pipes and on its console, with the exit code; the start without those rights held two pipes, no console handle, and was not attached to that console'
Write-Output 'PASS: a second start that wrote nothing, 200000 bytes to each stream or control characters, or left a program running that held the pipe, silent or writing, ended the first start with its exit code, at most 16384 bytes of each stream and no control character'
