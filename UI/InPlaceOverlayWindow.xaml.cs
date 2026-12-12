// D:\Codex Project\QuickLensTranslate\UI\InPlaceOverlayWindow.xaml.cs
// C# / .NET 8 WPF / Pixel-exact 1:1 in-place screen translation overlay anchored at PhysicalRect

using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Threading;

namespace QuickLensTranslate;

public partial class InPlaceOverlayWindow : Window
{
    private static readonly IntPtr HwndTopMost = new(-1);
    private const uint SwpShowWindow = 0x0040;
    private const uint SwpNoActivate = 0x0010;
    private const int WmGetMinMaxInfo = 0x0024;
    private const int DwmwaWindowCornerPreference = 33;
    private const int DwmwcpDoNotRound = 1;
    private const uint GaRootOwner = 3;

    private static readonly SolidColorBrush BorderScanningBrush = CreateFrozenBrush(165, 56, 189, 248);
    private static readonly SolidColorBrush BorderReadyBrush = CreateFrozenBrush(95, 56, 189, 248);
    private static readonly SolidColorBrush BorderErrorBrush = CreateFrozenBrush(190, 245, 158, 11);

    private readonly PhysicalRect _physicalBounds;
    private readonly IReadOnlyList<LanguageOption> _languages;
    private readonly DispatcherTimer _outsideDismissTimer;

    private OverlayToolbarWindow? _toolbar;
    private HwndSource? _hwndSource;
    private string _currentLanguage;
    private bool _hasTranslation;
    private bool _showingOriginal;
    private bool _interactiveGateActive;
    private bool _isClosing;
    private int _resultGeneration;

    public event Action<string>? LanguageChanged;
    public event Action? RetryRequested;

    public InPlaceOverlayWindow(
        SnipRequest initialRequest,
        IReadOnlyList<LanguageOption> languages)
        : this(
            (initialRequest ?? throw new ArgumentNullException(nameof(initialRequest))).PhysicalBounds,
            initialRequest.TargetLanguage,
            languages)
    {
        OriginalImage.Source = DecodeFrozenBitmap(initialRequest.PngBytes);
    }

    public InPlaceOverlayWindow(
        BitmapSource previewBitmap,
        PhysicalRect physicalBounds,
        string initialLanguage,
        IReadOnlyList<LanguageOption> languages)
        : this(physicalBounds, initialLanguage, languages)
    {
        OriginalImage.Source = previewBitmap ?? throw new ArgumentNullException(nameof(previewBitmap));
    }

    private InPlaceOverlayWindow(
        PhysicalRect physicalBounds,
        string initialLanguage,
        IReadOnlyList<LanguageOption> languages)
    {
        _physicalBounds = physicalBounds;
        _languages = languages ?? throw new ArgumentNullException(nameof(languages));
        _currentLanguage = string.IsNullOrWhiteSpace(initialLanguage) ? "vi" : initialLanguage;

        InitializeComponent();

        LoadingBadgeText.Text = UiText.T("Đang dịch...", "Translating...");
        RetryButton.Content = UiText.T("Thử lại", "Retry");

        // Hide centered loading pill if region is too small to fit it comfortably
        if (_physicalBounds.Width < 115 || _physicalBounds.Height < 44)
        {
            LoadingBadge.Visibility = Visibility.Collapsed;
        }

        _outsideDismissTimer = new DispatcherTimer
        {
            Interval = TimeSpan.FromMilliseconds(55),
        };
        _outsideDismissTimer.Tick += OnOutsideDismissTimerTick;

        SourceInitialized += OnSourceInitialized;
        Loaded += OnLoaded;
        Deactivated += OnAnyOverlayDeactivated;
        PreviewKeyDown += OnPreviewKeyDown;
        MouseDoubleClick += OnMouseDoubleClick;

        StartScanningAnimation();
    }

    public void SetLanguageSilent(string code)
    {
        if (_isClosing) return;
        _currentLanguage = code;
        _toolbar?.SetSelectedLanguageSilent(code);
    }

    public void BeginTranslating(string? status = null)
    {
        if (_isClosing) return;
        _resultGeneration++;
        _interactiveGateActive = false;
        _hasTranslation = false;
        _showingOriginal = false;

        ErrorOverlay.Visibility = Visibility.Collapsed;
        TranslatedImage.BeginAnimation(OpacityProperty, null);
        TranslatedImage.Opacity = 0;
        TranslatedImage.Source = null;

        LoadingBadgeText.Text = string.IsNullOrWhiteSpace(status) ? UiText.T("Đang dịch...", "Translating...") : status;
        LoadingOverlay.Visibility = Visibility.Visible;
        AccentBorder.BorderBrush = BorderScanningBrush;
        StartScanningAnimation();

        _toolbar?.SetLoadingState(status ?? UiText.T("Đang dịch...", "Translating..."));
    }

