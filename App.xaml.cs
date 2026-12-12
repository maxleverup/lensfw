// D:\Codex Project\QuickLensTranslate\App.xaml.cs
// C# / .NET 8 WPF / Tray icon, hotkey, named-pipe listener, snip & WebView2 orchestration

using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Input;
using System.Windows.Threading;
using Forms = System.Windows.Forms;

namespace QuickLensTranslate;

public partial class App : Application
{
    private readonly LaunchOptions _options;
    private readonly SingleInstancePipe? _pipe;

    private AppConfig _config = null!;
    private ITranslateHost? _translateHost;
    private GlobalHotkey? _hotkey;
    private Forms.NotifyIcon? _trayIcon;
    private Forms.ContextMenuStrip? _trayMenu;
    private Font? _boldMenuFont;
    private Icon? _appIconHandle;
    private readonly Dictionary<string, Forms.ToolStripMenuItem> _langMenuItems = new(StringComparer.OrdinalIgnoreCase);
    private Forms.ToolStripMenuItem? _snipMenuItem;
    private Forms.ToolStripMenuItem? _langRootMenuItem;
    private Forms.ToolStripMenuItem? _uiLangRootMenuItem;
    private Forms.ToolStripMenuItem? _uiLangEnItem;
    private Forms.ToolStripMenuItem? _uiLangViItem;
    private readonly Dictionary<Key, Forms.ToolStripMenuItem> _hotkeyChoiceItems = new();
    private Forms.ToolStripMenuItem? _hotkeyMenuItem;
    private Forms.ToolStripMenuItem? _hotkeyDisableItem;
    private Forms.ToolStripMenuItem? _startupMenuItem;
    private Forms.ToolStripMenuItem? _exitMenuItem;

    private SnipOverlayWindow? _activeSnip;
    private InPlaceOverlayWindow? _activeOverlay;
    private SnipRequest? _activeSnipRequest;
    private bool _pendingSnipAfterOverlayClose;
    private bool _exiting;

    public int TestExitCode { get; private set; }

