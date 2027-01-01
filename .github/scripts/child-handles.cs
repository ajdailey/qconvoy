// ChildHandles for check-installer.ps1, compiled with Add-Type.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;

public class ChildProcess {
    public string Image;
    public string[] Handles;
    // GetFileType of each File handle: 1 disk, 2 character device, such as a console, 3 pipe.
    public int[] Types;
    // Whether the process was seen attached to this process's console.
    public bool Attached;
}

// Runs a program under the debugger API and records the handles each process it starts holds
// at its creation debug event, before that process runs any code: the handles it inherited.
// The program inherits every inheritable handle of this process.
public static class ChildHandles {
    // The path of each DLL the program Run last ran loaded, as "\\?\<path>".
    public static readonly List<string> Dlls = new List<string>();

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
    static extern uint WaitForSingleObject(IntPtr h, uint ms);
    [DllImport("kernel32.dll")]
    static extern bool GetExitCodeProcess(IntPtr process, out int code);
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
    [DllImport("kernel32.dll")]
    static extern uint GetConsoleProcessList([Out] int[] pids, uint count);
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
    // the query can block on a synchronous pipe. Adds GetFileType of a File handle to types.
    static string Describe(IntPtr process, IntPtr value, List<int> types) {
        IntPtr dup;
        // 2 DUPLICATE_SAME_ACCESS
        if (!DuplicateHandle(process, value, GetCurrentProcess(), out dup, 0, false, 2)) return value.ToString("x") + " (duplicate error " + Marshal.GetLastWin32Error() + ")";
        IntPtr info = Marshal.AllocHGlobal(1024);
        try {
            int needed;
            // 2 ObjectTypeInformation: a UNICODE_STRING first.
            string type = NtQueryObject(dup, 2, info, 1024, out needed) == 0
                ? Marshal.PtrToStringUni(Marshal.ReadIntPtr(info, IntPtr.Size), Marshal.ReadInt16(info) / 2) : "?";
            if (type == "File") {
                int kind = GetFileType(dup);
                types.Add(kind);
                // 1 FILE_TYPE_DISK
                if (kind == 1) type += " " + FilePath(dup);
            }
            return value.ToString("x") + " " + type;
        } finally {
            Marshal.FreeHGlobal(info);
            CloseHandle(dup);
        }
    }

