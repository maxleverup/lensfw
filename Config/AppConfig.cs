// D:\Codex Project\QuickLensTranslate\Config\AppConfig.cs
// C# / .NET 8 WPF / Persistent JSON config + HKCU Run startup registration

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Windows.Input;
using Microsoft.Win32;

namespace QuickLensTranslate;

public sealed class AppConfig
{
    public const string AppName = "QuickLensTranslate";
    private const string RunRegistryKey = @"Software\Microsoft\Windows\CurrentVersion\Run";

    public static readonly IReadOnlyList<LanguageOption> SupportedLanguages = new LanguageOption[]
    {
        new("vi", "Tiếng Việt (VI)"),
        new("en", "English (EN)"),
        new("ja", "日本語 (JA)"),
        new("zh-CN", "中文 简体 (ZH-CN)"),
        new("zh-TW", "中文 繁體 (ZH-TW)"),
        new("ko", "한국어 (KO)"),
        new("fr", "Français (FR)"),
        new("de", "Deutsch (DE)"),
        new("es", "Español (ES)"),
        new("ru", "Русский (RU)"),
        new("th", "ไทย (TH)"),
    };

    public static readonly IReadOnlyList<Key> SupportedHotkeyKeys = new Key[]
    {
        Key.Q,
        Key.W,
        Key.E,
        Key.R,
    };

    public string UiLanguage { get; set; } = "vi";
    public string TargetLanguage { get; set; } = "vi";
    public bool HotkeyEnabled { get; set; } = true;
    public ModifierKeys HotkeyModifiers { get; set; } = ModifierKeys.Control | ModifierKeys.Shift;
    public Key HotkeyKey { get; set; } = Key.Q;
    public bool StartWithWindows { get; set; } = false;

    public static string DataDirectory =>
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), AppName);

    public static string ConfigFilePath => Path.Combine(DataDirectory, "config.json");

    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        WriteIndented = true,
        PropertyNameCaseInsensitive = true,
    };

    public static AppConfig Load()
    {
        try
        {
            if (File.Exists(ConfigFilePath))
            {
                string json = File.ReadAllText(ConfigFilePath);
                var cfg = JsonSerializer.Deserialize<AppConfig>(json, JsonOptions);
                if (cfg != null)
                {
                    if (!IsSupportedLanguage(cfg.TargetLanguage))
                    {
                        cfg.TargetLanguage = "vi";
                    }
                    bool migrated = false;
                    string normalizedUi = string.Equals(cfg.UiLanguage, "en", StringComparison.OrdinalIgnoreCase) ? "en" : "vi";
                    if (!string.Equals(cfg.UiLanguage, normalizedUi, StringComparison.Ordinal))
                    {
                        cfg.UiLanguage = normalizedUi;
                        migrated = true;
                    }
                    UiText.Language = cfg.UiLanguage;
                    var desiredMods = ModifierKeys.Control | ModifierKeys.Shift;
                    if (cfg.HotkeyModifiers != desiredMods)
                    {
                        cfg.HotkeyModifiers = desiredMods;
                        migrated = true;
                    }
                    if (!IsSupportedHotkeyKey(cfg.HotkeyKey))
                    {
                        cfg.HotkeyKey = Key.Q;
                        migrated = true;
                    }
                    cfg.StartWithWindows = ReadStartupRegistryFlag();
                    if (migrated)
                    {
                        cfg.Save();
                    }
                    return cfg;
                }
            }
        }
        catch
        {
            // Fall through to defaults on corrupted config
        }

        var fallback = new AppConfig { StartWithWindows = ReadStartupRegistryFlag() };
        UiText.Language = fallback.UiLanguage;
        return fallback;
    }

    public void Save()
    {
        try
        {
            Directory.CreateDirectory(DataDirectory);
            string json = JsonSerializer.Serialize(this, JsonOptions);
            File.WriteAllText(ConfigFilePath, json);
        }
        catch
        {
            // Ignore transient IO failures during shutdown
        }
    }

    public static bool IsSupportedLanguage(string? code) =>
        !string.IsNullOrWhiteSpace(code) &&
        SupportedLanguages.Any(l => string.Equals(l.Code, code, StringComparison.OrdinalIgnoreCase));

    public static string GetLanguageLabel(string code) =>
        SupportedLanguages.FirstOrDefault(l => string.Equals(l.Code, code, StringComparison.OrdinalIgnoreCase))?.Label ?? code;

    public static bool IsSupportedHotkeyKey(Key key) => SupportedHotkeyKeys.Contains(key);

    public static string FormatHotkeyLabel(Key key) => $"Ctrl+Shift+{key}";

    [System.Text.Json.Serialization.JsonIgnore]
    public string CurrentHotkeyLabel => FormatHotkeyLabel(IsSupportedHotkeyKey(HotkeyKey) ? HotkeyKey : Key.Q);

    public static bool IsSupportedUiLanguage(string? code) =>
        string.Equals(code, "vi", StringComparison.OrdinalIgnoreCase) ||
        string.Equals(code, "en", StringComparison.OrdinalIgnoreCase);

    public static bool ReadStartupRegistryFlag()
    {
        try
        {
            using RegistryKey? key = Registry.CurrentUser.OpenSubKey(RunRegistryKey, writable: false);
            return key?.GetValue(AppName) is string val && !string.IsNullOrWhiteSpace(val);
        }
        catch
        {
            return false;
        }
    }

    public bool ApplyStartWithWindows(bool enabled)
    {
        try
        {
            using RegistryKey? key = Registry.CurrentUser.OpenSubKey(RunRegistryKey, writable: true)
                ?? Registry.CurrentUser.CreateSubKey(RunRegistryKey, writable: true);
            if (key == null) return false;

            if (enabled)
            {
                string? exePath = Environment.ProcessPath;
                if (string.IsNullOrWhiteSpace(exePath)) return false;
                key.SetValue(AppName, $"\"{exePath}\" --background", RegistryValueKind.String);
            }
            else
            {
                if (key.GetValue(AppName) != null)
                {
                    key.DeleteValue(AppName, throwOnMissingValue: false);
                }
            }

            StartWithWindows = enabled;
            Save();
            return true;
        }
        catch
        {
            return false;
        }
    }
}
