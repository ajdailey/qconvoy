# Dot-sourced by the scripts that walk the pages of setup.
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class ProgressBar {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string text);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

  // The position and the upper limit of the visible progress bar on a page of setup, null without one.
  public static int[] Read(IntPtr setup) {
    IntPtr page = IntPtr.Zero;
    while ((page = FindWindowExW(setup, page, "#32770", null)) != IntPtr.Zero) {
      IntPtr bar = FindWindowExW(page, IntPtr.Zero, "msctls_progress32", null);
      // PBM_GETPOS, PBM_GETRANGE
      if (bar != IntPtr.Zero && IsWindowVisible(bar)) { return new int[] { (int) SendMessageW(bar, 0x0408, IntPtr.Zero, IntPtr.Zero), (int) SendMessageW(bar, 0x0407, IntPtr.Zero, IntPtr.Zero) }; }
    }
    return null;
  }
}
"@

# Returns $true when the complete page $Hwnd of setup has a progress bar, and throws unless that is full.
function Test-ProgressFull([IntPtr] $Hwnd) {
  $bar = [ProgressBar]::Read($Hwnd)
  if ($null -eq $bar) { return $false }
  Write-Host "progress bar at $($bar[0]) of $($bar[1])"
  if ($bar[1] -le 0 -or $bar[0] -ne $bar[1]) { throw "setup completed with its progress bar at $($bar[0]) of $($bar[1])" }
  $true
}
