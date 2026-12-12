// D:\Codex Project\QuickLensTranslate\Translate\TranslateHost.cs
// C# / .NET 8 WPF / Hidden off-screen WebView2 host extracting full-res Google-inpainted translated PNGs

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Microsoft.Web.WebView2.Core;

namespace QuickLensTranslate;

public sealed class TranslateHost : ITranslateHost
{
    private const uint MONITOR_DEFAULTTONEAREST = 2;
    private const int MDT_EFFECTIVE_DPI = 0;

    private static readonly byte[] PngMagic = { 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A };

    private readonly IReadOnlyList<LanguageOption> _supportedLanguages;
    private readonly Dispatcher _dispatcher;
    private readonly SemaphoreSlim _opLock = new(1, 1);
    private readonly object _stateLock = new();
    private readonly ConcurrentDictionary<string, TaskCompletionSource<ExtractedImagePayload>> _pendingImageExtracts = new();

    private TranslatePopupWindow? _window;
    private CoreWebView2Environment? _environment;
    private Task? _initTask;
    private TaskCompletionSource<bool>? _navigationTcs;
    private TaskCompletionSource<TranslationResultInfo> _resultTcs = CreateResultTcs();
    private CancellationTokenSource? _activeCts;

    private string _currentLanguage = "vi";
    private SnipRequest? _lastRequest;
    private bool _disposed;
    private string? _lastNavigationError;
    private volatile bool _suppressDownloads;

    public bool IsWebViewWindowVisible
    {
        get
        {
            TranslatePopupWindow? win = _window;
            if (win == null) return false;
            if (_dispatcher.CheckAccess())
            {
                return win.IsSurfacedForUser && win.IsVisible;
            }
            return win.IsSurfacedForUser;
        }
    }

    public event Action? ResnipRequested
    {
        add { }
        remove { }
    }

    public event Action<string>? LanguageChanged
    {
        add { }
        remove { }
    }

    public event Action<TranslationResultInfo>? TranslationCompleted;
    public event Action<string>? StatusChanged;
    public event Action? InteractiveGateRequired;

    public TranslateHost(IReadOnlyList<LanguageOption> supportedLanguages)
    {
        _supportedLanguages = supportedLanguages ?? throw new ArgumentNullException(nameof(supportedLanguages));
        _dispatcher = System.Windows.Application.Current?.Dispatcher ?? Dispatcher.CurrentDispatcher;
        if (_supportedLanguages.Count > 0)
        {
            _currentLanguage = _supportedLanguages[0].Code;
        }
    }

    public void Prewarm(string targetLanguage)
    {
        if (_disposed) return;

        string lang = NormalizeLanguage(targetLanguage);
        _currentLanguage = lang;

        _ = RunOnUiAsync(async () =>
        {
            try
            {
                await EnsureInitializedAsync(lang, navigateOnInit: true, CancellationToken.None);
            }
            catch
            {
                // Prewarm failures are retried lazily when TranslateAsync runs
            }
        });
    }

    public void SetLanguage(string targetLanguage)
    {
        if (_disposed) return;

        string lang = NormalizeLanguage(targetLanguage);
        bool changed;
        SnipRequest? cachedRequest;

        lock (_stateLock)
        {
            if (_disposed) return;
            changed = !string.Equals(_currentLanguage, lang, StringComparison.OrdinalIgnoreCase);
            _currentLanguage = lang;
            cachedRequest = _lastRequest;
        }

        if (!changed) return;

        if (cachedRequest != null)
        {
            SnipRequest updated = cachedRequest with { TargetLanguage = lang };
            _ = TranslateAsync(updated);
            return;
        }

        _ = RunOnUiAsync(() =>
        {
            if (_disposed) return Task.CompletedTask;
            if (_window?.CoreWebView != null && !_window.IsSurfacedForUser)
            {
                try
                {
                    _window.CoreWebView.Navigate(GoogleTranslateScript.BuildTranslateUrl(lang));
                }
                catch
                {
                    // Ignore background pre-navigation errors
                }
            }
            return Task.CompletedTask;
        });
    }

    public Task TranslateAsync(SnipRequest request)
    {
        if (_disposed) return Task.CompletedTask;
        if (request == null) throw new ArgumentNullException(nameof(request));
        if (request.PngBytes == null || request.PngBytes.Length == 0)
        {
            throw new ArgumentException("PNG payload cannot be empty.", nameof(request));
        }

        string lang = NormalizeLanguage(request.TargetLanguage);
        SnipRequest normalized = request with { TargetLanguage = lang };

        CancellationTokenSource cts = new();
        TaskCompletionSource<TranslationResultInfo> resultTcs = CreateResultTcs();
        CancellationTokenSource? previousCts;

        lock (_stateLock)
        {
            if (_disposed)
            {
                cts.Dispose();
                return Task.CompletedTask;
            }

            previousCts = _activeCts;
            _activeCts = cts;
            _lastRequest = normalized;
            _currentLanguage = lang;
            _resultTcs = resultTcs;
        }

        SafeCancel(previousCts);
        return ExecuteTranslationFlowAsync(normalized, forceReload: false, resultTcs, cts);
    }

