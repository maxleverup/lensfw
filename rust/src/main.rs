// D:\Codex Project\QuickLensTranslate\rust\src\main.rs
// Language: Rust | File: rust/src/main.rs | Runtime: Win32 Native + Direct2D | Target: lensFW

#![windows_subsystem = "windows"]

mod capture;
mod config;
mod ipc;
mod script;
mod tiny_codec;
mod tray;
mod ui;
mod uninstall;
mod webview;

use crate::capture::{capture_virtual_screen, synthetic_test_screen};
use crate::config::{apply_startup_registry, normalize_language_code, to_wide_null, AppConfig};
use crate::ipc::{
    start_pipe_server, try_signal_existing_fast, SingleInstanceGuard, WM_APP_EXIT,
    WM_APP_TRIGGER_SNIP,
};
use crate::tiny_codec::json_quote;
use crate::tray::{
    show_classic_startup_notice, show_context_menu, TrayManager, TrayMenuAction, HOTKEY_ID,
    WM_APP_TRAY_ICON,
};
use crate::ui::d2d::D2dEngine;
use crate::ui::overlay::{
    OverlayWindow, WM_APP_OV_COPY, WM_APP_OV_DISMISS, WM_APP_OV_RETRY, WM_APP_OV_TOGGLE_ORIG,
};
use crate::ui::snip::{SnipCompleted, SnipWindow, WM_APP_SNIP_CANCELLED, WM_APP_SNIP_DONE};
use crate::ui::toolbar::{
    ToolbarWindow, WM_APP_TB_CLOSE, WM_APP_TB_COPY, WM_APP_TB_LANG_CHANGED,
    WM_APP_TB_TOGGLE_ORIG,
};
use crate::webview::WebViewTranslator;
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage, GWLP_USERDATA, MSG,
    WM_APP, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

const WM_APP_WEBVIEW_DONE: u32 = WM_APP + 102;
const TIMER_PREWARM_ID: usize = 9301;
const TIMER_SNIP_CAPTURE_ID: usize = 9302;
const CF_UNICODETEXT_VAL: u32 = 13;

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
static ALLOW_SYNTHETIC_CAPTURE: AtomicBool = AtomicBool::new(false);

struct TestImageReport {
    success: bool,
    status: String,
    target_language: String,
    translated_png_length: usize,
    translated_width: u32,
    translated_height: u32,
    webview_visible: bool,
    extracted_text: String,
    page_url: String,
    error: Option<String>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--uninstall") || a.eq_ignore_ascii_case("/UNINSTALL"))
    {
        let silent = args
            .iter()
            .any(|a| a.eq_ignore_ascii_case("/S") || a.eq_ignore_ascii_case("--silent"));
        let code = uninstall::run_uninstall(silent);
        if code != 0 {
            std::process::exit(code);
        }
        return;
    }

    if args.iter().any(|a| a.eq_ignore_ascii_case("--ping-pipe")) {
        let ok = try_signal_existing_fast("PING");
        std::process::exit(if ok { 0 } else { 1 });
    }

    let is_test_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--test-image"));
    let _single_guard = if !is_test_mode {
        let guard = SingleInstanceGuard::acquire();
        if guard.already_running {
            let _ = try_signal_existing_fast("TRIGGER");
            return;
        }
        Some(guard)
    } else {
        None
    };

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let exit_code = if is_test_mode {
        run_cli_test(&args)
    } else {
        if args
            .iter()
            .any(|a| a.eq_ignore_ascii_case("--test-synthetic-capture"))
        {
            ALLOW_SYNTHETIC_CAPTURE.store(true, Ordering::Relaxed);
        }
        let background = args
            .iter()
            .any(|a| a.eq_ignore_ascii_case("--background") || a.eq_ignore_ascii_case("--silent"));
        run_tray_daemon(background)
    };

    unsafe {
        CoUninitialize();
    }
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}

