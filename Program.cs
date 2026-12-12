// D:\Codex Project\QuickLensTranslate\Program.cs
// C# / .NET 8 / Zero-WPF, Zero-System.IO.Pipes Win32 fast-path trigger entry point

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace QuickLensTranslate;

public sealed record LaunchOptions(
    bool StartInBackground,
    string? TestImagePath,
    string? TestLanguage,
    string? TestOutputPath,
    string? TestTranslatedPngPath,
    int TestTimeoutSeconds);

public static class Program
{
    private const string Win32PipePath = @"\\.\pipe\QuickLensTranslate.Trigger.v1";
    private const uint GenericWrite = 0x40000000;
    private const uint OpenExisting = 3;
    private static readonly IntPtr InvalidHandleValue = new(-1);

    [STAThread]
    public static int Main(string[] args)
    {
        // Fast-path for 1-click taskbar/desktop icon (no args):
        // Raw Win32 CreateFileW/WriteFile avoids loading WPF, WinForms, WebView2, AND System.IO.Pipes!
        if (args.Length == 0 && TrySignalPipeFast())
        {
            return 0;
        }

        LaunchOptions options = ParseArgs(args);

        // Automated E2E test mode runs isolated without interfering with any resident user instance
        if (!string.IsNullOrWhiteSpace(options.TestImagePath))
        {
            return WpfBootstrapper.RunTest(options);
        }

        return WpfBootstrapper.RunWithSingleInstance(options);
    }

    private static bool TrySignalPipeFast()
    {
        IntPtr hPipe = CreateFileW(
            Win32PipePath,
            GenericWrite,
            0,
            IntPtr.Zero,
            OpenExisting,
            0,
            IntPtr.Zero);

        if (hPipe == InvalidHandleValue || hPipe == IntPtr.Zero)
        {
            return false;
        }

        try
        {
            // ASCII "TRIGGER\n"
            byte[] payload = { (byte)'T', (byte)'R', (byte)'I', (byte)'G', (byte)'G', (byte)'E', (byte)'R', (byte)'\n' };
            return WriteFile(hPipe, payload, (uint)payload.Length, out _, IntPtr.Zero);
        }
        finally
        {
            CloseHandle(hPipe);
        }
    }

    private static LaunchOptions ParseArgs(string[] args)
    {
        bool background = false;
        string? testImage = null;
        string? testLang = null;
        string? testOut = null;
        string? testTranslatedPng = null;
        int testTimeout = 35;

        for (int i = 0; i < args.Length; i++)
        {
            string arg = args[i];
            if (string.Equals(arg, "--background", StringComparison.OrdinalIgnoreCase) ||
                string.Equals(arg, "--silent", StringComparison.OrdinalIgnoreCase))
            {
                background = true;
            }
            else if (string.Equals(arg, "--test-image", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
            {
                testImage = args[++i];
            }
            else if (string.Equals(arg, "--lang", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
            {
                testLang = args[++i];
            }
            else if (string.Equals(arg, "--test-out", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
            {
                testOut = args[++i];
            }
            else if (string.Equals(arg, "--test-translated-png", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
            {
                testTranslatedPng = args[++i];
            }
            else if (string.Equals(arg, "--timeout", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
            {
                if (int.TryParse(args[++i], out int parsed))
                {
                    testTimeout = parsed;
                }
            }
        }

        return new LaunchOptions(background, testImage, testLang, testOut, testTranslatedPng, testTimeout);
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

    // Isolated helper ensures WPF/WinForms/WebView2/System.IO.Pipes assemblies never load on 2nd-invocation fast-path
    private static class WpfBootstrapper
    {
        [MethodImpl(MethodImplOptions.NoInlining)]
        public static int RunTest(LaunchOptions options)
        {
            var testApp = new App(options, pipe: null);
            testApp.InitializeComponent();
            testApp.Run();
            return testApp.TestExitCode;
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        public static int RunWithSingleInstance(LaunchOptions options)
        {
            using var pipe = new SingleInstancePipe();
            if (!pipe.TryAcquirePrimary())
            {
                if (!options.StartInBackground)
                {
                    SingleInstancePipe.TrySignalExistingInstance(timeoutMs: 300);
                }
                return 0;
            }

            var app = new App(options, pipe);
            app.InitializeComponent();
            return app.Run();
        }
    }
}
