// D:\Codex Project\QuickLensTranslate\rust\src\tray.rs
// Language: Rust | File: rust/src/tray.rs | Runtime: Win32 Native | Target: QuickLensTranslate

use crate::config::{to_wide_null, AppConfig, SUPPORTED_HOTKEYS, SUPPORTED_LANGUAGES};
use std::thread;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, MessageBoxW,
    RegisterWindowMessageW, SetForegroundWindow, SetMenuDefaultItem, TrackPopupMenuEx, HICON,
    IDI_APPLICATION, MB_ICONINFORMATION, MB_OK, MB_TOPMOST, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    WM_APP,
};

pub const WM_APP_TRAY_ICON: u32 = WM_APP + 130;
pub const HOTKEY_ID: i32 = 1;

const CMD_SNIP: usize = 1001;
const CMD_LANG_BASE: usize = 1100;
const CMD_UI_VI: usize = 1201;
const CMD_UI_EN: usize = 1202;
const CMD_HOTKEY_BASE: usize = 1300;
const CMD_HOTKEY_OFF: usize = 1399;
const CMD_STARTUP_TOGGLE: usize = 1401;
const CMD_EXIT: usize = 1501;

pub enum TrayMenuAction {
    None,
    Snip,
    SetTargetLanguage(String),
    SetUiLanguage(String),
    SetHotkey(Option<u32>),
    ToggleStartup,
    Exit,
}

pub struct TrayManager {
    hwnd: HWND,
    icon_added: bool,
    hicon: HICON,
    pub taskbar_created_msg: u32,
}

impl TrayManager {
    pub fn new(hwnd: HWND, cfg: &AppConfig) -> Self {
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        // tauri-winres embeds primary icon at resource ID 32512.
        let hicon = unsafe {
            LoadIconW(Some(hinst.into()), PCWSTR(32512usize as *const u16))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default()
        };
        let tc_w = to_wide_null("TaskbarCreated");
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(PCWSTR(tc_w.as_ptr())) };

        let mut mgr = Self {
            hwnd,
            icon_added: false,
            hicon,
            taskbar_created_msg,
        };
        mgr.add_or_update(cfg);
        mgr.sync_hotkey(cfg);
        mgr
    }

    pub fn add_or_update(&mut self, cfg: &AppConfig) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY_ICON,
            hIcon: self.hicon,
            ..Default::default()
        };

        let tip_text = format!(
            "QuickLensTranslate — {} [{}]",
            cfg.target_language.to_ascii_uppercase(),
            cfg.hotkey_display()
        );
        let tip_u16: Vec<u16> = tip_text.encode_utf16().collect();
        let copy_len = tip_u16.len().min(nid.szTip.len().saturating_sub(1));
        nid.szTip[..copy_len].copy_from_slice(&tip_u16[..copy_len]);
        nid.szTip[copy_len] = 0;

        let op = if self.icon_added { NIM_MODIFY } else { NIM_ADD };
        if unsafe { Shell_NotifyIconW(op, &nid).as_bool() } {
            self.icon_added = true;
        }
    }

    pub fn readd_after_explorer_restart(&mut self, cfg: &AppConfig) {
        self.icon_added = false;
        self.add_or_update(cfg);
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn sync_hotkey(&self, cfg: &AppConfig) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_ID);
            if cfg.hotkey_enabled {
                let mods = HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0);
                let _ = RegisterHotKey(Some(self.hwnd), HOTKEY_ID, mods, cfg.hotkey_vk());
            }
        }
    }
}