fn run_cli_test(args: &[String]) -> i32 {
    let mut test_image: Option<PathBuf> = None;
    let mut lang = "en".to_string();
    let mut test_out: Option<PathBuf> = None;
    let mut test_png_out: Option<PathBuf> = None;
    let mut timeout_secs: u64 = 35;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--test-image" if i + 1 < args.len() => {
                test_image = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--lang" if i + 1 < args.len() => {
                lang = normalize_language_code(&args[i + 1]);
                i += 2;
            }
            "--test-out" if i + 1 < args.len() => {
                test_out = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--test-translated-png" if i + 1 < args.len() => {
                test_png_out = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--timeout" if i + 1 < args.len() => {
                timeout_secs = args[i + 1].parse().unwrap_or(35);
                i += 2;
            }
            _ => i += 1,
        }
    }

    let Some(img_path) = test_image else {
        return 1;
    };

    let raw = match fs::read(&img_path) {
        Ok(b) => b,
        Err(e) => {
            write_test_report(
                test_out.as_ref(),
                TestImageReport {
                    success: false,
                    status: "Error".to_string(),
                    target_language: lang,
                    translated_png_length: 0,
                    translated_width: 0,
                    translated_height: 0,
                    webview_visible: false,
                    extracted_text: String::new(),
                    page_url: String::new(),
                    error: Some(format!("failed to read test image: {e}")),
                },
            );
            return 1;
        }
    };

    let notify_hwnd = create_simple_notify_window();
    let translator = match WebViewTranslator::new(notify_hwnd, WM_APP_WEBVIEW_DONE) {
        Ok(t) => t,
        Err(e) => {
            write_test_report(
                test_out.as_ref(),
                TestImageReport {
                    success: false,
                    status: "Error".to_string(),
                    target_language: lang,
                    translated_png_length: 0,
                    translated_width: 0,
                    translated_height: 0,
                    webview_visible: false,
                    extracted_text: String::new(),
                    page_url: String::new(),
                    error: Some(e),
                },
            );
            return 1;
        }
    };

    let _req_id = translator.start_translate(raw, &lang, timeout_secs);
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        if msg.message == WM_APP_WEBVIEW_DONE {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    if let Some(out) = translator.take_completed() {
        if out.success {
            if let Some(png_path) = test_png_out.as_ref() {
                let _ = fs::write(png_path, &out.translated_png);
            }
        }
        let ok = out.success;
        write_test_report(
            test_out.as_ref(),
            TestImageReport {
                success: out.success,
                status: out.status,
                target_language: out.target_language,
                translated_png_length: out.translated_png.len(),
                translated_width: out.translated_width,
                translated_height: out.translated_height,
                webview_visible: out.webview_visible,
                extracted_text: out.extracted_text,
                page_url: out.page_url,
                error: out.error,
            },
        );
        unsafe {
            let _ = DestroyWindow(notify_hwnd);
        }
        return if ok { 0 } else { 1 };
    }

    1
}

fn write_test_report(path: Option<&PathBuf>, report: TestImageReport) {
    if let Some(p) = path {
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let err_json = match report.error.as_deref() {
            Some(e) => json_quote(e),
            None => "null".to_string(),
        };
        let json = format!(
            "{{\n  \"Success\": {},\n  \"Status\": {},\n  \"TargetLanguage\": {},\n  \"TranslatedPngLength\": {},\n  \"TranslatedWidth\": {},\n  \"TranslatedHeight\": {},\n  \"WebviewVisible\": {},\n  \"ExtractedText\": {},\n  \"PageUrl\": {},\n  \"Error\": {}\n}}\n",
            report.success,
            json_quote(&report.status),
            json_quote(&report.target_language),
            report.translated_png_length,
            report.translated_width,
            report.translated_height,
            report.webview_visible,
            json_quote(&report.extracted_text),
            json_quote(&report.page_url),
            err_json
        );
        let _ = fs::write(p, json);
    }
}

struct ActiveTranslationSession {
    crop_png: Vec<u8>,
    extracted_text: String,
    has_translated: bool,
    showing_original: bool,
    active_request_id: u64,
    overlay: OverlayWindow,
    toolbar: ToolbarWindow,
}

struct AppController {
    hwnd: HWND,
    cfg: AppConfig,
    d2d: Rc<D2dEngine>,
    translator: Rc<WebViewTranslator>,
    tray: TrayManager,
    snip: Option<SnipWindow>,
    session: Option<ActiveTranslationSession>,
}

