// D:\Codex Project\QuickLensTranslate\rust\src\config.rs
// Language: Rust | File: rust/src/config.rs | Runtime: Win32 Native | Target: lensFW

use crate::tiny_codec::{obj_bool, obj_i64, obj_str, parse_json_object, json_quote, JsonVal};
use std::fs;
use std::path::PathBuf;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_SET_VALUE, REG_SZ,
};

pub const MOD_CONTROL_VAL: u32 = 0x0002;
pub const MOD_SHIFT_VAL: u32 = 0x0004;
pub const DEFAULT_HOTKEY_MODIFIERS: u32 = MOD_CONTROL_VAL | MOD_SHIFT_VAL;

// Match WPF System.Windows.Input.Key integer values for config.json compatibility.
pub const WPF_KEY_E: u32 = 48;
pub const WPF_KEY_Q: u32 = 60;
pub const WPF_KEY_R: u32 = 61;
pub const WPF_KEY_W: u32 = 66;

pub const VK_E_VAL: u32 = 0x45;
pub const VK_Q_VAL: u32 = 0x51;
pub const VK_R_VAL: u32 = 0x52;
pub const VK_W_VAL: u32 = 0x57;

#[derive(Clone, Copy)]
pub struct LanguageOption {
    pub code: &'static str,
    pub label: &'static str,
}

pub const SUPPORTED_LANGUAGES: &[LanguageOption] = &[
    LanguageOption {
        code: "en",
        label: "English (EN)",
    },
    LanguageOption {
        code: "vi",
        label: "Tiếng Việt (VI)",
    },
    LanguageOption {
        code: "ja",
        label: "日本語 (JA)",
    },
    LanguageOption {
        code: "zh-CN",
        label: "中文 简体 (ZH-CN)",
    },
    LanguageOption {
        code: "zh-TW",
        label: "中文 繁體 (ZH-TW)",
    },
    LanguageOption {
        code: "ko",
        label: "한국어 (KO)",
    },
    LanguageOption {
        code: "fr",
        label: "Français (FR)",
    },
    LanguageOption {
        code: "de",
        label: "Deutsch (DE)",
    },
    LanguageOption {
        code: "es",
        label: "Español (ES)",
    },
    LanguageOption {
        code: "ru",
        label: "Русский (RU)",
    },
    LanguageOption {
        code: "th",
        label: "ไทย (TH)",
    },
];

pub const SUPPORTED_HOTKEYS: &[(u32, u32, &str)] = &[
    (WPF_KEY_Q, VK_Q_VAL, "Ctrl+Shift+Q"),
    (WPF_KEY_W, VK_W_VAL, "Ctrl+Shift+W"),
    (WPF_KEY_E, VK_E_VAL, "Ctrl+Shift+E"),
    (WPF_KEY_R, VK_R_VAL, "Ctrl+Shift+R"),
];

pub fn normalize_language_code(code: &str) -> String {
    let trimmed = code.trim();
    for item in SUPPORTED_LANGUAGES {
        if item.code.eq_ignore_ascii_case(trimmed) {
            return item.code.to_string();
        }
    }
    "en".to_string()
}

pub fn language_label(code: &str) -> &'static str {
    for item in SUPPORTED_LANGUAGES {
        if item.code.eq_ignore_ascii_case(code.trim()) {
            return item.label;
        }
    }
    "English (EN)"
}

pub fn normalize_ui_language(code: &str) -> String {
    if code.trim().eq_ignore_ascii_case("vi") {
        "vi".to_string()
    } else {
        "en".to_string()
    }
}

pub fn normalize_hotkey_key(wpf_key: u32) -> u32 {
    match wpf_key {
        WPF_KEY_Q | WPF_KEY_W | WPF_KEY_E | WPF_KEY_R => wpf_key,
        _ => WPF_KEY_E,
    }
}

pub fn wpf_key_to_vk(wpf_key: u32) -> u32 {
    match normalize_hotkey_key(wpf_key) {
        WPF_KEY_Q => VK_Q_VAL,
        WPF_KEY_W => VK_W_VAL,
        WPF_KEY_R => VK_R_VAL,
        _ => VK_E_VAL,
    }
}

pub fn hotkey_display_for_key(wpf_key: u32) -> &'static str {
    match normalize_hotkey_key(wpf_key) {
        WPF_KEY_Q => "Ctrl+Shift+Q",
        WPF_KEY_W => "Ctrl+Shift+W",
        WPF_KEY_R => "Ctrl+Shift+R",
        _ => "Ctrl+Shift+E",
    }
}

