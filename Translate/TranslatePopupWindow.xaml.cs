// D:\Codex Project\QuickLensTranslate\Translate\TranslatePopupWindow.xaml.cs
// C# / .NET 8 WPF / Hidden off-screen WebView2 host window (surfaced ONLY on interactive Consent/CAPTCHA)

using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using Microsoft.Web.WebView2.Core;

namespace QuickLensTranslate;

public partial class TranslatePopupWindow : Window
{
    private const int DWMWA_USE_IMMERSIVE_DARK_MODE = 20;
    private const int DWMWA_WINDOW_CORNER_PREFERENCE = 33;
    private const int DWMWCP_ROUND = 2;

    private const int GWL_EXSTYLE = -20;
    private const int WS_EX_TOOLWINDOW = 0x00000080;
    private const int WS_EX_APPWINDOW = 0x00040000;
    private const int WS_EX_NOACTIVATE = 0x08000000;

    private const double HiddenLeft = -32000.0;
    private const double HiddenTop = -32000.0;
    private const double HiddenWidth = 1280.0;
    private const double HiddenHeight = 900.0;

    private bool _allowClose;
    private CoreWebView2Controller? _controller;

    public CoreWebView2? CoreWebView => _controller?.CoreWebView2;

    /// <summary>
    /// True ONLY when explicitly surfaced on a visible monitor for interactive Google Consent/CAPTCHA.
    /// Always false while parked hidden off-screen for background translation.
    /// </summary>
    public bool IsSurfacedForUser { get; private set; }

    public event Action? ReloadClicked;
    public event Action? RetryClicked;
    public event Action? InteractiveGateClosed;

    public TranslatePopupWindow(IReadOnlyList<LanguageOption> _)
    {
        InitializeComponent();
        ApplyUiLanguage();
        SizeChanged += (_, _) => UpdateControllerBounds();
        LocationChanged += (_, _) => _controller?.NotifyParentWindowPositionChanged();
        WebViewSurfaceHost.SizeChanged += (_, _) => UpdateControllerBounds();
    }

    public void ApplyUiLanguage()
    {
        string title = UiText.T("QuickLens — Xác minh Google", "QuickLens — Google Verification");
        Title = title;
        HeaderTitleText.Text = title;
        RetryHeaderButton.Content = UiText.T("Tiếp tục dịch", "Continue");
        RetryHeaderButton.ToolTip = UiText.T("Thử dịch lại sau khi hoàn tất xác minh Google", "Retry translation after completing Google verification");
        ReloadButton.ToolTip = UiText.T("Tải lại trang (F5)", "Reload page (F5)");
        CloseButton.ToolTip = UiText.T("Đóng cửa sổ xác minh (Esc)", "Close verification window (Esc)");
        ErrorTitleText.Text = UiText.T("Không thể tải Google Dịch", "Could not load Google Translate");
        ErrorRetryButton.Content = UiText.T("Thử lại", "Retry");
        ErrorCloseButton.Content = UiText.T("Đóng", "Close");
    }

    public async Task<CoreWebView2> EnsureCoreWebView2Async(CoreWebView2Environment environment)
    {
        if (_controller?.CoreWebView2 != null)
        {
            return _controller.CoreWebView2;
        }

        EnsureHiddenHostAlive();
        var helper = new WindowInteropHelper(this);
        IntPtr hwnd = helper.Handle != IntPtr.Zero ? helper.Handle : helper.EnsureHandle();

        _controller = await environment.CreateCoreWebView2ControllerAsync(hwnd);
        _controller.DefaultBackgroundColor = System.Drawing.Color.FromArgb(0xFF, 0x16, 0x18, 0x1D);
        _controller.IsVisible = ErrorPanel.Visibility != Visibility.Visible;
        UpdateControllerBounds();

        return _controller.CoreWebView2;
    }

    protected override void OnDpiChanged(DpiScale oldDpi, DpiScale newDpi)
    {
        base.OnDpiChanged(oldDpi, newDpi);
        UpdateControllerBounds();
    }

    private void UpdateControllerBounds()
    {
        if (_controller == null) return;

        DpiScale dpi = VisualTreeHelper.GetDpi(this);
        double scaleX = dpi.DpiScaleX > 0 ? dpi.DpiScaleX : 1.0;
        double scaleY = dpi.DpiScaleY > 0 ? dpi.DpiScaleY : 1.0;

        double hostX = 1.0;
        double hostY = 48.0;
        double hostW = Math.Max(100.0, (ActualWidth > 2 ? ActualWidth : Width) - 2.0);
        double hostH = Math.Max(100.0, (ActualHeight > 50 ? ActualHeight : Height) - 49.0);

        if (WebViewSurfaceHost.ActualWidth > 1 && WebViewSurfaceHost.ActualHeight > 1)
        {
            try
            {
                Point p = WebViewSurfaceHost.TransformToAncestor(this).Transform(new Point(0, 0));
                hostX = p.X;
                hostY = p.Y;
                hostW = WebViewSurfaceHost.ActualWidth;
                hostH = WebViewSurfaceHost.ActualHeight;
            }
            catch
            {
                // Fallback to calculated client area before first layout pass
            }
        }

        _controller.Bounds = new System.Drawing.Rectangle(
            (int)Math.Round(hostX * scaleX),
            (int)Math.Round(hostY * scaleY),
            Math.Max(100, (int)Math.Round(hostW * scaleX)),
            Math.Max(100, (int)Math.Round(hostH * scaleY)));
    }