fn run_tray_daemon(background: bool) -> i32 {
    let cfg = AppConfig::load();
    let d2d = match D2dEngine::new() {
        Ok(d) => Rc::new(d),
        Err(_) => return 1,
    };

    register_controller_class();

    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("lensFWControllerWindow"),
            w!("lensFWController"),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    };
    let Ok(hwnd) = hwnd else { return 1 };

    let translator = match WebViewTranslator::new(hwnd, WM_APP_WEBVIEW_DONE) {
        Ok(t) => Rc::new(t),
        Err(_) => return 1,
    };
    let tray = TrayManager::new(hwnd, &cfg);
    TASKBAR_CREATED_MSG.store(tray.taskbar_created_msg, Ordering::Relaxed);

    let controller = Rc::new(RefCell::new(AppController {
        hwnd,
        cfg: cfg.clone(),
        d2d,
        translator,
        tray,
        snip: None,
        session: None,
    }));

    let raw_ptr = Rc::into_raw(controller.clone()) as isize;
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr);
    }

    start_pipe_server(hwnd.0 as usize);

    unsafe {
        let _ = SetTimer(Some(hwnd), TIMER_PREWARM_ID, 400, None);
    }

    if !background {
        show_classic_startup_notice(&cfg);
    }

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    0
}

fn dismiss_active_session(ctrl_rc: &Rc<RefCell<AppController>>) {
    let (translator, old_sess) = {
        let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() else {
            return;
        };
        (ctrl.translator.clone(), ctrl.session.take())
    };
    translator.cancel_current();
    if let Some(sess) = old_sess {
        sess.toolbar.close();
        sess.overlay.close();
    }
}

fn log_runtime_error(context: &str, err: &str) {
    use std::io::Write;
    let dir = AppConfig::app_data_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("last_error.log");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{context}] {err}");
    }
}

fn begin_snip_flow(ctrl_rc: &Rc<RefCell<AppController>>) {
    let hwnd = {
        let Ok(ctrl) = ctrl_rc.try_borrow() else {
            log_runtime_error("begin_snip_flow", "try_borrow failed");
            return;
        };
        if ctrl.snip.is_some() {
            return;
        }
        ctrl.hwnd
    };
    dismiss_active_session(ctrl_rc);
    unsafe {
        let _ = SetTimer(Some(hwnd), TIMER_SNIP_CAPTURE_ID, 50, None);
    }
}

fn open_snip_now(ctrl_rc: &Rc<RefCell<AppController>>) {
    let (d2d, hwnd, target_language, ui_is_vi) = {
        let Ok(ctrl) = ctrl_rc.try_borrow() else {
            log_runtime_error("open_snip_now", "try_borrow failed");
            return;
        };
        if ctrl.snip.is_some() {
            return;
        }
        (
            ctrl.d2d.clone(),
            ctrl.hwnd,
            ctrl.cfg.target_language.clone(),
            ctrl.cfg.ui_is_vi(),
        )
    };

    let screen = match capture_virtual_screen() {
        Ok(s) => s,
        Err(e) => {
            if ALLOW_SYNTHETIC_CAPTURE.load(Ordering::Relaxed) {
                synthetic_test_screen(1280, 720)
            } else {
                log_runtime_error("capture_virtual_screen", &e);
                return;
            }
        }
    };

    // Call SnipWindow::show with ZERO RefCell borrows held because SetForegroundWindow
    // synchronously dispatches WM_ACTIVATEAPP back to controller_wnd_proc!
    let win = match SnipWindow::show(d2d, hwnd, screen, &target_language, ui_is_vi) {
        Ok(w) => w,
        Err(e) => {
            log_runtime_error("SnipWindow::show", &e);
            return;
        }
    };

    if let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() {
        if ctrl.snip.is_none() {
            ctrl.snip = Some(win);
            return;
        }
    }
    win.close();
}

