// FolderAccess for installer-no-folder.ps1, compiled with Add-Type.
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.AccessControl;

// Sets the DACL of one folder that only TrustedInstaller may change, through the restore
// privilege of an administrator, which is enabled only meanwhile: with it, CreateDirectory ignores
// the DACL, in the programs this process starts too. The owner stays, and nothing is propagated to
// the folder's entries.
public static class FolderAccess {
    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    struct TOKEN_PRIVILEGES { public int Count; public long Luid; public int Attributes; }

    [DllImport("kernel32.dll")]
    static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll")]
    static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern IntPtr CreateFileW(string path, uint access, int share, IntPtr sa, int disposition, uint flags, IntPtr template);
    [DllImport("advapi32.dll", SetLastError = true)]
    static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
    [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool LookupPrivilegeValueW(string system, string name, out long luid);
    [DllImport("advapi32.dll", SetLastError = true)]
    static extern bool AdjustTokenPrivileges(IntPtr token, bool disableAll, ref TOKEN_PRIVILEGES state, int size, IntPtr previous, IntPtr needed);
    [DllImport("advapi32.dll", SetLastError = true)]
    static extern bool SetKernelObjectSecurity(IntPtr handle, int information, byte[] descriptor);

    static void AdjustRestore(bool enable) {
        IntPtr token;
        // TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY
        if (!OpenProcessToken(GetCurrentProcess(), 0x28, out token)) throw new Win32Exception();
        try {
            TOKEN_PRIVILEGES state = new TOKEN_PRIVILEGES();
            state.Count = 1;
            // SE_PRIVILEGE_ENABLED
            state.Attributes = enable ? 2 : 0;
            if (!LookupPrivilegeValueW(null, "SeRestorePrivilege", out state.Luid)) throw new Win32Exception();
            // Succeeds with ERROR_NOT_ALL_ASSIGNED when the token lacks the privilege.
            bool done = AdjustTokenPrivileges(token, false, ref state, 0, IntPtr.Zero, IntPtr.Zero);
            int error = Marshal.GetLastWin32Error();
            if (!done || error != 0) throw new Win32Exception(error, "AdjustTokenPrivileges error " + error);
        } finally {
            CloseHandle(token);
        }
    }

    // sddl holds the DACL alone ("D:...").
    public static void Set(string path, string sddl) {
        RawSecurityDescriptor descriptor = new RawSecurityDescriptor(sddl);
        // Windows keeps the auto-inherited flag (AI) only when the request flag is set too.
        if ((descriptor.ControlFlags & ControlFlags.DiscretionaryAclAutoInherited) != 0) descriptor.SetFlags(descriptor.ControlFlags | ControlFlags.DiscretionaryAclAutoInheritRequired);
        byte[] bytes = new byte[descriptor.BinaryLength];
        descriptor.GetBinaryForm(bytes, 0);
        // WRITE_DAC, FILE_SHARE_READ | WRITE | DELETE, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS
        AdjustRestore(true);
        IntPtr folder;
        int error;
        try {
            folder = CreateFileW(path, 0x00040000, 7, IntPtr.Zero, 3, 0x02000000, IntPtr.Zero);
            error = Marshal.GetLastWin32Error();
        } finally {
            AdjustRestore(false);
        }
        if (folder == new IntPtr(-1)) throw new Win32Exception(error, "CreateFile " + path);
        try {
            // DACL_SECURITY_INFORMATION
            if (!SetKernelObjectSecurity(folder, 4, bytes)) throw new Win32Exception(Marshal.GetLastWin32Error(), "SetKernelObjectSecurity " + path);
        } finally {
            CloseHandle(folder);
        }
    }
}