    protected override void OnSourceInitialized(EventArgs e)
    {
        base.OnSourceInitialized(e);

        IntPtr hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd != IntPtr.Zero)
        {
            int dark = 1;
            _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, ref dark, sizeof(int));

            int cornerPref = DWMWCP_ROUND;
            _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, ref cornerPref, sizeof(int));

            ApplyWindowExStyles(hwnd, surfaced: IsSurfacedForUser);
        }
    }

    /// <summary>
    /// Ensures the HWND exists and WebView2 renders unthrottled off-screen while remaining 100% invisible
    /// (zero taskbar icon, zero Alt+Tab entry, zero focus steal).
    /// </summary>
    public void EnsureHiddenHostAlive()
    {
        if (IsSurfacedForUser)
        {
            return;
        }

        ParkHiddenOffscreen();
        if (!IsVisible)
        {
            Show();
        }
    }

    /// <summary>
    /// Moves the host window completely off-screen and invisible without calling Hide(),
    /// so Chromium keeps full rendering/decoding speed for background image translation.
    /// </summary>
    public void ParkHiddenOffscreen()
    {
        bool wasSurfaced = IsSurfacedForUser;
        IsSurfacedForUser = false;

        ShowActivated = false;
        Topmost = false;
        ShowInTaskbar = false;
        Opacity = 0.0;
        IsHitTestVisible = false;

        if (WindowState != WindowState.Normal)
        {
            WindowState = WindowState.Normal;
        }

        Width = HiddenWidth;
        Height = HiddenHeight;
        Left = HiddenLeft;
        Top = HiddenTop;

        IntPtr hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd != IntPtr.Zero)
        {
            ApplyWindowExStyles(hwnd, surfaced: false);
        }

        UpdateControllerBounds();
        _controller?.NotifyParentWindowPositionChanged();

        if (wasSurfaced)
        {
            InteractiveGateClosed?.Invoke();
        }
    }

    /// <summary>
    /// Surfaces the WebView2 host visibly on the user's monitor ONLY when Google presents an
    /// interactive Consent or CAPTCHA gate that the user must complete directly.
    /// </summary>
    public void SurfaceForInteractiveGate(Rect workAreaDip)
    {
        ApplyUiLanguage();
        IsSurfacedForUser = true;
        ClearError();

        double targetWidth = Math.Clamp(workAreaDip.Width - 80.0, MinWidth, 1024.0);
        double targetHeight = Math.Clamp(workAreaDip.Height - 80.0, MinHeight, 780.0);
        double targetLeft = workAreaDip.Left + Math.Max(0.0, (workAreaDip.Width - targetWidth) / 2.0);
        double targetTop = workAreaDip.Top + Math.Max(0.0, (workAreaDip.Height - targetHeight) / 2.0);

        ShowActivated = true;
        ShowInTaskbar = true;
        Topmost = true;
        IsHitTestVisible = true;

        if (WindowState != WindowState.Normal)
        {
            WindowState = WindowState.Normal;
        }

        Width = targetWidth;
        Height = targetHeight;
        Left = targetLeft;
        Top = targetTop;
        Opacity = 1.0;

        IntPtr hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd != IntPtr.Zero)
        {
            ApplyWindowExStyles(hwnd, surfaced: true);
        }

        if (!IsVisible)
        {
            Show();
        }

        UpdateControllerBounds();
        _controller?.NotifyParentWindowPositionChanged();
        Activate();
    }

    public void SetStatus(string text, bool isBusy, bool isWarning = false)
    {
        StatusText.Text = text;
        StatusText.Foreground = isWarning
            ? new SolidColorBrush(System.Windows.Media.Color.FromRgb(0xFB, 0xBF, 0x24))
            : isBusy
                ? new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x7D, 0xD3, 0xFC))
                : new SolidColorBrush(System.Windows.Media.Color.FromRgb(0x86, 0xEF, 0xAC));

        LoadingBar.Visibility = isBusy ? Visibility.Visible : Visibility.Collapsed;
    }

    public void ShowError(string message)
    {
        ErrorMessageText.Text = message;
        ErrorPanel.Visibility = Visibility.Visible;
        if (_controller != null)
        {
            _controller.IsVisible = false;
        }
        SetStatus(UiText.T("Lỗi kết nối", "Connection error"), isBusy: false, isWarning: true);
    }

    public void ClearError()
    {
        ErrorPanel.Visibility = Visibility.Collapsed;
        if (_controller != null)
        {
            _controller.IsVisible = true;
            UpdateControllerBounds();
        }
    }

    public void AllowCloseAndDispose()
    {
        _allowClose = true;
        IsSurfacedForUser = false;
        try
        {
            _controller?.Close();
        }
        catch
        {
            // Ignore disposal errors during app shutdown
        }
        _controller = null;
        Close();
    }

    protected override void OnClosing(CancelEventArgs e)
    {
        if (!_allowClose)
        {
            // Keep pre-warmed hidden WebView2 alive when user closes the gate window
            e.Cancel = true;
            ParkHiddenOffscreen();
            return;
        }

        base.OnClosing(e);
    }

    private void Header_MouseLeftButtonDown(object sender, MouseButtonEventArgs e)
    {
        if (!IsSurfacedForUser || e.ChangedButton != MouseButton.Left || e.ButtonState != MouseButtonState.Pressed)
        {
            return;
        }

        if (e.OriginalSource is DependencyObject source && IsInteractiveControl(source))
        {
            return;
        }

        try
        {
            DragMove();
        }
        catch
        {
            // Ignore if mouse was released before DragMove started
        }
    }

    private static bool IsInteractiveControl(DependencyObject current)
    {
        DependencyObject? node = current;
        while (node != null)
        {
            if (node is System.Windows.Controls.Primitives.ButtonBase)
            {
                return true;
            }
            node = VisualTreeHelper.GetParent(node);
        }
        return false;
    }

    private void ReloadButton_Click(object sender, RoutedEventArgs e)
    {
        ReloadClicked?.Invoke();
    }

    private void RetryButton_Click(object sender, RoutedEventArgs e)
    {
        RetryClicked?.Invoke();
    }

    private void CloseButton_Click(object sender, RoutedEventArgs e)
    {
        ParkHiddenOffscreen();
    }

    private void Window_PreviewKeyDown(object sender, System.Windows.Input.KeyEventArgs e)
    {
        if (!IsSurfacedForUser) return;

        if (e.Key == Key.Escape)
        {
            e.Handled = true;
            ParkHiddenOffscreen();
        }
        else if (e.Key == Key.F5 || (e.Key == Key.R && Keyboard.Modifiers == ModifierKeys.Control))
        {
            e.Handled = true;
            ReloadClicked?.Invoke();
        }
    }

    private static void ApplyWindowExStyles(IntPtr hwnd, bool surfaced)
    {
        IntPtr rawStyle = GetWindowLongPtrCompat(hwnd, GWL_EXSTYLE);
        long style = rawStyle.ToInt64();
        if (surfaced)
        {
            style &= ~(long)(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
            style |= WS_EX_APPWINDOW;
        }
        else
        {
            style |= WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            style &= ~(long)WS_EX_APPWINDOW;
        }

        _ = SetWindowLongPtrCompat(hwnd, GWL_EXSTYLE, new IntPtr(style));
    }

    private static IntPtr GetWindowLongPtrCompat(IntPtr hwnd, int nIndex) =>
        IntPtr.Size == 8 ? GetWindowLongPtr64(hwnd, nIndex) : new IntPtr(GetWindowLong32(hwnd, nIndex));

    private static IntPtr SetWindowLongPtrCompat(IntPtr hwnd, int nIndex, IntPtr dwNewLong) =>
        IntPtr.Size == 8 ? SetWindowLongPtr64(hwnd, nIndex, dwNewLong) : new IntPtr(SetWindowLong32(hwnd, nIndex, dwNewLong.ToInt32()));

    [DllImport("dwmapi.dll", PreserveSig = true)]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int attrValue, int attrSize);

    [DllImport("user32.dll", EntryPoint = "GetWindowLong", SetLastError = true)]
    private static extern int GetWindowLong32(IntPtr hWnd, int nIndex);

    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtr", SetLastError = true)]
    private static extern IntPtr GetWindowLongPtr64(IntPtr hWnd, int nIndex);

    [DllImport("user32.dll", EntryPoint = "SetWindowLong", SetLastError = true)]
    private static extern int SetWindowLong32(IntPtr hWnd, int nIndex, int dwNewLong);

    [DllImport("user32.dll", EntryPoint = "SetWindowLongPtr", SetLastError = true)]
    private static extern IntPtr SetWindowLongPtr64(IntPtr hWnd, int nIndex, IntPtr dwNewLong);
}