fn handle_snip_done(ctrl_rc: &Rc<RefCell<AppController>>, completed: SnipCompleted) {
    let old_snip = ctrl_rc
        .try_borrow_mut()
        .ok()
        .and_then(|mut c| c.snip.take());
    if let Some(snip) = old_snip {
        snip.close();
    }

    dismiss_active_session(ctrl_rc);

    let (d2d, hwnd, translator, active_lang, vi) = {
        let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() else {
            return;
        };
        if !ctrl.cfg.target_language.eq_ignore_ascii_case(&completed.target_language) {
            ctrl.cfg.target_language = normalize_language_code(&completed.target_language);
            let _ = ctrl.cfg.save();
            let cfg_snap = ctrl.cfg.clone();
            ctrl.tray.add_or_update(&cfg_snap);
        }
        (
            ctrl.d2d.clone(),
            ctrl.hwnd,
            ctrl.translator.clone(),
            ctrl.cfg.target_language.clone(),
            ctrl.cfg.ui_is_vi(),
        )
    };

    let overlay = match OverlayWindow::new(
        d2d.clone(),
        hwnd,
        completed.screen_x,
        completed.screen_y,
        completed.width,
        completed.height,
        &completed.orig_premul_bgra,
        vi,
    ) {
        Ok(o) => o,
        Err(e) => {
            log_runtime_error("OverlayWindow::new", &e);
            return;
        }
    };

    let toolbar = match ToolbarWindow::new(
        d2d,
        hwnd,
        completed.screen_x,
        completed.screen_y,
        completed.width,
        completed.height,
        &active_lang,
        vi,
    ) {
        Ok(t) => t,
        Err(e) => {
            log_runtime_error("ToolbarWindow::new", &e);
            overlay.close();
            return;
        }
    };

    overlay.set_peer_toolbar(toolbar.hwnd(), toolbar.popup_hwnd());
    toolbar.set_state(false, false, false);

    let req_id = translator.start_translate(completed.crop_png.clone(), &active_lang, 35);

    if let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() {
        ctrl.session = Some(ActiveTranslationSession {
            crop_png: completed.crop_png,
            extracted_text: String::new(),
            has_translated: false,
            showing_original: false,
            active_request_id: req_id,
            overlay,
            toolbar,
        });
    } else {
        translator.cancel_current();
        toolbar.close();
        overlay.close();
    }
}

fn handle_webview_done(ctrl_rc: &Rc<RefCell<AppController>>) {
    let translator = {
        let Ok(ctrl) = ctrl_rc.try_borrow() else {
            return;
        };
        ctrl.translator.clone()
    };
    let Some(out) = translator.take_completed() else {
        return;
    };

    let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() else {
        return;
    };
    let Some(sess) = ctrl.session.as_mut() else {
        return;
    };
    if sess.active_request_id != out.request_id {
        return;
    }

    if out.success {
        sess.extracted_text = out.extracted_text;
        if sess.overlay.set_translated_image(&out.translated_png).is_ok() {
            sess.has_translated = true;
            sess.showing_original = false;
            sess.toolbar
                .set_state(true, false, !sess.extracted_text.trim().is_empty());
        } else {
            sess.has_translated = false;
            sess.overlay.set_error("Failed to decode translated image.");
            sess.toolbar.set_state(false, false, false);
        }
    } else {
        let msg = out.error.unwrap_or_else(|| "Translation failed.".to_string());
        sess.has_translated = false;
        sess.overlay.set_error(&msg);
        sess.toolbar.set_state(false, false, false);
    }
}

fn handle_change_session_language(ctrl_rc: &Rc<RefCell<AppController>>, new_lang: String) {
    let normalized = normalize_language_code(&new_lang);
    let translator = {
        let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() else {
            return;
        };
        ctrl.cfg.target_language = normalized.clone();
        let _ = ctrl.cfg.save();
        let cfg_snap = ctrl.cfg.clone();
        ctrl.tray.add_or_update(&cfg_snap);

        let Some(sess) = ctrl.session.as_mut() else {
            return;
        };
        sess.has_translated = false;
        sess.showing_original = false;
        sess.extracted_text.clear();
        sess.overlay.set_loading();
        sess.toolbar.set_state(false, false, false);
        ctrl.translator.clone()
    };

    let crop_opt = ctrl_rc
        .try_borrow()
        .ok()
        .and_then(|c| c.session.as_ref().map(|s| s.crop_png.clone()));
    if let Some(crop_png) = crop_opt {
        let req_id = translator.start_translate(crop_png, &normalized, 35);
        if let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() {
            if let Some(sess) = ctrl.session.as_mut() {
                sess.active_request_id = req_id;
            }
        }
    }
}

fn handle_retry_session(ctrl_rc: &Rc<RefCell<AppController>>) {
    let (translator, lang, crop_opt) = {
        let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() else {
            return;
        };
        let lang = ctrl.cfg.target_language.clone();
        let translator = ctrl.translator.clone();
        let Some(sess) = ctrl.session.as_mut() else {
            return;
        };
        sess.has_translated = false;
        sess.showing_original = false;
        sess.extracted_text.clear();
        sess.overlay.set_loading();
        sess.toolbar.set_state(false, false, false);
        (translator, lang, Some(sess.crop_png.clone()))
    };
    if let Some(crop_png) = crop_opt {
        let req_id = translator.start_translate(crop_png, &lang, 35);
        if let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() {
            if let Some(sess) = ctrl.session.as_mut() {
                sess.active_request_id = req_id;
            }
        }
    }
}