    public void UpdateStatus(string status)
    {
        if (_isClosing || string.IsNullOrWhiteSpace(status)) return;
        if (LoadingOverlay.Visibility == Visibility.Visible)
        {
            LoadingBadgeText.Text = status;
        }
        _toolbar?.UpdateStatusText(status);
    }

    public void SetInteractiveGateActive(bool active)
    {
        if (_isClosing) return;
        _interactiveGateActive = active;
        if (active)
        {
            _outsideDismissTimer.Stop();
            UpdateStatus(UiText.T("Cần xác minh Google...", "Google verification required..."));
        }
    }

    public void ApplyTranslationResult(TranslationResultInfo result)
    {
        if (_isClosing || result == null) return;
        int gen = ++_resultGeneration;

        bool isInteractiveGate = string.Equals(
            result.Status,
            "ConsentOrCaptchaRequired",
            StringComparison.OrdinalIgnoreCase);
        if (isInteractiveGate)
        {
            _interactiveGateActive = true;
            _outsideDismissTimer.Stop();
        }
        else
        {
            _interactiveGateActive = false;
        }

        if (result.Success && result.TranslatedPngBytes is { Length: > 0 } pngBytes)
        {
            _ = ApplyDecodedTranslatedImageAsync(pngBytes, result.ExtractedText, result.Status, gen);
            return;
        }

        StopScanningAnimation();
        LoadingOverlay.Visibility = Visibility.Collapsed;
        ShowErrorOnOverlay(result.Error, result.Status);
    }

    private async Task ApplyDecodedTranslatedImageAsync(byte[] pngBytes, string? extractedText, string status, int gen)
    {
        BitmapImage? translatedBmp = await Task.Run(() => DecodeFrozenBitmap(pngBytes));
        if (_isClosing || gen != _resultGeneration) return;

        StopScanningAnimation();
        LoadingOverlay.Visibility = Visibility.Collapsed;

        if (translatedBmp != null)
        {
            ErrorOverlay.Visibility = Visibility.Collapsed;
            TranslatedImage.Source = translatedBmp;
            _hasTranslation = true;
            _showingOriginal = false;

            var fadeIn = new DoubleAnimation(0.0, 1.0, TimeSpan.FromMilliseconds(220))
            {
                EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
            };
            TranslatedImage.BeginAnimation(OpacityProperty, fadeIn);

            AccentBorder.BorderBrush = BorderReadyBrush;
            _toolbar?.SetTranslatedState(extractedText);
            return;
        }

        ShowErrorOnOverlay(null, status);
    }

    private void ShowErrorOnOverlay(string? errorText, string status)
    {
        _hasTranslation = false;
        _showingOriginal = false;
        TranslatedImage.BeginAnimation(OpacityProperty, null);
        TranslatedImage.Opacity = 0;

        string errMsg = !string.IsNullOrWhiteSpace(errorText)
            ? errorText
            : UiText.T($"Không thể dịch ({status})", $"Translation failed ({status})");
        ErrorMessageText.Text = errMsg;
        if (_physicalBounds.Width < 130 || _physicalBounds.Height < 64)
        {
            ErrorMessageText.Visibility = Visibility.Collapsed;
            RetryButton.ToolTip = errMsg;
        }
        else
        {
            ErrorMessageText.Visibility = Visibility.Visible;
            RetryButton.ToolTip = null;
        }

        ErrorOverlay.Visibility = Visibility.Visible;
        AccentBorder.BorderBrush = BorderErrorBrush;
        _toolbar?.SetErrorState(errMsg);
    }

