// D:\Codex Project\QuickLensTranslate\UI\SnipOverlayWindow.xaml.cs
// C# / .NET 8 WPF / PerMonitorV2 frozen-screen drag selector with exact physical-pixel cropping

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;

namespace QuickLensTranslate;

public partial class SnipOverlayWindow : Window
{
    private const int MinSelectionPixels = 8;
    private static readonly IntPtr HwndTopMost = new(-1);
    private const uint SwpShowWindow = 0x0040;
    private static readonly string[] QuickChipCodes = { "vi", "en", "ja", "zh-CN" };

    private readonly CapturedScreen _captured;
    private readonly IReadOnlyList<LanguageOption> _languages;
    private readonly Dictionary<string, Button> _chipButtons = new(StringComparer.OrdinalIgnoreCase);

    private string _selectedLanguage;
    private bool _suppressComboEvent;
    private bool _isDragging;
    private Point _dragStartDip;
    private Rect _currentRectDip = Rect.Empty;
    private bool _completedOrCancelled;
    private double _dpiScaleX = 1.0;
    private double _dpiScaleY = 1.0;

    public event Action<PendingSnipCapture>? SnipCaptured;
    public event Action<SnipRequest>? SnipCompleted;
    public event Action? SnipCancelled;
    public event Action<string>? LanguageChanged;

    public SnipOverlayWindow(
        CapturedScreen captured,
        IReadOnlyList<LanguageOption> languages,
        string initialLanguage)
    {
        _captured = captured ?? throw new ArgumentNullException(nameof(captured));
        _languages = languages ?? throw new ArgumentNullException(nameof(languages));
        _selectedLanguage = string.IsNullOrWhiteSpace(initialLanguage) ? "vi" : initialLanguage;

        InitializeComponent();

        HeaderTitleText.Text = UiText.T("Kéo chọn vùng dịch", "Drag to select region");
        EscHintText.Text = UiText.T("Esc: Hủy", "Esc: Cancel");
        CancelButton.ToolTip = UiText.T("Hủy (Esc)", "Cancel (Esc)");

        FrozenImage.Source = _captured.FrozenImage;

        BuildLanguageControls();

        SourceInitialized += OnSourceInitialized;
        Loaded += OnLoaded;
        PreviewKeyDown += OnPreviewKeyDown;
        OverlayCanvas.SizeChanged += (_, _) =>
        {
            if (!_isDragging)
            {
                UpdateDimBackdrop(_currentRectDip);
                PositionTopToolbar();
            }
        };
    }

    private void BuildLanguageControls()
    {
        QuickChipsPanel.Children.Clear();
        _chipButtons.Clear();

        foreach (string code in QuickChipCodes)
        {
            var btn = new Button
            {
                Content = code.ToUpperInvariant().Replace("-CN", ""),
                Tag = code,
                Height = 26,
                MinWidth = 34,
                Padding = new Thickness(7, 0, 7, 0),
                Margin = new Thickness(0, 0, 4, 0),
                FontFamily = new FontFamily("Segoe UI"),
                FontSize = 11.5,
                FontWeight = FontWeights.SemiBold,
                BorderThickness = new Thickness(1),
                Cursor = Cursors.Hand,
            };
            btn.Click += QuickChip_Click;
            _chipButtons[code] = btn;
            QuickChipsPanel.Children.Add(btn);
        }

        _suppressComboEvent = true;
        LanguageCombo.ItemsSource = _languages;
        LanguageCombo.SelectedValue = _selectedLanguage;
        _suppressComboEvent = false;

        UpdateChipVisuals();
    }

    private void UpdateChipVisuals()
    {
        foreach (var kvp in _chipButtons)
        {
            bool active = string.Equals(kvp.Key, _selectedLanguage, StringComparison.OrdinalIgnoreCase);
            kvp.Value.Background = new SolidColorBrush(active ? Color.FromRgb(14, 165, 233) : Color.FromRgb(30, 41, 59));
            kvp.Value.Foreground = new SolidColorBrush(active ? Colors.White : Color.FromRgb(203, 213, 225));
            kvp.Value.BorderBrush = new SolidColorBrush(active ? Color.FromRgb(56, 189, 248) : Color.FromRgb(51, 65, 85));
        }
    }

    private void QuickChip_Click(object sender, RoutedEventArgs e)
    {
        e.Handled = true;
        if (sender is Button btn && btn.Tag is string code)
        {
            SetSelectedLanguage(code);
        }
    }