fn handle_toggle_original(ctrl_rc: &Rc<RefCell<AppController>>) {
    let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() else {
        return;
    };
    let Some(sess) = ctrl.session.as_mut() else {
        return;
    };
    if !sess.has_translated {
        return;
    }
    sess.showing_original = !sess.showing_original;
    sess.overlay.set_showing_original(sess.showing_original);
    sess.toolbar.set_state(
        sess.has_translated,
        sess.showing_original,
        !sess.extracted_text.trim().is_empty(),
    );
}

fn handle_copy_text(ctrl_rc: &Rc<RefCell<AppController>>) {
    let Ok(ctrl) = ctrl_rc.try_borrow() else {
        return;
    };
    let Some(sess) = ctrl.session.as_ref() else {
        return;
    };
    let text = sess.extracted_text.trim();
    if text.is_empty() {
        return;
    }
    if copy_unicode_to_clipboard(ctrl.hwnd, text) {
        sess.toolbar.set_copied_flash(true);
    }
}

fn copy_unicode_to_clipboard(owner: HWND, text: &str) -> bool {
    let wide = to_wide_null(text);
    let byte_len = wide.len() * 2;
    let Ok(hmem): Result<HGLOBAL, _> = (unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }) else {
        return false;
    };
    let locked = unsafe { GlobalLock(hmem) };
    if locked.is_null() {
        return false;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(wide.as_ptr(), locked as *mut u16, wide.len());
        let _ = GlobalUnlock(hmem);
    }
    if unsafe { OpenClipboard(Some(owner)).is_err() } {
        return false;
    }
    let _ = unsafe { EmptyClipboard() };
    let ok = unsafe { SetClipboardData(CF_UNICODETEXT_VAL, Some(HANDLE(hmem.0))) }.is_ok();
    let _ = unsafe { CloseClipboard() };
    ok
}

fn handle_tray_menu(ctrl_rc: &Rc<RefCell<AppController>>) {
    let (tray_hwnd, cfg_snap) = {
        let Ok(ctrl) = ctrl_rc.try_borrow() else {
            return;
        };
        (ctrl.tray.hwnd(), ctrl.cfg.clone())
    };

    // TrackPopupMenuEx runs a modal message loop; keep ZERO RefCell borrows across it.
    let action = show_context_menu(tray_hwnd, &cfg_snap);

    match action {
        TrayMenuAction::None => {}
        TrayMenuAction::Snip => begin_snip_flow(ctrl_rc),
        TrayMenuAction::SetTargetLanguage(code) => {
            let (translator, new_lang) = {
                let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() else {
                    return;
                };
                ctrl.cfg.target_language = normalize_language_code(&code);
                let _ = ctrl.cfg.save();
                let snap = ctrl.cfg.clone();
                ctrl.tray.add_or_update(&snap);
                (ctrl.translator.clone(), snap.target_language)
            };
            translator.prewarm(&new_lang);
        }
        TrayMenuAction::SetUiLanguage(ui_lang) => {
            if let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() {
                ctrl.cfg.ui_language = ui_lang;
                let _ = ctrl.cfg.save();
                let snap = ctrl.cfg.clone();
                ctrl.tray.add_or_update(&snap);
            }
        }
        TrayMenuAction::SetHotkey(key_opt) => {
            if let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() {
                match key_opt {
                    Some(k) => {
                        ctrl.cfg.hotkey_enabled = true;
                        ctrl.cfg.hotkey_key = k;
                    }
                    None => {
                        ctrl.cfg.hotkey_enabled = false;
                    }
                }
                let _ = ctrl.cfg.save();
                let snap = ctrl.cfg.clone();
                ctrl.tray.sync_hotkey(&snap);
                ctrl.tray.add_or_update(&snap);
            }
        }
        TrayMenuAction::ToggleStartup => {
            if let Ok(mut ctrl) = ctrl_rc.try_borrow_mut() {
                ctrl.cfg.start_with_windows = !ctrl.cfg.start_with_windows;
                apply_startup_registry(ctrl.cfg.start_with_windows);
                let _ = ctrl.cfg.save();
                let snap = ctrl.cfg.clone();
                ctrl.tray.add_or_update(&snap);
            }
        }
        TrayMenuAction::Exit => {
            dismiss_active_session(ctrl_rc);
            let old_snip = ctrl_rc
                .try_borrow_mut()
                .ok()
                .and_then(|mut c| c.snip.take());
            if let Some(snip) = old_snip {
                snip.close();
            }
            unsafe { PostQuitMessage(0) };
        }
    }
}

