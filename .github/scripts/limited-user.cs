// LimitedUser for installer-elevated.ps1, compiled with Add-Type.
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;

// Starts a program as this user without administrator rights: a LUA token at medium integrity,
// as UAC gives an unelevated program.
public static class LimitedUser {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct STARTUPINFO {
        public int cb; public string lpReserved, lpDesktop, lpTitle;
        public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
        public short wShowWindow, cbReserved2;
        public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct PROCESS_INFORMATION { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }
    [StructLayout(LayoutKind.Sequential)]
    struct TOKEN_MANDATORY_LABEL { public IntPtr Sid; public int Attributes; }

    [DllImport("kernel32.dll")]
    static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr h);
    [DllImport("advapi32.dll", SetLastError = true)]
    static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
    [DllImport("advapi32.dll", SetLastError = true)]
    static extern bool CreateRestrictedToken(IntPtr token, uint flags, int disable, IntPtr sids, int delete, IntPtr privileges, int restrict, IntPtr restricted, out IntPtr result);
    [DllImport("advapi32.dll", SetLastError = true)]
    static extern bool SetTokenInformation(IntPtr token, int cls, IntPtr info, int size);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool CreateProcessAsUserW(IntPtr token, string app, StringBuilder cmd, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string dir, ref STARTUPINFO si, out PROCESS_INFORMATION pi);

    static IntPtr Copy(byte[] bytes) {
        IntPtr p = Marshal.AllocHGlobal(bytes.Length);
        Marshal.Copy(bytes, 0, p, bytes.Length);
        return p;
    }

    static void Set(IntPtr token, int cls, IntPtr info, int size) {
        if (!SetTokenInformation(token, cls, info, size)) throw new Win32Exception(Marshal.GetLastWin32Error(), "SetTokenInformation " + cls);
    }

    // Starts the command line in dir, with no window and no inherited handle, and returns the
    // process id. The buffers live as long as the calling script.
    public static int Start(string command, string dir) {
        IntPtr own, token;
        // TOKEN_ALL_ACCESS, LUA_TOKEN
        if (!OpenProcessToken(GetCurrentProcess(), 0xF01FF, out own)) throw new Win32Exception(Marshal.GetLastWin32Error(), "OpenProcessToken");
        if (!CreateRestrictedToken(own, 4, 0, IntPtr.Zero, 0, IntPtr.Zero, 0, IntPtr.Zero, out token)) throw new Win32Exception(Marshal.GetLastWin32Error(), "CreateRestrictedToken");
        // The objects the program creates: open to this user, not to Administrators only.
        string sddl = "D:(A;;GA;;;" + WindowsIdentity.GetCurrent().User.Value + ")(A;;GA;;;SY)";
        RawAcl acl = new RawSecurityDescriptor(sddl).DiscretionaryAcl;
        byte[] dacl = new byte[acl.BinaryLength];
        acl.GetBinaryForm(dacl, 0);
        IntPtr holder = Marshal.AllocHGlobal(IntPtr.Size);
        Marshal.WriteIntPtr(holder, Copy(dacl));
        // TokenDefaultDacl
        Set(token, 6, holder, IntPtr.Size);
        SecurityIdentifier medium = new SecurityIdentifier("S-1-16-8192");
        byte[] sid = new byte[medium.BinaryLength];
        medium.GetBinaryForm(sid, 0);
        TOKEN_MANDATORY_LABEL label = new TOKEN_MANDATORY_LABEL();
        label.Sid = Copy(sid);
        // SE_GROUP_INTEGRITY
        label.Attributes = 0x20;
        int size = Marshal.SizeOf(typeof(TOKEN_MANDATORY_LABEL));
        IntPtr info = Marshal.AllocHGlobal(size);
        Marshal.StructureToPtr(label, info, false);
        // TokenIntegrityLevel
        Set(token, 25, info, size);
        STARTUPINFO si = new STARTUPINFO();
        si.cb = Marshal.SizeOf(typeof(STARTUPINFO));
        PROCESS_INFORMATION pi;
        // CREATE_NO_WINDOW
        if (!CreateProcessAsUserW(token, null, new StringBuilder(command), IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, dir, ref si, out pi)) throw new Win32Exception(Marshal.GetLastWin32Error(), "CreateProcessAsUser");
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        CloseHandle(token);
        CloseHandle(own);
        return pi.dwProcessId;
    }
}
