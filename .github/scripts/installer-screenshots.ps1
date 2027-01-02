# Walks the $env:TARGET setup interactively and saves each page as a PNG in
# installer-screenshots\: a per-machine install that ticks the desktop
# shortcuts box and leaves Run QConvoy Send checked, its uninstaller, then a
# portable install into a temporary folder, then the elevated instance the
# type page starts for all users (/MACHINE /ELEVATED), here with /SERVICE,
# which must open on the folder page with Back disabled, show the service
# page and leave the QConvoyReceive service running, which its silent
# uninstall removes. Before that, setup over the service shows the page with
# the installed values: unedited it changes nothing, and a new port is all it
# changes. After each install the finish page must
# have started qconvoy-send.exe from an explorer.exe, with its token elevation
# equal to the shell's, setup's progress bar must have been full when its page
# was complete, and the per-machine install must have written both
# common desktop shortcuts, which its uninstaller removes; QConvoy Send is
# then stopped. Each page must show a bitmap, and every visible bitmap control
# must have SS_CENTERIMAGE, which setup's scaled-art functions set; the walk
# prints each one's size and the window DPI. A shell with elevation 0 makes
# this the unelevated check; on a runner whose shell is elevated it checks the
# launch path only. Pages are driven by window messages (the Next button's
# WM_COMMAND, BM_CLICK on a radio button or check box, WM_SETTEXT on the
# folder box) and captured with PrintWindow, so no window needs the focus. A
# held-file or running-QConvoy box gets Retry, up to 10 times. After the
# uninstaller walk, %TEMP% holds no temporary copy it added. A page that
# does not settle logs and saves the setup's windows (diag-*.png). Run with
# Windows PowerShell from the repository root on a runner with a desktop,
# with no QConvoy installed.
$ErrorActionPreference = 'Stop'

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public static class SetupUi {
  [StructLayout(LayoutKind.Sequential)]
  public struct Rect { public int Left, Top, Right, Bottom; }
  public delegate bool EnumProc(IntPtr hwnd, IntPtr data);

  [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr hwnd);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr hwnd, EnumProc proc, IntPtr data);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr w, string l);

  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  static extern int GetClassName(IntPtr hwnd, StringBuilder name, int max);

  [DllImport("user32.dll")] static extern IntPtr GetShellWindow();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);

  // The process id of the desktop shell, 0 without one.
  public static int ShellPid() {
    int pid = 0;
    IntPtr shell = GetShellWindow();
    if (shell != IntPtr.Zero) { GetWindowThreadProcessId(shell, out pid); }
    return pid;
  }

  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
  [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
  [DllImport("advapi32.dll")]
  static extern bool GetTokenInformation(IntPtr token, int infoClass, out int info, int length, out int returned);

  // A DWORD from process pid's token: class 20 TokenElevation (1 elevated, 0 not)
  // or 18 TokenElevationType (1 default, 2 full, 3 limited); -1 when unreadable.
  public static int TokenValue(int pid, int infoClass) {
    IntPtr process = OpenProcess(0x1000, false, pid);
    if (process == IntPtr.Zero) { return -1; }
    try {
      IntPtr token;
      if (!OpenProcessToken(process, 0x0008, out token)) { return -1; }
      try {
        int value;
        int returned;
        return GetTokenInformation(token, infoClass, out value, 4, out returned) ? value : -1;
      } finally {
        CloseHandle(token);
      }
    } finally {
      CloseHandle(process);
    }
  }

  // The visible dialog whose caption starts with prefix: a page may append
  // to the caption.
  public static IntPtr Find(string prefix) {
    IntPtr found = IntPtr.Zero;
    EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
      StringBuilder cls = new StringBuilder(64);
      GetClassName(hwnd, cls, cls.Capacity);
      if (IsWindowVisible(hwnd) && cls.ToString() == "#32770" && TextOf(hwnd).StartsWith(prefix)) {
        found = hwnd;
        return false;
      }
      return true;
    }, IntPtr.Zero);
    return found;
  }

  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr data);

  // The titles of the visible top-level windows, one per line.
  public static string TopLevel() {
    StringBuilder all = new StringBuilder();
    EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
      if (IsWindowVisible(hwnd)) { all.Append(TextOf(hwnd)).Append('\n'); }
      return true;
    }, IntPtr.Zero);
    return all.ToString();
  }

  public static bool NextEnabled(IntPtr hwnd) {
    IntPtr next = GetDlgItem(hwnd, 1);
    return next != IntPtr.Zero && IsWindowEnabled(next);
  }

  public static bool BackEnabled(IntPtr hwnd) {
    IntPtr back = GetDlgItem(hwnd, 3);
    return back != IntPtr.Zero && IsWindowVisible(back) && IsWindowEnabled(back);
  }

  [DllImport("user32.dll")]
  static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

  // Posted, so a page that opens a message box does not block the caller.
  public static void Next(IntPtr hwnd) { Command(hwnd, 1); }

  // Posts WM_COMMAND for control id id, as a click on that button does.
  public static void Command(IntPtr hwnd, int id) { PostMessage(hwnd, 0x0111, (IntPtr) id, IntPtr.Zero); }

  public static bool Visible(IntPtr hwnd) { return IsWindowVisible(hwnd); }

  public static int ProcessOf(IntPtr hwnd) {
    int pid;
    GetWindowThreadProcessId(hwnd, out pid);
    return pid;
  }

  // The top-level windows, visible or not, of the processes in pids.
  public static IntPtr[] WindowsOf(int[] pids) {
    List<IntPtr> found = new List<IntPtr>();
    EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
      if (Array.IndexOf(pids, ProcessOf(hwnd)) >= 0) { found.Add(hwnd); }
      return true;
    }, IntPtr.Zero);
    return found.ToArray();
  }

  public static string ClassOf(IntPtr hwnd) {
    StringBuilder cls = new StringBuilder(64);
    GetClassName(hwnd, cls, cls.Capacity);
    return cls.ToString();
  }

  // hwnd's class, caption and visibility, then each child's class, control id
  // and text, one per line.
  public static string Describe(IntPtr hwnd) {
    StringBuilder all = new StringBuilder();
    all.AppendFormat("{0} [{1}] \"{2}\" {3}\n", hwnd, ClassOf(hwnd), TextOf(hwnd), IsWindowVisible(hwnd) ? "visible" : "hidden");
    EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr data) {
      all.AppendFormat("  [{0}] {1} \"{2}\"{3}\n", ClassOf(child), GetDlgCtrlID(child), TextOf(child), IsWindowVisible(child) ? "" : " hidden");
      return true;
    }, IntPtr.Zero);
    return all.ToString();
  }

  static string TextOf(IntPtr hwnd) {
    StringBuilder text = new StringBuilder(1024);
    GetWindowText(hwnd, text, text.Capacity);
    return text.ToString();
  }

  // The visible text of every child window, one per line: changes with the page.
  public static string Texts(IntPtr hwnd) {
    StringBuilder all = new StringBuilder();
    EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr data) {
      if (IsWindowVisible(child)) { all.Append(TextOf(child)).Append('\n'); }
      return true;
    }, IntPtr.Zero);
    return all.ToString();
  }

  // Sends BM_CLICK to the visible child whose text is exactly text.
  public static bool Click(IntPtr hwnd, string text) {
    IntPtr found = IntPtr.Zero;
    EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr data) {
      if (IsWindowVisible(child) && TextOf(child) == text) { found = child; return false; }
      return true;
    }, IntPtr.Zero);
    if (found == IntPtr.Zero) { return false; }
    SendMessage(found, 0x00F5, IntPtr.Zero, IntPtr.Zero);
    return true;
  }

  // Sets the text of the visible child with control id id.
  public static bool SetText(IntPtr hwnd, int id, string text) {
    IntPtr found = IntPtr.Zero;
    EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr data) {
      if (IsWindowVisible(child) && GetDlgCtrlID(child) == id) { found = child; return false; }
      return true;
    }, IntPtr.Zero);
    if (found == IntPtr.Zero) { return false; }
    SendMessage(found, 0x000C, IntPtr.Zero, text);
    return true;
  }

  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr hwnd, int index);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);

  // Each visible bitmap static under hwnd, one per line: control id, client
  // size, and "centered" when it has SS_CENTERIMAGE.
  public static string Art(IntPtr hwnd) {
    StringBuilder all = new StringBuilder();
    EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr data) {
      StringBuilder cls = new StringBuilder(64);
      GetClassName(child, cls, cls.Capacity);
      int style = GetWindowLong(child, -16);
      if (IsWindowVisible(child) && cls.ToString() == "Static" && (style & 0x1F) == 0x0E) {
        Rect rect;
        GetClientRect(child, out rect);
        all.AppendFormat("{0} {1}x{2}{3}\n", GetDlgCtrlID(child), rect.Right, rect.Bottom, (style & 0x200) != 0 ? " centered" : "");
      }
      return true;
    }, IntPtr.Zero);
    return all.ToString();
  }

  public static void Capture(IntPtr hwnd, string path) {
    Rect rect;
    GetWindowRect(hwnd, out rect);
    using (Bitmap image = new Bitmap(rect.Right - rect.Left, rect.Bottom - rect.Top)) {
      using (Graphics g = Graphics.FromImage(image)) {
        IntPtr hdc = g.GetHdc();
        PrintWindow(hwnd, hdc, 2);
        g.ReleaseHdc(hdc);
      }
      image.Save(path, ImageFormat.Png);
    }
  }
}
'@
. (Join-Path $PSScriptRoot 'temp-copies.ps1')
. (Join-Path $PSScriptRoot 'progress-bar.ps1')