    public async Task<TranslationResultInfo> WaitForTranslationReadyAsync(TimeSpan timeout)
    {
        Task<TranslationResultInfo> task;
        lock (_stateLock)
        {
            task = _resultTcs.Task;
        }

        if (task.IsCompleted)
        {
            return await task;
        }

        using CancellationTokenSource timeoutCts = new(timeout);
        Task delayTask = Task.Delay(Timeout.Infinite, timeoutCts.Token);
        Task completed = await Task.WhenAny(task, delayTask);
        if (completed == task)
        {
            return await task;
        }

        string? pageUrl = null;
        try
        {
            pageUrl = await RunOnUiAsync(() => Task.FromResult(_window?.CoreWebView?.Source));
        }
        catch
        {
            // Ignore
        }

        return new TranslationResultInfo(
            Success: false,
            Status: "Timeout",
            TargetLanguage: _currentLanguage,
            TranslatedPngBytes: null,
            ExtractedText: null,
            PageUrl: pageUrl,
            Error: $"Timed out after {timeout.TotalSeconds:F1}s waiting for translation result.");
    }

    public void Dispose()
    {
        CancellationTokenSource? activeCts;
        lock (_stateLock)
        {
            if (_disposed) return;
            _disposed = true;
            activeCts = _activeCts;
            _activeCts = null;
            _resultTcs.TrySetResult(new TranslationResultInfo(
                Success: false,
                Status: "Disposed",
                TargetLanguage: _currentLanguage,
                TranslatedPngBytes: null,
                ExtractedText: null,
                PageUrl: null,
                Error: "TranslateHost disposed."));
        }

        SafeCancel(activeCts);

        foreach (var kv in _pendingImageExtracts)
        {
            kv.Value.TrySetCanceled();
        }
        _pendingImageExtracts.Clear();

        try
        {
            if (_dispatcher.CheckAccess())
            {
                DisposeWindowOnUi();
            }
            else if (!_dispatcher.HasShutdownStarted && !_dispatcher.HasShutdownFinished)
            {
                _dispatcher.Invoke(DisposeWindowOnUi, DispatcherPriority.Send);
            }
        }
        catch
        {
            // Ignore dispatcher shutdown races
        }

        _opLock.Dispose();
    }

    private void DisposeWindowOnUi()
    {
        if (_window == null) return;

        TranslatePopupWindow win = _window;
        _window = null;

        win.ReloadClicked -= OnWindowReloadClicked;
        win.RetryClicked -= OnWindowRetryClicked;
        win.InteractiveGateClosed -= OnInteractiveGateClosed;

        CoreWebView2? core = win.CoreWebView;
        if (core != null)
        {
            core.NavigationCompleted -= CoreWebView2_NavigationCompleted;
            core.DOMContentLoaded -= CoreWebView2_DOMContentLoaded;
            core.NewWindowRequested -= CoreWebView2_NewWindowRequested;
            core.WebMessageReceived -= CoreWebView2_WebMessageReceived;
            core.DownloadStarting -= CoreWebView2_DownloadStarting;
        }

        win.AllowCloseAndDispose();
    }

