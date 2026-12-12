// D:\Codex Project\QuickLensTranslate\rust\src\ui\snip.rs
// Language: Rust | File: rust/src/ui/snip.rs | Runtime: Win32 Direct2D/DirectWrite | Target: QuickLensTranslate

use crate::capture::{encode_crop_png, CapturedScreen};
use crate::config::{language_label, SUPPORTED_LANGUAGES};
use crate::ui::d2d::{
    color_argb, color_rgb, create_bitmap_from_premul_bgra, create_brush, dpi_scale_for_point,
    draw_text_line, point_in_rect, rounded_rect, D2dEngine,
};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::{w, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1HwndRenderTarget, ID2D1RenderTarget, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, UpdateWindow, ValidateRect, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
const WM_MOUSELEAVE: u32 = 0x02A3;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, PostMessageW, RegisterClassW,
    SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow, CREATESTRUCTW, CS_HREDRAW,
    CS_VREDRAW, GWLP_USERDATA, HWND_TOPMOST, IDC_CROSS, IDC_HAND, SWP_SHOWWINDOW, SW_HIDE, WM_APP,
    WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_SNIP_DONE: u32 = WM_APP + 103;
pub const WM_APP_SNIP_CANCELLED: u32 = WM_APP + 104;

const QUICK_LANG_CODES: &[&str] = &["vi", "en", "ja", "zh-CN"];

#[derive(Clone, Debug)]
pub struct SnipCompleted {
    pub screen_x: i32,
    pub screen_y: i32,
    pub width: i32,
    pub height: i32,
    pub target_language: String,
    pub crop_png: Vec<u8>,
    pub orig_premul_bgra: Vec<u8>,
}

struct SnipState {
    hwnd: HWND,
    notify_hwnd: HWND,
    d2d: Rc<D2dEngine>,
    screen: CapturedScreen,
    rt: Option<ID2D1HwndRenderTarget>,
    bg_bitmap: Option<ID2D1Bitmap>,
    fmt_bar: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    fmt_dropdown: IDWriteTextFormat,
    scale: f32,
    ui_is_vi: bool,
    target_language: String,
    dropdown_open: bool,
    dragging: bool,
    start_pt: POINT,
    cur_pt: POINT,
    mouse_x: f32,
    mouse_y: f32,
    bar_rect: D2D_RECT_F,
    chip_rects: Vec<(String, D2D_RECT_F)>,
    dropdown_btn_rect: D2D_RECT_F,
    cancel_btn_rect: D2D_RECT_F,
    dropdown_popup_rect: D2D_RECT_F,
    dropdown_item_rects: Vec<(String, D2D_RECT_F)>,
}

pub struct SnipWindow {
    inner: Rc<RefCell<SnipState>>,
}

impl SnipWindow {
    pub fn show(
        d2d: Rc<D2dEngine>,
        notify_hwnd: HWND,
        screen: CapturedScreen,
        target_language: &str,
        ui_is_vi: bool,
    ) -> Result<Self, String> {
        register_snip_class();

        let primary_mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work_rect = if unsafe { GetMonitorInfoW(primary_mon, &mut mi).as_bool() } {
            mi.rcWork
        } else {
            RECT {
                left: screen.virtual_x,
                top: screen.virtual_y,
                right: screen.virtual_x + screen.width,
                bottom: screen.virtual_y + screen.height,
            }
        };

        let scale = dpi_scale_for_point(
            (work_rect.left + work_rect.right) / 2,
            work_rect.top + 32,
        );

        let fmt_bar = d2d.create_text_format(12.0 * scale, false, true, true, true, false)?;
        let fmt_badge = d2d.create_text_format(11.5 * scale, true, false, true, true, false)?;
        let fmt_dropdown = d2d.create_text_format(12.0 * scale, false, false, false, true, false)?;

        let mut state = SnipState {
            hwnd: HWND::default(),
            notify_hwnd,
            d2d,
            screen,
            rt: None,
            bg_bitmap: None,
            fmt_bar,
            fmt_badge,
            fmt_dropdown,
            scale,
            ui_is_vi,
            target_language: target_language.to_string(),
            dropdown_open: false,
            dragging: false,
            start_pt: POINT::default(),
            cur_pt: POINT::default(),
            mouse_x: -1.0,
            mouse_y: -1.0,
            bar_rect: D2D_RECT_F::default(),
            chip_rects: Vec::new(),
            dropdown_btn_rect: D2D_RECT_F::default(),
            cancel_btn_rect: D2D_RECT_F::default(),
            dropdown_popup_rect: D2D_RECT_F::default(),
            dropdown_item_rects: Vec::new(),
        };
        layout_top_bar(&mut state, work_rect);

        let vx = state.screen.virtual_x;
        let vy = state.screen.virtual_y;
        let vw = state.screen.width;
        let vh = state.screen.height;

        let inner = Rc::new(RefCell::new(state));
        let raw_ptr = Rc::into_raw(inner.clone()) as isize;
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("QuickLensSnipWindow"),
                w!("QuickLensTranslate Snip"),
                WS_POPUP,
                vx,
                vy,
                vw,
                vh,
                None,
                None,
                Some(hinst.into()),
                Some(raw_ptr as *const core::ffi::c_void),
            )
        }
        .map_err(|e| format!("CreateWindowExW(Snip) failed: {e}"))?;

        inner.borrow_mut().hwnd = hwnd;

        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), vx, vy, vw, vh, SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = UpdateWindow(hwnd);
        }

        Ok(Self { inner })
    }

    pub fn close(&self) {
        let hwnd = self.inner.borrow().hwnd;
        if !hwnd.is_invalid() && !hwnd.0.is_null() {
            unsafe {
                let _ = ReleaseCapture();
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

fn layout_top_bar(st: &mut SnipState, primary_work: RECT) {
    let s = st.scale;
    let bar_h = 40.0 * s;
    let pad = 8.0 * s;
    let gap = 6.0 * s;
    let chip_w = 50.0 * s;
    let chip_h = 26.0 * s;
    let dd_w = 136.0 * s;
    let cancel_w = 64.0 * s;

    let total_w =
        pad * 2.0 + (QUICK_LANG_CODES.len() as f32) * chip_w + (QUICK_LANG_CODES.len() as f32) * gap + dd_w + gap + cancel_w;

    let center_x = ((primary_work.left + primary_work.right) as f32 * 0.5) - st.screen.virtual_x as f32;
    let left = (center_x - total_w * 0.5).max(8.0 * s);
    let top = (primary_work.top - st.screen.virtual_y) as f32 + 16.0 * s;

    st.bar_rect = D2D_RECT_F {
        left,
        top,
        right: left + total_w,
        bottom: top + bar_h,
    };

    let mut x = left + pad;
    let item_top = top + (bar_h - chip_h) * 0.5;
    st.chip_rects.clear();
    for code in QUICK_LANG_CODES {
        st.chip_rects.push((
            (*code).to_string(),
            D2D_RECT_F {
                left: x,
                top: item_top,
                right: x + chip_w,
                bottom: item_top + chip_h,
            },
        ));
        x += chip_w + gap;
    }

    st.dropdown_btn_rect = D2D_RECT_F {
        left: x,
        top: item_top,
        right: x + dd_w,
        bottom: item_top + chip_h,
    };
    x += dd_w + gap;

    st.cancel_btn_rect = D2D_RECT_F {
        left: x,
        top: item_top,
        right: x + cancel_w,
        bottom: item_top + chip_h,
    };

    // Dropdown menu below dropdown button
    let item_h = 28.0 * s;
    let menu_pad = 6.0 * s;
    let menu_w = 168.0 * s;
    let menu_h = menu_pad * 2.0 + (SUPPORTED_LANGUAGES.len() as f32) * item_h;
    let menu_left = st.dropdown_btn_rect.left;
    let menu_top = st.bar_rect.bottom + 6.0 * s;
    st.dropdown_popup_rect = D2D_RECT_F {
        left: menu_left,
        top: menu_top,
        right: menu_left + menu_w,
        bottom: menu_top + menu_h,
    };
    st.dropdown_item_rects.clear();
    for (idx, lang) in SUPPORTED_LANGUAGES.iter().enumerate() {
        let iy = menu_top + menu_pad + (idx as f32) * item_h;
        st.dropdown_item_rects.push((
            lang.code.to_string(),
            D2D_RECT_F {
                left: menu_left + menu_pad,
                top: iy,
                right: menu_left + menu_w - menu_pad,
                bottom: iy + item_h,
            },
        ));
    }
}

fn ensure_render_resources(st: &mut SnipState) -> Result<(), String> {
    if st.rt.is_none() {
        let rt = st.d2d.create_hwnd_render_target(
            st.hwnd,
            st.screen.width as u32,
            st.screen.height as u32,
        )?;
        let base_rt: ID2D1RenderTarget = rt.cast().unwrap();
        let bmp = create_bitmap_from_premul_bgra(
            &base_rt,
            st.screen.width as u32,
            st.screen.height as u32,
            &st.screen.bgra_premul,
        )?;
        st.rt = Some(rt);
        st.bg_bitmap = Some(bmp);
    }
    Ok(())
}

fn selection_rect_pixels(st: &SnipState) -> Option<(i32, i32, i32, i32)> {
    if !st.dragging {
        return None;
    }
    let x1 = st.start_pt.x.min(st.cur_pt.x).max(0);
    let y1 = st.start_pt.y.min(st.cur_pt.y).max(0);
    let x2 = st.start_pt.x.max(st.cur_pt.x).min(st.screen.width);
    let y2 = st.start_pt.y.max(st.cur_pt.y).min(st.screen.height);
    Some((x1, y1, (x2 - x1).max(0), (y2 - y1).max(0)))
}

fn render_snip(st: &mut SnipState) {
    if let Err(e) = ensure_render_resources(st) {
        use std::io::Write;
        let path = crate::config::AppConfig::app_data_dir().join("last_error.log");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "[ensure_render_resources] {e}");
        }
        return;
    }
    let rt_hwnd = st.rt.as_ref().unwrap().clone();
    let rt: ID2D1RenderTarget = rt_hwnd.cast().unwrap();
    let bmp = st.bg_bitmap.as_ref().unwrap().clone();
    let s = st.scale;

    let vw = st.screen.width as f32;
    let vh = st.screen.height as f32;

    unsafe { rt.BeginDraw() };

    let full_rect = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: vw,
        bottom: vh,
    };
    unsafe {
        rt.DrawBitmap(
            &bmp,
            Some(&full_rect),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }

    if let Ok(dim_brush) = create_brush(&rt, color_argb(0x8A090E1A)) {
        if let Some((sx, sy, sw, sh)) = selection_rect_pixels(st) {
            if sw > 0 && sh > 0 {
                let rx = sx as f32;
                let ry = sy as f32;
                let rx2 = (sx + sw) as f32;
                let ry2 = (sy + sh) as f32;

                // Top, Bottom, Left, Right dim masks around cut-out selection.
                unsafe {
                    rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: vw, bottom: ry }, &dim_brush);
                    rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: ry2, right: vw, bottom: vh }, &dim_brush);
                    rt.FillRectangle(&D2D_RECT_F { left: 0.0, top: ry, right: rx, bottom: ry2 }, &dim_brush);
                    rt.FillRectangle(&D2D_RECT_F { left: rx2, top: ry, right: vw, bottom: ry2 }, &dim_brush);
                }

                if let Ok(border_brush) = create_brush(&rt, color_rgb(0x38BDF8, 1.0)) {
                    let sel_r = D2D_RECT_F {
                        left: rx,
                        top: ry,
                        right: rx2,
                        bottom: ry2,
                    };
                    unsafe {
                        rt.DrawRectangle(&sel_r, &border_brush, 2.0 * s, None);
                    }
                }

                // Pixel size badge
                let badge_txt = format!("{sw} × {sh}");
                let (tw, _) = st.d2d.measure_text(&badge_txt, &st.fmt_badge, 240.0 * s, 30.0 * s);
                let bw = tw + 16.0 * s;
                let bh = 22.0 * s;
                let bx = rx;
                let by = if ry - bh - 6.0 * s >= 4.0 * s {
                    ry - bh - 6.0 * s
                } else {
                    (ry2 + 6.0 * s).min(vh - bh - 4.0 * s)
                };
                let badge_r = D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + bw,
                    bottom: by + bh,
                };
                if let (Ok(bg_b), Ok(bd_b), Ok(tx_b)) = (
                    create_brush(&rt, color_argb(0xEA0F172A)),
                    create_brush(&rt, color_rgb(0x38BDF8, 0.7)),
                    create_brush(&rt, color_rgb(0xE2E8F0, 1.0)),
                ) {
                    let rr = rounded_rect(badge_r, 6.0 * s);
                    unsafe {
                        rt.FillRoundedRectangle(&rr, &bg_b);
                        rt.DrawRoundedRectangle(&rr, &bd_b, 1.0, None);
                    }
                    draw_text_line(&rt, &badge_txt, &st.fmt_badge, badge_r, &tx_b);
                }
            } else {
                unsafe { rt.FillRectangle(&full_rect, &dim_brush) };
            }
        } else {
            unsafe { rt.FillRectangle(&full_rect, &dim_brush) };
        }
    }

    // Floating top dark pill bar
    draw_snip_top_bar(&rt, st);

    let _ = unsafe { rt.EndDraw(None, None) };
}

