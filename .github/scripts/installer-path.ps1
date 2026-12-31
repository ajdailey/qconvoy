# Dot-sourced by check-installer.ps1. Over each user Path of $cases, setup /S /USER leaves the value
# expected with its type, and the uninstaller the one expected after it. Over one that is no text,
# setup changes nothing and says so. Setup tells a program of the new environment, and does not wait
# for each window of one that does not answer.

$dir = Join-Path $env:LOCALAPPDATA 'Programs\QConvoy'
$long = (1..400 | ForEach-Object { "%SystemRoot%\qconvoy-path-check-$_" }) -join ';'
# Name, type before, value before, value after setup, value after the uninstall.
$cases = @(
  @('no value', $null, $null, $dir, ''),
  @('REG_SZ with a variable', 'String', 'C:\mock;%MOCK%\bin', "C:\mock;%MOCK%\bin;$dir", 'C:\mock;%MOCK%\bin'),
  @("$($long.Length) characters", 'ExpandString', $long, "$long;$dir", $long),
  @("$($long.Length) characters around the entry", 'ExpandString', "$long;$dir;$long", "$long;$dir;$long", "$long;$long"),
  @('the entry in capitals with a backslash', 'ExpandString', "C:\mock;$($dir.ToUpperInvariant())\;D:\mock", "C:\mock;$($dir.ToUpperInvariant())\;D:\mock", 'C:\mock;D:\mock'),
  @('the entry first, last and twice', 'ExpandString', "$dir;C:\mock;$dir", "$dir;C:\mock;$dir", 'C:\mock'),
  @('empty entries', 'ExpandString', ';C:\mock;;D:\mock', ";C:\mock;;D:\mock;$dir", ';C:\mock;;D:\mock'),
  @('only a semicolon', 'ExpandString', ';', ";$dir;", ';'),
  @('similar folders', 'ExpandString', "$dir\bin;${dir}2;`"$dir`"", "$dir\bin;${dir}2;`"$dir`";$dir", "$dir\bin;${dir}2;`"$dir`"")
)

function Set-UserPath($Value, $Kind) {
  $key = Get-PathKey 'user'
  try {
    if ($null -eq $Kind) { $key.DeleteValue('Path', $false) } else { $key.SetValue('Path', $Value, [Microsoft.Win32.RegistryValueKind] $Kind) }
  } finally { $key.Close() }
}

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;

