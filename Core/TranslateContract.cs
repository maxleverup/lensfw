// D:\Codex Project\QuickLensTranslate\Core\TranslateContract.cs
// C# / .NET 8 WPF / Shared contract between shell, in-place overlay & hidden WebView2 TranslateHost

using System;
using System.Threading.Tasks;

namespace QuickLensTranslate;

public sealed record LanguageOption(string Code, string Label);

public sealed record PhysicalRect(int X, int Y, int Width, int Height);

public sealed record SnipRequest(
    byte[] PngBytes,
    PhysicalRect PhysicalBounds,
    System.Windows.Rect SelectionDipBounds,
    string TargetLanguage);

public sealed record PendingSnipCapture(
    System.Drawing.Bitmap CroppedBitmap,
    System.Windows.Media.Imaging.BitmapSource PreviewBitmap,
    PhysicalRect PhysicalBounds,
    System.Windows.Rect SelectionDipBounds,
    string TargetLanguage);

public sealed record TranslationResultInfo(
    bool Success,
    string Status,
    string TargetLanguage,
    byte[]? TranslatedPngBytes,
    string? ExtractedText,
    string? PageUrl,
    string? Error);

public interface ITranslateHost : IDisposable
{
    void Prewarm(string targetLanguage);
    Task TranslateAsync(SnipRequest request);
    void SetLanguage(string targetLanguage);
    Task<TranslationResultInfo> WaitForTranslationReadyAsync(TimeSpan timeout);
    bool IsWebViewWindowVisible { get; }

    event Action? ResnipRequested;
    event Action<string>? LanguageChanged;
    event Action<TranslationResultInfo>? TranslationCompleted;
    event Action<string>? StatusChanged;
    event Action? InteractiveGateRequired;
}
