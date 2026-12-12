// D:\Codex Project\QuickLensTranslate\rust\src\ui\overlay.rs
// Language: Rust | File: rust/src/ui/overlay.rs | Runtime: Win32 Direct2D/DirectWrite | Target: QuickLensTranslate

use crate::ui::d2d::{
    color_argb, color_rgb, create_bitmap_from_encoded_bytes, create_bitmap_from_premul_bgra,
    create_brush, disable_dwm_rounding, dpi_scale_for_point, draw_text_line, point_in_rect,
    rounded_rect, D2dEngine, LayeredSurface,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;
use windows::core::{w, Interface};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_GRADIENT_STOP, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1LinearGradientBrush, ID2D1RenderTarget,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_C, VK_CONTROL, VK_ESCAPE, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, PostMessageW, RegisterClassW,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, CREATESTRUCTW, CS_DBLCLKS,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HWND_TOPMOST, SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE,
    WM_ACTIVATE, WM_APP, WM_CREATE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_OV_DISMISS: u32 = WM_APP + 120;
pub const WM_APP_OV_RETRY: u32 = WM_APP + 121;
pub const WM_APP_OV_TOGGLE_ORIG: u32 = WM_APP + 122;
pub const WM_APP_OV_COPY: u32 = WM_APP + 123;

const TIMER_ANIM_ID: usize = 9201;

#[derive(Clone, PartialEq, Eq)]
pub enum OverlayPhase {
    Loading,
    Translated,
    Error,
}

struct OverlayState {
    hwnd: HWND,
    notify_hwnd: HWND,
    toolbar_hwnd: HWND,
    toolbar_popup_hwnd: HWND,
    dc_target: ID2D1DCRenderTarget,
    surface: LayeredSurface,
    fmt_pill: IDWriteTextFormat,
    fmt_err_title: IDWriteTextFormat,
    fmt_err_body: IDWriteTextFormat,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: f32,
    ui_is_vi: bool,
    phase: OverlayPhase,
    showing_original: bool,
    orig_bitmap: Option<ID2D1Bitmap>,
    trans_bitmap: Option<ID2D1Bitmap>,
    error_message: String,
    start_anim: Instant,
    fade_start: Instant,
    mouse_x: f32,
    mouse_y: f32,
    retry_btn_rect: D2D_RECT_F,
    close_btn_rect: D2D_RECT_F,
}

pub struct OverlayWindow {
    inner: Rc<RefCell<OverlayState>>,
}

impl OverlayWindow {
    pub fn new(
        d2d: Rc<D2dEngine>,
        notify_hwnd: HWND,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        orig_premul_bgra: &[u8],
        ui_is_vi: bool,
    ) -> Result<Self, String> {
        register_overlay_class();

        let scale = dpi_scale_for_point(x + w / 2, y + h / 2);
        let fmt_pill = d2d.create_text_format(12.0 * scale, false, true, true, true, false)?;
        let fmt_err_title = d2d.create_text_format(13.0 * scale, true, false, false, true, false)?;
        let fmt_err_body = d2d.create_text_format(11.5 * scale, false, false, false, false, true)?;

        let dc_target = d2d.create_dc_render_target()?;
        let surface = LayeredSurface::new(w, h)?;
        let rt: ID2D1RenderTarget = dc_target.cast().unwrap();
        let orig_bmp =
            create_bitmap_from_premul_bgra(&rt, w as u32, h as u32, orig_premul_bgra).ok();

        let now = Instant::now();
        let inner = Rc::new(RefCell::new(OverlayState {
            hwnd: HWND::default(),
            notify_hwnd,
            toolbar_hwnd: HWND::default(),
            toolbar_popup_hwnd: HWND::default(),
            dc_target,
            surface,
            fmt_pill,
            fmt_err_title,
            fmt_err_body,
            x,
            y,
            w,
            h,
            scale,
            ui_is_vi,
            phase: OverlayPhase::Loading,
            showing_original: false,
            orig_bitmap: orig_bmp,
            trans_bitmap: None,
            error_message: String::new(),
            start_anim: now,
            fade_start: now,
            mouse_x: -1.0,
            mouse_y: -1.0,
            retry_btn_rect: D2D_RECT_F::default(),
            close_btn_rect: D2D_RECT_F::default(),
        }));

        let raw_ptr = Rc::into_raw(inner.clone()) as isize;
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("QuickLensInPlaceOverlay"),
                w!("QuickLensOverlay"),
                WS_POPUP,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(hinst.into()),
                Some(raw_ptr as *const core::ffi::c_void),
            )
        }
        .map_err(|e| format!("CreateWindowExW(Overlay) failed: {e}"))?;

        disable_dwm_rounding(hwnd);
        {
            let st = inner.borrow_mut();
            let mut st_mut = st;
            st_mut.hwnd = hwnd;
            render_overlay(&mut st_mut);
        }

        unsafe {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetTimer(Some(hwnd), TIMER_ANIM_ID, 16, None);
        }

        Ok(Self { inner })
    }

    pub fn set_peer_toolbar(&self, toolbar_hwnd: HWND, toolbar_popup_hwnd: HWND) {
        let mut st = self.inner.borrow_mut();
        st.toolbar_hwnd = toolbar_hwnd;
        st.toolbar_popup_hwnd = toolbar_popup_hwnd;
    }

    pub fn set_loading(&self) {
        let hwnd = {
            let mut st = self.inner.borrow_mut();
            st.phase = OverlayPhase::Loading;
            st.showing_original = false;
            st.error_message.clear();
            st.start_anim = Instant::now();
            render_overlay(&mut st);
            st.hwnd
        };
        unsafe {
            let _ = SetTimer(Some(hwnd), TIMER_ANIM_ID, 16, None);
        }
    }

    pub fn set_translated_image(&self, png_bytes: &[u8]) -> Result<(), String> {
        let hwnd = {
            let mut st = self.inner.borrow_mut();
            let rt: ID2D1RenderTarget = st.dc_target.cast().unwrap();
            let (bmp, _, _) = create_bitmap_from_encoded_bytes(&rt, png_bytes)?;
            st.trans_bitmap = Some(bmp);
            st.phase = OverlayPhase::Translated;
            st.showing_original = false;
            st.fade_start = Instant::now();
            render_overlay(&mut st);
            st.hwnd
        };
        unsafe {
            let _ = SetTimer(Some(hwnd), TIMER_ANIM_ID, 16, None);
        }
        Ok(())
    }

    pub fn set_error(&self, error: &str) {
        let hwnd = {
            let mut st = self.inner.borrow_mut();
            st.phase = OverlayPhase::Error;
            st.error_message = error.to_string();
            render_overlay(&mut st);
            st.hwnd
        };
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_ANIM_ID);
        }
    }

    pub fn set_showing_original(&self, show_orig: bool) {
        let hwnd = {
            let mut st = self.inner.borrow_mut();
            st.showing_original = show_orig;
            st.fade_start = Instant::now();
            render_overlay(&mut st);
            st.hwnd
        };
        unsafe {
            let _ = SetTimer(Some(hwnd), TIMER_ANIM_ID, 16, None);
        }
    }

    pub fn close(&self) {
        let hwnd = self.inner.borrow().hwnd;
        if !hwnd.is_invalid() && !hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_ANIM_ID);
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

