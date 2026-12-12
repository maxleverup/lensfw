// D:\Codex Project\QuickLensTranslate\Core\GlobalHotkey.cs
// C# / .NET 8 WPF / Win32 RegisterHotKey wrapper on hidden HWND_MESSAGE window

using System;
using System.Runtime.InteropServices;
using System.Windows.Input;
using System.Windows.Interop;

namespace QuickLensTranslate;

public sealed class GlobalHotkey : IDisposable
{
    private const int WmHotkey = 0x0312;
    private const int HotkeyId = 0x514C; // "QL"
    private const uint ModAlt = 0x0001;
    private const uint ModControl = 0x0002;
    private const uint ModShift = 0x0004;
    private const uint ModWin = 0x0008;
    private const uint ModNoRepeat = 0x4000;
    private static readonly IntPtr HwndMessage = new(-3);

    private readonly HwndSource _hwndSource;
    private readonly Action _callback;
    private bool _registered;
    private bool _disposed;

    public bool IsRegistered => _registered;

    public GlobalHotkey(Action callback)
    {
        _callback = callback ?? throw new ArgumentNullException(nameof(callback));
        var parameters = new HwndSourceParameters("QuickLensTranslate_HotkeyHost")
        {
            ParentWindow = HwndMessage,
            Width = 0,
            Height = 0,
            WindowStyle = 0,
        };
        _hwndSource = new HwndSource(parameters);
        _hwndSource.AddHook(WndProc);
    }

    public bool Register(ModifierKeys modifiers, Key key)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        Unregister();

        uint fsModifiers = ModNoRepeat;
        if (modifiers.HasFlag(ModifierKeys.Alt)) fsModifiers |= ModAlt;
        if (modifiers.HasFlag(ModifierKeys.Control)) fsModifiers |= ModControl;
        if (modifiers.HasFlag(ModifierKeys.Shift)) fsModifiers |= ModShift;
        if (modifiers.HasFlag(ModifierKeys.Windows)) fsModifiers |= ModWin;

        uint vk = (uint)KeyInterop.VirtualKeyFromKey(key);
        if (vk == 0) return false;

        _registered = RegisterHotKey(_hwndSource.Handle, HotkeyId, fsModifiers, vk);
        return _registered;
    }

    public void Unregister()
    {
        if (_registered && !_disposed)
        {
            UnregisterHotKey(_hwndSource.Handle, HotkeyId);
            _registered = false;
        }
    }

    private IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == WmHotkey && wParam.ToInt32() == HotkeyId)
        {
            handled = true;
            _callback();
        }
        return IntPtr.Zero;
    }

    public void Dispose()
    {
        if (_disposed) return;
        Unregister();
        _disposed = true;
        _hwndSource.RemoveHook(WndProc);
        _hwndSource.Dispose();
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool RegisterHotKey(IntPtr hWnd, int id, uint fsModifiers, uint vk);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool UnregisterHotKey(IntPtr hWnd, int id);
}