// Hidden top-level windows of this process: one that records the text of each WM_SETTINGCHANGE, and
// some whose threads answer no message until Release.
public static class SettingWindows {
  delegate IntPtr Proc(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

  static readonly List<string> texts = new List<string>();
  static readonly Proc record = Record;
  static volatile bool released;

  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern IntPtr CreateWindowExW(uint ex, string cls, string name, uint style, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr param);
  [DllImport("user32.dll", SetLastError = true)] static extern IntPtr SetWindowLongPtrW(IntPtr hwnd, int index, Proc proc);
  [DllImport("user32.dll")] static extern IntPtr DefWindowProcW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  // msg: a buffer for a MSG, 48 bytes.
  [DllImport("user32.dll")] static extern int GetMessageW(IntPtr msg, IntPtr hwnd, uint min, uint max);
  [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(IntPtr msg);
  [DllImport("kernel32.dll")] static extern void Sleep(uint ms);

  static IntPtr Record(IntPtr hwnd, uint msg, IntPtr w, IntPtr l) {
    if (msg == 0x1A && l != IntPtr.Zero) {
      lock (texts) { texts.Add(Marshal.PtrToStringUni(l)); }
    }
    return DefWindowProcW(hwnd, msg, w, l);
  }

  static void Run(bool answer) {
    ManualResetEvent ready = new ManualResetEvent(false);
    IntPtr hwnd = IntPtr.Zero;
    Thread thread = new Thread(delegate() {
      hwnd = CreateWindowExW(0, "STATIC", "qconvoy-mock", 0, 0, 0, 1, 1, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
      if (answer) { SetWindowLongPtrW(hwnd, -4, record); }
      ready.Set();
      if (answer) {
        IntPtr msg = Marshal.AllocHGlobal(48);
        while (GetMessageW(msg, IntPtr.Zero, 0, 0) > 0) { DispatchMessageW(msg); }
      }
      // A managed wait would answer sent messages.
      while (!released) { Sleep(100); }
    });
    thread.IsBackground = true;
    thread.Start();
    ready.WaitOne();
    if (hwnd == IntPtr.Zero) { throw new InvalidOperationException("no window"); }
  }

  public static void Answering() { Run(true); }
  public static void NotAnswering(int count) { for (int i = 0; i < count; i++) { Run(false); } }
  public static void Release() { released = true; }
  public static string[] Texts() { lock (texts) { return texts.ToArray(); } }
}
'@

$saved = Get-RawPath 'user'
try {
  foreach ($case in $cases) {
    $name, $kind, $before, $installed, $removed = $case
    Set-UserPath $before $kind
    if ($null -eq $kind) { $kind = 'ExpandString' }
    $code = Invoke-Setup @('/S', '/USER')
    if ($code -ne 0) { throw "setup /S /USER over a user Path with $name exited $code" }
    $after = Get-RawPath 'user'
    if ($after.Value -cne $installed -or $after.Kind -ne $kind) { throw "setup over a user Path with $name wrote $($after.Kind) [$($after.Value)], expected $kind [$installed]" }
    Invoke-Uninstall $dir "per-user over a Path with $name"
    $after = Get-RawPath 'user'
    if ($after.Value -cne $removed -or $after.Kind -ne $kind) { throw "uninstall over a user Path with $name left $($after.Kind) [$($after.Value)], expected $kind [$removed]" }
  }
  Write-Output "PASS: over a user Path with $(($cases | ForEach-Object { $_[0] }) -join ', '), setup added one entry at most, the uninstaller removed only entries naming the folder, and the type stayed"

  [byte[]] $bytes = 1, 2, 3, 4
  Set-UserPath $bytes 'Binary'
  $err = Join-Path $work 'path.err'
  $process = Start-Wait $setup @('/S', '/USER') $err
  $text = Get-Content -LiteralPath $err -Raw
  if ($process.ExitCode -ne 0) { throw "setup /S /USER over a binary user Path exited $($process.ExitCode): $text" }
  $expected = "could not add $dir in the user Path: its registry type is 3, not text"
  if (-not $text -or -not $text.Contains($expected)) { throw "setup over a binary user Path wrote [$text] to standard error, expected [$expected]" }
  $key = Get-PathKey 'user'
  try { $left = @($key.GetValue('Path')) -join ',' } finally { $key.Close() }
  if ($left -ne '1,2,3,4') { throw "setup changed a binary user Path to [$left]" }
  Invoke-Uninstall $dir 'per-user over a binary Path'
  Write-Output 'PASS: setup /S named a user Path that is no text on standard error, left it as it was and installed'
} finally {
  Set-UserPath $saved.Value $saved.Kind
}

# 5 s for each of these windows would be 100 s.
[SettingWindows]::Answering()
[SettingWindows]::NotAnswering(20)
try {
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $code = Invoke-Setup @('/S', '/USER')
  $seconds = [int]$clock.Elapsed.TotalSeconds
  if ($code -ne 0) { throw "setup /S /USER beside windows that do not answer exited $code" }
  Wait-Until { [SettingWindows]::Texts() -ccontains 'Environment' } "a window got no WM_SETTINGCHANGE for Environment, only [$([SettingWindows]::Texts() -join ', ')]"
  if ($seconds -ge 80) { throw "setup /S /USER beside 20 windows that do not answer took $seconds s" }
  Write-Output "PASS: beside 20 windows that do not answer, setup /S ended in $seconds s and another window learned of the new environment"
} finally {
  [SettingWindows]::Release()
}
Invoke-Uninstall $dir 'per-user after the environment broadcast'