fn parse_hotkey_key_val(val: &JsonVal) -> u32 {
    match val {
        JsonVal::Num(n) => normalize_hotkey_key((*n).max(0) as u32),
        JsonVal::Str(s) => {
            let up = s.trim().to_ascii_uppercase();
            match up.as_str() {
                "Q" | "60" => WPF_KEY_Q,
                "W" | "66" => WPF_KEY_W,
                "R" | "61" => WPF_KEY_R,
                _ => WPF_KEY_E,
            }
        }
        _ => WPF_KEY_E,
    }
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub ui_language: String,
    pub target_language: String,
    pub hotkey_enabled: bool,
    pub hotkey_modifiers: u32,
    pub hotkey_key: u32,
    pub start_with_windows: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ui_language: "en".to_string(),
            target_language: "en".to_string(),
            hotkey_enabled: true,
            hotkey_modifiers: DEFAULT_HOTKEY_MODIFIERS,
            hotkey_key: WPF_KEY_E,
            start_with_windows: false,
        }
    }
}

impl AppConfig {
    pub fn app_data_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir());
        base.join("lensFW")
    }

    pub fn config_path() -> PathBuf {
        Self::app_data_dir().join("config.json")
    }

    pub fn webview_user_data_dir() -> PathBuf {
        Self::app_data_dir().join("WebView2")
    }

    pub fn normalize(&mut self) {
        self.ui_language = normalize_ui_language(&self.ui_language);
        self.target_language = normalize_language_code(&self.target_language);
        self.hotkey_modifiers = DEFAULT_HOTKEY_MODIFIERS;
        self.hotkey_key = normalize_hotkey_key(self.hotkey_key);
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            let trimmed = raw.trim_start_matches('\u{feff}');
            if let Some(pairs) = parse_json_object(trimmed) {
                let mut cfg = Self::default();
                if let Some(v) = obj_str(&pairs, "UiLanguage") {
                    cfg.ui_language = v.to_string();
                }
                if let Some(v) = obj_str(&pairs, "TargetLanguage") {
                    cfg.target_language = v.to_string();
                }
                if let Some(b) = obj_bool(&pairs, "HotkeyEnabled") {
                    cfg.hotkey_enabled = b;
                }
                if let Some(n) = obj_i64(&pairs, "HotkeyModifiers") {
                    cfg.hotkey_modifiers = n.max(0) as u32;
                }
                if let Some((_, hk_val)) = pairs.iter().find(|(k, _)| k == "HotkeyKey") {
                    cfg.hotkey_key = parse_hotkey_key_val(hk_val);
                }
                if let Some(b) = obj_bool(&pairs, "StartWithWindows") {
                    cfg.start_with_windows = b;
                }
                cfg.normalize();
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = Self::app_data_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("create config dir failed: {e}"))?;
        let mut copy = self.clone();
        copy.normalize();
        let json = format!(
            "{{\n  \"UiLanguage\": {},\n  \"TargetLanguage\": {},\n  \"HotkeyEnabled\": {},\n  \"HotkeyModifiers\": {},\n  \"HotkeyKey\": {},\n  \"StartWithWindows\": {}\n}}\n",
            json_quote(&copy.ui_language),
            json_quote(&copy.target_language),
            copy.hotkey_enabled,
            copy.hotkey_modifiers,
            copy.hotkey_key,
            copy.start_with_windows
        );
        fs::write(Self::config_path(), json).map_err(|e| format!("write config failed: {e}"))?;
        Ok(())
    }

    pub fn ui_is_vi(&self) -> bool {
        self.ui_language.eq_ignore_ascii_case("vi")
    }

    pub fn hotkey_vk(&self) -> u32 {
        wpf_key_to_vk(self.hotkey_key)
    }

    pub fn hotkey_display(&self) -> &'static str {
        if !self.hotkey_enabled {
            if self.ui_is_vi() {
                "Tắt"
            } else {
                "Off"
            }
        } else {
            hotkey_display_for_key(self.hotkey_key)
        }
    }
}

pub fn get_current_exe_path() -> Option<String> {
    let mut buf = vec![0u16; 32768];
    let len = unsafe { GetModuleFileNameW(None, &mut buf) };
    if len == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

pub fn apply_startup_registry(enable: bool) {
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "lensFW\0".encode_utf16().collect();

    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return;
    }

    if enable {
        if let Some(exe_path) = get_current_exe_path() {
            let cmd = format!("\"{exe_path}\" --background");
            let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let byte_slice = unsafe {
                std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
            };
            let _ = unsafe { RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), Some(0), REG_SZ, Some(byte_slice)) };
        }
    } else {
        let _ = unsafe { RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr())) };
    }

    let _ = unsafe { RegCloseKey(hkey) };
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn wide_ptr_to_string(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { ptr.to_string().unwrap_or_default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_fallbacks_are_english() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.ui_language, "en");
        assert_eq!(cfg.target_language, "en");
        assert!(!cfg.ui_is_vi());
        assert_eq!(normalize_ui_language(""), "en");
        assert_eq!(normalize_ui_language("vi"), "vi");
        assert_eq!(normalize_language_code("invalid"), "en");
        assert_eq!(language_label("invalid"), "English (EN)");
    }
}
