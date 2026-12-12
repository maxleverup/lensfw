// D:\Codex Project\QuickLensTranslate\UI\OverlayToolbarWindow.xaml.cs
// C# / .NET 8 WPF / Floating Lens-style action pill auto-positioned around PhysicalRect at any DPI

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;

namespace QuickLensTranslate;

public partial class OverlayToolbarWindow : Window
{
    private static readonly IntPtr HwndTopMost = new(-1);
    private const uint SwpNoSize = 0x0001;
    private const uint SwpNoActivate = 0x0010;
    private const uint SwpShowWindow = 0x0040;
    private const uint MonitorDefaultToNearest = 2;
    private const int MdtEffectiveDpi = 0;

    private static readonly SolidColorBrush BrushActiveBg = CreateFrozenBrush(2, 132, 199);
    private static readonly SolidColorBrush BrushActiveBorder = CreateFrozenBrush(56, 189, 248);
    private static readonly SolidColorBrush BrushCopiedBg = CreateFrozenBrush(20, 83, 45);
    private static readonly SolidColorBrush BrushCopiedBorder = CreateFrozenBrush(34, 197, 94);
    private static readonly SolidColorBrush BrushDefaultBg = CreateFrozenBrush(30, 41, 59);
    private static readonly SolidColorBrush BrushDefaultBorder = CreateFrozenBrush(51, 65, 85);
    private static readonly SolidColorBrush BrushDefaultFg = CreateFrozenBrush(226, 232, 240);

    private readonly PhysicalRect _anchorPhysicalRect;
    private readonly DispatcherTimer _toastTimer;
    private bool _suppressLanguageEvent;
    private bool _hasTranslation;
    private bool _showingOriginal;
    private bool _showingCopied;
    private string? _extractedText;
    private bool _isClosed;
    private Win32Rect? _cachedWorkArea;
    private double _cachedScaleX = 1.0;
    private double _cachedScaleY = 1.0;
    private double _lastPlacedW;
    private double _lastPlacedH;

    public bool IsLanguageDropdownOpen => LanguageCombo.IsDropDownOpen;

    public event Action<string>? LanguageChanged;
    public event Action? ToggleOriginalRequested;
    public event Action? CloseRequested;

    public OverlayToolbarWindow(
        PhysicalRect anchorPhysicalRect,
        IReadOnlyList<LanguageOption> languages,
        string initialLanguage)
    {
        _anchorPhysicalRect = anchorPhysicalRect;
        InitializeComponent();

        _toastTimer = new DispatcherTimer
        {
            Interval = TimeSpan.FromMilliseconds(1600),
        };
        _toastTimer.Tick += (_, _) =>
        {
            _toastTimer.Stop();
            _showingCopied = false;
            UpdateCopyButtonVisual();
        };

        _suppressLanguageEvent = true;
        LanguageCombo.ItemsSource = languages;
        LanguageCombo.SelectedValue = initialLanguage;
        _suppressLanguageEvent = false;

        SourceInitialized += (_, _) =>
        {
            CacheMonitorGeometry();
            RepositionClamped();
        };
        Loaded += (_, _) => RepositionClamped();
        SizeChanged += (_, _) =>
        {
            if (IsLoaded && !_isClosed &&
                (Math.Abs(ActualWidth - _lastPlacedW) >= 1.5 || Math.Abs(ActualHeight - _lastPlacedH) >= 1.5))
            {
                RepositionClamped();
            }
        };
        PreviewKeyDown += OnPreviewKeyDown;

        ApplyUiLanguage();
        SetLoadingState(UiText.T("Đang dịch...", "Translating..."));
    }

    public void ApplyUiLanguage()
    {
        if (_isClosed) return;
        LanguageCombo.ToolTip = UiText.T("Đổi ngôn ngữ đích (dịch lại trực tiếp)", "Change target language (re-translate in-place)");
        ToggleOriginalButton.ToolTip = UiText.T("Chuyển xem ảnh gốc / ảnh đã dịch (Space)", "Toggle original / translated image (Space)");
        UpdateCopyButtonVisual();
        CopyTextButton.ToolTip = _extractedText != null
            ? UiText.T("Sao chép văn bản đã dịch (Ctrl+C)", "Copy translated text (Ctrl+C)")
            : UiText.T("Không phát hiện văn bản để sao chép", "No text detected to copy");
        CloseButton.ToolTip = UiText.T("Đóng (Esc)", "Close (Esc)");
        UpdateToggleOriginalVisual();
    }

