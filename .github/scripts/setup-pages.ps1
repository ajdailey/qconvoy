# Dot-sourced by the scripts that walk the pages of setup or the uninstaller, by window message.
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class SetupPages {
  delegate bool EnumProc(IntPtr hwnd, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr hwnd, EnumProc proc, IntPtr data);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int max);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int max);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);

  // The visible window, other than not, of setup or the uninstaller. It keeps its handle while
  // its caption changes with the page.
  public static IntPtr Find(IntPtr not) {
    IntPtr found = IntPtr.Zero;
    EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
      StringBuilder cls = new StringBuilder(64);
      GetClassNameW(hwnd, cls, cls.Capacity);
      if (hwnd != not && IsWindowVisible(hwnd) && cls.ToString() == "#32770" && (TextOf(hwnd).StartsWith("QConvoy Setup") || TextOf(hwnd).StartsWith("QConvoy Uninstall"))) { found = hwnd; }
      return found == IntPtr.Zero;
    }, IntPtr.Zero);
    return found;
  }

  // The visible texts of the page, "" while Next is disabled.
  public static string Texts(IntPtr setup) {
    return IsWindowEnabled(GetDlgItem(setup, 1)) ? AllTexts(setup) : "";
  }

  // The visible texts of a window or message box.
  public static string AllTexts(IntPtr setup) {
    StringBuilder page = new StringBuilder();
    EnumChildWindows(setup, delegate(IntPtr hwnd, IntPtr data) {
      if (IsWindowVisible(hwnd)) { page.Append(TextOf(hwnd)).Append('|'); }
      return true;
    }, IntPtr.Zero);
    return page.ToString();
  }

  public static bool BackEnabled(IntPtr setup) { return IsWindowEnabled(GetDlgItem(setup, 3)); }

  // Clicks the visible control whose text starts with label, if any, then presses Next; true
  // when it was there.
  public static bool Next(IntPtr setup, string label) {
    IntPtr control = IntPtr.Zero;
    EnumChildWindows(setup, delegate(IntPtr hwnd, IntPtr data) {
      if (IsWindowVisible(hwnd) && TextOf(hwnd).StartsWith(label)) { control = hwnd; }
      return true;
    }, IntPtr.Zero);
    // BM_CLICK, then WM_COMMAND of the Next button.
    if (control != IntPtr.Zero) { SendMessageW(control, 0x00F5, IntPtr.Zero, IntPtr.Zero); }
    PostMessageW(setup, 0x0111, new IntPtr(1), IntPtr.Zero);
    return control != IntPtr.Zero;
  }

  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);

  // Each visible top-level window: its process id, class, caption and texts, one per line.
  public static string Windows() {
    StringBuilder all = new StringBuilder();
    EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
      if (IsWindowVisible(hwnd)) {
        int pid;
        GetWindowThreadProcessId(hwnd, out pid);
        StringBuilder cls = new StringBuilder(64);
        GetClassNameW(hwnd, cls, cls.Capacity);
        all.AppendFormat("{0} [{1}] {2}: {3}\n", pid, cls, TextOf(hwnd), AllTexts(hwnd));
      }
      return true;
    }, IntPtr.Zero);
    return all.ToString();
  }

  [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] static extern IntPtr ReadText(IntPtr hwnd, uint msg, IntPtr max, StringBuilder text);

  // The text in each visible edit control, which Texts does not have, each followed by "|".
  public static string Fields(IntPtr setup) {
    StringBuilder all = new StringBuilder();
    EnumChildWindows(setup, delegate(IntPtr hwnd, IntPtr data) {
      StringBuilder cls = new StringBuilder(64);
      GetClassNameW(hwnd, cls, cls.Capacity);
      if (IsWindowVisible(hwnd) && cls.ToString() == "Edit") {
        StringBuilder text = new StringBuilder(4096);
        // WM_GETTEXT
        ReadText(hwnd, 0x000D, new IntPtr(text.Capacity), text);
        all.Append(text).Append('|');
      }
      return true;
    }, IntPtr.Zero);
    return all.ToString();
  }

  // Posts WM_COMMAND for control id id, as a click on that button does.
  public static void Command(IntPtr hwnd, int id) { PostMessageW(hwnd, 0x0111, new IntPtr(id), IntPtr.Zero); }

  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);

  static string TextOf(IntPtr hwnd) {
    StringBuilder text = new StringBuilder(4096);
    GetWindowTextW(hwnd, text, text.Capacity);
    return text.ToString();
  }
}
"@

# Setup's visible window other than $Not, within 120 s.
function Wait-Setup([IntPtr] $Not) {
  $deadline = (Get-Date).AddSeconds(120)
  while (($hwnd = [SetupPages]::Find($Not)) -eq [IntPtr]::Zero) {
    if ((Get-Date) -gt $deadline) { throw 'setup showed no window within 120 s' }
    Start-Sleep -Milliseconds 200
  }
  $hwnd
}

# The texts of the page after the one with the texts $Old, within 300 s. A page is complete when
# its texts stay the same for 1.5 s, as in installer-screenshots.ps1.
function Wait-Page([IntPtr] $Hwnd, [string] $Old) {
  $last = ''
  $since = Get-Date
  $deadline = $since.AddSeconds(300)
  while ($true) {
    if ((Get-Date) -gt $deadline) { throw "setup showed no other page within 300 s; last page: $last" }
    Start-Sleep -Milliseconds 200
    $page = [SetupPages]::Texts($Hwnd)
    if ($page -cne $last) {
      $last = $page
      $since = Get-Date
    } elseif ($page -cne '' -and $page -cne $Old -and ((Get-Date) - $since).TotalMilliseconds -ge 1500) {
      return $page
    }
  }
}
