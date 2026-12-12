// D:\Codex Project\QuickLensTranslate\rust\src\ui\toolbar.rs
// Language: Rust | File: rust/src/ui/toolbar.rs | Runtime: Win32 Direct2D/DirectWrite | Target: QuickLensTranslate

use crate::config::{language_label, SUPPORTED_LANGUAGES};
use crate::ui::d2d::{
    color_argb, color_rgb, create_brush, disable_dwm_rounding, dpi_scale_for_point,
    draw_text_line, monitor_work_area_for_rect, point_in_rect, rounded_rect, D2dEngine,
    LayeredSurface,
};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::{w, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1DCRenderTarget, ID2D1RenderTarget};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
const WM_MOUSELEAVE: u32 = 0x02A3;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassW, SetCursor, SetTimer, SetWindowPos, ShowWindow, CREATESTRUCTW, CS_HREDRAW,
    CS_VREDRAW, GWLP_USERDATA, HWND_TOPMOST, IDC_HAND, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    WM_APP, WM_CREATE, WM_DESTROY, WM_LBUTTONUP, WM_MOUSEMOVE, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_TB_LANG_CHANGED: u32 = WM_APP + 110;
pub const WM_APP_TB_TOGGLE_ORIG: u32 = WM_APP + 111;
pub const WM_APP_TB_COPY: u32 = WM_APP + 112;
pub const WM_APP_TB_CLOSE: u32 = WM_APP + 113;

const TIMER_COPIED_RESET: usize = 9101;

// Exact logical widths preserving fixed pill geometry (zero status dot/text, zero Re-snip/Pin).
const LOG_PAD: f32 = 8.0;
const LOG_GAP: f32 = 6.0;
const LOG_LANG_W: f32 = 134.0;
const LOG_TOGGLE_W: f32 = 82.0;
const LOG_COPY_W: f32 = 68.0;
const LOG_CLOSE_W: f32 = 26.0;
const LOG_BTN_H: f32 = 28.0;
const LOG_PILL_H: f32 = 42.0;

struct ToolbarState {
    hwnd: HWND,
    popup_hwnd: HWND,
    notify_hwnd: HWND,
    dc_target: ID2D1DCRenderTarget,
    surface: LayeredSurface,
    popup_dc_target: ID2D1DCRenderTarget,
    popup_surface: LayeredSurface,
    fmt_btn: IDWriteTextFormat,
    fmt_menu: IDWriteTextFormat,
    scale: f32,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    popup_x: i32,
    popup_y: i32,
    popup_w: i32,
    popup_h: i32,
    dropdown_open: bool,
    ui_is_vi: bool,
    target_language: String,
    has_translated: bool,
    showing_original: bool,
    has_text: bool,
    copied_flash: bool,
    mouse_x: f32,
    mouse_y: f32,
    popup_mouse_x: f32,
    popup_mouse_y: f32,
    lang_rect: D2D_RECT_F,
    toggle_rect: D2D_RECT_F,
    copy_rect: D2D_RECT_F,
    close_rect: D2D_RECT_F,
    menu_item_rects: Vec<(String, D2D_RECT_F)>,
}

pub struct ToolbarWindow {
    inner: Rc<RefCell<ToolbarState>>,
}