fn draw_snip_top_bar(rt: &ID2D1RenderTarget, st: &SnipState) {
    let s = st.scale;
    if let (Ok(bar_bg), Ok(bar_border)) = (
        create_brush(rt, color_argb(0xEA0F172A)),
        create_brush(rt, color_rgb(0x334155, 1.0)),
    ) {
        let rr = rounded_rect(st.bar_rect, 11.0 * s);
        unsafe {
            rt.FillRoundedRectangle(&rr, &bar_bg);
            rt.DrawRoundedRectangle(&rr, &bar_border, 1.0, None);
        }
    }

    let text_white = create_brush(rt, color_rgb(0xF8FAFC, 1.0)).ok();
    let text_muted = create_brush(rt, color_rgb(0xCBD5E1, 1.0)).ok();
    let active_fill = create_brush(rt, color_rgb(0x0284C7, 0.92)).ok();
    let active_border = create_brush(rt, color_rgb(0x38BDF8, 1.0)).ok();
    let btn_fill = create_brush(rt, color_rgb(0x1E293B, 1.0)).ok();
    let btn_hover = create_brush(rt, color_rgb(0x273549, 1.0)).ok();
    let btn_border = create_brush(rt, color_rgb(0x334155, 1.0)).ok();

    for (code, rect) in &st.chip_rects {
        let is_active = st.target_language.eq_ignore_ascii_case(code);
        let is_hover = point_in_rect(st.mouse_x, st.mouse_y, *rect);
        let fill = if is_active {
            active_fill.as_ref()
        } else if is_hover {
            btn_hover.as_ref()
        } else {
            btn_fill.as_ref()
        };
        let border = if is_active {
            active_border.as_ref()
        } else {
            btn_border.as_ref()
        };
        let rr = rounded_rect(*rect, 7.0 * s);
        if let Some(f) = fill {
            unsafe { rt.FillRoundedRectangle(&rr, f) };
        }
        if let Some(b) = border {
            unsafe { rt.DrawRoundedRectangle(&rr, b, 1.0, None) };
        }
        let short_label = code.to_ascii_uppercase();
        if let Some(t) = if is_active {
            text_white.as_ref()
        } else {
            text_muted.as_ref()
        } {
            draw_text_line(rt, &short_label, &st.fmt_bar, *rect, t);
        }
    }

    // Language dropdown button
    {
        let r = st.dropdown_btn_rect;
        let hovered = st.dropdown_open || point_in_rect(st.mouse_x, st.mouse_y, r);
        let rr = rounded_rect(r, 7.0 * s);
        if let Some(f) = if hovered {
            btn_hover.as_ref()
        } else {
            btn_fill.as_ref()
        } {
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
            draw_text_line(rt, &lbl, &st.fmt_bar, r, t);
        }
    }

    // Cancel button
    {
        let r = st.cancel_btn_rect;
        let hovered = point_in_rect(st.mouse_x, st.mouse_y, r);
        let rr = rounded_rect(r, 7.0 * s);
        let hover_red = create_brush(rt, color_rgb(0x471B27, 1.0)).ok();
        let border_red = create_brush(rt, color_rgb(0x991B1B, 0.85)).ok();
        if let Some(f) = if hovered {
            hover_red.as_ref()
        } else {
            btn_fill.as_ref()
        } {
            unsafe { rt.FillRoundedRectangle(&rr, f) };
        }
        if let Some(b) = if hovered {
            border_red.as_ref()
        } else {
            btn_border.as_ref()
        } {
            unsafe { rt.DrawRoundedRectangle(&rr, b, 1.0, None) };
        }
        let cancel_txt = if st.ui_is_vi { "✕ Hủy" } else { "✕ Esc" };
        if let Some(t) = text_muted.as_ref() {
            draw_text_line(rt, cancel_txt, &st.fmt_bar, r, t);
        }
    }

    // Dropdown menu popup if open
    if st.dropdown_open {
        let rr = rounded_rect(st.dropdown_popup_rect, 10.0 * s);
        if let (Ok(bg), Ok(bd)) = (
            create_brush(rt, color_argb(0xF60F172A)),
            create_brush(rt, color_rgb(0x334155, 1.0)),
        ) {
            unsafe {
                rt.FillRoundedRectangle(&rr, &bg);
                rt.DrawRoundedRectangle(&rr, &bd, 1.0, None);
            }
        }
        for (code, item_r) in &st.dropdown_item_rects {
            let selected = st.target_language.eq_ignore_ascii_case(code);
            let hovered = point_in_rect(st.mouse_x, st.mouse_y, *item_r);
            if selected || hovered {
                let ir = rounded_rect(*item_r, 6.0 * s);
                if let Some(f) = if selected {
                    active_fill.as_ref()
                } else {
                    btn_hover.as_ref()
                } {
                    unsafe { rt.FillRoundedRectangle(&ir, f) };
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
                draw_text_line(rt, language_label(code), &st.fmt_dropdown, text_r, t);
            }
        }
    }
}

fn hit_test_ui(st: &SnipState, x: f32, y: f32) -> bool {
    if point_in_rect(x, y, st.bar_rect) {
        return true;
    }
    if st.dropdown_open && point_in_rect(x, y, st.dropdown_popup_rect) {
        return true;
    }
    false
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UiClickOutcome {
    Ignored,
    Consumed,
    CancelRequested,
}

fn handle_ui_click(st: &mut SnipState, x: f32, y: f32) -> UiClickOutcome {
    if st.dropdown_open {
        for (code, item_r) in &st.dropdown_item_rects {
            if point_in_rect(x, y, *item_r) {
                st.target_language = code.clone();
                st.dropdown_open = false;
                return UiClickOutcome::Consumed;
            }
        }
        if !point_in_rect(x, y, st.dropdown_btn_rect) {
            st.dropdown_open = false;
            return if point_in_rect(x, y, st.dropdown_popup_rect)
                || point_in_rect(x, y, st.bar_rect)
            {
                UiClickOutcome::Consumed
            } else {
                UiClickOutcome::Ignored
            };
        }
    }

    for (code, rect) in &st.chip_rects {
        if point_in_rect(x, y, *rect) {
            st.target_language = code.clone();
            st.dropdown_open = false;
            return UiClickOutcome::Consumed;
        }
    }

    if point_in_rect(x, y, st.dropdown_btn_rect) {
        st.dropdown_open = !st.dropdown_open;
        return UiClickOutcome::Consumed;
    }

    if point_in_rect(x, y, st.cancel_btn_rect) {
        return UiClickOutcome::CancelRequested;
    }

    if point_in_rect(x, y, st.bar_rect) {
        UiClickOutcome::Consumed
    } else {
        UiClickOutcome::Ignored
    }
}

fn post_cancel_handles(hwnd: HWND, notify: HWND) {
    unsafe {
        let _ = ReleaseCapture();
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = PostMessageW(Some(notify), WM_APP_SNIP_CANCELLED, WPARAM(0), LPARAM(0));
    }
}

fn finish_selection_rc(keep: &Rc<RefCell<SnipState>>) {
    let info = {
        let Ok(mut st) = keep.try_borrow_mut() else {
            return;
        };
        let Some((sx, sy, sw, sh)) = selection_rect_pixels(&st) else {
            return;
        };
        st.dragging = false;
        Some((st.hwnd, st.notify_hwnd, sx, sy, sw, sh))
    };

    let Some((hwnd, notify, sx, sy, sw, sh)) = info else {
        return;
    };

    unsafe {
        let _ = ReleaseCapture();
    }

    if sw < 12 || sh < 12 {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        return;
    }

    // Hide snip window immediately before PNG crop encoding for instant perceived responsiveness.
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = UpdateWindow(hwnd);
    }

    let payload_opt = {
        let Ok(st) = keep.try_borrow() else {
            post_cancel_handles(hwnd, notify);
            return;
        };
        let built = encode_crop_png(&st.screen, sx, sy, sw, sh)
            .ok()
            .map(|crop_png| {
                let stride = (st.screen.width as usize) * 4;
                let crop_stride = (sw as usize) * 4;
                let mut orig_bgra = vec![0u8; crop_stride * (sh as usize)];
                for row in 0..(sh as usize) {
                    let src_off = ((sy as usize) + row) * stride + (sx as usize) * 4;
                    let dst_off = row * crop_stride;
                    orig_bgra[dst_off..dst_off + crop_stride]
                        .copy_from_slice(&st.screen.bgra_premul[src_off..src_off + crop_stride]);
                }

                SnipCompleted {
                    screen_x: st.screen.virtual_x + sx,
                    screen_y: st.screen.virtual_y + sy,
                    width: sw,
                    height: sh,
                    target_language: st.target_language.clone(),
                    crop_png,
                    orig_premul_bgra: orig_bgra,
                }
            });
        drop(st);
        if built.is_none() {
            post_cancel_handles(hwnd, notify);
            return;
        }
        built
    };

    if let Some(result) = payload_opt {
        let ptr = Box::into_raw(Box::new(result)) as isize;
        unsafe {
            let _ = PostMessageW(Some(notify), WM_APP_SNIP_DONE, WPARAM(0), LPARAM(ptr));
        }
    }
}

fn signed_lo_hi(lp: LPARAM) -> (i32, i32) {
    let x = (lp.0 & 0xFFFF) as i16 as i32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

fn register_snip_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(snip_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("QuickLensSnipWindow"),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });
}