pub fn show_context_menu(hwnd: HWND, cfg: &AppConfig) -> TrayMenuAction {
        let vi = cfg.ui_is_vi();
        let Ok(main_menu) = (unsafe { CreatePopupMenu() }) else {
            return TrayMenuAction::None;
        };
        let Ok(lang_menu) = (unsafe { CreatePopupMenu() }) else {
            let _ = unsafe { DestroyMenu(main_menu) };
            return TrayMenuAction::None;
        };
        let Ok(ui_menu) = (unsafe { CreatePopupMenu() }) else {
            let _ = unsafe { DestroyMenu(lang_menu) };
            let _ = unsafe { DestroyMenu(main_menu) };
            return TrayMenuAction::None;
        };
        let Ok(hk_menu) = (unsafe { CreatePopupMenu() }) else {
            let _ = unsafe { DestroyMenu(ui_menu) };
            let _ = unsafe { DestroyMenu(lang_menu) };
            let _ = unsafe { DestroyMenu(main_menu) };
            return TrayMenuAction::None;
        };

        let snip_label = if vi {
            if cfg.hotkey_enabled {
                format!("Chụp vùng dịch ({})", cfg.hotkey_display())
            } else {
                "Chụp vùng dịch".to_string()
            }
        } else if cfg.hotkey_enabled {
            format!("Snip & Translate ({})", cfg.hotkey_display())
        } else {
            "Snip & Translate".to_string()
        };

        unsafe {
            let snip_w = to_wide_null(&snip_label);
            let _ = AppendMenuW(main_menu, MF_STRING, CMD_SNIP, PCWSTR(snip_w.as_ptr()));
            let _ = SetMenuDefaultItem(main_menu, 0, 1);
            let _ = AppendMenuW(main_menu, MF_SEPARATOR, 0, PCWSTR::null());

            // Target Language submenu
            for (idx, item) in SUPPORTED_LANGUAGES.iter().enumerate() {
                let lbl_w = to_wide_null(item.label);
                let flags = MF_STRING
                    | if cfg.target_language.eq_ignore_ascii_case(item.code) {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    };
                let _ = AppendMenuW(lang_menu, flags, CMD_LANG_BASE + idx, PCWSTR(lbl_w.as_ptr()));
            }
            let target_lbl = to_wide_null(if vi { "Ngôn ngữ dịch" } else { "Target Language" });
            let _ = AppendMenuW(
                main_menu,
                MF_POPUP,
                lang_menu.0 as usize,
                PCWSTR(target_lbl.as_ptr()),
            );

            // UI Language submenu (Tiếng Việt / English)
            let vi_w = to_wide_null("Tiếng Việt");
            let en_w = to_wide_null("English");
            let _ = AppendMenuW(
                ui_menu,
                MF_STRING | if vi { MF_CHECKED } else { MF_UNCHECKED },
                CMD_UI_VI,
                PCWSTR(vi_w.as_ptr()),
            );
            let _ = AppendMenuW(
                ui_menu,
                MF_STRING | if !vi { MF_CHECKED } else { MF_UNCHECKED },
                CMD_UI_EN,
                PCWSTR(en_w.as_ptr()),
            );
            let ui_lbl = to_wide_null(if vi {
                "Ngôn ngữ ứng dụng"
            } else {
                "App Language"
            });
            let _ = AppendMenuW(
                main_menu,
                MF_POPUP,
                ui_menu.0 as usize,
                PCWSTR(ui_lbl.as_ptr()),
            );

            // Global Hotkey submenu
            for (idx, (wpf_key, _, label)) in SUPPORTED_HOTKEYS.iter().enumerate() {
                let lbl_w = to_wide_null(label);
                let checked = cfg.hotkey_enabled && cfg.hotkey_key == *wpf_key;
                let _ = AppendMenuW(
                    hk_menu,
                    MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED },
                    CMD_HOTKEY_BASE + idx,
                    PCWSTR(lbl_w.as_ptr()),
                );
            }
            let _ = AppendMenuW(hk_menu, MF_SEPARATOR, 0, PCWSTR::null());
            let off_w = to_wide_null(if vi {
                "Tắt phím tắt"
            } else {
                "Disable Hotkey"
            });
            let _ = AppendMenuW(
                hk_menu,
                MF_STRING | if !cfg.hotkey_enabled { MF_CHECKED } else { MF_UNCHECKED },
                CMD_HOTKEY_OFF,
                PCWSTR(off_w.as_ptr()),
            );
            let hk_lbl = to_wide_null(if vi {
                "Phím tắt toàn cục"
            } else {
                "Global Hotkey"
            });
            let _ = AppendMenuW(
                main_menu,
                MF_POPUP,
                hk_menu.0 as usize,
                PCWSTR(hk_lbl.as_ptr()),
            );

            // Start with Windows
            let sw_w = to_wide_null(if vi {
                "Khởi động cùng Windows"
            } else {
                "Start with Windows"
            });
            let _ = AppendMenuW(
                main_menu,
                MF_STRING | if cfg.start_with_windows { MF_CHECKED } else { MF_UNCHECKED },
                CMD_STARTUP_TOGGLE,
                PCWSTR(sw_w.as_ptr()),
            );

            let _ = AppendMenuW(main_menu, MF_SEPARATOR, 0, PCWSTR::null());
            let exit_w = to_wide_null(if vi { "Thoát" } else { "Exit" });
            let _ = AppendMenuW(main_menu, MF_STRING, CMD_EXIT, PCWSTR(exit_w.as_ptr()));
        }

        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
        }

        let cmd = unsafe {
            TrackPopupMenuEx(
                main_menu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN).0,
                pt.x,
                pt.y,
                hwnd,
                None,
            )
            .0 as usize
        };

        unsafe {
            let _ = DestroyMenu(main_menu);
        }

        match cmd {
            CMD_SNIP => TrayMenuAction::Snip,
            c if (CMD_LANG_BASE..CMD_LANG_BASE + SUPPORTED_LANGUAGES.len()).contains(&c) => {
                TrayMenuAction::SetTargetLanguage(
                    SUPPORTED_LANGUAGES[c - CMD_LANG_BASE].code.to_string(),
                )
            }
            CMD_UI_VI => TrayMenuAction::SetUiLanguage("vi".to_string()),
            CMD_UI_EN => TrayMenuAction::SetUiLanguage("en".to_string()),
            c if (CMD_HOTKEY_BASE..CMD_HOTKEY_BASE + SUPPORTED_HOTKEYS.len()).contains(&c) => {
                TrayMenuAction::SetHotkey(Some(SUPPORTED_HOTKEYS[c - CMD_HOTKEY_BASE].0))
            }
            CMD_HOTKEY_OFF => TrayMenuAction::SetHotkey(None),
            CMD_STARTUP_TOGGLE => TrayMenuAction::ToggleStartup,
            CMD_EXIT => TrayMenuAction::Exit,
            _ => TrayMenuAction::None,
        }
}

impl Drop for TrayManager {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_ID);
            if self.icon_added {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                self.icon_added = false;
            }
        }
    }
}

pub fn show_classic_startup_notice(cfg: &AppConfig) {
    let vi = cfg.ui_is_vi();
    let hk = cfg.hotkey_display().to_string();
    thread::spawn(move || {
        let title = to_wide_null("QuickLensTranslate");
        let body_str = if vi {
            format!(
                "QuickLensTranslate đã bật trong khay hệ thống.\n\nNhấn phím tắt ({hk}) hoặc nhấp vào biểu tượng khay hệ thống để chụp và dịch vùng màn hình."
            )
        } else {
            format!(
                "QuickLensTranslate is active in the system tray.\n\nPress ({hk}) or click the tray icon to snip and translate a screen region."
            )
        };
        let body = to_wide_null(&body_str);
        unsafe {
            let _ = MessageBoxW(
                None,
                PCWSTR(body.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONINFORMATION | MB_TOPMOST,
            );
        }
    });
}

