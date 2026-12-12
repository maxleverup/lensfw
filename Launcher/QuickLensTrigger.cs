// D:\Codex Project\QuickLensTranslate\Launcher\QuickLensTrigger.cs
// C# / .NET Framework 4 NGEN'd Win32 fast-trigger launcher (~40ms end-to-end)

using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;

internal static class QuickLensTrigger
{
    private const string PipePath = @"\\.\pipe\QuickLensTranslate.Trigger.v1";
    private const uint GenericWrite = 0x40000000u;
    private const uint OpenExisting = 3u;
    private static readonly IntPtr InvalidHandleValue = new IntPtr(-1);

    [STAThread]
    private static int Main(string[] args)
    {
        if (args.Length == 0 && TrySignalPipe())
        {
            return 0;
        }

        string dir = AppDomain.CurrentDomain.BaseDirectory;
        string mainExe = Path.Combine(dir, "QuickLensTranslate.exe");
        if (!File.Exists(mainExe))
        {
            return 1;
        }

        var psi = new ProcessStartInfo
        {
            FileName = mainExe,
            WorkingDirectory = dir,
            UseShellExecute = false,
            Arguments = args.Length > 0 ? string.Join(" ", args) : string.Empty,
        };
        using (Process.Start(psi))
        {
        }
        return 0;
    }

    private static bool TrySignalPipe()
    {
        IntPtr hPipe = CreateFileW(
            PipePath,
            GenericWrite,
            0u,
            IntPtr.Zero,
            OpenExisting,
            0u,
            IntPtr.Zero);

        if (hPipe == InvalidHandleValue || hPipe == IntPtr.Zero)
        {
            return false;
        }

        try
        {
            byte[] payload = { (byte)'T', (byte)'R', (byte)'I', (byte)'G', (byte)'G', (byte)'E', (byte)'R', (byte)'\n' };
            uint written;
            return WriteFile(hPipe, payload, (uint)payload.Length, out written, IntPtr.Zero);
        }
        finally
        {
            CloseHandle(hPipe);
        }
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateFileW(
        string lpFileName,
        uint dwDesiredAccess,
        uint dwShareMode,
        IntPtr lpSecurityAttributes,
        uint dwCreationDisposition,
        uint dwFlagsAndAttributes,
        IntPtr hTemplateFile);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool WriteFile(
        IntPtr hFile,
        byte[] lpBuffer,
        uint nNumberOfBytesToWrite,
        out uint lpNumberOfBytesWritten,
        IntPtr lpOverlapped);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(IntPtr hObject);
}
