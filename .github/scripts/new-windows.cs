using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

// A job that holds this process and every process that it or one of those starts from now on.
// Windows puts a new process in the jobs of the one that creates it, also once that one has ended,
// and the job lets no process leave. A process that a service starts for one of them is not in it.
public static class RunJob {
    public const string Name = @"Global\QConvoyInstallerRun";

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateJobObjectW(IntPtr attributes, string name);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] static extern bool IsProcessInJob(IntPtr process, IntPtr job, out bool inside);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);

    static IntPtr job;

    public static void Start() {
        job = CreateJobObjectW(IntPtr.Zero, Name);
        if (job == IntPtr.Zero || !AssignProcessToJobObject(job, GetCurrentProcess())) { throw new Win32Exception(); }
    }

    // True only when Windows says that the process of hwnd is not in the job. An ended process or one
    // that cannot be opened gives false.
    public static bool IsOutside(IntPtr hwnd) {
        int pid, now;
        GetWindowThreadProcessId(hwnd, out pid);
        // PROCESS_QUERY_LIMITED_INFORMATION
        IntPtr process = OpenProcess(0x1000, false, pid);
        if (process == IntPtr.Zero) { return false; }
        try {
            bool inside;
            if (!IsProcessInJob(process, job, out inside) || inside) { return false; }
            // The window is still there, so the handle is not of a later process with the same id.
            return GetWindowThreadProcessId(hwnd, out now) != 0 && now == pid;
        } finally {
            CloseHandle(process);
        }
    }
}

// Records every window that becomes visible between Start and Stop, as "process id [class] caption".
public static class NewWindows {
    delegate bool EnumProc(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int max);

    static HashSet<IntPtr> known;
    static List<string> found, others;
    static volatile bool stop;
    static Thread thread;

    static void Look(bool record) {
        EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
            if (IsWindowVisible(hwnd) && known.Add(hwnd) && record) {
                bool outside = RunJob.IsOutside(hwnd);
                int pid;
                GetWindowThreadProcessId(hwnd, out pid);
                string name = "?";
                try { name = Process.GetProcessById(pid).ProcessName; } catch (Exception) { }
                StringBuilder cls = new StringBuilder(64), text = new StringBuilder(256);
                GetClassNameW(hwnd, cls, cls.Capacity);
                GetWindowTextW(hwnd, text, text.Capacity);
                lock (known) { (outside ? others : found).Add(name + " " + pid + " [" + cls + "] " + text); }
            }
            return true;
        }, IntPtr.Zero);
    }

    public static void Start() {
        known = new HashSet<IntPtr>();
        found = new List<string>();
        others = new List<string>();
        stop = false;
        Look(false);
        thread = new Thread(delegate() { while (!stop) { Look(true); Thread.Sleep(5); } });
        thread.IsBackground = true;
        thread.Start();
    }

    public static void Stop() {
        stop = true;
        thread.Join();
    }

    // The windows of processes outside RunJob.
    public static string[] Others() { lock (known) { return others.ToArray(); } }

    // All others.
    public static string[] Found() { lock (known) { return found.ToArray(); } }
}