    private async Task ExecuteTranslationFlowAsync(
        SnipRequest request,
        bool forceReload,
        TaskCompletionSource<TranslationResultInfo> resultTcs,
        CancellationTokenSource requestCts)
    {
        CancellationToken ct = requestCts.Token;
        bool lockAcquired = false;
        try
        {
            await _opLock.WaitAsync(ct).ConfigureAwait(false);
            lockAcquired = true;

            await RunOnUiAsync(async () =>
            {
                ct.ThrowIfCancellationRequested();

                TranslatePopupWindow win = EnsureWindowCreatedOnUi();
                win.EnsureHiddenHostAlive();
                win.ClearError();
                ReportStatusOnUi(win, UiText.T("Đang tải Google Dịch...", "Loading Google Translate..."), isBusy: true);

                await EnsureInitializedAsync(request.TargetLanguage, navigateOnInit: false, ct);
                ct.ThrowIfCancellationRequested();

                CoreWebView2 core = win.CoreWebView
                    ?? throw new InvalidOperationException("WebView2 Core failed to initialize.");

                string targetUrl = GoogleTranslateScript.BuildTranslateUrl(request.TargetLanguage);
                bool needNavigate = forceReload || !GoogleTranslateScript.IsMatchingTranslateImagesUrl(core.Source, request.TargetLanguage);

                if (!needNavigate)
                {
                    PageProbeState? probe = await ProbePageAsync(core);
                    if (probe == null)
                    {
                        needNavigate = true;
                    }
                    else if (probe.IsConsentOrCaptcha)
                    {
                        HandleConsentOrCaptchaOnUi(win, core, request, resultTcs);
                        return;
                    }
                    else if (probe.HasBlobOrDataImage || probe.HasClearImage || probe.HasCopyOrDownload || !probe.HasImageInput)
                    {
                        bool cleared = await TryClearExistingImageAsync(core, ct);
                        if (!cleared)
                        {
                            needNavigate = true;
                        }
                    }
                }

                if (needNavigate)
                {
                    ReportStatusOnUi(win, UiText.T("Đang mở Google Dịch...", "Opening Google Translate..."), isBusy: true);
                    bool navOk = await NavigateAndWaitAsync(core, targetUrl, forceReload, ct);
                    if (!navOk)
                    {
                        string errMsg = string.IsNullOrWhiteSpace(_lastNavigationError)
                            ? UiText.T("Không thể kết nối đến translate.google.com. Vui lòng kiểm tra mạng.", "Cannot connect to translate.google.com. Please check your internet connection.")
                            : UiText.T($"Không thể tải Google Dịch ({_lastNavigationError}).", $"Could not load Google Translate ({_lastNavigationError}).");
                        win.ShowError(errMsg);
                        ReportStatusOnUi(win, UiText.T("Lỗi kết nối", "Connection error"), isBusy: false, isWarning: true);
                        CompleteResultOnUi(resultTcs, new TranslationResultInfo(
                            Success: false,
                            Status: "NavigationError",
                            TargetLanguage: request.TargetLanguage,
                            TranslatedPngBytes: null,
                            ExtractedText: null,
                            PageUrl: core.Source,
                            Error: errMsg), ct);
                        return;
                    }
                }

                PageProbeState? readyProbe = await WaitForUploadReadyAsync(core, TimeSpan.FromSeconds(15), ct);
                ct.ThrowIfCancellationRequested();

                if (readyProbe?.IsConsentOrCaptcha == true)
                {
                    HandleConsentOrCaptchaOnUi(win, core, request, resultTcs);
                    return;
                }

                if (readyProbe == null || !readyProbe.HasImageInput)
                {
                    string err = UiText.T("Không tìm thấy khung tải ảnh trên Google Dịch. Thử lại sau.", "Could not find the image upload input on Google Translate. Please try again.");
                    ReportStatusOnUi(win, UiText.T("Cần thử lại", "Retry needed"), isBusy: false, isWarning: true);
                    CompleteResultOnUi(resultTcs, new TranslationResultInfo(
                        Success: false,
                        Status: "InputNotFound",
                        TargetLanguage: request.TargetLanguage,
                        TranslatedPngBytes: null,
                        ExtractedText: null,
                        PageUrl: core.Source,
                        Error: err), ct);
                    return;
                }

                await InjectTrimChromeCssAsync(core);
                await ResetUploadStateAsync(core, request.PngBytes.Length);

                ReportStatusOnUi(win, UiText.T("Đang dịch ảnh...", "Translating image..."), isBusy: true);
                UploadResult upload = await UploadPngAsync(core, request.PngBytes);
                if (!upload.Ok)
                {
                    string err = UiText.T($"Không thể gửi ảnh lên Google Dịch: {upload.Reason ?? "unknown"}", $"Could not upload image to Google Translate: {upload.Reason ?? "unknown"}");
                    ReportStatusOnUi(win, UiText.T("Lỗi tải ảnh", "Upload failed"), isBusy: false, isWarning: true);
                    CompleteResultOnUi(resultTcs, new TranslationResultInfo(
                        Success: false,
                        Status: "UploadFailed",
                        TargetLanguage: request.TargetLanguage,
                        TranslatedPngBytes: null,
                        ExtractedText: null,
                        PageUrl: core.Source,
                        Error: err), ct);
                    return;
                }

                TranslationResultInfo result = await WaitForTranslatedImageAndTextAsync(
                    win, core, request, TimeSpan.FromSeconds(30), ct);

                CompleteResultOnUi(resultTcs, result, ct);
            });
        }
        catch (OperationCanceledException)
        {
            resultTcs.TrySetResult(new TranslationResultInfo(
                Success: false,
                Status: "Cancelled",
                TargetLanguage: request.TargetLanguage,
                TranslatedPngBytes: null,
                ExtractedText: null,
                PageUrl: null,
                Error: "Translation cancelled by newer request."));
        }
        catch (ObjectDisposedException) when (ct.IsCancellationRequested || _disposed)
        {
            resultTcs.TrySetResult(new TranslationResultInfo(
                Success: false,
                Status: "Cancelled",
                TargetLanguage: request.TargetLanguage,
                TranslatedPngBytes: null,
                ExtractedText: null,
                PageUrl: null,
                Error: "Translation cancelled during shutdown."));
        }
        catch (Exception ex)
        {
            var errResult = new TranslationResultInfo(
                Success: false,
                Status: "Error",
                TargetLanguage: request.TargetLanguage,
                TranslatedPngBytes: null,
                ExtractedText: null,
                PageUrl: null,
                Error: ex.Message);

            if (!ct.IsCancellationRequested && !_disposed)
            {
                try
                {
                    await RunOnUiAsync(() =>
                    {
                        if (!ct.IsCancellationRequested && !_disposed)
                        {
                            _window?.ShowError(ex.Message);
                            CompleteResultOnUi(resultTcs, errResult, ct);
                        }
                        return Task.CompletedTask;
                    });
                }
                catch
                {
                    resultTcs.TrySetResult(errResult);
                }
            }
            else
            {
                resultTcs.TrySetResult(errResult);
            }
        }
        finally
        {
            if (lockAcquired)
            {
                try
                {
                    _opLock.Release();
                }
                catch (ObjectDisposedException)
                {
                    // Host disposed while unwinding
                }
            }

            lock (_stateLock)
            {
                if (ReferenceEquals(_activeCts, requestCts))
                {
                    _activeCts = null;
                }
            }

            requestCts.Dispose();
        }
    }

    private TranslatePopupWindow EnsureWindowCreatedOnUi()
    {
        if (_window != null) return _window;

        TranslatePopupWindow win = new(_supportedLanguages);
        win.ReloadClicked += OnWindowReloadClicked;
        win.RetryClicked += OnWindowRetryClicked;
        win.InteractiveGateClosed += OnInteractiveGateClosed;
        win.ParkHiddenOffscreen();
        _window = win;
        return win;
    }