impl ToolbarWindow {
    pub fn new(
        d2d: Rc<D2dEngine>,
        notify_hwnd: HWND,
        target_rect_x: i32,
        target_rect_y: i32,
        target_rect_w: i32,
        target_rect_h: i32,
        target_language: &str,
        ui_is_vi: bool,
    ) -> Result<Self, String> {
        register_toolbar_classes();

        let scale = dpi_scale_for_point(
            target_rect_x + target_rect_w / 2,
            target_rect_y + target_rect_h / 2,
        );
        let fmt_btn = d2d.create_text_format(12.0 * scale, false, true, true, true, false)?;
        let fmt_menu = d2d.create_text_format(12.0 * scale, false, false, false, true, false)?;

        let total_w = ((LOG_PAD * 2.0
            + LOG_LANG_W
            + LOG_GAP
            + LOG_TOGGLE_W
            + LOG_GAP
            + LOG_COPY_W
            + LOG_GAP
            + LOG_CLOSE_W)
            * scale)
            .round() as i32;
        let total_h = (LOG_PILL_H * scale).round() as i32;

        let wa = monitor_work_area_for_rect(
            target_rect_x,
            target_rect_y,
            target_rect_x + target_rect_w,
            target_rect_y + target_rect_h,
        );
        let gap_px = (8.0 * scale).round() as i32;
        let desired_x = target_rect_x + (target_rect_w - total_w) / 2;
        let win_x = desired_x.clamp(wa.left + 6, (wa.right - total_w - 6).max(wa.left + 6));
        let below_y = target_rect_y + target_rect_h + gap_px;
        let win_y = if below_y + total_h <= wa.bottom - 6 {
            below_y
        } else {
            let above_y = target_rect_y - total_h - gap_px;
            if above_y >= wa.top + 6 {
                above_y
            } else {
                (wa.bottom - total_h - 8).max(wa.top + 6)
            }
        };

        let dc_target = d2d.create_dc_render_target()?;
        let surface = LayeredSurface::new(total_w, total_h)?;
        let popup_dc_target = d2d.create_dc_render_target()?;

        let popup_w = (176.0 * scale).round() as i32;
        let item_h = (28.0 * scale).round() as f32;
        let menu_pad = (6.0 * scale).round() as f32;
        let popup_h = (menu_pad * 2.0 + (SUPPORTED_LANGUAGES.len() as f32) * item_h).round() as i32;
        let popup_surface = LayeredSurface::new(popup_w, popup_h)?;

        let btn_top = ((LOG_PILL_H - LOG_BTN_H) * 0.5) * scale;
        let btn_h = LOG_BTN_H * scale;
        let pad = LOG_PAD * scale;
        let gap = LOG_GAP * scale;

        let x0 = pad;
        let x1 = x0 + LOG_LANG_W * scale + gap;
        let x2 = x1 + LOG_TOGGLE_W * scale + gap;
        let x3 = x2 + LOG_COPY_W * scale + gap;

        let mut menu_item_rects = Vec::with_capacity(SUPPORTED_LANGUAGES.len());
        for (idx, lang) in SUPPORTED_LANGUAGES.iter().enumerate() {
            let iy = menu_pad + (idx as f32) * item_h;
            menu_item_rects.push((
                lang.code.to_string(),
                D2D_RECT_F {
                    left: menu_pad,
                    top: iy,
                    right: popup_w as f32 - menu_pad,
                    bottom: iy + item_h,
                },
            ));
        }

        let inner = Rc::new(RefCell::new(ToolbarState {
            hwnd: HWND::default(),
            popup_hwnd: HWND::default(),
            notify_hwnd,
            dc_target,
            surface,
            popup_dc_target,
            popup_surface,
            fmt_btn,
            fmt_menu,
            scale,
            win_x,
            win_y,
            win_w: total_w,
            win_h: total_h,
            popup_x: win_x,
            popup_y: win_y + total_h + 4,
            popup_w,
            popup_h,
            dropdown_open: false,
            ui_is_vi,
            target_language: target_language.to_string(),
            has_translated: false,
            showing_original: false,
            has_text: false,
            copied_flash: false,
            mouse_x: -1.0,
            mouse_y: -1.0,
            popup_mouse_x: -1.0,
            popup_mouse_y: -1.0,
            lang_rect: D2D_RECT_F {
                left: x0,
                top: btn_top,
                right: x0 + LOG_LANG_W * scale,
                bottom: btn_top + btn_h,
            },
            toggle_rect: D2D_RECT_F {
                left: x1,
                top: btn_top,
                right: x1 + LOG_TOGGLE_W * scale,
                bottom: btn_top + btn_h,
            },
            copy_rect: D2D_RECT_F {
                left: x2,
                top: btn_top,
                right: x2 + LOG_COPY_W * scale,
                bottom: btn_top + btn_h,
            },
            close_rect: D2D_RECT_F {
                left: x3,
                top: btn_top,
                right: x3 + LOG_CLOSE_W * scale,
                bottom: btn_top + btn_h,
            },
            menu_item_rects,
        }));

        let raw_ptr = Rc::into_raw(inner.clone()) as isize;
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;

        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                w!("QuickLensToolbarWindow"),
                w!("QuickLensToolbar"),
                WS_POPUP,
                win_x,
                win_y,
                total_w,
                total_h,
                None,
                None,
                Some(hinst.into()),
                Some(raw_ptr as *const core::ffi::c_void),
            )
        }
        .map_err(|e| format!("CreateWindowExW(Toolbar) failed: {e}"))?;

        let raw_ptr2 = Rc::into_raw(inner.clone()) as isize;
        let popup_hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                w!("QuickLensToolbarPopup"),
                w!("QuickLensToolbarPopup"),
                WS_POPUP,
                win_x,
                win_y + total_h + 4,
                popup_w,
                popup_h,
                None,
                None,
                Some(hinst.into()),
                Some(raw_ptr2 as *const core::ffi::c_void),
            )
        }
        .map_err(|e| format!("CreateWindowExW(ToolbarPopup) failed: {e}"))?;

        disable_dwm_rounding(hwnd);
        disable_dwm_rounding(popup_hwnd);

        {
            let mut st = inner.borrow_mut();
            st.hwnd = hwnd;
            st.popup_hwnd = popup_hwnd;
            render_toolbar(&st);
        }

        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                win_x,
                win_y,
                total_w,
                total_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }

        Ok(Self { inner })
    }

    pub fn hwnd(&self) -> HWND {
        self.inner.borrow().hwnd
    }

    pub fn popup_hwnd(&self) -> HWND {
        self.inner.borrow().popup_hwnd
    }

    pub fn set_state(&self, has_translated: bool, showing_original: bool, has_text: bool) {
        let mut st = self.inner.borrow_mut();
        st.has_translated = has_translated;
        st.showing_original = showing_original;
        st.has_text = has_text;
        render_toolbar(&st);
    }

    pub fn set_copied_flash(&self, flash: bool) {
        let hwnd = {
            let mut st = self.inner.borrow_mut();
            st.copied_flash = flash;
            render_toolbar(&st);
            st.hwnd
        };
        if flash {
            unsafe {
                let _ = SetTimer(Some(hwnd), TIMER_COPIED_RESET, 1600, None);
            }
        }
    }

    pub fn close(&self) {
        let (hwnd, popup_hwnd) = {
            let st = self.inner.borrow();
            (st.hwnd, st.popup_hwnd)
        };
        unsafe {
            if !popup_hwnd.is_invalid() && !popup_hwnd.0.is_null() {
                let _ = ShowWindow(popup_hwnd, SW_HIDE);
                let _ = DestroyWindow(popup_hwnd);
            }
            if !hwnd.is_invalid() && !hwnd.0.is_null() {
                let _ = KillTimer(Some(hwnd), TIMER_COPIED_RESET);
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

fn toggle_dropdown_rc(keep: &Rc<RefCell<ToolbarState>>) {
    enum DropdownWinOp {
        Show(HWND, i32, i32, i32, i32),
        Hide(HWND),
    }

    let op = {
        let Ok(mut st) = keep.try_borrow_mut() else {
            return;
        };
        st.dropdown_open = !st.dropdown_open;
        let out = if st.dropdown_open {
            let wa = monitor_work_area_for_rect(
                st.win_x,
                st.win_y,
                st.win_x + st.win_w,
                st.win_y + st.win_h,
            );
            let gap = (6.0 * st.scale).round() as i32;
            let px = st.win_x.clamp(wa.left + 6, (wa.right - st.popup_w - 6).max(wa.left + 6));
            let py = if st.win_y + st.win_h + gap + st.popup_h <= wa.bottom - 6 {
                st.win_y + st.win_h + gap
            } else {
                (st.win_y - st.popup_h - gap).max(wa.top + 6)
            };
            st.popup_x = px;
            st.popup_y = py;
            render_popup(&st);
            DropdownWinOp::Show(st.popup_hwnd, px, py, st.popup_w, st.popup_h)
        } else {
            DropdownWinOp::Hide(st.popup_hwnd)
        };
        render_toolbar(&st);
        out
    };

    match op {
        DropdownWinOp::Show(popup_hwnd, px, py, pw, ph) => unsafe {
            let _ = SetWindowPos(
                popup_hwnd,
                Some(HWND_TOPMOST),
                px,
                py,
                pw,
                ph,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        },
        DropdownWinOp::Hide(popup_hwnd) => unsafe {
            let _ = ShowWindow(popup_hwnd, SW_HIDE);
        },
    }
}

fn render_toolbar(st: &ToolbarState) {
    if st.surface.bind_and_begin(&st.dc_target).is_err() {
        return;
    }
    let rt: ID2D1RenderTarget = st.dc_target.cast().unwrap();
    let s = st.scale;

    let pill_r = D2D_RECT_F {
        left: 0.5,
        top: 0.5,
        right: st.win_w as f32 - 0.5,
        bottom: st.win_h as f32 - 0.5,
    };

    if let (Ok(bg), Ok(bd)) = (
        create_brush(&rt, color_argb(0xEA0F172A)),
        create_brush(&rt, color_rgb(0x334155, 1.0)),
    ) {
        let rr = rounded_rect(pill_r, 12.0 * s);
        unsafe {
            rt.FillRoundedRectangle(&rr, &bg);
            rt.DrawRoundedRectangle(&rr, &bd, 1.0, None);
        }
    }

    let text_white = create_brush(&rt, color_rgb(0xF8FAFC, 1.0)).ok();
    let text_muted = create_brush(&rt, color_rgb(0xE2E8F0, 1.0)).ok();
    let text_disabled = create_brush(&rt, color_rgb(0x64748B, 1.0)).ok();
    let btn_fill = create_brush(&rt, color_rgb(0x1E293B, 1.0)).ok();
    let btn_hover = create_brush(&rt, color_rgb(0x273549, 1.0)).ok();
    let btn_border = create_brush(&rt, color_rgb(0x334155, 1.0)).ok();
    let active_fill = create_brush(&rt, color_rgb(0x0284C7, 0.35)).ok();
    let active_border = create_brush(&rt, color_rgb(0x38BDF8, 1.0)).ok();

    // 1. Language button (fixed 134)
    {
        let r = st.lang_rect;
        let hov = st.dropdown_open || point_in_rect(st.mouse_x, st.mouse_y, r);
        let rr = rounded_rect(r, 8.0 * s);
        if let Some(f) = if hov { btn_hover.as_ref() } else { btn_fill.as_ref() } {
            unsafe { rt.FillRoundedRectangle(&rr, f) };
        }
        if let Some(b) = if st.dropdown_open {
            active_border.as_ref()
        } else {
            btn_border.as_ref()
        } {
            unsafe { rt.DrawRoundedRectangle(&rr, b, 1.0, None) };
        }
        let lbl = format!("{} ▾", language_label(&st.target_language));
        if let Some(t) = text_white.as_ref() {
            draw_text_line(&rt, &lbl, &st.fmt_btn, r, t);
        }
    }

    // 2. Original / Translated button (fixed 82)
    {
        let r = st.toggle_rect;
        let enabled = st.has_translated;
        let hov = enabled && point_in_rect(st.mouse_x, st.mouse_y, r);
        let rr = rounded_rect(r, 8.0 * s);
        let fill = if st.showing_original {
            active_fill.as_ref()
        } else if hov {
            btn_hover.as_ref()
        } else {
            btn_fill.as_ref()
        };
        let border = if st.showing_original {
            active_border.as_ref()
        } else {
            btn_border.as_ref()
        };
        if let Some(f) = fill {
            unsafe { rt.FillRoundedRectangle(&rr, f) };
        }
        if let Some(b) = border {
            unsafe { rt.DrawRoundedRectangle(&rr, b, 1.0, None) };
        }
        let lbl = if st.showing_original {
            if st.ui_is_vi { "Bản dịch" } else { "Translated" }
        } else if st.ui_is_vi {
            "Gốc"
        } else {
            "Original"
        };
        if let Some(t) = if enabled {
            if st.showing_original {
                text_white.as_ref()
            } else {
                text_muted.as_ref()
            }
        } else {
            text_disabled.as_ref()
        } {
            draw_text_line(&rt, lbl, &st.fmt_btn, r, t);
        }
    }

    // 3. Copy / Copied button (fixed 68)
    {
        let r = st.copy_rect;
        let enabled = st.has_text;
        let hov = enabled && point_in_rect(st.mouse_x, st.mouse_y, r);
        let rr = rounded_rect(r, 8.0 * s);
        let copied_fill = create_brush(&rt, color_rgb(0x14532D, 0.95)).ok();
        let copied_border = create_brush(&rt, color_rgb(0x22C55E, 1.0)).ok();

        let fill = if st.copied_flash {
            copied_fill.as_ref()
        } else if hov {
            btn_hover.as_ref()
        } else {
            btn_fill.as_ref()
        };
        let border = if st.copied_flash {
            copied_border.as_ref()
        } else {
            btn_border.as_ref()
        };
        if let Some(f) = fill {
            unsafe { rt.FillRoundedRectangle(&rr, f) };
        }
        if let Some(b) = border {
            unsafe { rt.DrawRoundedRectangle(&rr, b, 1.0, None) };
        }
        let lbl = if st.copied_flash {
            if st.ui_is_vi { "Đã chép" } else { "Copied" }
        } else if st.ui_is_vi {
            "Chép"
        } else {
            "Copy"
        };
        if let Some(t) = if st.copied_flash {
            text_white.as_ref()
        } else if enabled {
            text_muted.as_ref()
        } else {
            text_disabled.as_ref()
        } {
            draw_text_line(&rt, lbl, &st.fmt_btn, r, t);
        }
    }

    // 4. Close button (fixed 26)
    {
        let r = st.close_rect;
        let hov = point_in_rect(st.mouse_x, st.mouse_y, r);
        let rr = rounded_rect(r, 8.0 * s);
        let close_hov = create_brush(&rt, color_rgb(0x471B27, 1.0)).ok();
        let close_bd = create_brush(&rt, color_rgb(0x991B1B, 0.9)).ok();
        if let Some(f) = if hov { close_hov.as_ref() } else { btn_fill.as_ref() } {
            unsafe { rt.FillRoundedRectangle(&rr, f) };
        }
        if let Some(b) = if hov { close_bd.as_ref() } else { btn_border.as_ref() } {
            unsafe { rt.DrawRoundedRectangle(&rr, b, 1.0, None) };
        }
        if let Some(t) = text_muted.as_ref() {
            draw_text_line(&rt, "✕", &st.fmt_btn, r, t);
        }
    }

    st.surface
        .end_and_present(&st.dc_target, st.hwnd, st.win_x, st.win_y, 255);
}

fn render_popup(st: &ToolbarState) {
    if st.popup_surface.bind_and_begin(&st.popup_dc_target).is_err() {
        return;
    }
    let rt: ID2D1RenderTarget = st.popup_dc_target.cast().unwrap();
    let s = st.scale;

    let full = D2D_RECT_F {
        left: 0.5,
        top: 0.5,
        right: st.popup_w as f32 - 0.5,
        bottom: st.popup_h as f32 - 0.5,
    };
    if let (Ok(bg), Ok(bd)) = (
        create_brush(&rt, color_argb(0xF60F172A)),
        create_brush(&rt, color_rgb(0x334155, 1.0)),
    ) {
        let rr = rounded_rect(full, 10.0 * s);
        unsafe {
            rt.FillRoundedRectangle(&rr, &bg);
            rt.DrawRoundedRectangle(&rr, &bd, 1.0, None);
        }
    }

    let sel_fill = create_brush(&rt, color_rgb(0x0284C7, 0.9)).ok();
    let hov_fill = create_brush(&rt, color_rgb(0x1E293B, 1.0)).ok();
    let text_white = create_brush(&rt, color_rgb(0xF8FAFC, 1.0)).ok();
    let text_muted = create_brush(&rt, color_rgb(0xCBD5E1, 1.0)).ok();

    for (code, item_r) in &st.menu_item_rects {
        let selected = st.target_language.eq_ignore_ascii_case(code);
        let hov = point_in_rect(st.popup_mouse_x, st.popup_mouse_y, *item_r);
        if selected || hov {
            let rr = rounded_rect(*item_r, 6.0 * s);
            if let Some(f) = if selected {
                sel_fill.as_ref()
            } else {
                hov_fill.as_ref()
            } {
                unsafe { rt.FillRoundedRectangle(&rr, f) };
            }
        }
        let text_r = D2D_RECT_F {
            left: item_r.left + 10.0 * s,
            top: item_r.top,
            right: item_r.right - 8.0 * s,
            bottom: item_r.bottom,
        };
        if let Some(t) = if selected {
            text_white.as_ref()
        } else {
            text_muted.as_ref()
        } {
            draw_text_line(&rt, language_label(code), &st.fmt_menu, text_r, t);
        }
    }

    st.popup_surface.end_and_present(
        &st.popup_dc_target,
        st.popup_hwnd,
        st.popup_x,
        st.popup_y,
        255,
    );
}

fn signed_lo_hi(lp: LPARAM) -> (f32, f32) {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

fn register_toolbar_classes() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let wc1 = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(toolbar_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("QuickLensToolbarWindow"),
            ..Default::default()
        };
        let wc2 = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(popup_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("QuickLensToolbarPopup"),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc1);
            RegisterClassW(&wc2);
        }
    });
}

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW};

    if msg == WM_CREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(0);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<ToolbarState>;
    if !ptr.is_null() {
        let rc: Rc<RefCell<ToolbarState>> = Rc::from_raw(ptr);
        let keep = rc.clone();
        std::mem::forget(rc);

        match msg {
            WM_SETCURSOR => {
                if let Ok(hcur) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(hcur));
                }
                return LRESULT(1);
            }
            WM_MOUSEMOVE => {
                let (x, y) = signed_lo_hi(lparam);
                if let Ok(mut st) = keep.try_borrow_mut() {
                    st.mouse_x = x;
                    st.mouse_y = y;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    render_toolbar(&st);
                }
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                if let Ok(mut st) = keep.try_borrow_mut() {
                    st.mouse_x = -1.0;
                    st.mouse_y = -1.0;
                    render_toolbar(&st);
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (x, y) = signed_lo_hi(lparam);
                enum TbClick {
                    None,
                    ToggleDropdown,
                    PostMsg(HWND, u32),
                }
                let action = {
                    let Ok(st) = keep.try_borrow() else {
                        return LRESULT(0);
                    };
                    if point_in_rect(x, y, st.lang_rect) {
                        TbClick::ToggleDropdown
                    } else if point_in_rect(x, y, st.toggle_rect) && st.has_translated {
                        TbClick::PostMsg(st.notify_hwnd, WM_APP_TB_TOGGLE_ORIG)
                    } else if point_in_rect(x, y, st.copy_rect) && st.has_text {
                        TbClick::PostMsg(st.notify_hwnd, WM_APP_TB_COPY)
                    } else if point_in_rect(x, y, st.close_rect) {
                        TbClick::PostMsg(st.notify_hwnd, WM_APP_TB_CLOSE)
                    } else {
                        TbClick::None
                    }
                };
                match action {
                    TbClick::ToggleDropdown => toggle_dropdown_rc(&keep),
                    TbClick::PostMsg(notify, m) => unsafe {
                        let _ = PostMessageW(Some(notify), m, WPARAM(0), LPARAM(0));
                    },
                    TbClick::None => {}
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                if wparam.0 == TIMER_COPIED_RESET {
                    let _ = KillTimer(Some(hwnd), TIMER_COPIED_RESET);
                    if let Ok(mut st) = keep.try_borrow_mut() {
                        st.copied_flash = false;
                        render_toolbar(&st);
                    }
                    return LRESULT(0);
                }
            }
            WM_DESTROY => {
                let _ = Rc::from_raw(ptr);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW};

    if msg == WM_CREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(0);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<ToolbarState>;
    if !ptr.is_null() {
        let rc: Rc<RefCell<ToolbarState>> = Rc::from_raw(ptr);
        let keep = rc.clone();
        std::mem::forget(rc);

        match msg {
            WM_SETCURSOR => {
                if let Ok(hcur) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(hcur));
                }
                return LRESULT(1);
            }
            WM_MOUSEMOVE => {
                let (x, y) = signed_lo_hi(lparam);
                if let Ok(mut st) = keep.try_borrow_mut() {
                    st.popup_mouse_x = x;
                    st.popup_mouse_y = y;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    render_popup(&st);
                }
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                if let Ok(mut st) = keep.try_borrow_mut() {
                    st.popup_mouse_x = -1.0;
                    st.popup_mouse_y = -1.0;
                    render_popup(&st);
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (x, y) = signed_lo_hi(lparam);
                let (selected_code, notify) = {
                    let Ok(mut st) = keep.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    let mut sel: Option<String> = None;
                    for (code, item_r) in &st.menu_item_rects {
                        if point_in_rect(x, y, *item_r) {
                            sel = Some(code.clone());
                            break;
                        }
                    }
                    if let Some(ref c) = sel {
                        st.target_language = c.clone();
                        st.dropdown_open = false;
                        render_toolbar(&st);
                    }
                    (sel, st.notify_hwnd)
                };
                if let Some(code) = selected_code {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    let boxed = Box::into_raw(Box::new(code)) as isize;
                    let _ = PostMessageW(Some(notify), WM_APP_TB_LANG_CHANGED, WPARAM(0), LPARAM(boxed));
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
                let _ = Rc::from_raw(ptr);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}