    public App(LaunchOptions options, SingleInstancePipe? pipe)
    {
        _options = options;
        _pipe = pipe;
    }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);

        _config = AppConfig.Load();
        _translateHost = new TranslateHost(AppConfig.SupportedLanguages);
        _translateHost.ResnipRequested += OnResnipRequested;
        _translateHost.LanguageChanged += OnLanguageChangedFromUi;
        _translateHost.TranslationCompleted += OnTranslationCompleted;
        _translateHost.StatusChanged += OnStatusChanged;
        _translateHost.InteractiveGateRequired += OnInteractiveGateRequired;

        if (!string.IsNullOrWhiteSpace(_options.TestImagePath))
        {
            _ = RunAutomatedTestModeAsync();
            return;
        }

        InitializeTrayIcon();
        InitializeHotkey();

        _pipe?.StartListening(() =>
        {
            Dispatcher.BeginInvoke(new Action(BeginSnip));
        });

        // Defer hidden WebView2 prewarm slightly so tray UI and startup dialog open immediately
        _ = Task.Delay(400).ContinueWith(_ =>
        {
            if (_exiting) return;
            Dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(() =>
            {
                if (!_exiting) _translateHost?.Prewarm(_config.TargetLanguage);
            }));
        });

        if (!_options.StartInBackground)
        {
            Dispatcher.BeginInvoke(new Action(ShowStartupTrayMessageBox));
        }
    }

    private async Task RunAutomatedTestModeAsync()
    {
        TranslationResultInfo result;
        string targetLang = !string.IsNullOrWhiteSpace(_options.TestLanguage)
            ? _options.TestLanguage!
            : _config.TargetLanguage;

        try
        {
            if (string.IsNullOrWhiteSpace(_options.TestImagePath) || !File.Exists(_options.TestImagePath))
            {
                result = new TranslationResultInfo(false, "file_not_found", targetLang, null, null, null, $"Test image not found: {_options.TestImagePath}");
            }
            else
            {
                byte[] pngBytes = await File.ReadAllBytesAsync(_options.TestImagePath);
                if (!ScreenCapture.TryGetPngDimensions(pngBytes, out int inW, out int inH))
                {
                    inW = 640;
                    inH = 320;
                }

                var req = new SnipRequest(
                    pngBytes,
                    new PhysicalRect(120, 120, inW, inH),
                    new Rect(120, 120, inW, inH),
                    targetLang);
                await _translateHost!.TranslateAsync(req);
                result = await _translateHost.WaitForTranslationReadyAsync(TimeSpan.FromSeconds(Math.Clamp(_options.TestTimeoutSeconds, 5, 120)));
            }
        }
        catch (Exception ex)
        {
            result = new TranslationResultInfo(false, "exception", targetLang, null, null, null, ex.ToString());
        }

        bool webViewVisible = _translateHost?.IsWebViewWindowVisible ?? false;

        if (!string.IsNullOrWhiteSpace(_options.TestTranslatedPngPath) &&
            result.TranslatedPngBytes is { Length: > 0 })
        {
            try
            {
                string? pngDir = Path.GetDirectoryName(_options.TestTranslatedPngPath);
                if (!string.IsNullOrWhiteSpace(pngDir)) Directory.CreateDirectory(pngDir);
                await File.WriteAllBytesAsync(_options.TestTranslatedPngPath, result.TranslatedPngBytes);
            }
            catch
            {
                // Ignore output path errors in teardown
            }
        }

        ScreenCapture.TryGetPngDimensions(result.TranslatedPngBytes, out int translatedW, out int translatedH);

        var summary = new
        {
            result.Success,
            result.Status,
            result.TargetLanguage,
            TranslatedPngLength = result.TranslatedPngBytes?.Length ?? 0,
            TranslatedWidth = translatedW,
            TranslatedHeight = translatedH,
            WebViewVisible = webViewVisible,
            result.ExtractedText,
            result.PageUrl,
            result.Error,
        };

        string json = JsonSerializer.Serialize(summary, new JsonSerializerOptions { WriteIndented = true });
        if (!string.IsNullOrWhiteSpace(_options.TestOutputPath))
        {
            try
            {
                string? dir = Path.GetDirectoryName(_options.TestOutputPath);
                if (!string.IsNullOrWhiteSpace(dir)) Directory.CreateDirectory(dir);
                await File.WriteAllTextAsync(_options.TestOutputPath, json);
            }
            catch
            {
                // Ignore output path errors in teardown
            }
        }

        TestExitCode = result.Success ? 0 : 1;
        ExitApplication();
    }

    private void InitializeTrayIcon()
    {
        Forms.Application.EnableVisualStyles();
        _appIconHandle = LoadEmbeddedIcon();
        _trayMenu = new Forms.ContextMenuStrip
        {
            ShowImageMargin = false,
            ShowCheckMargin = true,
        };

        _boldMenuFont = new Font(_trayMenu.Font, System.Drawing.FontStyle.Bold);
        _snipMenuItem = new Forms.ToolStripMenuItem("Snip")
        {
            Font = _boldMenuFont,
        };
        _snipMenuItem.Click += (_, _) => Dispatcher.BeginInvoke(new Action(BeginSnip));
        _trayMenu.Items.Add(_snipMenuItem);

        _trayMenu.Items.Add(new Forms.ToolStripSeparator());

        _langRootMenuItem = new Forms.ToolStripMenuItem("Target Language");
        foreach (var lang in AppConfig.SupportedLanguages)
        {
            string code = lang.Code;
            var item = new Forms.ToolStripMenuItem(lang.Label)
            {
                Checked = string.Equals(code, _config.TargetLanguage, StringComparison.OrdinalIgnoreCase),
            };
            item.Click += (_, _) => Dispatcher.BeginInvoke(new Action(() => SetTargetLanguage(code, notifyHost: true)));
            _langMenuItems[code] = item;
            _langRootMenuItem.DropDownItems.Add(item);
        }
        _trayMenu.Items.Add(_langRootMenuItem);

        _uiLangRootMenuItem = new Forms.ToolStripMenuItem("App Language");
        _uiLangEnItem = new Forms.ToolStripMenuItem("English");
        _uiLangEnItem.Click += (_, _) => Dispatcher.BeginInvoke(new Action(() => SetUiLanguage("en")));
        _uiLangViItem = new Forms.ToolStripMenuItem("Tiếng Việt");
        _uiLangViItem.Click += (_, _) => Dispatcher.BeginInvoke(new Action(() => SetUiLanguage("vi")));
        _uiLangRootMenuItem.DropDownItems.Add(_uiLangEnItem);
        _uiLangRootMenuItem.DropDownItems.Add(_uiLangViItem);
        _trayMenu.Items.Add(_uiLangRootMenuItem);

        _hotkeyMenuItem = new Forms.ToolStripMenuItem("Global Hotkey");
        foreach (Key hotkey in AppConfig.SupportedHotkeyKeys)
        {
            Key capturedKey = hotkey;
            var choice = new Forms.ToolStripMenuItem(AppConfig.FormatHotkeyLabel(capturedKey));
            choice.Click += (_, _) => Dispatcher.BeginInvoke(new Action(() => SelectHotkey(capturedKey)));
            _hotkeyChoiceItems[capturedKey] = choice;
            _hotkeyMenuItem.DropDownItems.Add(choice);
        }
        _hotkeyMenuItem.DropDownItems.Add(new Forms.ToolStripSeparator());
        _hotkeyDisableItem = new Forms.ToolStripMenuItem("Disable Hotkey");
        _hotkeyDisableItem.Click += (_, _) => Dispatcher.BeginInvoke(new Action(DisableHotkey));
        _hotkeyMenuItem.DropDownItems.Add(_hotkeyDisableItem);
        _trayMenu.Items.Add(_hotkeyMenuItem);

        _startupMenuItem = new Forms.ToolStripMenuItem("Start with Windows")
        {
            Checked = _config.StartWithWindows,
            CheckOnClick = false,
        };
        _startupMenuItem.Click += (_, _) => Dispatcher.BeginInvoke(new Action(ToggleStartWithWindows));
        _trayMenu.Items.Add(_startupMenuItem);

        _trayMenu.Items.Add(new Forms.ToolStripSeparator());

        _exitMenuItem = new Forms.ToolStripMenuItem("Exit");
        _exitMenuItem.Click += (_, _) => Dispatcher.BeginInvoke(new Action(ExitApplication));
        _trayMenu.Items.Add(_exitMenuItem);

        _trayIcon = new Forms.NotifyIcon
        {
            Icon = _appIconHandle ?? SystemIcons.Application,
            Text = BuildTrayTooltip(),
            ContextMenuStrip = _trayMenu,
            Visible = true,
        };
        _trayIcon.MouseClick += (_, args) =>
        {
            if (args.Button == Forms.MouseButtons.Left)
            {
                Dispatcher.BeginInvoke(new Action(BeginSnip));
            }
        };
        RefreshAllTrayMenuText();
    }

    private string BuildTrayTooltip()
    {
        string actionHint = UiText.T("Click: Dịch vùng", "Click: Snip");
        string tip = _config.HotkeyEnabled
            ? $"QuickLensTranslate → {_config.TargetLanguage.ToUpperInvariant()} ({_config.CurrentHotkeyLabel})"
            : $"QuickLensTranslate → {_config.TargetLanguage.ToUpperInvariant()} ({actionHint})";
        return tip.Length > 63 ? tip[..63] : tip;
    }

    private static Icon? LoadEmbeddedIcon()
    {
        try
        {
            var info = GetResourceStream(new Uri("pack://application:,,,/Assets/app.ico"));
            if (info?.Stream != null)
            {
                using Stream stream = info.Stream;
                return new Icon(stream);
            }
        }
        catch
        {
            // Fallback to executable icon
        }

        try
        {
            string? exe = Environment.ProcessPath;
            if (!string.IsNullOrWhiteSpace(exe) && File.Exists(exe))
            {
                return Icon.ExtractAssociatedIcon(exe);
            }
        }
        catch
        {
        }
        return null;
    }

    private void InitializeHotkey()
    {
        _hotkey = new GlobalHotkey(() => Dispatcher.BeginInvoke(new Action(BeginSnip)));
        if (_config.HotkeyEnabled && !_hotkey.Register(_config.HotkeyModifiers, _config.HotkeyKey))
        {
            _trayIcon?.ShowBalloonTip(
                3000,
                AppConfig.AppName,
                UiText.T(
                    $"Không thể đăng ký {_config.CurrentHotkeyLabel} (đang bị ứng dụng khác sử dụng).",
                    $"Could not register {_config.CurrentHotkeyLabel} (already in use by another app)."),
                Forms.ToolTipIcon.Warning);
        }
        RefreshAllTrayMenuText();
    }

    private void SelectHotkey(Key key)
    {
        if (!AppConfig.IsSupportedHotkeyKey(key)) return;
        bool prevEnabled = _config.HotkeyEnabled;
        Key prevKey = AppConfig.IsSupportedHotkeyKey(_config.HotkeyKey) ? _config.HotkeyKey : Key.E;
        bool registered = _hotkey?.Register(ModifierKeys.Control | ModifierKeys.Shift, key) ?? false;
        if (!registered)
        {
            if (prevEnabled)
            {
                bool restored = _hotkey?.Register(ModifierKeys.Control | ModifierKeys.Shift, prevKey) ?? false;
                if (!restored)
                {
                    _config.HotkeyEnabled = false;
                    _config.Save();
                }
            }
            string hotLabel = AppConfig.FormatHotkeyLabel(key);
            _trayIcon?.ShowBalloonTip(
                3000,
                AppConfig.AppName,
                UiText.T(
                    $"Không thể đăng ký {hotLabel} (đang bị ứng dụng khác sử dụng).",
                    $"Could not register {hotLabel} (already in use by another app)."),
                Forms.ToolTipIcon.Warning);
            RefreshAllTrayMenuText();
            return;
        }
        _config.HotkeyModifiers = ModifierKeys.Control | ModifierKeys.Shift;
        _config.HotkeyKey = key;
        _config.HotkeyEnabled = true;
        _config.Save();
        RefreshAllTrayMenuText();
    }

    private void DisableHotkey()
    {
        _hotkey?.Unregister();
        _config.HotkeyEnabled = false;
        _config.Save();
        RefreshAllTrayMenuText();
    }

    private void SetUiLanguage(string lang)
    {
        if (!AppConfig.IsSupportedUiLanguage(lang)) return;
        string normalized = string.Equals(lang, "en", StringComparison.OrdinalIgnoreCase) ? "en" : "vi";
        _config.UiLanguage = normalized;
        UiText.Language = normalized;
        _config.Save();
        RefreshAllTrayMenuText();
        _activeOverlay?.ApplyUiLanguage();
    }

    private void RefreshAllTrayMenuText()
    {
        if (_snipMenuItem != null)
        {
            string baseLabel = UiText.T("Chụp && Dịch vùng màn hình", "Snip && Translate Screen");
            _snipMenuItem.Text = _config.HotkeyEnabled
                ? $"{baseLabel} ({_config.CurrentHotkeyLabel})"
                : baseLabel;
        }
        if (_langRootMenuItem != null)
        {
            _langRootMenuItem.Text = UiText.T("Ngôn ngữ đích", "Target Language");
        }
        if (_uiLangRootMenuItem != null)
        {
            _uiLangRootMenuItem.Text = UiText.T("Ngôn ngữ ứng dụng", "App Language");
        }
        if (_uiLangEnItem != null)
        {
            _uiLangEnItem.Checked = UiText.IsEnglish;
        }
        if (_uiLangViItem != null)
        {
            _uiLangViItem.Checked = !UiText.IsEnglish;
        }
        if (_hotkeyMenuItem != null)
        {
            string baseHot = UiText.T("Phím tắt toàn cục", "Global Hotkey");
            string offLabel = UiText.T("Đang tắt", "Off");
            _hotkeyMenuItem.Text = _config.HotkeyEnabled
                ? $"{baseHot} ({_config.CurrentHotkeyLabel})"
                : $"{baseHot} ({offLabel})";
        }
        foreach ((Key k, Forms.ToolStripMenuItem item) in _hotkeyChoiceItems)
        {
            item.Checked = _config.HotkeyEnabled && _config.HotkeyKey == k;
        }
        if (_hotkeyDisableItem != null)
        {
            _hotkeyDisableItem.Text = UiText.T("Tắt phím tắt toàn cục", "Disable Global Hotkey");
            _hotkeyDisableItem.Checked = !_config.HotkeyEnabled;
        }
        if (_startupMenuItem != null)
        {
            _startupMenuItem.Text = UiText.T("Khởi động cùng Windows", "Start with Windows");
        }
        if (_exitMenuItem != null)
        {
            _exitMenuItem.Text = UiText.T("Thoát", "Exit");
        }
        if (_trayIcon != null)
        {
            _trayIcon.Text = BuildTrayTooltip();
        }
    }

    private void ToggleStartWithWindows()
    {
        bool desired = !_config.StartWithWindows;
        _config.ApplyStartWithWindows(desired);
        if (_startupMenuItem != null)
        {
            _startupMenuItem.Checked = _config.StartWithWindows;
        }
    }

    private void OnResnipRequested()
    {
        Dispatcher.BeginInvoke(new Action(async () =>
        {
            // Allow popup hide animation / frame clear before capturing desktop
            await Task.Delay(75);
            BeginSnip();
        }));
    }

    private void OnLanguageChangedFromUi(string newLang)
    {
        Dispatcher.BeginInvoke(new Action(() => SetTargetLanguage(newLang, notifyHost: false)));
    }

    private void OnTranslationCompleted(TranslationResultInfo result)
    {
        Dispatcher.BeginInvoke(new Action(() =>
        {
            if (_exiting || _activeOverlay == null) return;

            // Ignore cancelled/superseded completions from an earlier request
            if (string.Equals(result.Status, "Cancelled", StringComparison.OrdinalIgnoreCase) ||
                string.Equals(result.Status, "Canceled", StringComparison.OrdinalIgnoreCase) ||
                string.Equals(result.Status, "Superseded", StringComparison.OrdinalIgnoreCase) ||
                string.Equals(result.Status, "Disposed", StringComparison.OrdinalIgnoreCase))
            {
                return;
            }

            if (_activeSnipRequest != null &&
                !string.IsNullOrWhiteSpace(result.TargetLanguage) &&
                !string.Equals(result.TargetLanguage, _activeSnipRequest.TargetLanguage, StringComparison.OrdinalIgnoreCase))
            {
                return;
            }

            _activeOverlay.ApplyTranslationResult(result);
        }));
    }

    private void OnStatusChanged(string status)
    {
        Dispatcher.BeginInvoke(new Action(() =>
        {
            if (_exiting) return;
            _activeOverlay?.UpdateStatus(status);
        }));
    }

    private void OnInteractiveGateRequired()
    {
        Dispatcher.BeginInvoke(new Action(() =>
        {
            if (_exiting) return;
            _activeOverlay?.SetInteractiveGateActive(true);
        }));
    }

    private void SetTargetLanguage(string code, bool notifyHost)
    {
        if (!AppConfig.IsSupportedLanguage(code)) return;
        _config.TargetLanguage = code;
        _config.Save();

        foreach (var kvp in _langMenuItems)
        {
            kvp.Value.Checked = string.Equals(kvp.Key, code, StringComparison.OrdinalIgnoreCase);
        }

        if (_trayIcon != null)
        {
            _trayIcon.Text = BuildTrayTooltip();
        }

        if (notifyHost)
        {
            if (_activeOverlay != null && _activeSnipRequest != null)
            {
                _activeOverlay.SetLanguageSilent(code);
                _activeOverlay.BeginTranslating(UiText.T("Đang dịch...", "Translating..."));
                _activeSnipRequest = _activeSnipRequest with { TargetLanguage = code };
                _ = DispatchTranslationAsync(_activeSnipRequest);
            }
            else
            {
                _translateHost?.SetLanguage(code);
            }
        }
    }

    private void ShowStartupTrayMessageBox()
    {
        if (_exiting) return;
        string hotkeyHint = _config.HotkeyEnabled
            ? UiText.T(
                $"Nhấn {_config.CurrentHotkeyLabel} hoặc bấm biểu tượng dưới khay hệ thống để chụp và dịch vùng màn hình.",
                $"Press {_config.CurrentHotkeyLabel} or click the system tray icon to snip and translate a screen region.")
            : UiText.T(
                "Bấm biểu tượng dưới khay hệ thống để chụp và dịch vùng màn hình.",
                "Click the system tray icon to snip and translate a screen region.");
        string msg = UiText.T(
            $"QuickLensTranslate đã bật trong khay hệ thống.\n\n{hotkeyHint}",
            $"QuickLensTranslate is now running in the system tray.\n\n{hotkeyHint}");

        // Show classic Win32 MessageBox on background thread so WPF UI & tray menu stay 100% responsive
        var t = new Thread(() =>
        {
            _ = MessageBoxW(IntPtr.Zero, msg, AppConfig.AppName, 0x00000040u | 0x00010000u);
        })
        {
            IsBackground = true,
        };
        t.Start();
    }

    private void CloseActiveOverlay()
    {
        if (_activeOverlay == null) return;
        var existing = _activeOverlay;
        _activeOverlay = null;
        existing.CloseCleanly();
    }

    private void BeginSnip()
    {
        if (_exiting) return;

        if (_activeSnip != null)
        {
            _activeSnip.Activate();
            return;
        }

        // Dismiss any active in-place overlay first and let DWM clear a frame before screen capture
        if (_activeOverlay != null)
        {
            CloseActiveOverlay();
            if (!_pendingSnipAfterOverlayClose)
            {
                _pendingSnipAfterOverlayClose = true;
                Dispatcher.BeginInvoke(new Action(async () =>
                {
                    await Task.Delay(55);
                    _pendingSnipAfterOverlayClose = false;
                    BeginSnip();
                }));
            }
            return;
        }

        CapturedScreen captured;
        try
        {
            captured = ScreenCapture.CaptureVirtualScreen();
        }
        catch (Exception ex)
        {
            MessageBox.Show(
                UiText.T($"Không thể chụp màn hình: {ex.Message}", $"Could not capture screen: {ex.Message}"),
                AppConfig.AppName,
                MessageBoxButton.OK,
                MessageBoxImage.Warning);
            return;
        }

        SnipOverlayWindow? snip = null;
        try
        {
            snip = new SnipOverlayWindow(captured, AppConfig.SupportedLanguages, _config.TargetLanguage);
            _activeSnip = snip;

            snip.LanguageChanged += code => SetTargetLanguage(code, notifyHost: true);
            snip.SnipCancelled += () => _activeSnip = null;
            snip.Closed += (_, _) =>
            {
                if (ReferenceEquals(_activeSnip, snip))
                {
                    _activeSnip = null;
                }
            };
            snip.SnipCaptured += capture =>
            {
                _activeSnip = null;
                ShowInPlaceOverlayAndTranslate(capture);
            };
            snip.SnipCompleted += req =>
            {
                _activeSnip = null;
                ShowInPlaceOverlayAndTranslate(req);
            };

            snip.Show();
        }
        catch (Exception ex)
        {
            if (ReferenceEquals(_activeSnip, snip))
            {
                _activeSnip = null;
            }
            try { snip?.Close(); } catch { }
            captured.Dispose();
            MessageBox.Show(
                UiText.T($"Không thể mở khung chọn vùng: {ex.Message}", $"Could not open region selector: {ex.Message}"),
                AppConfig.AppName,
                MessageBoxButton.OK,
                MessageBoxImage.Warning);
        }
    }

    private void ShowInPlaceOverlayAndTranslate(PendingSnipCapture capture)
    {
        if (_exiting)
        {
            capture.CroppedBitmap.Dispose();
            return;
        }

        CloseActiveOverlay();
        _activeSnipRequest = null;

        var overlay = new InPlaceOverlayWindow(
            capture.PreviewBitmap,
            capture.PhysicalBounds,
            capture.TargetLanguage,
            AppConfig.SupportedLanguages);
        _activeOverlay = overlay;

        WireOverlayEvents(overlay);
        overlay.Show();

        _ = EncodeAndDispatchCaptureAsync(capture, overlay);
    }

    private async Task EncodeAndDispatchCaptureAsync(PendingSnipCapture capture, InPlaceOverlayWindow overlay)
    {
        byte[] pngBytes = await Task.Run(() => ScreenCapture.EncodeBitmapToPngAndDispose(capture.CroppedBitmap));
        if (_exiting || !ReferenceEquals(_activeOverlay, overlay)) return;

        var request = new SnipRequest(
            pngBytes,
            capture.PhysicalBounds,
            capture.SelectionDipBounds,
            capture.TargetLanguage);
        _activeSnipRequest = request;
        await DispatchTranslationAsync(request);
    }

    private void ShowInPlaceOverlayAndTranslate(SnipRequest request)
    {
        if (_exiting) return;

        CloseActiveOverlay();
        _activeSnipRequest = request;

        var overlay = new InPlaceOverlayWindow(request, AppConfig.SupportedLanguages);
        _activeOverlay = overlay;

        WireOverlayEvents(overlay);
        overlay.Show();
        _ = DispatchTranslationAsync(request);
    }

    private void WireOverlayEvents(InPlaceOverlayWindow overlay)
    {
        overlay.LanguageChanged += newLang =>
        {
            SetTargetLanguage(newLang, notifyHost: false);
            if (_activeSnipRequest != null)
            {
                _activeSnipRequest = _activeSnipRequest with { TargetLanguage = newLang };
                _ = DispatchTranslationAsync(_activeSnipRequest);
            }
        };
        overlay.RetryRequested += () =>
        {
            if (_activeSnipRequest != null)
            {
                _ = DispatchTranslationAsync(_activeSnipRequest);
            }
        };
        overlay.Closed += (_, _) =>
        {
            if (ReferenceEquals(_activeOverlay, overlay))
            {
                _activeOverlay = null;
            }
        };
    }

    private async Task DispatchTranslationAsync(SnipRequest request)
    {
        try
        {
            if (_translateHost != null)
            {
                await _translateHost.TranslateAsync(request);
            }
        }
        catch (Exception ex)
        {
            if (_activeOverlay != null)
            {
                _activeOverlay.ApplyTranslationResult(new TranslationResultInfo(
                    Success: false,
                    Status: "Error",
                    TargetLanguage: request.TargetLanguage,
                    TranslatedPngBytes: null,
                    ExtractedText: null,
                    PageUrl: null,
                    Error: UiText.T($"Lỗi khởi chạy dịch ảnh: {ex.Message}", $"Failed to start image translation: {ex.Message}")));
            }
            else
            {
                MessageBox.Show(
                    UiText.T($"Lỗi khởi chạy dịch ảnh: {ex.Message}", $"Failed to start image translation: {ex.Message}"),
                    AppConfig.AppName,
                    MessageBoxButton.OK,
                    MessageBoxImage.Error);
            }
        }
    }

    private void ExitApplication()
    {
        if (_exiting) return;
        _exiting = true;
        Shutdown(TestExitCode);
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _exiting = true;

        try { _activeSnip?.Close(); } catch { }
        _activeSnip = null;

        CloseActiveOverlay();

        if (_translateHost != null)
        {
            _translateHost.ResnipRequested -= OnResnipRequested;
            _translateHost.LanguageChanged -= OnLanguageChangedFromUi;
            _translateHost.TranslationCompleted -= OnTranslationCompleted;
            _translateHost.StatusChanged -= OnStatusChanged;
            _translateHost.InteractiveGateRequired -= OnInteractiveGateRequired;
            try { _translateHost.Dispose(); } catch { }
            _translateHost = null;
        }

        try { _hotkey?.Dispose(); } catch { }
        _hotkey = null;

        if (_trayIcon != null)
        {
            _trayIcon.Visible = false;
            try { _trayIcon.Dispose(); } catch { }
            _trayIcon = null;
        }

        try { _trayMenu?.Dispose(); } catch { }
        _trayMenu = null;

        try { _boldMenuFont?.Dispose(); } catch { }
        _boldMenuFont = null;

        try { _appIconHandle?.Dispose(); } catch { }
        _appIconHandle = null;

        try { _pipe?.Dispose(); } catch { }

        base.OnExit(e);
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int MessageBoxW(IntPtr hWnd, string lpText, string lpCaption, uint uType);
}