    private Task EnsureInitializedAsync(string targetLanguage, bool navigateOnInit, CancellationToken ct)
    {
        if (_initTask != null && !_initTask.IsFaulted && !_initTask.IsCanceled)
        {
            return _initTask.WaitAsync(ct);
        }

        _initTask = InitializeWebViewOnUiAsync(targetLanguage, navigateOnInit);
        return _initTask.WaitAsync(ct);
    }

    private async Task InitializeWebViewOnUiAsync(string targetLanguage, bool navigateOnInit)
    {
        TranslatePopupWindow win = EnsureWindowCreatedOnUi();
        win.EnsureHiddenHostAlive();

        string userDataFolder = Path.Combine(AppConfig.DataDirectory, "WebView2");
        Directory.CreateDirectory(userDataFolder);

        _environment ??= await CoreWebView2Environment.CreateAsync(
            browserExecutableFolder: null,
            userDataFolder: userDataFolder);

        CoreWebView2 core = await win.EnsureCoreWebView2Async(_environment);
        core.Profile.PreferredColorScheme = CoreWebView2PreferredColorScheme.Dark;
        core.Settings.IsStatusBarEnabled = false;
        core.Settings.AreDefaultContextMenusEnabled = true;
        core.Settings.IsWebMessageEnabled = true;
        core.Settings.AreDevToolsEnabled = string.Equals(
            Environment.GetEnvironmentVariable("QLT_DEVTOOLS"),
            "1",
            StringComparison.Ordinal);

        await core.AddScriptToExecuteOnDocumentCreatedAsync(GoogleTranslateScript.BuildDocumentInitScript());

        core.NavigationCompleted += CoreWebView2_NavigationCompleted;
        core.DOMContentLoaded += CoreWebView2_DOMContentLoaded;
        core.NewWindowRequested += CoreWebView2_NewWindowRequested;
        core.WebMessageReceived += CoreWebView2_WebMessageReceived;
        core.DownloadStarting += CoreWebView2_DownloadStarting;

        if (navigateOnInit)
        {
            core.Navigate(GoogleTranslateScript.BuildTranslateUrl(targetLanguage));
        }
    }

    private void CoreWebView2_NavigationCompleted(object? sender, CoreWebView2NavigationCompletedEventArgs e)
    {
        _lastNavigationError = e.IsSuccess ? null : e.WebErrorStatus.ToString();
        _navigationTcs?.TrySetResult(e.IsSuccess);

        if (e.IsSuccess && sender is CoreWebView2 core)
        {
            _ = InjectTrimChromeCssAsync(core);
        }
    }

    private void CoreWebView2_DOMContentLoaded(object? sender, CoreWebView2DOMContentLoadedEventArgs e)
    {
        if (sender is CoreWebView2 core)
        {
            _ = InjectTrimChromeCssAsync(core);
        }
    }

    private void CoreWebView2_NewWindowRequested(object? sender, CoreWebView2NewWindowRequestedEventArgs e)
    {
        if (!string.IsNullOrWhiteSpace(e.Uri) &&
            Uri.TryCreate(e.Uri, UriKind.Absolute, out Uri? uri) &&
            (uri.Scheme == Uri.UriSchemeHttp || uri.Scheme == Uri.UriSchemeHttps))
        {
            e.Handled = true;
            if (IsWebViewWindowVisible)
            {
                try
                {
                    Process.Start(new ProcessStartInfo(uri.AbsoluteUri) { UseShellExecute = true });
                }
                catch
                {
                    // Ignore browser launch errors
                }
            }
        }
    }

    private void CoreWebView2_DownloadStarting(object? sender, CoreWebView2DownloadStartingEventArgs e)
    {
        // Never allow background image extraction or hidden WebView2 to write files to the user's Downloads folder
        if (_suppressDownloads || !IsWebViewWindowVisible)
        {
            e.Cancel = true;
            e.Handled = true;
        }
    }

    private void CoreWebView2_WebMessageReceived(object? sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        try
        {
            string json = e.WebMessageAsJson;
            if (string.IsNullOrWhiteSpace(json)) return;

            ExtractedImagePayload? payload = JsonSerializer.Deserialize<ExtractedImagePayload>(json, JsonOptions);
            if (payload == null ||
                !string.Equals(payload.Type, "qlt-image-result", StringComparison.Ordinal) ||
                string.IsNullOrWhiteSpace(payload.RequestId))
            {
                return;
            }

            if (_pendingImageExtracts.TryRemove(payload.RequestId, out var tcs))
            {
                tcs.TrySetResult(payload);
            }
        }
        catch
        {
            // Ignore unrelated or malformed messages
        }
    }

    private async Task<bool> NavigateAndWaitAsync(CoreWebView2 core, string targetUrl, bool forceReload, CancellationToken ct)
    {
        TaskCompletionSource<bool> navTcs = new(TaskCreationOptions.RunContinuationsAsynchronously);
        _navigationTcs = navTcs;
        _lastNavigationError = null;

        if (forceReload && string.Equals(core.Source, targetUrl, StringComparison.OrdinalIgnoreCase))
        {
            core.Reload();
        }
        else
        {
            core.Navigate(targetUrl);
        }

        using CancellationTokenSource timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeoutCts.CancelAfter(TimeSpan.FromSeconds(18));

        try
        {
            return await navTcs.Task.WaitAsync(timeoutCts.Token);
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            _lastNavigationError = "NavigationTimeout";
            return false;
        }
        finally
        {
            if (ReferenceEquals(_navigationTcs, navTcs))
            {
                _navigationTcs = null;
            }
        }
    }

