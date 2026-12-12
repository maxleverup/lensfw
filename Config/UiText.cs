// D:\Codex Project\QuickLensTranslate\Config\UiText.cs
// C# / .NET 8 WPF / App UI language helper (vi / en)

using System;

namespace QuickLensTranslate;

internal static class UiText
{
    public static string Language { get; set; } = "vi";

    public static bool IsEnglish =>
        string.Equals(Language, "en", StringComparison.OrdinalIgnoreCase);

    public static string T(string vi, string en) => IsEnglish ? en : vi;
}