    public void ToggleOriginalTranslated()
    {
        if (_isClosing || !_hasTranslation) return;
        _showingOriginal = !_showingOriginal;

        double targetOpacity = _showingOriginal ? 0.0 : 1.0;
        var anim = new DoubleAnimation(targetOpacity, TimeSpan.FromMilliseconds(150))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
        };
        TranslatedImage.BeginAnimation(OpacityProperty, anim);
        _toolbar?.SetShowingOriginal(_showingOriginal);
    }

    private void OnSourceInitialized(object? sender, EventArgs e)
    {
        IntPtr hwnd = new WindowInteropHelper(this).Handle;
        _hwndSource = HwndSource.FromHwnd(hwnd);
        _hwndSource?.AddHook(WndProc);

        // Prevent Windows 11 DWM from rounding corners of pixel-exact in-place image overlay
        try
        {
            int pref = DwmwcpDoNotRound;
            _ = DwmSetWindowAttribute(hwnd, DwmwaWindowCornerPreference, ref pref, sizeof(int));
        }
        catch
        {
            // Ignore on older Windows builds
        }

        ApplyExactPhysicalBounds(activate: true);
    }

    private void OnLoaded(object sender, RoutedEventArgs e)
    {
        // Re-lock exact physical pixel rect after initial WPF layout pass (0px drift at 1.25x DPI)
        ApplyExactPhysicalBounds(activate: true);
        EnsureToolbarShown();
        Activate();
        Focus();
    }

    protected override void OnDpiChanged(DpiScale oldDpi, DpiScale newDpi)
    {
        base.OnDpiChanged(oldDpi, newDpi);
        if (!_isClosing)
        {
            ApplyExactPhysicalBounds(activate: false);
            _toolbar?.RepositionClamped();
        }
    }

    private void ApplyExactPhysicalBounds(bool activate)
    {
        IntPtr hwnd = new WindowInteropHelper(this).Handle;
        if (hwnd == IntPtr.Zero) return;

        // Sync WPF logical DIP Width/Height with exact physical bounds so layout never drifts at 1.25x+ DPI
        DpiScale dpi = VisualTreeHelper.GetDpi(this);
        double scaleX = dpi.DpiScaleX > 0 ? dpi.DpiScaleX : 1.0;
        double scaleY = dpi.DpiScaleY > 0 ? dpi.DpiScaleY : 1.0;
        Width = Math.Max(1, _physicalBounds.Width) / scaleX;
        Height = Math.Max(1, _physicalBounds.Height) / scaleY;

        uint flags = SwpShowWindow | (activate ? 0u : SwpNoActivate);
        SetWindowPos(
            hwnd,
            HwndTopMost,
            _physicalBounds.X,
            _physicalBounds.Y,
            Math.Max(1, _physicalBounds.Width),
            Math.Max(1, _physicalBounds.Height),
            flags);
    }

    private void EnsureToolbarShown()
    {
        if (_isClosing || _toolbar != null) return;

        _toolbar = new OverlayToolbarWindow(_physicalBounds, _languages, _currentLanguage)
        {
            Owner = this,
        };
        _toolbar.LanguageChanged += OnToolbarLanguageChanged;
        _toolbar.ToggleOriginalRequested += ToggleOriginalTranslated;
        _toolbar.CloseRequested += CloseCleanly;
        _toolbar.Deactivated += OnAnyOverlayDeactivated;

        _toolbar.Show();
        _toolbar.RepositionClamped();
    }

    public void ApplyUiLanguage()
    {
        if (_isClosing) return;
        RetryButton.Content = UiText.T("Thử lại", "Retry");
        _toolbar?.ApplyUiLanguage();
    }

    private void OnToolbarLanguageChanged(string code)
    {
        if (_isClosing) return;
        _currentLanguage = code;
        BeginTranslating(UiText.T("Đang dịch...", "Translating..."));
        LanguageChanged?.Invoke(code);
    }

    private void RetryButton_Click(object sender, RoutedEventArgs e)
    {
        if (_isClosing) return;
        BeginTranslating(UiText.T("Đang thử lại...", "Retrying..."));
        RetryRequested?.Invoke();
    }

    private void OnMouseDoubleClick(object sender, MouseButtonEventArgs e)
    {
        if (_hasTranslation)
        {
            e.Handled = true;
            ToggleOriginalTranslated();
        }
    }

    private void OnPreviewKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape)
        {
            e.Handled = true;
            CloseCleanly();
        }
        else if (e.Key == Key.Space && _hasTranslation)
        {
            e.Handled = true;
            ToggleOriginalTranslated();
        }
        else if (e.Key == Key.C && (Keyboard.Modifiers & ModifierKeys.Control) == ModifierKeys.Control)
        {
            if (_toolbar?.TryCopyExtractedText() == true)
            {
                e.Handled = true;
            }
        }
    }

    private void OnAnyOverlayDeactivated(object? sender, EventArgs e)
    {
        if (_isClosing || _interactiveGateActive) return;
        _outsideDismissTimer.Stop();
        _outsideDismissTimer.Start();
    }

    private void OnOutsideDismissTimerTick(object? sender, EventArgs e)
    {
        _outsideDismissTimer.Stop();
        if (_isClosing || _interactiveGateActive) return;
        if (_toolbar?.IsLanguageDropdownOpen == true) return;

        IntPtr fg = GetForegroundWindow();
        if (fg == IntPtr.Zero) return;

        IntPtr selfHwnd = new WindowInteropHelper(this).Handle;
        IntPtr toolbarHwnd = _toolbar != null ? new WindowInteropHelper(_toolbar).Handle : IntPtr.Zero;
        IntPtr fgOwner = GetAncestor(fg, GaRootOwner);

        if (fg == selfHwnd || fg == toolbarHwnd || fgOwner == selfHwnd || (toolbarHwnd != IntPtr.Zero && fgOwner == toolbarHwnd))
        {
            return;
        }

        CloseCleanly();
    }

    public void CloseCleanly()
    {
        if (_isClosing) return;
        _isClosing = true;
        _outsideDismissTimer.Stop();

        try { Close(); } catch { }
    }

    private void StartScanningAnimation()
    {
        var anim = new DoubleAnimation(-1.25, 1.25, TimeSpan.FromMilliseconds(1300))
        {
            RepeatBehavior = RepeatBehavior.Forever,
        };
        ShimmerTranslate.BeginAnimation(TranslateTransform.XProperty, anim);
    }

    private void StopScanningAnimation()
    {
        ShimmerTranslate.BeginAnimation(TranslateTransform.XProperty, null);
    }

    private IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == WmGetMinMaxInfo && lParam != IntPtr.Zero)
        {
            // Allow arbitrary small snipped regions without Windows enforcing SM_CXMINTRACK (~136px)
            var mmi = Marshal.PtrToStructure<MinMaxInfo>(lParam);
            mmi.ptMinTrackSize.X = 1;
            mmi.ptMinTrackSize.Y = 1;
            Marshal.StructureToPtr(mmi, lParam, fDeleteOld: false);
            handled = true;
        }

        return IntPtr.Zero;
    }

    protected override void OnClosed(EventArgs e)
    {
        _isClosing = true;
        _outsideDismissTimer.Stop();
        StopScanningAnimation();

        if (_hwndSource != null)
        {
            _hwndSource.RemoveHook(WndProc);
            _hwndSource = null;
        }

        if (_toolbar != null)
        {
            _toolbar.LanguageChanged -= OnToolbarLanguageChanged;
            _toolbar.ToggleOriginalRequested -= ToggleOriginalTranslated;
            _toolbar.CloseRequested -= CloseCleanly;
            _toolbar.Deactivated -= OnAnyOverlayDeactivated;
            try { _toolbar.Close(); } catch { }
            _toolbar = null;
        }

        OriginalImage.Source = null;
        TranslatedImage.Source = null;

        base.OnClosed(e);
    }

    private static BitmapImage? DecodeFrozenBitmap(byte[] pngBytes)
    {
        try
        {
            using var ms = new MemoryStream(pngBytes, writable: false);
            var bmp = new BitmapImage();
            bmp.BeginInit();
            bmp.CacheOption = BitmapCacheOption.OnLoad;
            bmp.CreateOptions = BitmapCreateOptions.PreservePixelFormat;
            bmp.StreamSource = ms;
            bmp.EndInit();
            bmp.Freeze();
            return bmp;
        }
        catch
        {
            return null;
        }
    }

    private static SolidColorBrush CreateFrozenBrush(byte a, byte r, byte g, byte b)
    {
        var brush = new SolidColorBrush(Color.FromArgb(a, r, g, b));
        brush.Freeze();
        return brush;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Win32Point
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MinMaxInfo
    {
        public Win32Point ptReserved;
        public Win32Point ptMaxSize;
        public Win32Point ptMaxPosition;
        public Win32Point ptMinTrackSize;
        public Win32Point ptMaxTrackSize;
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool SetWindowPos(
        IntPtr hWnd,
        IntPtr hWndInsertAfter,
        int X,
        int Y,
        int cx,
        int cy,
        uint uFlags);

    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    private static extern IntPtr GetAncestor(IntPtr hwnd, uint gaFlags);

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int dwAttribute, ref int pvAttribute, int cbAttribute);
}