    private async Task<bool> TryClearExistingImageAsync(CoreWebView2 core, CancellationToken ct)
    {
        try
        {
            string raw = await core.ExecuteScriptAsync(GoogleTranslateScript.BuildClearExistingImageScript());
            bool clicked = string.Equals(raw.Trim(), "true", StringComparison.OrdinalIgnoreCase);
            if (!clicked) return false;

            Stopwatch sw = Stopwatch.StartNew();
            while (sw.Elapsed < TimeSpan.FromMilliseconds(1600))
            {
                ct.ThrowIfCancellationRequested();
                await Task.Delay(120, ct);
                PageProbeState? probe = await ProbePageAsync(core);
                if (probe != null && probe.HasImageInput && !probe.HasBlobOrDataImage && !probe.HasClearImage)
                {
                    return true;
                }
            }
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            // Fall through to full navigation
        }

        return false;
    }

    private async Task<PageProbeState?> WaitForUploadReadyAsync(CoreWebView2 core, TimeSpan timeout, CancellationToken ct)
    {
        Stopwatch sw = Stopwatch.StartNew();
        PageProbeState? last = null;

        while (sw.Elapsed < timeout)
        {
            ct.ThrowIfCancellationRequested();
            last = await ProbePageAsync(core);
            if (last != null && (last.IsConsentOrCaptcha || last.HasImageInput))
            {
                return last;
            }

            await Task.Delay(150, ct);
        }

        return last;
    }

    private async Task<TranslationResultInfo> WaitForTranslatedImageAndTextAsync(
        TranslatePopupWindow win,
        CoreWebView2 core,
        SnipRequest request,
        TimeSpan timeout,
        CancellationToken ct)
    {
        Stopwatch sw = Stopwatch.StartNew();
        int stableReadyHits = 0;
        int identicalRejectCount = 0;
        byte[]? lastIdenticalFallback = null;

        while (sw.Elapsed < timeout)
        {
            ct.ThrowIfCancellationRequested();
            await Task.Delay(200, ct);

            PageProbeState? probe = await ProbePageAsync(core);
            if (probe == null) continue;

            if (probe.IsConsentOrCaptcha)
            {
                SurfaceInteractiveGateOnUi(win, core, request);
                return new TranslationResultInfo(
                    Success: false,
                    Status: "ConsentOrCaptchaRequired",
                    TargetLanguage: request.TargetLanguage,
                    TranslatedPngBytes: null,
                    ExtractedText: null,
                    PageUrl: probe.Url,
                    Error: "Google consent or CAPTCHA verification is required. Please complete it directly in the surfaced window.");
            }

            bool hasRenderedVisual = probe.NonInputDynamicImageCount > 0 ||
                                     probe.NonInputBlobCount > 0 ||
                                     probe.HasBlobOrDataImage ||
                                     probe.CanvasCount > 0 ||
                                     probe.DynamicImageCount > 0;
            bool hasTranslationControls = probe.HasDownloadButton || probe.HasCopyOrDownload || probe.HasSwitch;
            bool finishedLoading = !probe.HasProgress;

            bool readyWithControls = hasRenderedVisual && hasTranslationControls && finishedLoading;
            bool readyNoTextFallback = hasRenderedVisual && probe.HasClearImage && finishedLoading && sw.Elapsed > TimeSpan.FromSeconds(5.5);

            if (!readyWithControls && !readyNoTextFallback)
            {
                stableReadyHits = 0;
                continue;
            }

            stableReadyHits++;
            if (stableReadyHits < 2 && !readyNoTextFallback)
            {
                continue;
            }

            ReportStatusOnUi(win, "Đang trích xuất ảnh đã dịch...", isBusy: true);
            ExtractedImageResult? extractedImg = await TryExtractTranslatedImageAsync(core, request.PngBytes, ct);

            if (extractedImg != null && extractedImg.PngBytes.Length > 0)
            {
                if (extractedImg.IsIdenticalToInput)
                {
                    lastIdenticalFallback = extractedImg.PngBytes;
                    identicalRejectCount++;

                    // Never immediately accept an exact copy of the input PNG — Google may still be swapping
                    // the original preview for the translated blob. Allow up to 4 retries (~2s) unless
                    // it came from the authoritative Download Translation button on a textless image.
                    bool allowNoTextReturn = readyNoTextFallback || (extractedImg.FromDownloadIntercept && identicalRejectCount >= 3);
                    if (!allowNoTextReturn && sw.Elapsed < timeout - TimeSpan.FromSeconds(3))
                    {
                        await Task.Delay(350, ct);
                        continue;
                    }
                }

                string? extractedText = await TryExtractTranslatedTextAsync(core, ct);

                // If user had surfaced the gate window earlier, park it back hidden now that translation succeeded
                if (win.IsSurfacedForUser)
                {
                    win.ParkHiddenOffscreen();
                }

                ReportStatusOnUi(win, "Đã dịch", isBusy: false);
                return new TranslationResultInfo(
                    Success: true,
                    Status: readyNoTextFallback ? "TranslatedImageOnly" : "Translated",
                    TargetLanguage: request.TargetLanguage,
                    TranslatedPngBytes: extractedImg.PngBytes,
                    ExtractedText: string.IsNullOrWhiteSpace(extractedText) ? null : extractedText,
                    PageUrl: probe.Url,
                    Error: probe.ErrorBanner);
            }

            if (readyNoTextFallback && lastIdenticalFallback != null)
            {
                string? extractedText = await TryExtractTranslatedTextAsync(core, ct);
                if (win.IsSurfacedForUser)
                {
                    win.ParkHiddenOffscreen();
                }

                ReportStatusOnUi(win, "Đã dịch", isBusy: false);
                return new TranslationResultInfo(
                    Success: true,
                    Status: "TranslatedImageOnly",
                    TargetLanguage: request.TargetLanguage,
                    TranslatedPngBytes: lastIdenticalFallback,
                    ExtractedText: string.IsNullOrWhiteSpace(extractedText) ? null : extractedText,
                    PageUrl: probe.Url,
                    Error: probe.ErrorBanner);
            }
        }

        ReportStatusOnUi(win, "Quá thời gian chờ", isBusy: false, isWarning: true);
        return new TranslationResultInfo(
            Success: false,
            Status: "TranslationTimeout",
            TargetLanguage: request.TargetLanguage,
            TranslatedPngBytes: null,
            ExtractedText: null,
            PageUrl: core.Source,
            Error: "Google Translate did not finish rendering the translated image within the timeout.");
    }