fn register_controller_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(controller_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("lensFWControllerWindow"),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });
}

unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW};

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<AppController>;
    if !ptr.is_null() {
        let rc: Rc<RefCell<AppController>> = Rc::from_raw(ptr);
        let keep = rc.clone();
        std::mem::forget(rc);

        let tc_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
        if msg == tc_msg && tc_msg != 0 {
            if let Ok(mut ctrl) = keep.try_borrow_mut() {
                let cfg = ctrl.cfg.clone();
                ctrl.tray.readd_after_explorer_restart(&cfg);
            }
            return LRESULT(0);
        }

        match msg {
            WM_TIMER => {
                if wparam.0 == TIMER_PREWARM_ID {
                    let _ = KillTimer(Some(hwnd), TIMER_PREWARM_ID);
                    let target = keep
                        .try_borrow()
                        .ok()
                        .map(|c| (c.translator.clone(), c.cfg.target_language.clone()));
                    if let Some((translator, lang)) = target {
                        translator.prewarm(&lang);
                    }
                    return LRESULT(0);
                }
                if wparam.0 == TIMER_SNIP_CAPTURE_ID {
                    let _ = KillTimer(Some(hwnd), TIMER_SNIP_CAPTURE_ID);
                    open_snip_now(&keep);
                    return LRESULT(0);
                }
            }
            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_ID {
                    begin_snip_flow(&keep);
                    return LRESULT(0);
                }
            }
            WM_APP_TRIGGER_SNIP => {
                begin_snip_flow(&keep);
                return LRESULT(0);
            }
            WM_APP_TRAY_ICON => {
                let ev = lparam.0 as u32;
                if ev == WM_LBUTTONUP {
                    begin_snip_flow(&keep);
                } else if ev == WM_RBUTTONUP {
                    handle_tray_menu(&keep);
                }
                return LRESULT(0);
            }
            WM_APP_SNIP_DONE => {
                let p = lparam.0 as *mut SnipCompleted;
                if !p.is_null() {
                    let completed = Box::from_raw(p);
                    handle_snip_done(&keep, *completed);
                }
                return LRESULT(0);
            }
            WM_APP_SNIP_CANCELLED => {
                let old_snip = keep.try_borrow_mut().ok().and_then(|mut c| c.snip.take());
                if let Some(snip) = old_snip {
                    snip.close();
                }
                return LRESULT(0);
            }
            WM_APP_WEBVIEW_DONE => {
                handle_webview_done(&keep);
                return LRESULT(0);
            }
            WM_APP_TB_LANG_CHANGED => {
                let p = lparam.0 as *mut String;
                if !p.is_null() {
                    let new_lang = *Box::from_raw(p);
                    handle_change_session_language(&keep, new_lang);
                }
                return LRESULT(0);
            }
            WM_APP_TB_TOGGLE_ORIG | WM_APP_OV_TOGGLE_ORIG => {
                handle_toggle_original(&keep);
                return LRESULT(0);
            }
            WM_APP_TB_COPY | WM_APP_OV_COPY => {
                handle_copy_text(&keep);
                return LRESULT(0);
            }
            WM_APP_OV_RETRY => {
                handle_retry_session(&keep);
                return LRESULT(0);
            }
            WM_APP_TB_CLOSE | WM_APP_OV_DISMISS => {
                dismiss_active_session(&keep);
                return LRESULT(0);
            }
            WM_APP_EXIT => {
                dismiss_active_session(&keep);
                let old_snip = keep.try_borrow_mut().ok().and_then(|mut c| c.snip.take());
                if let Some(snip) = old_snip {
                    snip.close();
                }
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_DESTROY => {
                let _ = Rc::from_raw(ptr);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn simple_notify_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_DESTROY {
        PostQuitMessage(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn create_simple_notify_window() -> HWND {
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(simple_notify_wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: w!("lensFWTestNotify"),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
        CreateWindowExW(
            Default::default(),
            w!("lensFWTestNotify"),
            w!(""),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .unwrap_or_default()
    }
}

pub fn _unused_imports() {
    let _: Option<fn(HWND, u32, WPARAM, LPARAM)> = Some(|h, m, w, l| unsafe {
        let _ = PostMessageW(Some(h), m, w, l);
    });
    let _: PCWSTR = PCWSTR::null();
    let _: fn() = || {
        let _ = show_classic_startup_notice;
    };
}