$policy = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
$elevated = ([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Write-Host "UAC: EnableLUA=$($policy.EnableLUA) ConsentPromptBehaviorAdmin=$($policy.ConsentPromptBehaviorAdmin) elevated=$elevated"
$out = Join-Path $PWD 'installer-screenshots'
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Path $out | Out-Null
$setup = (Get-Item "dist\qconvoy-*-$env:TARGET-setup.exe").FullName
$script:n = 0
$script:heldSaved = $false
$shellPid = [SetupUi]::ShellPid()
if ($shellPid -eq 0) { throw 'no desktop shell window' }
$shellElevation = [SetupUi]::TokenValue($shellPid, 20)
Write-Host "shell $shellPid $((Get-Process -Id $shellPid).Name): elevation $shellElevation, type $([SetupUi]::TokenValue($shellPid, 18)); this PowerShell: elevation $([SetupUi]::TokenValue($PID, 20)), type $([SetupUi]::TokenValue($PID, 18))"

# True while a process has a QConvoy program under $Dir loaded; the uninstaller then stops at its
# "QConvoy is running" prompt. Same test as installer-helpers.ps1.
function Test-Loaded([string] $Dir) {
  foreach ($file in @('qconvoy.exe', 'qconvoy-send.exe', 'qconvoy-receive.exe')) {
    try {
      [IO.File]::Open((Join-Path $Dir $file), 'Open', 'Write', 'ReadWrite, Delete').Dispose()
    } catch {
      $e = $_.Exception
      if ($e.InnerException) { $e = $e.InnerException }
      # 0x80070020 ERROR_SHARING_VIOLATION
      if ($e.HResult -eq -2147024864) { return $true }
      throw
    }
  }
  $false
}

# The processes running an executable under $Dir, except the QConvoyReceive service, which the
# /SERVICE walk leaves running for its own check and the uninstaller stops.
function Get-QConvoyProcess([string] $Dir) {
  $servicePid = (Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'" -ErrorAction SilentlyContinue).ProcessId
  @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith("$Dir\", [StringComparison]::OrdinalIgnoreCase) -and $_.ProcessId -ne $servicePid })
}

# Stops every process Get-QConvoyProcess lists and waits up to 120 s until Windows releases
# their images; with the service running, until they have exited.
function Stop-QConvoy([string] $Dir) {
  Get-QConvoyProcess $Dir | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  $deadline = (Get-Date).AddSeconds(120)
  $service = Get-Service QConvoyReceive -ErrorAction SilentlyContinue
  while ($(if ($service) { (Get-QConvoyProcess $Dir).Count -gt 0 } else { Test-Loaded $Dir })) {
    if ((Get-Date) -gt $deadline) { throw "QConvoy from $Dir still holds its images" }
    Start-Sleep -Milliseconds 500
  }
}

# Records each qconvoy-send.exe and explorer.exe start under the source identifier $Name.
function Watch-Starts([string] $Name) {
  Register-CimIndicationEvent -Query "SELECT * FROM Win32_ProcessStartTrace WHERE ProcessName = 'qconvoy-send.exe' OR ProcessName = 'explorer.exe'" -SourceIdentifier $Name | Out-Null
}

# Returns the dialog whose caption starts with $Title, waiting up to 60 s.
function Wait-Window([string] $Title) {
  $deadline = (Get-Date).AddSeconds(60)
  while ((Get-Date) -lt $deadline) {
    $hwnd = [SetupUi]::Find($Title)
    if ($hwnd -ne [IntPtr]::Zero) { return $hwnd }
    Start-Sleep -Milliseconds 200
  }
  Write-Host "visible top-level windows:`n$([SetupUi]::TopLevel())"
  throw "no window titled $Title within 60 s"
}

# Logs each top-level window of the process that owns $Hwnd and of its
# descendants, with its controls, and saves each visible one as diag-*.png. The
# uninstaller's window belongs to the copy of uninstall-worker.exe in %TEMP%.
function Write-Windows([IntPtr] $Hwnd) {
  $pids = @([SetupUi]::ProcessOf($Hwnd))
  $processes = @(Get-CimInstance Win32_Process)
  for ($i = 0; $i -lt $pids.Count; $i++) {
    foreach ($process in $processes) {
      if ($process.ParentProcessId -eq $pids[$i] -and $pids -notcontains [int] $process.ProcessId) { $pids += [int] $process.ProcessId }
    }
  }
  foreach ($process in @($processes | Where-Object { $pids -contains [int] $_.ProcessId })) {
    Write-Host "process $($process.ProcessId) parent $($process.ParentProcessId) $($process.ExecutablePath)"
  }
  $windows = [SetupUi]::WindowsOf([int[]] $pids)
  for ($i = 0; $i -lt $windows.Count; $i++) {
    Write-Host ([SetupUi]::Describe($windows[$i]))
    if ([SetupUi]::Visible($windows[$i])) { Save-Diagnostic $windows[$i] "window-$i" }
  }
}

function Save-Diagnostic([IntPtr] $Hwnd, [string] $Name) {
  $file = Join-Path $out "diag-$Name.png"
  [SetupUi]::Capture($Hwnd, $file)
  Write-Host "saved $file"
}

# The visible #32770 box, other than $Hwnd, of the process that owns $Hwnd and
# shows the held-file or running-QConvoy text of CloseHeld or CloseRunning;
# IntPtr.Zero without one.
function Find-HeldBox([IntPtr] $Hwnd) {
  foreach ($window in [SetupUi]::WindowsOf(@([SetupUi]::ProcessOf($Hwnd)))) {
    if ($window -ne $Hwnd -and [SetupUi]::Visible($window) -and [SetupUi]::ClassOf($window) -eq '#32770') {
      $text = [SetupUi]::Texts($window)
      if ($text.Contains('Another program has ') -or $text.Contains('QConvoy is running from ')) { return $window }
    }
  }
  [IntPtr]::Zero
}

# Waits up to 180 s for a page other than $Previous whose text has not changed
# for 1.5 s with Next enabled, and returns its text; $null once the window
# $Hwnd is gone. Pages may change the window's caption, so the window is
# tracked by handle. A held-file or running-QConvoy box gets Retry after 2 s, as
# a user would press it, up to 10 times; the first is saved as diag-held.png.
# A timeout logs and saves the process's windows first.
function Wait-Page([IntPtr] $Hwnd, [string] $Previous) {
  $deadline = (Get-Date).AddSeconds(180)
  $last = $null
  $since = Get-Date
  $retries = 0
  while ((Get-Date) -lt $deadline) {
    if (-not [SetupUi]::IsWindow($Hwnd)) { return $null }
    $box = Find-HeldBox $Hwnd
    if ($box -ne [IntPtr]::Zero) {
      $boxText = [SetupUi]::Texts($box)
      if ($retries -eq 10) { throw "the box stayed after 10 retries:`n$boxText" }
      $retries++
      $held = if ($boxText -match 'Another program has (.+?) open in ') { "held file $($Matches[1])" } else { 'QConvoy running' }
      Write-Host "$(Get-Date -Format o) retry $retries`: $held"
      if (-not $script:heldSaved) {
        $script:heldSaved = $true
        Save-Diagnostic $box 'held'
      }
      Start-Sleep -Seconds 2
      # IDRETRY
      [SetupUi]::Command($box, 4)
      $closed = (Get-Date).AddSeconds(10)
      while ([SetupUi]::IsWindow($box) -and (Get-Date) -lt $closed) { Start-Sleep -Milliseconds 100 }
      continue
    }
    $text = [SetupUi]::Texts($Hwnd)
    if ($text -cne $last) {
      $last = $text
      $since = Get-Date
    } elseif ($text -cne $Previous -and [SetupUi]::NextEnabled($Hwnd) -and ((Get-Date) - $since).TotalMilliseconds -ge 1500) {
      return $text
    }
    Start-Sleep -Milliseconds 200
  }
  Write-Windows $Hwnd
  throw "the window showed no new settled page within 180 s; last text:`n$last"
}

function Save-Window([IntPtr] $Hwnd, [string] $Name) {
  $script:n++
  $file = Join-Path $out ('{0:D2}-{1}.png' -f $script:n, $Name)
  [SetupUi]::Capture($Hwnd, $file)
  Write-Host "saved $file"
}

# Saves each page of the window $Title and presses Next until the window
# closes. $OnPage runs on each page and returns $true when it changed the
# page, which is then saved again before Next. Setup's progress bar must be
# full once its page is complete.
function Invoke-Walk([string] $Title, [string] $Prefix, [scriptblock] $OnPage) {
  $hwnd = Wait-Window $Title
  $previous = ''
  $full = $Title -ne 'QConvoy Setup'
  for ($page = 1; $page -le 12; $page++) {
    $text = Wait-Page $hwnd $previous
    if ($null -eq $text) {
      if (-not $full) { throw "$Title showed no progress bar" }
      return
    }
    Write-Host "page $page`: $(($text -split "`n" | Where-Object { $_ }) -join ' | ')"
    Save-Window $hwnd ('{0}-{1}' -f $Prefix, $page)
    if ($Title -eq 'QConvoy Setup' -and (Test-ProgressFull $hwnd)) { $full = $true }
    $art = @([SetupUi]::Art($hwnd) -split "`n" | Where-Object { $_ })
    Write-Host "page $page bitmaps at $([SetupUi]::GetDpiForWindow($hwnd)) DPI: $($art -join ', ')"
    if ($art.Count -eq 0) { throw "page $page shows no bitmap" }
    if (@($art | Where-Object { -not $_.EndsWith(' centered') }).Count -gt 0) { throw "page $page shows a bitmap the scaled art did not set: $($art -join ', ')" }
    if ($OnPage -and (& $OnPage $hwnd)) {
      Start-Sleep -Milliseconds 800
      Save-Window $hwnd ('{0}-{1}-set' -f $Prefix, $page)
    }
    $previous = [SetupUi]::Texts($hwnd)
    [SetupUi]::Next($hwnd)
  }
  throw "$Title still open after 12 pages"
}

# Waits for the QConvoy Send the finish page started from $Dir; throws unless
# the qconvoy-send.exe started (events under $Name) has an explorer.exe parent and every
# process running from $Dir has the shell's token elevation; then stops them.
function Test-Launched([string] $Dir, [string] $Name) {
  $deadline = (Get-Date).AddSeconds(60)
  do {
    $running = Get-QConvoyProcess $Dir
    if ($running.Count -gt 0) { break }
    Start-Sleep -Milliseconds 500
  } while ((Get-Date) -lt $deadline)
  if ($running.Count -eq 0) { throw "the finish page started no QConvoy Send from $Dir within 60 s" }
  try {
    # The start trace event can arrive after the process is listed.
    $deadline = (Get-Date).AddSeconds(30)
    do {
      $starts = @(Get-Event -SourceIdentifier $Name -ErrorAction SilentlyContinue | ForEach-Object { $_.SourceEventArgs.NewEvent })
      if (@($starts | Where-Object { $_.ProcessName -eq 'qconvoy-send.exe' }).Count -gt 0) { break }
      Start-Sleep -Milliseconds 500
    } while ((Get-Date) -lt $deadline)
    $explorers = @($shellPid)
    foreach ($start in $starts) {
      Write-Host "$($start.ProcessName) $($start.ProcessID) started by $($start.ParentProcessID)"
      if ($start.ProcessName -eq 'explorer.exe') { $explorers += [int] $start.ProcessID }
    }
    $launches = @($starts | Where-Object { $_.ProcessName -eq 'qconvoy-send.exe' })
    if ($launches.Count -eq 0) { throw "no qconvoy-send.exe start was traced" }
    foreach ($launch in $launches) {
      if ($explorers -notcontains [int] $launch.ParentProcessID) { throw "qconvoy-send.exe $($launch.ProcessID) was started by $($launch.ParentProcessID), not by explorer.exe" }
    }
    foreach ($process in $running) {
      $elevation = [SetupUi]::TokenValue($process.ProcessId, 20)
      $type = [SetupUi]::TokenValue($process.ProcessId, 18)
      $owner = Invoke-CimMethod -InputObject $process -MethodName GetOwner
      Write-Host "$($process.ExecutablePath) $($process.ProcessId) parent $($process.ParentProcessId) owner $($owner.Domain)\$($owner.User): elevation $elevation, type $type"
      if ($elevation -ne $shellElevation) { throw "$($process.ExecutablePath) runs with token elevation $elevation, the shell with $shellElevation" }
    }
  } finally {
    Unregister-Event -SourceIdentifier $Name
    Remove-Event -SourceIdentifier $Name -ErrorAction SilentlyContinue
    Stop-QConvoy $Dir
  }
  Write-Output "PASS: explorer.exe started QConvoy Send from $Dir with the shell's token elevation $shellElevation"
}

$installed = Join-Path $env:ProgramFiles 'QConvoy'
$links = @('QConvoy Send.lnk', 'QConvoy Receive.lnk')
$commonDesktop = [Environment]::GetFolderPath('CommonDesktopDirectory')
Write-Host "starting $setup"
Watch-Starts 'setup-start'
Start-Process -FilePath $setup | Out-Null
Invoke-Walk 'QConvoy Setup' 'setup' {
  param($hwnd)
  [SetupUi]::Click($hwnd, 'Create &desktop shortcuts')
}
Test-Launched $installed 'setup-start'
foreach ($link in $links) {
  $path = Join-Path $commonDesktop $link
  if (-not (Test-Path $path)) { throw "the desktop shortcuts box wrote no $path" }
}

# The uninstaller runs from a copy in %TEMP%; its window is found by title. The copy and its
# folder must be gone after the walk.
$temp = @(Get-TempCopies)
Start-Process -FilePath (Join-Path $installed 'uninstall.exe') | Out-Null
Invoke-Walk 'QConvoy Uninstall' 'uninstall' $null
foreach ($link in $links) {
  if (Test-Path (Join-Path $commonDesktop $link)) { throw "the uninstaller left $(Join-Path $commonDesktop $link)" }
}
Assert-NoTempCopy $temp 'the interactive uninstall'

# The portable walk picks Portable on the type page and a temporary folder on
# the folder page (control 1019).
$portable = Join-Path $env:RUNNER_TEMP 'QConvoy Portable'
Write-Host "starting $setup"
Watch-Starts 'portable-start'
Start-Process -FilePath $setup | Out-Null
Invoke-Walk 'QConvoy Setup' 'portable' {
  param($hwnd)
  if ([SetupUi]::Click($hwnd, '&Portable')) { return $true }
  if ([SetupUi]::SetText($hwnd, 1019, $portable)) { return $true }
  $false
}
if (-not (Test-Path (Join-Path $portable 'portable.txt'))) { throw "the portable install wrote no portable.txt in $portable" }
Test-Launched $portable 'portable-start'
foreach ($folder in @($commonDesktop, [Environment]::GetFolderPath('Desktop'))) {
  foreach ($link in $links) {
    if (Test-Path (Join-Path $folder $link)) { throw "the portable install wrote $(Join-Path $folder $link)" }
  }
}
# A stopped program's image stays locked briefly after it exits.
$deadline = (Get-Date).AddSeconds(30)
while ($true) {
  try {
    Remove-Item -Recurse -Force $portable
    break
  } catch {
    if ((Get-Date) -gt $deadline) {
      Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath } | ForEach-Object { Write-Host "$($_.ProcessId) $($_.ExecutablePath)" }
      throw
    }
    Start-Sleep -Milliseconds 500
  }
}

# The elevated instance: this shell is elevated already, so it starts setup
# with the switches the type page passes.
Write-Host "starting $setup /MACHINE /ELEVATED /SERVICE"
Watch-Starts 'elevated-start'
Start-Process -FilePath $setup -ArgumentList '/MACHINE', '/ELEVATED', '/SERVICE' | Out-Null
$script:elevatedPage = 0
Invoke-Walk 'QConvoy Setup' 'elevated' {
  param($hwnd)
  $script:elevatedPage++
  if ($script:elevatedPage -eq 1) {
    $text = [SetupUi]::Texts($hwnd)
    if (-not $text.Contains('Choose Install Location')) { throw "the elevated setup opened on another page than the folder page:`n$text" }
    if ([SetupUi]::BackEnabled($hwnd)) { throw 'the elevated setup left Back enabled on the folder page' }
  }
  $text = [SetupUi]::Texts($hwnd)
  if ($text.Contains('has been installed') -and -not ($text.Contains('key fingerprint ') -and $text.Contains('the key for senders is in '))) { throw "the finish page shows no fingerprint or sender key:`n$text" }
  $false
}
Test-Launched $installed 'elevated-start'
$service = Get-Service QConvoyReceive -ErrorAction SilentlyContinue
if (-not $service -or $service.Status -ne 'Running') {
  $info = Get-CimInstance Win32_Service -Filter "Name='QConvoyReceive'"
  $log = Get-Content -LiteralPath (Join-Path $env:ProgramData 'QConvoy\qconvoy.log') -ErrorAction SilentlyContinue
  throw "the service page left the QConvoyReceive service [$($service.Status)], exit $($info.ExitCode)/$($info.ServiceSpecificExitCode), log:`n$($log -join "`n")"
}
# Over the installed service: the page shows its values and changes nothing, then takes a new port.
$toml = Join-Path $env:ProgramData 'QConvoy\qconvoy.toml'
$before = [IO.File]::ReadAllText($toml)
$landing = Join-Path $env:ProgramData 'QConvoy\landing'
foreach ($port in @('7655', '7726')) {
  Watch-Starts "service-$port"
  Start-Process -FilePath $setup -ArgumentList '/MACHINE', '/ELEVATED' | Out-Null
  $script:servicePages = 0
  Invoke-Walk 'QConvoy Setup' "service-$port" {
    param($hwnd)
    $text = [SetupUi]::Texts($hwnd)
    if (-not $text.Contains('Keep or change the settings of the installed receive service.')) { return $false }
    $script:servicePages++
    foreach ($value in @('7655', $landing)) {
      if (@($text -split "`n") -notcontains $value) { throw "the service page does not show the installed $value`:`n$text" }
    }
    # The port field.
    if ($port -ne '7655') { return [SetupUi]::SetText($hwnd, 1201, $port) }
    $false
  }
  Test-Launched $installed "service-$port"
  if ($script:servicePages -ne 1) { throw "setup over the service showed its page $($script:servicePages) times" }
  if ([IO.File]::ReadAllText($toml) -cne $before.Replace(':7655', ":$port")) { throw "setup over the service with port $port left`n$([IO.File]::ReadAllText($toml))" }
  (Get-Service QConvoyReceive).WaitForStatus('Running', [TimeSpan]::FromSeconds(60))
}
Write-Output 'PASS: the service page over an installed service showed its port and landing folder, changed nothing unedited, and changed the port alone'
$process = Start-Process -FilePath (Join-Path $installed 'uninstall.exe') -ArgumentList '/S', "_?=$installed" -PassThru
$null = $process.Handle
if (-not $process.WaitForExit(300000)) { throw 'the silent uninstall did not exit within 300 s' }
if ($process.ExitCode -ne 0) { throw "the silent uninstall exited $($process.ExitCode)" }
# uninstall.exe stays locked for a moment after its process exits.
$deadline = (Get-Date).AddSeconds(30)
while ($true) {
  try {
    Remove-Item -Recurse -Force -LiteralPath $installed -ErrorAction Stop
    break
  } catch {
    if ((Get-Date) -gt $deadline) { throw }
    Start-Sleep -Milliseconds 500
  }
}
if (Get-Service QConvoyReceive -ErrorAction SilentlyContinue) { throw 'the silent uninstall left the QConvoyReceive service' }
Remove-Item -Recurse -Force -LiteralPath (Join-Path $env:ProgramData 'QConvoy')
Write-Output 'PASS: the elevated instance opened on the folder page with Back disabled, installed for all users with the receive service running, and its uninstall removed the service'
Write-Output "PASS: saved $script:n installer pages in $out"