    private async Task<ExtractedImageResult?> TryExtractTranslatedImageAsync(
        CoreWebView2 core,
        byte[] inputPngBytes,
        CancellationToken ct)
    {
        string requestId = Guid.NewGuid().ToString("N");
        var tcs = new TaskCompletionSource<ExtractedImagePayload>(TaskCreationOptions.RunContinuationsAsynchronously);
        _pendingImageExtracts[requestId] = tcs;
        _suppressDownloads = true;

        try
        {
            await core.ExecuteScriptAsync(GoogleTranslateScript.BuildStartExtractTranslatedImageScript(requestId));

            using CancellationTokenSource timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
            timeoutCts.CancelAfter(TimeSpan.FromSeconds(5));

            ExtractedImagePayload payload = await tcs.Task.WaitAsync(timeoutCts.Token);
            if (!payload.Ok || string.IsNullOrWhiteSpace(payload.Base64))
            {
                return null;
            }

            (byte[]? normalizedPng, bool identicalFinal) = await Task.Run(() =>
            {
                byte[] rawBytes = Convert.FromBase64String(payload.Base64);
                if (rawBytes.Length < 64)
                {
                    return ((byte[]?)null, false);
                }

                bool identicalRaw = rawBytes.Length == inputPngBytes.Length &&
                                    rawBytes.AsSpan().SequenceEqual(inputPngBytes);

                byte[]? norm = NormalizeToPngBytes(rawBytes);
                if (norm == null || norm.Length < 64)
                {
                    return ((byte[]?)null, false);
                }

                bool identical = identicalRaw ||
                                 (norm.Length == inputPngBytes.Length &&
                                  norm.AsSpan().SequenceEqual(inputPngBytes));
                return (norm, identical);
            }, ct);

            if (normalizedPng == null || normalizedPng.Length < 64)
            {
                return null;
            }

            bool fromDownload = string.Equals(payload.Source, "download-intercept", StringComparison.OrdinalIgnoreCase) ||
                                string.Equals(payload.Source, "download-anchor", StringComparison.OrdinalIgnoreCase) ||
                                string.Equals(payload.Source, "download-blob", StringComparison.OrdinalIgnoreCase);

            return new ExtractedImageResult(normalizedPng, payload.Source ?? "unknown", identicalFinal, fromDownload);
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            return null;
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return null;
        }
        finally
        {
            _suppressDownloads = false;
            _pendingImageExtracts.TryRemove(requestId, out _);
        }
    }

    /// <summary>
    /// Ensures extracted image bytes always carry a valid PNG header (\x89PNG).
    /// Returns raw bytes untouched when already PNG; re-encodes losslessly via WPF BitmapDecoder
    /// if Google ever serves JPEG or WebP.
    /// </summary>
    private static byte[]? NormalizeToPngBytes(byte[] rawBytes)
    {
        if (HasPngMagic(rawBytes))
        {
            return rawBytes;
        }

        try
        {
            using var inMs = new MemoryStream(rawBytes, writable: false);
            BitmapDecoder decoder = BitmapDecoder.Create(
                inMs,
                BitmapCreateOptions.PreservePixelFormat,
                BitmapCacheOption.OnLoad);

            if (decoder.Frames.Count == 0)
            {
                return null;
            }

            var encoder = new PngBitmapEncoder();
            encoder.Frames.Add(BitmapFrame.Create(decoder.Frames[0]));

            using var outMs = new MemoryStream();
            encoder.Save(outMs);
            byte[] encoded = outMs.ToArray();
            return HasPngMagic(encoded) ? encoded : null;
        }
        catch
        {
            return null;
        }
    }

    private static bool HasPngMagic(byte[] data)
    {
        if (data.Length < PngMagic.Length) return false;
        for (int i = 0; i < PngMagic.Length; i++)
        {
            if (data[i] != PngMagic[i]) return false;
        }
        return true;
    }

    private void HandleConsentOrCaptchaOnUi(
        TranslatePopupWindow win,
        CoreWebView2 core,
        SnipRequest request,
        TaskCompletionSource<TranslationResultInfo> resultTcs)
    {
        SurfaceInteractiveGateOnUi(win, core, request);
        CompleteResultOnUi(resultTcs, new TranslationResultInfo(
            Success: false,
            Status: "ConsentOrCaptchaRequired",
            TargetLanguage: request.TargetLanguage,
            TranslatedPngBytes: null,
            ExtractedText: null,
            PageUrl: core.Source,
            Error: "Google consent or CAPTCHA verification is required. Complete it directly in the surfaced window."), CancellationToken.None);
    }

