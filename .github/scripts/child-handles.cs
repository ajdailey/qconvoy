// ChildHandles for check-installer.ps1, compiled with Add-Type.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

public class ChildProcess {
    public string Image;
    public string[] Handles;
}

// Runs a program under the debugger API and records the handles each process it starts holds
// at its creation debug event, before that process runs any code: the handles it inherited.
// The program inherits every inheritable handle of this process.
public static class ChildHandles {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct STARTUPINFO {
        public int cb; public string lpReserved, lpDesktop, lpTitle;
        public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
        public short wShowWindow, cbReserved2;
        public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct PROCESS_INFORMATION { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcessW(string app, StringBuilder cmd, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string dir, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool WaitForDebugEvent(IntPtr ev, uint ms);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool ContinueDebugEvent(int pid, int tid, uint status);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool TerminateProcess(IntPtr process, uint code);
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")]
    static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool DuplicateHandle(IntPtr sp, IntPtr sh, IntPtr tp, out IntPtr th, uint access, bool inherit, uint options);
    [DllImport("kernel32.dll")]
    static extern int GetFileType(IntPtr h);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern int GetFinalPathNameByHandleW(IntPtr h, StringBuilder path, int size, int flags);
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool SetHandleInformation(IntPtr h, int mask, int flags);
    [DllImport("ntdll.dll")]
    static extern int NtQueryInformationProcess(IntPtr process, int cls, IntPtr info, int size, out int needed);
    [DllImport("ntdll.dll")]
    static extern int NtQueryObject(IntPtr h, int cls, IntPtr info, int size, out int needed);

    // The parent process id: InheritedFromUniqueProcessId, the sixth pointer-sized field of
    // ProcessBasicInformation (0).
    static long Parent(IntPtr process) {
        IntPtr info = Marshal.AllocHGlobal(6 * IntPtr.Size);
        try {
            int needed;
            return NtQueryInformationProcess(process, 0, info, 6 * IntPtr.Size, out needed) == 0 ? Marshal.ReadIntPtr(info, 5 * IntPtr.Size).ToInt64() : -1;
        } finally {
            Marshal.FreeHGlobal(info);
        }
    }

    static string FilePath(IntPtr h) {
        StringBuilder path = new StringBuilder(1024);
        return GetFinalPathNameByHandleW(h, path, path.Capacity, 0) > 0 ? path.ToString() : "?";
    }

    // "<value> <type>", plus the path of a disk file. The name of any other type is not read:
    // the query can block on a synchronous pipe.
    static string Describe(IntPtr process, IntPtr value) {
        IntPtr dup;
        // 2 DUPLICATE_SAME_ACCESS
        if (!DuplicateHandle(process, value, GetCurrentProcess(), out dup, 0, false, 2)) return value.ToString("x") + " (duplicate error " + Marshal.GetLastWin32Error() + ")";
        IntPtr info = Marshal.AllocHGlobal(1024);
        try {
            int needed;
            // 2 ObjectTypeInformation: a UNICODE_STRING first.
            string type = NtQueryObject(dup, 2, info, 1024, out needed) == 0
                ? Marshal.PtrToStringUni(Marshal.ReadIntPtr(info, IntPtr.Size), Marshal.ReadInt16(info) / 2) : "?";
            // 1 FILE_TYPE_DISK
            if (type == "File" && GetFileType(dup) == 1) type += " " + FilePath(dup);
            return value.ToString("x") + " " + type;
        } finally {
            Marshal.FreeHGlobal(info);
            CloseHandle(dup);
        }
    }

    // The handles in a new process: ProcessHandleInformation (51), a count and a reserved word,
    // then one entry per handle with its value first.
    // Null when the process is not a child of one of parents.
    static List<string> Snapshot(int pid, HashSet<long> parents) {
        List<string> handles = new List<string>();
        // 0x0440 PROCESS_QUERY_INFORMATION | PROCESS_DUP_HANDLE
        IntPtr process = OpenProcess(0x0440, false, pid);
        if (process == IntPtr.Zero) { handles.Add("OpenProcess error " + Marshal.GetLastWin32Error()); return handles; }
        int size = 4096;
        try {
            if (!parents.Contains(Parent(process))) return null;
            while (true) {
                IntPtr info = Marshal.AllocHGlobal(size);
                try {
                    int needed;
                    int status = NtQueryInformationProcess(process, 51, info, size, out needed);
                    // 0xC0000004 STATUS_INFO_LENGTH_MISMATCH
                    if (status == unchecked((int)0xC0000004)) { size = Math.Max(size * 2, needed); continue; }
                    if (status != 0) { handles.Add("NtQueryInformationProcess status " + status.ToString("x")); return handles; }
                    long count = Marshal.ReadIntPtr(info).ToInt64();
                    int entry = 3 * IntPtr.Size + 16;
                    for (long i = 0; i < count; i++) handles.Add(Describe(process, Marshal.ReadIntPtr(info, (int)(2 * IntPtr.Size + i * entry))));
                    return handles;
                } finally {
                    Marshal.FreeHGlobal(info);
                }
            }
        } finally {
            CloseHandle(process);
        }
    }

    // Runs cmd, waits up to seconds for it and every process it starts to exit, sets exit to
    // its exit code, and returns the processes it started itself, and those a temporary
    // uninstall-worker.exe it started starts, with their handles.
    public static List<ChildProcess> Run(string cmd, int seconds, out int exit) {
        List<ChildProcess> children = new List<ChildProcess>();
        STARTUPINFO si = new STARTUPINFO();
        si.cb = Marshal.SizeOf(typeof(STARTUPINFO));
        PROCESS_INFORMATION pi;
        // 1 DEBUG_PROCESS
        if (!CreateProcessW(null, new StringBuilder(cmd), IntPtr.Zero, IntPtr.Zero, true, 1, IntPtr.Zero, null, ref si, out pi)) throw new Win32Exception();
        CloseHandle(pi.hThread);
        // DEBUG_EVENT: code, process id and thread id, then the union at 16 on 64-bit Windows.
        IntPtr ev = Marshal.AllocHGlobal(256);
        HashSet<int> live = new HashSet<int>();
        HashSet<long> parents = new HashSet<long>();
        parents.Add(pi.dwProcessId);
        bool started = false;
        exit = -1;
        DateTime deadline = DateTime.UtcNow.AddSeconds(seconds);
        try {
            do {
                if (DateTime.UtcNow > deadline) { TerminateProcess(pi.hProcess, 1); throw new TimeoutException(cmd + " did not exit within " + seconds + " s"); }
                if (!WaitForDebugEvent(ev, 1000)) continue;
                int code = Marshal.ReadInt32(ev), pid = Marshal.ReadInt32(ev, 4), tid = Marshal.ReadInt32(ev, 8);
                // 0x00010002 DBG_CONTINUE; 0x80010001 DBG_EXCEPTION_NOT_HANDLED
                uint status = 0x00010002;
                if (code == 3) {
                    // CREATE_PROCESS_DEBUG_EVENT: hFile first; close it.
                    IntPtr file = Marshal.ReadIntPtr(ev, 16);
                    live.Add(pid);
                    started = true;
                    List<string> handles = pid == pi.dwProcessId ? null : Snapshot(pid, parents);
                    if (handles != null) {
                        ChildProcess child = new ChildProcess();
                        child.Image = file == IntPtr.Zero ? "?" : FilePath(file);
                        child.Handles = handles.ToArray();
                        children.Add(child);
                        if (child.Image.EndsWith("\\uninstall-worker.exe", StringComparison.OrdinalIgnoreCase)) parents.Add(pid);
                    }
                    if (file != IntPtr.Zero) CloseHandle(file);
                } else if (code == 5) {
                    // EXIT_PROCESS_DEBUG_EVENT: the exit code at 16.
                    live.Remove(pid);
                    if (pid == pi.dwProcessId) exit = Marshal.ReadInt32(ev, 16);
                } else if (code == 6) {
                    // LOAD_DLL_DEBUG_EVENT: hFile first; close it.
                    IntPtr file = Marshal.ReadIntPtr(ev, 16);
                    if (file != IntPtr.Zero) CloseHandle(file);
                } else if (code == 1) {
                    // EXCEPTION_DEBUG_EVENT: a breakpoint (0x80000003, or 0x4000001F under WOW64)
                    // is the debugger's; any other goes to the program.
                    uint exception = (uint)Marshal.ReadInt32(ev, 16);
                    if (exception != 0x80000003 && exception != 0x4000001F) status = 0x80010001;
                }
                ContinueDebugEvent(pid, tid, status);
            } while (!started || live.Count > 0);
        } finally {
            Marshal.FreeHGlobal(ev);
            CloseHandle(pi.hProcess);
        }
        return children;
    }
}