    public void SetSelectedLanguageSilent(string code)
    {
        if (_isClosed) return;
        _suppressLanguageEvent = true;
        LanguageCombo.SelectedValue = code;
        _suppressLanguageEvent = false;
    }

    public void SetLoadingState(string? _)
    {
        if (_isClosed) return;
        _hasTranslation = false;
        _showingOriginal = false;
        _showingCopied = false;
        _toastTimer.Stop();
        _extractedText = null;

        ToggleOriginalButton.IsEnabled = false;
        CopyTextButton.IsEnabled = false;
        UpdateCopyButtonVisual();
        UpdateToggleOriginalVisual();
    }

    public void UpdateStatusText(string _)
    {
        // Intentionally empty: live translation status is displayed inside InPlaceOverlayWindow's LoadingBadge
    }

    public void SetTranslatedState(string? extractedText)
    {
        if (_isClosed) return;
        _hasTranslation = true;
        _showingOriginal = false;
        _showingCopied = false;
        _toastTimer.Stop();
        _extractedText = string.IsNullOrWhiteSpace(extractedText) ? null : extractedText.Trim();

        ToggleOriginalButton.IsEnabled = true;
        CopyTextButton.IsEnabled = _extractedText != null;
        CopyTextButton.ToolTip = _extractedText != null
            ? UiText.T("Sao chép văn bản đã dịch (Ctrl+C)", "Copy translated text (Ctrl+C)")
            : UiText.T("Không phát hiện văn bản để sao chép", "No text detected to copy");

        UpdateCopyButtonVisual();
        UpdateToggleOriginalVisual();
    }

    public void SetErrorState(string _)
    {
        if (_isClosed) return;
        _hasTranslation = false;
        _showingOriginal = false;
        _showingCopied = false;
        _toastTimer.Stop();
        _extractedText = null;

        ToggleOriginalButton.IsEnabled = false;
        CopyTextButton.IsEnabled = false;
        UpdateCopyButtonVisual();
        UpdateToggleOriginalVisual();
    }

    public void SetShowingOriginal(bool showingOriginal)
    {
        if (_isClosed || !_hasTranslation) return;
        _showingOriginal = showingOriginal;
        UpdateToggleOriginalVisual();
    }

    public bool TryCopyExtractedText()
    {
        if (_isClosed || string.IsNullOrWhiteSpace(_extractedText))
        {
            return false;
        }

        // Windows clipboard can briefly throw CLIPBRD_E_CANT_OPEN when another app inspects it
        for (int attempt = 0; attempt < 5; attempt++)
        {
            try
            {
                Clipboard.SetText(_extractedText);
                ShowCopiedToast();
                return true;
            }
            catch (COMException)
            {
                Thread.Sleep(25);
            }
            catch
            {
                break;
            }
        }

        return false;
    }

    private void ShowCopiedToast()
    {
        _showingCopied = true;
        UpdateCopyButtonVisual();
        _toastTimer.Stop();
        _toastTimer.Start();
    }

    private void UpdateCopyButtonVisual()
    {
        if (_showingCopied)
        {
            CopyTextButton.Content = UiText.T("Đã chép", "Copied");
            CopyTextButton.Background = BrushCopiedBg;
            CopyTextButton.BorderBrush = BrushCopiedBorder;
            CopyTextButton.Foreground = Brushes.White;
        }
        else
        {
            CopyTextButton.Content = UiText.T("Chép", "Copy");
            CopyTextButton.Background = BrushDefaultBg;
            CopyTextButton.BorderBrush = BrushDefaultBorder;
            CopyTextButton.Foreground = BrushDefaultFg;
        }
    }