    private void LanguageCombo_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_suppressComboEvent) return;
        if (LanguageCombo.SelectedValue is string code && !string.IsNullOrWhiteSpace(code))
        {
            SetSelectedLanguage(code);
        }
    }

    private void SetSelectedLanguage(string code)
    {
        if (string.Equals(_selectedLanguage, code, StringComparison.OrdinalIgnoreCase)) return;
        _selectedLanguage = code;

        _suppressComboEvent = true;
        LanguageCombo.SelectedValue = code;
        _suppressComboEvent = false;

        UpdateChipVisuals();
        LanguageChanged?.Invoke(code);
    }

    private void OnSourceInitialized(object? sender, EventArgs e)
    {
        // Position strictly at exact physical virtual-screen coordinates under PerMonitorV2
        var hwnd = new WindowInteropHelper(this).Handle;
        var b = _captured.PhysicalVirtualBounds;
        SetWindowPos(hwnd, HwndTopMost, b.X, b.Y, b.Width, b.Height, SwpShowWindow);
    }

    private void OnLoaded(object sender, RoutedEventArgs e)
    {
        PresentationSource? src = PresentationSource.FromVisual(this);
        if (src?.CompositionTarget != null)
        {
            Matrix m = src.CompositionTarget.TransformToDevice;
            if (m.M11 > 0) _dpiScaleX = m.M11;
            if (m.M22 > 0) _dpiScaleY = m.M22;
        }
        UpdateDimBackdrop(Rect.Empty);
        PositionTopToolbar();
        Activate();
        Focus();
    }

    private void PositionTopToolbar()
    {
        TopToolbar.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        double toolbarW = TopToolbar.DesiredSize.Width;

        // Center horizontally on primary monitor (expressed in overlay canvas DIPs)
        var primary = System.Windows.Forms.Screen.PrimaryScreen;
        double canvasW = OverlayCanvas.ActualWidth > 0 ? OverlayCanvas.ActualWidth : ActualWidth;
        double canvasH = OverlayCanvas.ActualHeight > 0 ? OverlayCanvas.ActualHeight : ActualHeight;

        double leftDip;
        double topDip = 18;

        if (primary != null && canvasW > 0 && canvasH > 0)
        {
            double pxToDipX = canvasW / _captured.PhysicalVirtualBounds.Width;
            double pxToDipY = canvasH / _captured.PhysicalVirtualBounds.Height;
            double primLeft = (primary.Bounds.X - _captured.PhysicalVirtualBounds.X) * pxToDipX;
            double primWidth = primary.Bounds.Width * pxToDipX;
            double primTop = (primary.Bounds.Y - _captured.PhysicalVirtualBounds.Y) * pxToDipY;
            leftDip = primLeft + (primWidth - toolbarW) / 2.0;
            topDip = primTop + 18;
        }
        else
        {
            leftDip = (canvasW - toolbarW) / 2.0;
        }

        Canvas.SetLeft(TopToolbar, Math.Max(12, leftDip));
        Canvas.SetTop(TopToolbar, Math.Max(12, topDip));
    }

    private void TopToolbar_StopPropagation(object sender, MouseButtonEventArgs e)
    {
        e.Handled = true;
    }

    private void CancelButton_Click(object sender, RoutedEventArgs e)
    {
        e.Handled = true;
        CancelAndClose();
    }

    private void OnPreviewKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape)
        {
            e.Handled = true;
            CancelAndClose();
        }
    }

    private void OverlayCanvas_MouseRightButtonDown(object sender, MouseButtonEventArgs e)
    {
        e.Handled = true;
        CancelAndClose();
    }

    private void OverlayCanvas_MouseLeftButtonDown(object sender, MouseButtonEventArgs e)
    {
        _isDragging = true;
        _dragStartDip = e.GetPosition(OverlayCanvas);
        _currentRectDip = new Rect(_dragStartDip, _dragStartDip);
        OverlayCanvas.CaptureMouse();
        TopToolbar.Visibility = Visibility.Collapsed;
        UpdateSelectionVisuals(_currentRectDip);
    }

    private void OverlayCanvas_MouseMove(object sender, MouseEventArgs e)
    {
        if (!_isDragging) return;
        Point cur = e.GetPosition(OverlayCanvas);
        double x = Math.Min(_dragStartDip.X, cur.X);
        double y = Math.Min(_dragStartDip.Y, cur.Y);
        double w = Math.Abs(cur.X - _dragStartDip.X);
        double h = Math.Abs(cur.Y - _dragStartDip.Y);
        _currentRectDip = new Rect(x, y, w, h);
        UpdateSelectionVisuals(_currentRectDip);
    }

    private void OverlayCanvas_MouseLeftButtonUp(object sender, MouseButtonEventArgs e)
    {
        if (!_isDragging) return;
        _isDragging = false;
        OverlayCanvas.ReleaseMouseCapture();

        Point cur = e.GetPosition(OverlayCanvas);
        double x = Math.Min(_dragStartDip.X, cur.X);
        double y = Math.Min(_dragStartDip.Y, cur.Y);
        double w = Math.Abs(cur.X - _dragStartDip.X);
        double h = Math.Abs(cur.Y - _dragStartDip.Y);
        _currentRectDip = new Rect(x, y, w, h);

        var physicalRect = MapDipRectToLocalPhysical(_currentRectDip);
        if (physicalRect.Width < MinSelectionPixels || physicalRect.Height < MinSelectionPixels)
        {
            // Ignore tiny accidental clicks; let the user try again
            SelectionFrame.Visibility = Visibility.Collapsed;
            SizeBadge.Visibility = Visibility.Collapsed;
            TopToolbar.Visibility = Visibility.Visible;
            UpdateDimBackdrop(Rect.Empty);
            return;
        }

        if (SnipCaptured != null)
        {
            System.Drawing.Bitmap croppedBmp = _captured.CloneCroppedBitmap(
                physicalRect,
                out PhysicalRect screenPhysicalBounds,
                out System.Windows.Media.Imaging.BitmapSource previewBmp);
            var clampedLocalPhysical = new System.Drawing.Rectangle(
                screenPhysicalBounds.X - _captured.PhysicalVirtualBounds.X,
                screenPhysicalBounds.Y - _captured.PhysicalVirtualBounds.Y,
                screenPhysicalBounds.Width,
                screenPhysicalBounds.Height);
            Rect screenDipBounds = MapLocalPhysicalToScreenDip(clampedLocalPhysical);

            _completedOrCancelled = true;
            var capture = new PendingSnipCapture(croppedBmp, previewBmp, screenPhysicalBounds, screenDipBounds, _selectedLanguage);
            Close();
            SnipCaptured.Invoke(capture);
            return;
        }

        byte[] pngBytes = _captured.CropPhysicalToPngWithBounds(physicalRect, out PhysicalRect fallbackScreenBounds);
        var fallbackLocalPhysical = new System.Drawing.Rectangle(
            fallbackScreenBounds.X - _captured.PhysicalVirtualBounds.X,
            fallbackScreenBounds.Y - _captured.PhysicalVirtualBounds.Y,
            fallbackScreenBounds.Width,
            fallbackScreenBounds.Height);
        Rect fallbackDipBounds = MapLocalPhysicalToScreenDip(fallbackLocalPhysical);

        _completedOrCancelled = true;
        var request = new SnipRequest(pngBytes, fallbackScreenBounds, fallbackDipBounds, _selectedLanguage);
        Close();
        SnipCompleted?.Invoke(request);
    }

    private void UpdateSelectionVisuals(Rect rectDip)
    {
        UpdateDimBackdrop(rectDip);

        if (rectDip.Width < 1 || rectDip.Height < 1)
        {
            SelectionFrame.Visibility = Visibility.Collapsed;
            SizeBadge.Visibility = Visibility.Collapsed;
            return;
        }

        SelectionFrame.Visibility = Visibility.Visible;
        Canvas.SetLeft(SelectionFrame, rectDip.X);
        Canvas.SetTop(SelectionFrame, rectDip.Y);
        SelectionFrame.Width = rectDip.Width;
        SelectionFrame.Height = rectDip.Height;

        int physW = Math.Max(0, (int)Math.Round(rectDip.Width * _dpiScaleX));
        int physH = Math.Max(0, (int)Math.Round(rectDip.Height * _dpiScaleY));
        SizeBadgeText.Text = $"{physW} × {physH} px  [{_selectedLanguage.ToUpperInvariant()}]";
        SizeBadge.Visibility = Visibility.Visible;

        double badgeW = SizeBadge.ActualWidth > 1 ? SizeBadge.ActualWidth : 150;
        double badgeH = SizeBadge.ActualHeight > 1 ? SizeBadge.ActualHeight : 24;

        double badgeX = Math.Clamp(rectDip.X, 8, Math.Max(8, OverlayCanvas.ActualWidth - badgeW - 8));
        double badgeY = rectDip.Y - badgeH - 8;
        if (badgeY < 8)
        {
            badgeY = rectDip.Y + 8;
        }
        Canvas.SetLeft(SizeBadge, badgeX);
        Canvas.SetTop(SizeBadge, badgeY);
    }

    private void UpdateDimBackdrop(Rect cutoutDip)
    {
        double w = Math.Max(1, OverlayCanvas.ActualWidth > 0 ? OverlayCanvas.ActualWidth : ActualWidth);
        double h = Math.Max(1, OverlayCanvas.ActualHeight > 0 ? OverlayCanvas.ActualHeight : ActualHeight);

        if (cutoutDip.IsEmpty || cutoutDip.Width < 1 || cutoutDip.Height < 1)
        {
            Canvas.SetLeft(DimTop, 0);
            Canvas.SetTop(DimTop, 0);
            DimTop.Width = w;
            DimTop.Height = h;
            DimTop.Visibility = Visibility.Visible;
            DimBottom.Visibility = Visibility.Collapsed;
            DimLeft.Visibility = Visibility.Collapsed;
            DimRight.Visibility = Visibility.Collapsed;
            return;
        }

        double left = Math.Clamp(cutoutDip.Left, 0, w);
        double top = Math.Clamp(cutoutDip.Top, 0, h);
        double right = Math.Clamp(cutoutDip.Right, left, w);
        double bottom = Math.Clamp(cutoutDip.Bottom, top, h);
        double ch = Math.Max(0, bottom - top);

        if (top > 0)
        {
            Canvas.SetLeft(DimTop, 0);
            Canvas.SetTop(DimTop, 0);
            DimTop.Width = w;
            DimTop.Height = top;
            DimTop.Visibility = Visibility.Visible;
        }
        else
        {
            DimTop.Visibility = Visibility.Collapsed;
        }

        if (bottom < h)
        {
            Canvas.SetLeft(DimBottom, 0);
            Canvas.SetTop(DimBottom, bottom);
            DimBottom.Width = w;
            DimBottom.Height = Math.Max(0, h - bottom);
            DimBottom.Visibility = Visibility.Visible;
        }
        else
        {
            DimBottom.Visibility = Visibility.Collapsed;
        }

        if (left > 0 && ch > 0)
        {
            Canvas.SetLeft(DimLeft, 0);
            Canvas.SetTop(DimLeft, top);
            DimLeft.Width = left;
            DimLeft.Height = ch;
            DimLeft.Visibility = Visibility.Visible;
        }
        else
        {
            DimLeft.Visibility = Visibility.Collapsed;
        }

        if (right < w && ch > 0)
        {
            Canvas.SetLeft(DimRight, right);
            Canvas.SetTop(DimRight, top);
            DimRight.Width = Math.Max(0, w - right);
            DimRight.Height = ch;
            DimRight.Visibility = Visibility.Visible;
        }
        else
        {
            DimRight.Visibility = Visibility.Collapsed;
        }
    }

    private System.Drawing.Rectangle MapDipRectToLocalPhysical(Rect rectDip)
    {
        // Use WPF PointToScreen for exact physical device coordinates under PerMonitorV2 (immune to 1.25x rounding)
        Point tlScreen = OverlayCanvas.PointToScreen(new Point(rectDip.Left, rectDip.Top));
        Point brScreen = OverlayCanvas.PointToScreen(new Point(rectDip.Right, rectDip.Bottom));

        var vBounds = _captured.PhysicalVirtualBounds;
        int x1 = (int)Math.Round(tlScreen.X) - vBounds.X;
        int y1 = (int)Math.Round(tlScreen.Y) - vBounds.Y;
        int x2 = (int)Math.Round(brScreen.X) - vBounds.X;
        int y2 = (int)Math.Round(brScreen.Y) - vBounds.Y;

        int left = Math.Clamp(Math.Min(x1, x2), 0, Math.Max(0, vBounds.Width - 1));
        int top = Math.Clamp(Math.Min(y1, y2), 0, Math.Max(0, vBounds.Height - 1));
        int right = Math.Clamp(Math.Max(x1, x2), left, vBounds.Width);
        int bottom = Math.Clamp(Math.Max(y1, y2), top, vBounds.Height);

        return new System.Drawing.Rectangle(left, top, Math.Max(0, right - left), Math.Max(0, bottom - top));
    }

    private Rect MapLocalPhysicalToScreenDip(System.Drawing.Rectangle localPhysical)
    {
        var vBounds = _captured.PhysicalVirtualBounds;
        double physLeft = vBounds.X + localPhysical.X;
        double physTop = vBounds.Y + localPhysical.Y;
        double physRight = physLeft + localPhysical.Width;
        double physBottom = physTop + localPhysical.Height;

        PresentationSource? source = PresentationSource.FromVisual(this);
        if (source?.CompositionTarget != null)
        {
            Matrix m = source.CompositionTarget.TransformFromDevice;
            Point tl = m.Transform(new Point(physLeft, physTop));
            Point br = m.Transform(new Point(physRight, physBottom));
            return new Rect(tl, br);
        }

        return new Rect(physLeft, physTop, localPhysical.Width, localPhysical.Height);
    }

    private void CancelAndClose()
    {
        if (_completedOrCancelled) return;
        _completedOrCancelled = true;
        if (_isDragging)
        {
            _isDragging = false;
            OverlayCanvas.ReleaseMouseCapture();
        }
        Close();
        SnipCancelled?.Invoke();
    }

    protected override void OnClosed(EventArgs e)
    {
        if (_isDragging)
        {
            _isDragging = false;
            OverlayCanvas.ReleaseMouseCapture();
        }
        _captured.Dispose();
        base.OnClosed(e);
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
}
