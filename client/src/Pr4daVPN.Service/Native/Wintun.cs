using System.Runtime.InteropServices;

namespace Pr4daVPN.Service.Native;

public static class WintunNative
{
    private const string DllName = "wintun.dll";

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr WintunCreateAdapter(
        [MarshalAs(UnmanagedType.LPWStr)] string name,
        [MarshalAs(UnmanagedType.LPWStr)] string tunnelType,
        in Guid requestedGuid);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr WintunOpenAdapter([MarshalAs(UnmanagedType.LPWStr)] string name);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, SetLastError = true)]
    public static extern void WintunCloseAdapter(IntPtr adapter);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, SetLastError = true)]
    public static extern IntPtr WintunStartSession(IntPtr adapter, uint capacity);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, SetLastError = true)]
    public static extern void WintunEndSession(IntPtr session);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, SetLastError = true)]
    public static extern IntPtr WintunGetReadWaitEvent(IntPtr session);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, SetLastError = true)]
    public static extern IntPtr WintunReceivePacket(IntPtr session, out uint packetSize);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, SetLastError = true)]
    public static extern void WintunReleaseReceivePacket(IntPtr session, IntPtr packet);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, SetLastError = true)]
    public static extern IntPtr WintunAllocateSendPacket(IntPtr session, uint packetSize);

    [DllImport(DllName, CallingConvention = CallingConvention.Cdecl, SetLastError = true)]
    public static extern void WintunSendPacket(IntPtr session, IntPtr packet);
}

public sealed class WintunAdapter : IDisposable
{
    private const uint RingBufferCapacity = 0x400000; // 4 MiB ring buffer
    private static readonly Guid AdapterGuid = new("7F8A3B21-4E65-4C3D-9A0B-1E2F3A4B5C6D");

    public string Name { get; }
    public IntPtr AdapterHandle { get; private set; }
    public IntPtr SessionHandle { get; private set; }
    public IntPtr ReadWaitEvent { get; private set; }

    public WintunAdapter(string name = "pr4daVPN")
    {
        Name = name;

        // 1. Try to open existing adapter first
        AdapterHandle = WintunNative.WintunOpenAdapter(Name);
        if (AdapterHandle == IntPtr.Zero)
        {
            // 2. Try create with default GUID
            AdapterHandle = WintunNative.WintunCreateAdapter(Name, "pr4daVPN Tunnel", AdapterGuid);
            if (AdapterHandle == IntPtr.Zero)
            {
                // 3. Retry with fresh GUID
                Guid fresh = Guid.NewGuid();
                AdapterHandle = WintunNative.WintunCreateAdapter(Name, "pr4daVPN Tunnel", fresh);
            }
        }

        if (AdapterHandle == IntPtr.Zero)
        {
            int error = Marshal.GetLastWin32Error();
            string msg = error == 5
                ? "Access Denied (Win32 error 5). Vui lòng chạy ứng dụng với quyền Administrator!"
                : $"Failed to create or open Wintun adapter: Win32 error {error}";
            throw new InvalidOperationException(msg);
        }

        SessionHandle = WintunNative.WintunStartSession(AdapterHandle, RingBufferCapacity);
        if (SessionHandle == IntPtr.Zero)
        {
            int error = Marshal.GetLastWin32Error();
            WintunNative.WintunCloseAdapter(AdapterHandle);
            throw new InvalidOperationException($"Failed to start Wintun session: Win32 error {error}");
        }

        ReadWaitEvent = WintunNative.WintunGetReadWaitEvent(SessionHandle);
    }

    public unsafe ReadOnlySpan<byte> ReceivePacket(out IntPtr packetPtr)
    {
        packetPtr = WintunNative.WintunReceivePacket(SessionHandle, out uint size);
        if (packetPtr == IntPtr.Zero) return ReadOnlySpan<byte>.Empty;
        return new ReadOnlySpan<byte>((void*)packetPtr, (int)size);
    }

    public void ReleaseReceivePacket(IntPtr packetPtr)
    {
        if (packetPtr != IntPtr.Zero)
        {
            WintunNative.WintunReleaseReceivePacket(SessionHandle, packetPtr);
        }
    }

    public unsafe bool SendPacket(ReadOnlySpan<byte> packet)
    {
        IntPtr buffer = WintunNative.WintunAllocateSendPacket(SessionHandle, (uint)packet.Length);
        if (buffer == IntPtr.Zero) return false;

        packet.CopyTo(new Span<byte>((void*)buffer, packet.Length));
        WintunNative.WintunSendPacket(SessionHandle, buffer);
        return true;
    }

    public void Dispose()
    {
        if (SessionHandle != IntPtr.Zero)
        {
            WintunNative.WintunEndSession(SessionHandle);
            SessionHandle = IntPtr.Zero;
        }

        if (AdapterHandle != IntPtr.Zero)
        {
            WintunNative.WintunCloseAdapter(AdapterHandle);
            AdapterHandle = IntPtr.Zero;
        }
    }
}