fn render_overlay(st: &mut OverlayState) {
    if st.surface.bind_and_begin(&st.dc_target).is_err() {
        return;
    }
    let rt: ID2D1RenderTarget = st.dc_target.cast().unwrap();
    let s = st.scale;
    let w = st.w as f32;
    let h = st.h as f32;
    let full = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };

    st.retry_btn_rect = D2D_RECT_F::default();
    st.close_btn_rect = D2D_RECT_F::default();

    match st.phase {
        OverlayPhase::Loading => {
            if let Some(orig) = st.orig_bitmap.as_ref() {
                unsafe {
                    rt.DrawBitmap(
                        orig,
                        Some(&full),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
            }
            if let Ok(dim) = create_brush(&rt, color_argb(0x440F172A)) {
                unsafe { rt.FillRectangle(&full, &dim) };
            }

            // Diagonal scanning shimmer band
            let elapsed = st.start_anim.elapsed().as_secs_f32();
            let cycle = (elapsed % 1.4) / 1.4;
            let band_x = -0.35 * w + cycle * (w * 1.7);
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_argb(0x0038BDF8),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.5,
                    color: color_argb(0x4238BDF8),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_argb(0x0038BDF8),
                },
            ];
            if let Ok(stop_col) =
                unsafe { rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
            {
                let mut props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
                props.startPoint.X = band_x - 80.0 * s;
                props.startPoint.Y = 0.0;
                props.endPoint.X = band_x + 80.0 * s;
                props.endPoint.Y = h * 0.65;
                let grad: Result<ID2D1LinearGradientBrush, _> =
                    unsafe { rt.CreateLinearGradientBrush(&props, None, &stop_col) };
                if let Ok(gb) = grad {
                    unsafe { rt.FillRectangle(&full, &gb) };
                }
            }

            if let Ok(border) = create_brush(&rt, color_rgb(0x38BDF8, 0.9)) {
                unsafe { rt.DrawRectangle(&full, &border, 1.5, None) };
            }

            // Center Translating pill if region >= 115x44 px (matches LoadingBadge rule!)
            if st.w >= 115 && st.h >= 44 {
                let txt = if st.ui_is_vi {
                    "Đang dịch..."
                } else {
                    "Translating..."
                };
                let pw = (112.0 * s).min(w - 16.0);
                let ph = 30.0 * s;
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5;
                let pill_r = D2D_RECT_F {
                    left: px,
                    top: py,
                    right: px + pw,
                    bottom: py + ph,
                };
                if let (Ok(bg), Ok(bd), Ok(tx)) = (
                    create_brush(&rt, color_argb(0xE60F172A)),
                    create_brush(&rt, color_rgb(0x38BDF8, 0.75)),
                    create_brush(&rt, color_rgb(0xF8FAFC, 1.0)),
                ) {
                    let rr = rounded_rect(pill_r, 15.0 * s);
                    unsafe {
                        rt.FillRoundedRectangle(&rr, &bg);
                        rt.DrawRoundedRectangle(&rr, &bd, 1.0, None);
                    }
                    draw_text_line(&rt, txt, &st.fmt_pill, pill_r, &tx);
                }
            }
        }
        OverlayPhase::Translated => {
            let fade_ms = if st.showing_original { 150.0 } else { 220.0 };
            let t = (st.fade_start.elapsed().as_secs_f32() * 1000.0 / fade_ms).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);

            if st.showing_original {
                if let Some(tr) = st.trans_bitmap.as_ref() {
                    unsafe {
                        rt.DrawBitmap(
                            tr,
                            Some(&full),
                            1.0 - ease,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                }
                if let Some(orig) = st.orig_bitmap.as_ref() {
                    unsafe {
                        rt.DrawBitmap(
                            orig,
                            Some(&full),
                            ease,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                }
            } else {
                if let Some(orig) = st.orig_bitmap.as_ref() {
                    unsafe {
                        rt.DrawBitmap(
                            orig,
                            Some(&full),
                            1.0 - ease,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                }
                if let Some(tr) = st.trans_bitmap.as_ref() {
                    unsafe {
                        rt.DrawBitmap(
                            tr,
                            Some(&full),
                            ease,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                }
            }

            if let Ok(bd) = create_brush(&rt, color_rgb(0x38BDF8, 0.45)) {
                unsafe { rt.DrawRectangle(&full, &bd, 1.0, None) };
            }
        }
        OverlayPhase::Error => {
            if let (Ok(bg), Ok(bd)) = (
                create_brush(&rt, color_argb(0xF20F172A)),
                create_brush(&rt, color_rgb(0xEF4444, 0.75)),
            ) {
                unsafe {
                    rt.FillRectangle(&full, &bg);
                    rt.DrawRectangle(&full, &bd, 1.5, None);
                }
            }

            let pad = 12.0 * s;
            let title_r = D2D_RECT_F {
                left: pad,
                top: pad,
                right: (w - pad).max(pad + 20.0),
                bottom: pad + 24.0 * s,
            };
            let title_txt = if st.ui_is_vi {
                "Không thể dịch vùng này"
            } else {
                "Translation failed"
            };
            if let Ok(title_b) = create_brush(&rt, color_rgb(0xF87171, 1.0)) {
                draw_text_line(&rt, title_txt, &st.fmt_err_title, title_r, &title_b);
            }

            let btn_h = 28.0 * s;
            let retry_w = 88.0 * s;
            let close_w = 72.0 * s;
            let btn_top = (h - pad - btn_h).max(title_r.bottom + 8.0 * s);

            let body_r = D2D_RECT_F {
                left: pad,
                top: title_r.bottom + 4.0 * s,
                right: (w - pad).max(pad + 20.0),
                bottom: (btn_top - 8.0 * s).max(title_r.bottom + 18.0 * s),
            };
            if let Ok(body_b) = create_brush(&rt, color_rgb(0xCBD5E1, 1.0)) {
                draw_text_line(&rt, &st.error_message, &st.fmt_err_body, body_r, &body_b);
            }

            let retry_r = D2D_RECT_F {
                left: pad,
                top: btn_top,
                right: (pad + retry_w).min(w - pad),
                bottom: (btn_top + btn_h).min(h - 4.0),
            };
            let close_r = D2D_RECT_F {
                left: retry_r.right + 8.0 * s,
                top: btn_top,
                right: (retry_r.right + 8.0 * s + close_w).min(w - pad),
                bottom: (btn_top + btn_h).min(h - 4.0),
            };
            st.retry_btn_rect = retry_r;
            st.close_btn_rect = close_r;

            let hov_r = point_in_rect(st.mouse_x, st.mouse_y, retry_r);
            let hov_c = point_in_rect(st.mouse_x, st.mouse_y, close_r);

            if let (Ok(rf), Ok(rb), Ok(tw)) = (
                create_brush(&rt, color_rgb(if hov_r { 0x0369A1 } else { 0x0284C7 }, 1.0)),
                create_brush(&rt, color_rgb(0x38BDF8, 1.0)),
                create_brush(&rt, color_rgb(0xF8FAFC, 1.0)),
            ) {
                let rr = rounded_rect(retry_r, 7.0 * s);
                unsafe {
                    rt.FillRoundedRectangle(&rr, &rf);
                    rt.DrawRoundedRectangle(&rr, &rb, 1.0, None);
                }
                let rtxt = if st.ui_is_vi { "Thử lại" } else { "Retry" };
                draw_text_line(&rt, rtxt, &st.fmt_pill, retry_r, &tw);
            }
            if close_r.right > close_r.left + 12.0 {
                if let (Ok(cf), Ok(cb), Ok(tm)) = (
                    create_brush(&rt, color_rgb(if hov_c { 0x334155 } else { 0x1E293B }, 1.0)),
                    create_brush(&rt, color_rgb(0x475569, 1.0)),
                    create_brush(&rt, color_rgb(0xE2E8F0, 1.0)),
                ) {
                    let rr = rounded_rect(close_r, 7.0 * s);
                    unsafe {
                        rt.FillRoundedRectangle(&rr, &cf);
                        rt.DrawRoundedRectangle(&rr, &cb, 1.0, None);
                    }
                    let ctxt = if st.ui_is_vi { "Đóng" } else { "Close" };
                    draw_text_line(&rt, ctxt, &st.fmt_pill, close_r, &tm);
                }
            }
        }
    }

    st.surface
        .end_and_present(&st.dc_target, st.hwnd, st.x, st.y, 255);
}

fn signed_lo_hi(lp: LPARAM) -> (f32, f32) {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

fn register_overlay_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("QuickLensInPlaceOverlay"),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });
}

unsafe extern "system" fn overlay_wnd_proc(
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

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<OverlayState>;
    if !ptr.is_null() {
        let rc: Rc<RefCell<OverlayState>> = Rc::from_raw(ptr);
        let keep = rc.clone();
        std::mem::forget(rc);

        match msg {
            WM_TIMER => {
                if wparam.0 == TIMER_ANIM_ID {
                    let kill = if let Ok(mut st) = keep.try_borrow_mut() {
                        match st.phase {
                            OverlayPhase::Loading => {
                                render_overlay(&mut st);
                                false
                            }
                            OverlayPhase::Translated => {
                                let fade_ms = if st.showing_original { 150.0 } else { 220.0 };
                                let elapsed = st.fade_start.elapsed().as_secs_f32() * 1000.0;
                                render_overlay(&mut st);
                                elapsed >= fade_ms
                            }
                            OverlayPhase::Error => true,
                        }
                    } else {
                        false
                    };
                    if kill {
                        let _ = KillTimer(Some(hwnd), TIMER_ANIM_ID);
                    }
                    return LRESULT(0);
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = signed_lo_hi(lparam);
                if let Ok(mut st) = keep.try_borrow_mut() {
                    if st.phase == OverlayPhase::Error {
                        st.mouse_x = x;
                        st.mouse_y = y;
                        render_overlay(&mut st);
                    }
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (x, y) = signed_lo_hi(lparam);
                let action = keep.try_borrow().ok().and_then(|st| {
                    if st.phase == OverlayPhase::Error {
                        if point_in_rect(x, y, st.retry_btn_rect) {
                            Some((st.notify_hwnd, WM_APP_OV_RETRY))
                        } else if point_in_rect(x, y, st.close_btn_rect) {
                            Some((st.notify_hwnd, WM_APP_OV_DISMISS))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                if let Some((notify, m)) = action {
                    let _ = PostMessageW(Some(notify), m, WPARAM(0), LPARAM(0));
                }
                return LRESULT(0);
            }
            WM_LBUTTONDBLCLK => {
                let notify_opt = keep.try_borrow().ok().and_then(|st| {
                    if st.phase == OverlayPhase::Translated {
                        Some(st.notify_hwnd)
                    } else {
                        None
                    }
                });
                if let Some(notify) = notify_opt {
                    let _ = PostMessageW(Some(notify), WM_APP_OV_TOGGLE_ORIG, WPARAM(0), LPARAM(0));
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let action = keep.try_borrow().ok().and_then(|st| {
                    if vk == VK_ESCAPE.0 {
                        Some((st.notify_hwnd, WM_APP_OV_DISMISS))
                    } else if vk == VK_SPACE.0 && st.phase == OverlayPhase::Translated {
                        Some((st.notify_hwnd, WM_APP_OV_TOGGLE_ORIG))
                    } else if vk == VK_C.0 && (GetKeyState(VK_CONTROL.0 as i32) < 0) {
                        Some((st.notify_hwnd, WM_APP_OV_COPY))
                    } else {
                        None
                    }
                });
                if let Some((notify, m)) = action {
                    let _ = PostMessageW(Some(notify), m, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
            }
            WM_ACTIVATE => {
                let state = (wparam.0 & 0xFFFF) as u32;
                if state == WA_INACTIVE {
                    let other = HWND(lparam.0 as *mut core::ffi::c_void);
                    let dismiss_notify = keep.try_borrow().ok().and_then(|st| {
                        let is_peer = other == st.toolbar_hwnd
                            || other == st.toolbar_popup_hwnd
                            || other == st.hwnd;
                        if !is_peer {
                            Some(st.notify_hwnd)
                        } else {
                            None
                        }
                    });
                    if let Some(notify) = dismiss_notify {
                        let _ = PostMessageW(Some(notify), WM_APP_OV_DISMISS, WPARAM(0), LPARAM(0));
                    }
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