unsafe extern "system" fn snip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW;
    use windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW;

    if msg == WM_CREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(0);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SnipState>;
    if !ptr.is_null() {
        let rc: Rc<RefCell<SnipState>> = Rc::from_raw(ptr);
        let keep = rc.clone();
        std::mem::forget(rc);

        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_SETCURSOR => {
                let over_ui = keep
                    .try_borrow()
                    .map(|st| !st.dragging && hit_test_ui(&st, st.mouse_x, st.mouse_y))
                    .unwrap_or(false);
                let cur_id = if over_ui { IDC_HAND } else { IDC_CROSS };
                if let Ok(hcur) = LoadCursorW(None, cur_id) {
                    SetCursor(Some(hcur));
                }
                return LRESULT(1);
            }
            WM_PAINT => {
                if let Ok(mut st) = keep.try_borrow_mut() {
                    render_snip(&mut st);
                }
                let _ = ValidateRect(Some(hwnd), None);
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (x, y) = signed_lo_hi(lparam);
                if let Ok(mut st) = keep.try_borrow_mut() {
                    st.mouse_x = x as f32;
                    st.mouse_y = y as f32;
                    if st.dragging {
                        st.cur_pt = POINT { x, y };
                    }
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                if let Ok(mut st) = keep.try_borrow_mut() {
                    st.mouse_x = -1.0;
                    st.mouse_y = -1.0;
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = signed_lo_hi(lparam);
                let (outcome, cancel_notify) = {
                    let Ok(mut st) = keep.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    st.mouse_x = x as f32;
                    st.mouse_y = y as f32;
                    let out = handle_ui_click(&mut st, x as f32, y as f32);
                    if out == UiClickOutcome::Ignored {
                        st.dropdown_open = false;
                        st.dragging = true;
                        st.start_pt = POINT { x, y };
                        st.cur_pt = POINT { x, y };
                    }
                    (out, st.notify_hwnd)
                };

                match outcome {
                    UiClickOutcome::CancelRequested => {
                        post_cancel_handles(hwnd, cancel_notify);
                    }
                    UiClickOutcome::Consumed => {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    UiClickOutcome::Ignored => {
                        SetCapture(hwnd);
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (x, y) = signed_lo_hi(lparam);
                let should_finish = {
                    let Ok(mut st) = keep.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if st.dragging {
                        st.cur_pt = POINT { x, y };
                        true
                    } else {
                        false
                    }
                };
                if should_finish {
                    finish_selection_rc(&keep);
                }
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let notify = keep.try_borrow().map(|st| st.notify_hwnd).ok();
                if let Some(n) = notify {
                    post_cancel_handles(hwnd, n);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                if wparam.0 as u16 == VK_ESCAPE.0 {
                    let action = {
                        let Ok(mut st) = keep.try_borrow_mut() else {
                            return LRESULT(0);
                        };
                        if st.dropdown_open {
                            st.dropdown_open = false;
                            None
                        } else {
                            Some(st.notify_hwnd)
                        }
                    };
                    if let Some(notify) = action {
                        post_cancel_handles(hwnd, notify);
                    } else {
                        let _ = InvalidateRect(Some(hwnd), None, false);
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

pub fn _unused_pt2() {}