    private void SurfaceInteractiveGateOnUi(TranslatePopupWindow win, CoreWebView2 core, SnipRequest request)
    {
        _ = InjectTrimChromeCssAsync(core); // Automatically removes trim CSS on gate pages
        Rect workAreaDip = GetMonitorWorkAreaDip(win, request.SelectionDipBounds);
        win.SurfaceForInteractiveGate(workAreaDip);
        ReportStatusOnUi(win, "Cần xác minh trên Google", isBusy: false, isWarning: true);
        InteractiveGateRequired?.Invoke();
    }

    private void ReportStatusOnUi(TranslatePopupWindow win, string status, bool isBusy, bool isWarning = false)
    {
        win.SetStatus(status, isBusy, isWarning);
        StatusChanged?.Invoke(status);
    }

    private void CompleteResultOnUi(
        TaskCompletionSource<TranslationResultInfo> resultTcs,
        TranslationResultInfo result,
        CancellationToken ct)
    {
        bool set = resultTcs.TrySetResult(result);
        if (set && !ct.IsCancellationRequested && !_disposed)
        {
            TranslationCompleted?.Invoke(result);
        }
    }

    private static async Task InjectTrimChromeCssAsync(CoreWebView2 core)
    {
        try
        {
            await core.ExecuteScriptAsync(GoogleTranslateScript.BuildTrimChromeCssScript());
        }
        catch
        {
            // Ignore transient script injection errors during navigation
        }
    }

    private static async Task ResetUploadStateAsync(CoreWebView2 core, int inputByteLength)
    {
        try
        {
            await core.ExecuteScriptAsync(GoogleTranslateScript.BuildResetUploadStateScript(inputByteLength));
        }
        catch
        {
            // Ignore if page is mid-transition
        }
    }

    private static async Task<PageProbeState?> ProbePageAsync(CoreWebView2 core)
    {
        try
        {
            string raw = await core.ExecuteScriptAsync(GoogleTranslateScript.BuildPageProbeScript());
            if (string.IsNullOrWhiteSpace(raw) || raw == "null") return null;
            return JsonSerializer.Deserialize<PageProbeState>(raw, JsonOptions);
        }
        catch
        {
            return null;
        }
    }

    private static async Task<UploadResult> UploadPngAsync(CoreWebView2 core, byte[] pngBytes)
    {
        try
        {
            string b64 = await Task.Run(() => Convert.ToBase64String(pngBytes));
            string raw = await core.ExecuteScriptAsync(GoogleTranslateScript.BuildUploadImageScript(b64));
            if (string.IsNullOrWhiteSpace(raw) || raw == "null")
            {
                return new UploadResult { Ok = false, Reason = "Empty script result" };
            }

            return JsonSerializer.Deserialize<UploadResult>(raw, JsonOptions)
                ?? new UploadResult { Ok = false, Reason = "Failed to parse upload result" };
        }
        catch (Exception ex)
        {
            return new UploadResult { Ok = false, Reason = ex.Message };
        }
    }

    private static async Task<string?> TryExtractTranslatedTextAsync(CoreWebView2 core, CancellationToken ct)
    {
        try
        {
            string started = await core.ExecuteScriptAsync(GoogleTranslateScript.BuildStartExtractTranslatedTextScript());
            if (!string.Equals(started.Trim(), "true", StringComparison.OrdinalIgnoreCase))
            {
                return null;
            }

            await Task.Delay(180, ct);
            string raw = await core.ExecuteScriptAsync(GoogleTranslateScript.BuildReadExtractedTextScript());
            if (string.IsNullOrWhiteSpace(raw) || raw == "null") return null;
            return JsonSerializer.Deserialize<string>(raw);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return null;
        }
    }

    private static Rect GetMonitorWorkAreaDip(Window window, Rect selectionDipBounds)
    {
        try
        {
            DpiScale windowDpi = VisualTreeHelper.GetDpi(window);
            double scaleX = windowDpi.DpiScaleX > 0 ? windowDpi.DpiScaleX : 1.0;
            double scaleY = windowDpi.DpiScaleY > 0 ? windowDpi.DpiScaleY : 1.0;

            int queryX;
            int queryY;
            if (selectionDipBounds.Width > 1 && selectionDipBounds.Height > 1)
            {
                queryX = (int)Math.Round((selectionDipBounds.Left + selectionDipBounds.Width / 2.0) * scaleX);
                queryY = (int)Math.Round((selectionDipBounds.Top + selectionDipBounds.Height / 2.0) * scaleY);
            }
            else
            {
                queryX = 0;
                queryY = 0;
            }

            IntPtr hMonitor = MonitorFromPoint(new POINT { X = queryX, Y = queryY }, MONITOR_DEFAULTTONEAREST);
            if (hMonitor != IntPtr.Zero)
            {
                MONITORINFO info = new() { cbSize = Marshal.SizeOf<MONITORINFO>() };
                if (GetMonitorInfo(hMonitor, ref info))
                {
                    if (GetDpiForMonitor(hMonitor, MDT_EFFECTIVE_DPI, out uint dpiX, out uint dpiY) == 0 && dpiX > 0 && dpiY > 0)
                    {
                        scaleX = dpiX / 96.0;
                        scaleY = dpiY / 96.0;
                    }

                    return new Rect(
                        info.rcWork.Left / scaleX,
                        info.rcWork.Top / scaleY,
                        (info.rcWork.Right - info.rcWork.Left) / scaleX,
                        (info.rcWork.Bottom - info.rcWork.Top) / scaleY);
                }
            }
        }
        catch
        {
            // Fall through to SystemParameters.WorkArea
        }

        return SystemParameters.WorkArea;
    }