    // The handles in a new process: ProcessHandleInformation (51), a count and a reserved word,
    // then one entry per handle with its value first. The entries are counted from the returned
    // length: for a process with no handle, Windows returns success and a length of 16 and writes
    // no count (measured on windows-11-arm).
    // Null when the process is not a child of one of parents.
    static List<string> Snapshot(int pid, HashSet<long> parents, List<int> types) {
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
                    int entry = 3 * IntPtr.Size + 16;
                    int count = (needed - 2 * IntPtr.Size) / entry;
                    if (needed < 2 * IntPtr.Size || needed > size || needed != 2 * IntPtr.Size + count * entry || (count > 0 && Marshal.ReadIntPtr(info).ToInt64() != count)) {
                        handles.Add("snapshot of " + needed + " bytes");
                        return handles;
                    }
                    for (int i = 0; i < count; i++) handles.Add(Describe(process, Marshal.ReadIntPtr(info, 2 * IntPtr.Size + i * entry), types));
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
    // its exit code, and returns the processes it started itself, and those an uninstall.exe or a
    // temporary uninstall-worker.exe among them starts, with their handles. A process has exited at its
    // exit debug event or once its process handle is signaled: on windows-11-arm, a process at
    // times exits with no exit debug event.
    public static List<ChildProcess> Run(string cmd, int seconds, out int exit) {
        List<ChildProcess> children = new List<ChildProcess>();
        Dictionary<int, ChildProcess> running = new Dictionary<int, ChildProcess>();
        int[] attached = new int[256];
        Dlls.Clear();
        STARTUPINFO si = new STARTUPINFO();
        si.cb = Marshal.SizeOf(typeof(STARTUPINFO));
        PROCESS_INFORMATION pi;
        // 1 DEBUG_PROCESS
        if (!CreateProcessW(null, new StringBuilder(cmd), IntPtr.Zero, IntPtr.Zero, true, 1, IntPtr.Zero, null, ref si, out pi)) throw new Win32Exception();
        CloseHandle(pi.hThread);
        // DEBUG_EVENT: code, process id and thread id, then the union at 16 on 64-bit Windows.
        IntPtr ev = Marshal.AllocHGlobal(256);
        // Each running process and a handle to it, which Run closes.
        Dictionary<int, IntPtr> live = new Dictionary<int, IntPtr>();
        Dictionary<int, string> images = new Dictionary<int, string>();
        HashSet<long> parents = new HashSet<long>();
        parents.Add(pi.dwProcessId);
        bool started = false;
        exit = -1;
        DateTime deadline = DateTime.UtcNow.AddSeconds(seconds);
        try {
            do {
                if (DateTime.UtcNow > deadline) {
                    List<string> late = new List<string>();
                    foreach (int p in live.Keys) late.Add(p + " " + images[p]);
                    TerminateProcess(pi.hProcess, 1);
                    throw new TimeoutException(cmd + " did not exit within " + seconds + " s; running: " + string.Join(", ", late.ToArray()));
                }
                if (!WaitForDebugEvent(ev, 1000)) {
                    foreach (int p in new List<int>(live.Keys)) {
                        if (WaitForSingleObject(live[p], 0) == 0) { CloseHandle(live[p]); live.Remove(p); }
                    }
                    continue;
                }
                // 0 without a console; more than the array holds writes nothing.
                uint count = GetConsoleProcessList(attached, (uint)attached.Length);
                for (int i = 0; i < count && count <= attached.Length; i++) {
                    ChildProcess one;
                    if (running.TryGetValue(attached[i], out one)) one.Attached = true;
                }
                int code = Marshal.ReadInt32(ev), pid = Marshal.ReadInt32(ev, 4), tid = Marshal.ReadInt32(ev, 8);
                // 0x00010002 DBG_CONTINUE; 0x80010001 DBG_EXCEPTION_NOT_HANDLED
                uint status = 0x00010002;
                if (code == 3) {
                    // CREATE_PROCESS_DEBUG_EVENT: hFile first; closed on every path.
                    IntPtr file = Marshal.ReadIntPtr(ev, 16);
                    try {
                        IntPtr own;
                        // hProcess at 24; 0x00101000 SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION.
                        if (!DuplicateHandle(GetCurrentProcess(), Marshal.ReadIntPtr(ev, 24), GetCurrentProcess(), out own, 0x00101000, false, 0)) throw new Win32Exception();
                        live[pid] = own;
                        started = true;
                        images[pid] = file == IntPtr.Zero ? "?" : FilePath(file);
                        List<int> types = new List<int>();
                        List<string> handles = pid == pi.dwProcessId ? null : Snapshot(pid, parents, types);
                        if (handles != null) {
                            ChildProcess child = new ChildProcess();
                            child.Image = images[pid];
                            child.Handles = handles.ToArray();
                            child.Types = types.ToArray();
                            children.Add(child);
                            running[pid] = child;
                            if (child.Image.EndsWith("\\uninstall-worker.exe", StringComparison.OrdinalIgnoreCase) || child.Image.EndsWith("\\uninstall.exe", StringComparison.OrdinalIgnoreCase)) parents.Add(pid);
                        }
                    } finally {
                        if (file != IntPtr.Zero) CloseHandle(file);
                    }
                } else if (code == 5) {
                    // EXIT_PROCESS_DEBUG_EVENT.
                    IntPtr own;
                    if (live.TryGetValue(pid, out own)) { CloseHandle(own); live.Remove(pid); }
                    running.Remove(pid);
                } else if (code == 6) {
                    // LOAD_DLL_DEBUG_EVENT: hFile first; close it.
                    IntPtr file = Marshal.ReadIntPtr(ev, 16);
                    if (file != IntPtr.Zero) {
                        if (pid == pi.dwProcessId) Dlls.Add(FilePath(file));
                        CloseHandle(file);
                    }
                } else if (code == 1) {
                    // EXCEPTION_DEBUG_EVENT: a breakpoint (0x80000003, or 0x4000001F under WOW64)
                    // is the debugger's; any other goes to the program.
                    uint exception = (uint)Marshal.ReadInt32(ev, 16);
                    if (exception != 0x80000003 && exception != 0x4000001F) status = 0x80010001;
                }
                ContinueDebugEvent(pid, tid, status);
            } while (!started || live.Count > 0);
            GetExitCodeProcess(pi.hProcess, out exit);
        } finally {
            foreach (IntPtr own in live.Values) CloseHandle(own);
            Marshal.FreeHGlobal(ev);
            CloseHandle(pi.hProcess);
        }
        return children;
    }
}