    private void UpdateToggleOriginalVisual()
    {
        if (_showingOriginal)
        {
            ToggleOriginalButton.Content = UiText.T("Dịch", "Translated");
            ToggleOriginalButton.Background = BrushActiveBg;
            ToggleOriginalButton.BorderBrush = BrushActiveBorder;
            ToggleOriginalButton.Foreground = Brushes.White;
        }
        else
        {
            ToggleOriginalButton.Content = UiText.T("Gốc", "Original");
            ToggleOriginalButton.Background = BrushDefaultBg;
            ToggleOriginalButton.BorderBrush = BrushDefaultBorder;
            ToggleOriginalButton.Foreground = BrushDefaultFg;
        }
    }

    private void CacheMonitorGeometry()
    {
        var targetRect = new Win32Rect
        {
            Left = _anchorPhysicalRect.X,
            Top = _anchorPhysicalRect.Y,
            Right = _anchorPhysicalRect.X + _anchorPhysicalRect.Width,
            Bottom = _anchorPhysicalRect.Y + _anchorPhysicalRect.Height,
        };

        IntPtr hMon = MonitorFromRect(ref targetRect, MonitorDefaultToNearest);
        _cachedWorkArea = GetMonitorWorkArea(hMon);
        (_cachedScaleX, _cachedScaleY) = GetMonitorDpiScale(hMon);
    }

    public void RepositionClamped()
    {
        if (_isClosed) return;
        IntPtr hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd == IntPtr.Zero) return;

        if (!_cachedWorkArea.HasValue)
        {
            CacheMonitorGeometry();
        }

        Win32Rect work = _cachedWorkArea!.Value;
        double scaleX = _cachedScaleX;
        double scaleY = _cachedScaleY;

        var targetRect = new Win32Rect
        {
            Left = _anchorPhysicalRect.X,
            Top = _anchorPhysicalRect.Y,
            Right = _anchorPhysicalRect.X + _anchorPhysicalRect.Width,
            Bottom = _anchorPhysicalRect.Y + _anchorPhysicalRect.Height,
        };

        // Measure current DIP dimensions cleanly
        double dipW = ActualWidth;
        double dipH = ActualHeight;
        if (dipW <= 1 || dipH <= 1)
        {
            Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            dipW = Math.Max(DesiredSize.Width, 260);
            dipH = Math.Max(DesiredSize.Height, 40);
        }

        _lastPlacedW = dipW;
        _lastPlacedH = dipH;

        int pillWinW = (int)Math.Ceiling(dipW * scaleX);
        int pillWinH = (int)Math.Ceiling(dipH * scaleY);

        int shadowPadX = (int)Math.Round(2 * scaleX);
        int shadowPadY = (int)Math.Round(2 * scaleY);
        int edgeMarginX = (int)Math.Round(8 * scaleX);
        int edgeMarginY = (int)Math.Round(8 * scaleY);
        int gapY = (int)Math.Round(6 * scaleY);

        // Horizontally center relative to target physical rect
        int prefX = targetRect.Left + ((targetRect.Right - targetRect.Left) - pillWinW) / 2;

        // Prefer placing directly below the translated region; flip above if near bottom edge
        int belowY = targetRect.Bottom + gapY - shadowPadY;
        int visibleBottomWhenBelow = belowY + pillWinH - shadowPadY;

        int aboveY = targetRect.Top - gapY - (pillWinH - shadowPadY);
        int visibleTopWhenAbove = aboveY + shadowPadY;

        int prefY;
        if (visibleBottomWhenBelow <= work.Bottom - edgeMarginY)
        {
            prefY = belowY;
        }
        else if (visibleTopWhenAbove >= work.Top + edgeMarginY)
        {
            prefY = aboveY;
        }
        else
        {
            // Full-height or near-full-height region: dock neatly near bottom of work area
            prefY = work.Bottom - pillWinH + shadowPadY - edgeMarginY;
        }

        int minX = work.Left + edgeMarginX - shadowPadX;
        int maxX = Math.Max(minX, work.Right - pillWinW + shadowPadX - edgeMarginX);
        int minY = work.Top + edgeMarginY - shadowPadY;
        int maxY = Math.Max(minY, work.Bottom - pillWinH + shadowPadY - edgeMarginY);

        int clampedX = Math.Clamp(prefX, minX, maxX);
        int clampedY = Math.Clamp(prefY, minY, maxY);

