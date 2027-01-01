using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;

// Holds the lock of the "qconvoy service" commands until it is disposed. The
// names are those of crates/qconvoy-sys/src/service/windows_lock.rs.
public sealed class CommandLock : IDisposable
{
    private const string Boundary = "QConvoyServiceCommand";
    private const string Permissions = "D:P(A;;GA;;;BA)(A;;GA;;;SY)";

    [StructLayout(LayoutKind.Sequential)]
    private struct Attributes
    {
        public int Length;
        public IntPtr Descriptor;
        public int Inherit;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateBoundaryDescriptorW(string name, uint flags);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AddSIDToBoundaryDescriptor(ref IntPtr boundary, byte[] sid);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreatePrivateNamespaceW(ref Attributes attributes, IntPtr boundary, string alias);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateMutexW(ref Attributes attributes, bool owned, string name);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr handle);

    [DllImport("kernel32.dll")]
    private static extern bool ClosePrivateNamespace(IntPtr handle, uint flags);

    [DllImport("kernel32.dll")]
    private static extern void DeleteBoundaryDescriptor(IntPtr boundary);

    private IntPtr space;
    private IntPtr mutex;

    public CommandLock()
    {
        var security = new RawSecurityDescriptor(Permissions);
        var bytes = new byte[security.BinaryLength];
        security.GetBinaryForm(bytes, 0);
        var admins = new SecurityIdentifier(WellKnownSidType.BuiltinAdministratorsSid, null);
        var sid = new byte[admins.BinaryLength];
        admins.GetBinaryForm(sid, 0);
        IntPtr descriptor = Marshal.AllocHGlobal(bytes.Length);
        IntPtr boundary = CreateBoundaryDescriptorW(Boundary, 0);
        try
        {
            Marshal.Copy(bytes, 0, descriptor, bytes.Length);
            var attributes = new Attributes { Descriptor = descriptor };
            attributes.Length = Marshal.SizeOf(attributes);
            if (boundary == IntPtr.Zero || !AddSIDToBoundaryDescriptor(ref boundary, sid)) throw new Win32Exception();
            space = CreatePrivateNamespaceW(ref attributes, boundary, "held");
            if (space == IntPtr.Zero) throw new Win32Exception();
            mutex = CreateMutexW(ref attributes, false, "held\\command");
            if (mutex == IntPtr.Zero) throw new Win32Exception();
        }
        finally
        {
            if (boundary != IntPtr.Zero) DeleteBoundaryDescriptor(boundary);
            Marshal.FreeHGlobal(descriptor);
        }
    }

    public void Dispose()
    {
        if (mutex != IntPtr.Zero) CloseHandle(mutex);
        if (space != IntPtr.Zero) ClosePrivateNamespace(space, 0);
        mutex = space = IntPtr.Zero;
    }
}