    private void OnWindowReloadClicked()
    {
        if (_disposed) return;

        SnipRequest? last;
        string lang;
        lock (_stateLock)
        {
            last = _lastRequest;
            lang = _currentLanguage;
        }

        if (last != null)
        {
            CancellationTokenSource cts = new();
            TaskCompletionSource<TranslationResultInfo> resultTcs = CreateResultTcs();
            SnipRequest updated = last with { TargetLanguage = lang };
            CancellationTokenSource? previousCts;

            lock (_stateLock)
            {
                if (_disposed)
                {
                    cts.Dispose();
                    return;
                }

                previousCts = _activeCts;
                _activeCts = cts;
                _resultTcs = resultTcs;
            }

            SafeCancel(previousCts);
            _ = ExecuteTranslationFlowAsync(updated, forceReload: true, resultTcs, cts);
        }
        else if (_window?.CoreWebView != null)
        {
            _window.ClearError();
            _window.CoreWebView.Navigate(GoogleTranslateScript.BuildTranslateUrl(lang));
        }
    }

    private void OnWindowRetryClicked()
    {
        if (_disposed) return;
        if (_window != null && _window.IsSurfacedForUser)
        {
            _window.ParkHiddenOffscreen();
        }
        OnWindowReloadClicked();
    }

    private void OnInteractiveGateClosed()
    {
        // Window is already parked hidden off-screen; keep prewarmed WebView2 ready.
    }

    private string NormalizeLanguage(string? code)
    {
        if (!string.IsNullOrWhiteSpace(code))
        {
            LanguageOption? match = _supportedLanguages.FirstOrDefault(
                l => string.Equals(l.Code, code.Trim(), StringComparison.OrdinalIgnoreCase));
            if (match != null) return match.Code;
            return code.Trim();
        }

        return _supportedLanguages.Count > 0 ? _supportedLanguages[0].Code : "vi";
    }

    private Task RunOnUiAsync(Func<Task> action)
    {
        if (_dispatcher.CheckAccess())
        {
            return action();
        }

        return _dispatcher.InvokeAsync(action).Task.Unwrap();
    }

    private Task<T> RunOnUiAsync<T>(Func<Task<T>> action)
    {
        if (_dispatcher.CheckAccess())
        {
            return action();
        }

        return _dispatcher.InvokeAsync(action).Task.Unwrap();
    }

    private static void SafeCancel(CancellationTokenSource? cts)
    {
        if (cts == null) return;
        try
        {
            cts.Cancel();
        }
        catch (ObjectDisposedException)
        {
            // Already unwound and disposed by its owning flow
        }
    }

    private static TaskCompletionSource<TranslationResultInfo> CreateResultTcs() =>
        new(TaskCreationOptions.RunContinuationsAsynchronously);

    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        PropertyNameCaseInsensitive = true,
    };

    private sealed record ExtractedImageResult(
        byte[] PngBytes,
        string Source,
        bool IsIdenticalToInput,
        bool FromDownloadIntercept);

    private sealed class ExtractedImagePayload
    {
        public string? Type { get; set; }
        public string? RequestId { get; set; }
        public bool Ok { get; set; }
        public string? Source { get; set; }
        public string? MimeType { get; set; }
        public int ByteLength { get; set; }
        public string? Base64 { get; set; }
        public string? Reason { get; set; }
        public string? Debug { get; set; }
    }

    private sealed class PageProbeState
    {
        public string? Url { get; set; }
        public string? Hostname { get; set; }
        public bool IsConsentOrCaptcha { get; set; }
        public bool HasImageInput { get; set; }
        public bool ImageInputVisible { get; set; }
        public bool HasBlobOrDataImage { get; set; }
        public int DynamicImageCount { get; set; }
        public int NonInputDynamicImageCount { get; set; }
        public int NonInputBlobCount { get; set; }
        public int CanvasCount { get; set; }
        public bool HasSwitch { get; set; }
        public bool HasDownloadButton { get; set; }
        public bool HasCopyOrDownload { get; set; }
        public bool HasClearImage { get; set; }
        public bool HasProgress { get; set; }
        public string? ErrorBanner { get; set; }
    }

    private sealed class UploadResult
    {
        public bool Ok { get; set; }
        public string? Method { get; set; }
        public int FileCount { get; set; }
        public string? Reason { get; set; }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct POINT
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct RECT
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MONITORINFO
    {
        public int cbSize;
        public RECT rcMonitor;
        public RECT rcWork;
        public uint dwFlags;
    }

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromPoint(POINT pt, uint dwFlags);

    [DllImport("user32.dll", CharSet = CharSet.Auto)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetMonitorInfo(IntPtr hMonitor, ref MONITORINFO lpmi);

    [DllImport("shcore.dll")]
    private static extern int GetDpiForMonitor(IntPtr hMonitor, int dpiType, out uint dpiX, out uint dpiY);
}