        SetWindowPos(hwnd, HwndTopMost, clampedX, clampedY, 0, 0, SwpNoSize | SwpNoActivate | SwpShowWindow);
    }

    private (double ScaleX, double ScaleY) GetMonitorDpiScale(IntPtr hMon)
    {
        if (hMon != IntPtr.Zero)
        {
            try
            {
                if (GetDpiForMonitor(hMon, MdtEffectiveDpi, out uint dpiX, out uint dpiY) == 0 && dpiX >= 96 && dpiY >= 96)
                {
                    return (dpiX / 96.0, dpiY / 96.0);
                }
            }
            catch
            {
                // Fallback to VisualTreeHelper
            }
        }

        var dpi = VisualTreeHelper.GetDpi(this);
        return (dpi.DpiScaleX > 0 ? dpi.DpiScaleX : 1.0, dpi.DpiScaleY > 0 ? dpi.DpiScaleY : 1.0);
    }

    private static Win32Rect GetMonitorWorkArea(IntPtr hMon)
    {
        if (hMon != IntPtr.Zero)
        {
            var info = new MonitorInfo { cbSize = Marshal.SizeOf<MonitorInfo>() };
            if (GetMonitorInfo(hMon, ref info))
            {
                return info.rcWork;
            }
        }

        var prim = System.Windows.Forms.Screen.PrimaryScreen?.WorkingArea
            ?? new System.Drawing.Rectangle(0, 0, 1920, 1080);
        return new Win32Rect
        {
            Left = prim.Left,
            Top = prim.Top,
            Right = prim.Right,
            Bottom = prim.Bottom,
        };
    }

    private void LanguageCombo_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_suppressLanguageEvent || _isClosed) return;
        if (LanguageCombo.SelectedValue is string code && !string.IsNullOrWhiteSpace(code))
        {
            LanguageChanged?.Invoke(code);
        }
    }

    private void LanguageCombo_DropDownOpened(object? sender, EventArgs e)
    {
        // Keep focus within toolbar while selecting language
    }

    private void LanguageCombo_DropDownClosed(object? sender, EventArgs e)
    {
        // Dropdown closed cleanly
    }

    private void ToggleOriginalButton_Click(object sender, RoutedEventArgs e)
    {
        ToggleOriginalRequested?.Invoke();
    }

    private void CopyTextButton_Click(object sender, RoutedEventArgs e)
    {
        TryCopyExtractedText();
    }

    private void CloseButton_Click(object sender, RoutedEventArgs e)
    {
        CloseRequested?.Invoke();
    }

    private void OnPreviewKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape)
        {
            e.Handled = true;
            CloseRequested?.Invoke();
        }
        else if (e.Key == Key.Space && _hasTranslation && !LanguageCombo.IsDropDownOpen)
        {
            e.Handled = true;
            ToggleOriginalRequested?.Invoke();
        }
        else if (e.Key == Key.C && (Keyboard.Modifiers & ModifierKeys.Control) == ModifierKeys.Control)
        {
            if (TryCopyExtractedText())
            {
                e.Handled = true;
            }
        }
    }

    protected override void OnClosed(EventArgs e)
    {
        _isClosed = true;
        _toastTimer.Stop();
        base.OnClosed(e);
    }

    private static SolidColorBrush CreateFrozenBrush(byte r, byte g, byte b)
    {
        var brush = new SolidColorBrush(Color.FromRgb(r, g, b));
        brush.Freeze();
        return brush;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Win32Rect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo
    {
        public int cbSize;
        public Win32Rect rcMonitor;
        public Win32Rect rcWork;
        public uint dwFlags;
    }

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromRect([In] ref Win32Rect lprc, uint dwFlags);

    [DllImport("user32.dll", CharSet = CharSet.Auto)]
    private static extern bool GetMonitorInfo(IntPtr hMonitor, ref MonitorInfo lpmi);

    [DllImport("shcore.dll")]
    private static extern int GetDpiForMonitor(IntPtr hmonitor, int dpiType, out uint dpiX, out uint dpiY);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool SetWindowPos(
        IntPtr hWnd,
        IntPtr hWndInsertAfter,
        int X,
        int Y,
        int cx,
        int cy,
        uint uFlags);
}
