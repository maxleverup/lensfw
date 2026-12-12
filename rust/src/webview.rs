// D:\Codex Project\QuickLensTranslate\rust\src\webview.rs
// Language: Rust | File: rust/src/webview.rs | Runtime: Win32 Native + WebView2 COM | Target: lensFW

use crate::capture::normalize_to_png;
use crate::config::{to_wide_null, wide_ptr_to_string, AppConfig};
use crate::script::{
    build_reset_upload_state_script, build_translate_url, build_upload_image_script,
    is_matching_translate_images_url, CLEAR_EXISTING_IMAGE_SCRIPT, DOCUMENT_INIT_SCRIPT,
    PAGE_PROBE_SCRIPT, READ_EXTRACTED_IMAGE_SCRIPT, READ_EXTRACTED_TEXT_SCRIPT,
    START_EXTRACT_TRANSLATED_IMAGE_SCRIPT, START_EXTRACT_TRANSLATED_TEXT_SCRIPT,
    TRIM_CHROME_CSS_SCRIPT,
};
use crate::tiny_codec::{
    base64_decode, base64_encode, json_unquote, obj_bool, obj_str, obj_usize, parse_json_object,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2_4,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DownloadStartingEventHandler, ExecuteScriptCompletedHandler, NavigationCompletedEventHandler,
};
use windows::core::{w, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, KillTimer, PostMessageW,
    RegisterClassW, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowPos,
    SetWindowTextW, ShowWindow, CS_HREDRAW, CS_VREDRAW, HWND_TOP, LWA_ALPHA, SET_WINDOW_POS_FLAGS,
    SWP_NOACTIVATE, SW_SHOW, SW_SHOWNOACTIVATE, WM_APP, WM_DESTROY, WM_SIZE, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
};

const TIMER_PROBE_ID: usize = 9001;
const PROBE_INTERVAL_MS: u32 = 150;
const WM_APP_IMAGE_NORMALIZED: u32 = WM_APP + 210;

#[derive(Clone, Debug)]
pub struct TranslationOutput {
    pub request_id: u64,
    pub success: bool,
    pub status: String,
    pub target_language: String,
    pub translated_png: Vec<u8>,
    pub translated_width: u32,
    pub translated_height: u32,
    pub extracted_text: String,
    pub page_url: String,
    pub webview_visible: bool,
    pub error: Option<String>,
}

struct ProbeResult {
    url: String,
    is_consent_or_captcha: bool,
    has_image_input: bool,
    has_blob_or_data_image: bool,
    dynamic_image_count: usize,
    non_input_dynamic_image_count: usize,
    non_input_blob_count: usize,
    canvas_count: usize,
    has_switch: bool,
    has_download_button: bool,
    has_copy_or_download: bool,
    has_clear_image: bool,
    has_progress: bool,
}

impl ProbeResult {
    fn from_json(raw: &str) -> Option<Self> {
        let p = parse_json_object(raw)?;
        Some(Self {
            url: obj_str(&p, "url").unwrap_or("").to_string(),
            is_consent_or_captcha: obj_bool(&p, "isConsentOrCaptcha").unwrap_or(false),
            has_image_input: obj_bool(&p, "hasImageInput").unwrap_or(false),
            has_blob_or_data_image: obj_bool(&p, "hasBlobOrDataImage").unwrap_or(false),
            dynamic_image_count: obj_usize(&p, "dynamicImageCount").unwrap_or(0),
            non_input_dynamic_image_count: obj_usize(&p, "nonInputDynamicImageCount").unwrap_or(0),
            non_input_blob_count: obj_usize(&p, "nonInputBlobCount").unwrap_or(0),
            canvas_count: obj_usize(&p, "canvasCount").unwrap_or(0),
            has_switch: obj_bool(&p, "hasSwitch").unwrap_or(false),
            has_download_button: obj_bool(&p, "hasDownloadButton").unwrap_or(false),
            has_copy_or_download: obj_bool(&p, "hasCopyOrDownload").unwrap_or(false),
            has_clear_image: obj_bool(&p, "hasClearImage").unwrap_or(false),
            has_progress: obj_bool(&p, "hasProgress").unwrap_or(false),
        })
    }
}

struct UploadResponse {
    ok: bool,
    reason: String,
}

impl UploadResponse {
    fn from_json(raw: &str) -> Option<Self> {
        let p = parse_json_object(raw)?;
        Some(Self {
            ok: obj_bool(&p, "ok").unwrap_or(false),
            reason: obj_str(&p, "reason").unwrap_or("").to_string(),
        })
    }
}

struct ExtractImagePayload {
    ok: bool,
    data_url: String,
    error: String,
}

impl ExtractImagePayload {
    fn from_json(raw: &str) -> Option<Self> {
        let p = parse_json_object(raw)?;
        Some(Self {
            ok: obj_bool(&p, "ok").unwrap_or(false),
            data_url: obj_str(&p, "dataUrl").unwrap_or("").to_string(),
            error: obj_str(&p, "error").unwrap_or("").to_string(),
        })
    }
}

struct ExtractTextPayload {
    text: String,
}

impl ExtractTextPayload {
    fn from_json(raw: &str) -> Option<Self> {
        let p = parse_json_object(raw)?;
        Some(Self {
            text: obj_str(&p, "text").unwrap_or("").to_string(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JobPhase {
    WaitEnvironment,
    WaitNavigation,
    ClearPrevious,
    WaitReadyForUpload,
    WaitUploadAck,
    WaitResult,
    WaitExtractImage,
    WaitExtractText,
    DecodingOffThread,
}

struct ActiveJob {
    request_id: u64,
    target_language: String,
    source_png: Vec<u8>,
    phase: JobPhase,
    started_at: Instant,
    upload_at: Option<Instant>,
    text_extract_at: Option<Instant>,
    deadline: Instant,
    in_flight_script: bool,
    trim_injected: bool,
    clear_ticks: u32,
    stable_ready_hits: u32,
    renavigate_attempts: u32,
    extracted_text: String,
    page_url: String,
    webview_visible: bool,
    last_trace: String,
    decoded_payload: Option<NormalizedPayload>,
}

struct NormalizedPayload {
    request_id: u64,
    result: Result<(Vec<u8>, u32, u32), String>,
}

struct Inner {
    host_hwnd: HWND,
    notify_hwnd: HWND,
    notify_msg: u32,
    controller: Option<ICoreWebView2Controller>,
    webview: Option<ICoreWebView2>,
    initializing: bool,
    prewarm_language: Option<String>,
    host_visible_to_user: bool,
    active_job: Option<ActiveJob>,
    completed_result: Option<TranslationOutput>,
    next_request_id: u64,
}

pub struct WebViewTranslator {
    inner: Rc<RefCell<Inner>>,
}

impl WebViewTranslator {
    pub fn new(notify_hwnd: HWND, notify_msg: u32) -> Result<Self, String> {
        register_host_class();
        let inner = Rc::new(RefCell::new(Inner {
            host_hwnd: HWND::default(),
            notify_hwnd,
            notify_msg,
            controller: None,
            webview: None,
            initializing: false,
            prewarm_language: None,
            host_visible_to_user: false,
            active_job: None,
            completed_result: None,
            next_request_id: 1,
        }));

        let raw_ptr = Rc::into_raw(inner.clone()) as isize;
        let title = to_wide_null("lensFW — Verification");
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                w!("lensFWWebViewHost"),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                -32000,
                -32000,
                1280,
                900,
                None,
                None,
                Some(hinst.into()),
                Some(raw_ptr as *const core::ffi::c_void),
            )
        }
        .map_err(|e| format!("CreateWindowExW(lensFWWebViewHost) failed: {e}"))?;

        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        inner.borrow_mut().host_hwnd = hwnd;
        Ok(Self { inner })
    }

    pub fn prewarm(&self, target_language: &str) {
        let mut st = self.inner.borrow_mut();
        st.prewarm_language = Some(target_language.to_string());
        let already_ready = st.webview.is_some();
        let initializing = st.initializing;
        drop(st);

        if already_ready {
            self.navigate_if_needed(target_language);
        } else if !initializing {
            self.begin_init();
        }
    }

    pub fn cancel_current(&self) {
        let (host, should_hide) = {
            let mut st = self.inner.borrow_mut();
            st.active_job = None;
            let hide = st.host_visible_to_user;
            st.host_visible_to_user = false;
            (st.host_hwnd, hide)
        };
        if should_hide {
            hide_host_window(host);
        }
        let _ = unsafe { KillTimer(Some(host), TIMER_PROBE_ID) };
    }

    pub fn start_translate(
        &self,
        source_png: Vec<u8>,
        target_language: &str,
        timeout_secs: u64,
    ) -> u64 {
        let mut st = self.inner.borrow_mut();
        let req_id = st.next_request_id;
        st.next_request_id += 1;
        st.completed_result = None;
        let host = st.host_hwnd;
        let has_webview = st.webview.is_some();
        let is_init = st.initializing;
        let now = Instant::now();

        st.active_job = Some(ActiveJob {
            request_id: req_id,
            target_language: target_language.to_string(),
            source_png,
            phase: if has_webview {
                JobPhase::WaitNavigation
            } else {
                JobPhase::WaitEnvironment
            },
            started_at: now,
            upload_at: None,
            text_extract_at: None,
            deadline: now + Duration::from_secs(timeout_secs.max(10)),
            in_flight_script: false,
            trim_injected: false,
            clear_ticks: 0,
            stable_ready_hits: 0,
            renavigate_attempts: 0,
            extracted_text: String::new(),
            page_url: String::new(),
            webview_visible: false,
            last_trace: String::new(),
            decoded_payload: None,
        });
        drop(st);

        unsafe {
            let _ = SetTimer(Some(host), TIMER_PROBE_ID, PROBE_INTERVAL_MS, None);
        }

        if has_webview {
            prepare_page_for_job_inner(&self.inner);
        } else if !is_init {
            self.begin_init();
        }

        req_id
    }

    pub fn take_completed(&self) -> Option<TranslationOutput> {
        self.inner.borrow_mut().completed_result.take()
    }

    fn begin_init(&self) {
        let mut st = self.inner.borrow_mut();
        if st.initializing || st.webview.is_some() {
            return;
        }
        st.initializing = true;
        let host_hwnd = st.host_hwnd;
        drop(st);

        let user_data_dir = AppConfig::webview_user_data_dir();
        let _ = std::fs::create_dir_all(&user_data_dir);
        let user_data_wide = to_wide_null(&user_data_dir.to_string_lossy());
        let inner_weak = Rc::downgrade(&self.inner);

        let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |hr, env_opt| {
                let Some(inner_rc) = inner_weak.upgrade() else {
                    return Ok(());
                };
                if let Err(e) = hr {
                    finish_with_error(&inner_rc, format!("WebView2 environment failed: {e}"));
                    return Ok(());
                }
                let Some(env) = env_opt else {
                    finish_with_error(&inner_rc, "WebView2 returned null environment".to_string());
                    return Ok(());
                };

                let inner_weak2 = Rc::downgrade(&inner_rc);
                let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |hr2, ctrl_opt| {
                        let Some(inner_rc2) = inner_weak2.upgrade() else {
                            return Ok(());
                        };
                        if let Err(e) = hr2 {
                            finish_with_error(
                                &inner_rc2,
                                format!("WebView2 controller failed: {e}"),
                            );
                            return Ok(());
                        }
                        let Some(ctrl) = ctrl_opt else {
                            finish_with_error(
                                &inner_rc2,
                                "WebView2 returned null controller".to_string(),
                            );
                            return Ok(());
                        };

                        on_controller_created(&inner_rc2, ctrl);
                        Ok(())
                    },
                ));

                let create_res =
                    unsafe { env.CreateCoreWebView2Controller(host_hwnd, &ctrl_handler) };
                if let Err(e) = create_res {
                    finish_with_error(
                        &inner_rc,
                        format!("CreateCoreWebView2Controller failed: {e}"),
                    );
                }
                Ok(())
            },
        ));

        let res = unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                PCWSTR(user_data_wide.as_ptr()),
                None,
                &env_handler,
            )
        };
        if let Err(e) = res {
            finish_with_error(&self.inner, format!("WebView2 Runtime init failed: {e}"));
        }
    }

    fn navigate_if_needed(&self, target_language: &str) {
        let webview = {
            let st = self.inner.borrow();
            st.webview.clone()
        };
        let Some(wv) = webview else { return };
        let current = current_webview_url(&wv);
        if !is_matching_translate_images_url(&current, target_language) {
            let url = build_translate_url(target_language);
            let url_w = to_wide_null(&url);
            let _ = unsafe { wv.Navigate(PCWSTR(url_w.as_ptr())) };
        }
    }
}

fn on_controller_created(inner_rc: &Rc<RefCell<Inner>>, ctrl: ICoreWebView2Controller) {
    let host_hwnd = inner_rc.borrow().host_hwnd;
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(host_hwnd, &mut rc);
        let _ = ctrl.SetBounds(rc);
        let _ = ctrl.SetIsVisible(true);
    }

    let webview = match unsafe { ctrl.CoreWebView2() } {
        Ok(w) => w,
        Err(e) => {
            finish_with_error(inner_rc, format!("CoreWebView2() failed: {e}"));
            return;
        }
    };

    unsafe {
        if let Ok(settings) = webview.Settings() {
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetAreDefaultContextMenusEnabled(false);
            let _ = settings.SetAreDevToolsEnabled(false);
        }
    }

    let init_wide = to_wide_null(DOCUMENT_INIT_SCRIPT);
    let init_handler =
        AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = webview
            .AddScriptToExecuteOnDocumentCreated(PCWSTR(init_wide.as_ptr()), &init_handler);
    }

    if let Ok(wv4) = webview.cast::<ICoreWebView2_4>() {
        let dl_handler = DownloadStartingEventHandler::create(Box::new(|_, args_opt| {
            if let Some(args) = args_opt {
                unsafe {
                    let _ = args.SetCancel(true);
                    let _ = args.SetHandled(true);
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            let _ = wv4.add_DownloadStarting(&dl_handler, &mut token);
        }
    }

    let weak_nav = Rc::downgrade(inner_rc);
    let nav_handler = NavigationCompletedEventHandler::create(Box::new(move |sender_opt, _| {
        let Some(rc_ref) = weak_nav.upgrade() else {
            return Ok(());
        };
        if let Some(wv) = sender_opt {
            let css_w = to_wide_null(TRIM_CHROME_CSS_SCRIPT);
            let noop = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
            unsafe {
                let _ = wv.ExecuteScript(PCWSTR(css_w.as_ptr()), &noop);
            }
        }
        let mut st = rc_ref.borrow_mut();
        if let Some(job) = st.active_job.as_mut() {
            if job.phase == JobPhase::WaitNavigation {
                job.phase = JobPhase::WaitReadyForUpload;
            }
        }
        Ok(())
    }));
    let mut nav_token = 0i64;
    unsafe {
        let _ = webview.add_NavigationCompleted(&nav_handler, &mut nav_token);
    }

    let (prewarm_lang, has_active_job) = {
        let mut st = inner_rc.borrow_mut();
        st.initializing = false;
        st.controller = Some(ctrl);
        st.webview = Some(webview.clone());
        let has_job = st.active_job.is_some();
        let prewarm = st.prewarm_language.take();
        (prewarm, has_job)
    };

    if has_active_job {
        prepare_page_for_job_inner(inner_rc);
    } else if let Some(lang) = prewarm_lang {
        let url = build_translate_url(&lang);
        let url_w = to_wide_null(&url);
        unsafe {
            let _ = webview.Navigate(PCWSTR(url_w.as_ptr()));
        }
    }
}

fn prepare_page_for_job_inner(inner_rc: &Rc<RefCell<Inner>>) {
    let (wv_opt, target_lang, src_len) = {
        let st = inner_rc.borrow();
        let Some(job) = st.active_job.as_ref() else {
            return;
        };
        (
            st.webview.clone(),
            job.target_language.clone(),
            job.source_png.len(),
        )
    };

    let Some(wv) = wv_opt else { return };
    let current = current_webview_url(&wv);
    if is_matching_translate_images_url(&current, &target_lang) {
        let reset_script = build_reset_upload_state_script(src_len);
        let reset_w = to_wide_null(&reset_script);
        let clear_w = to_wide_null(CLEAR_EXISTING_IMAGE_SCRIPT);
        let noop1 = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        let noop2 = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            let _ = wv.ExecuteScript(PCWSTR(reset_w.as_ptr()), &noop1);
            let _ = wv.ExecuteScript(PCWSTR(clear_w.as_ptr()), &noop2);
        }
        if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
            job.phase = JobPhase::ClearPrevious;
            job.clear_ticks = 0;
        }
    } else {
        if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
            job.phase = JobPhase::WaitNavigation;
        }
        let url = build_translate_url(&target_lang);
        let url_w = to_wide_null(&url);
        unsafe {
            let _ = wv.Navigate(PCWSTR(url_w.as_ptr()));
        }
    }
}

fn current_webview_url(wv: &ICoreWebView2) -> String {
    let mut ptr = PWSTR::null();
    if unsafe { wv.Source(&mut ptr) }.is_ok() {
        let s = wide_ptr_to_string(ptr);
        unsafe {
            windows::Win32::System::Com::CoTaskMemFree(Some(ptr.0 as *const core::ffi::c_void));
        }
        s
    } else {
        String::new()
    }
}

fn on_probe_timer(inner_rc: &Rc<RefCell<Inner>>) {
    let (wv_opt, req_id, phase, in_flight) = {
        let mut st = inner_rc.borrow_mut();
        let wv_opt = st.webview.clone();
        let host = st.host_hwnd;
        let Some(job) = st.active_job.as_mut() else {
            let _ = unsafe { KillTimer(Some(host), TIMER_PROBE_ID) };
            return;
        };
        if Instant::now() > job.deadline {
            let secs = job.started_at.elapsed().as_secs();
            let trace = job.last_trace.clone();
            drop(st);
            finish_with_error(
                inner_rc,
                format!("Timed out waiting for Google Translate response ({secs}s). {trace}"),
            );
            return;
        }
        (wv_opt, job.request_id, job.phase, job.in_flight_script)
    };

    if in_flight {
        return;
    }

    match phase {
        JobPhase::WaitEnvironment | JobPhase::DecodingOffThread => return,
        JobPhase::ClearPrevious => {
            let mut st = inner_rc.borrow_mut();
            if let Some(job) = st.active_job.as_mut() {
                job.clear_ticks += 1;
                if job.clear_ticks >= 2 {
                    job.phase = JobPhase::WaitReadyForUpload;
                }
            }
            return;
        }
        JobPhase::WaitNavigation => {
            if let Some(wv) = wv_opt {
                let cur = current_webview_url(&wv);
                let mut st = inner_rc.borrow_mut();
                if let Some(job) = st.active_job.as_mut() {
                    if cur.contains("consent.google.")
                        || cur.contains("accounts.google.")
                        || is_matching_translate_images_url(&cur, &job.target_language)
                    {
                        drop(st);
                        run_page_probe(inner_rc, &wv, req_id);
                    }
                }
            }
            return;
        }
        JobPhase::WaitReadyForUpload | JobPhase::WaitResult => {
            if let Some(wv) = wv_opt {
                run_page_probe(inner_rc, &wv, req_id);
            }
        }
        JobPhase::WaitUploadAck => {}
        JobPhase::WaitExtractImage => {
            if let Some(wv) = wv_opt {
                poll_extract_image(inner_rc, &wv, req_id);
            }
        }
        JobPhase::WaitExtractText => {
            let ready = inner_rc
                .borrow()
                .active_job
                .as_ref()
                .and_then(|j| j.text_extract_at)
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(180));
            if ready {
                if let Some(wv) = wv_opt {
                    poll_extract_text(inner_rc, &wv, req_id);
                }
            }
        }
    }
}

fn run_page_probe(inner_rc: &Rc<RefCell<Inner>>, wv: &ICoreWebView2, req_id: u64) {
    if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
        job.in_flight_script = true;
    }

    let weak = Rc::downgrade(inner_rc);
    let wv_clone = wv.clone();
    let script_w = to_wide_null(PAGE_PROBE_SCRIPT);
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw_json| {
        let Some(rc_ref) = weak.upgrade() else {
            return Ok(());
        };
        {
            let mut st = rc_ref.borrow_mut();
            let Some(job) = st.active_job.as_mut() else {
                return Ok(());
            };
            if job.request_id != req_id {
                return Ok(());
            }
            job.in_flight_script = false;
        }

        if hr.is_err() {
            return Ok(());
        }
        let unquoted = unquote_js_result(&raw_json);
        let Some(probe) = ProbeResult::from_json(&unquoted) else {
            return Ok(());
        };

        let host_hwnd = rc_ref.borrow().host_hwnd;
        if probe.is_consent_or_captcha {
            let mut st = rc_ref.borrow_mut();
            if let Some(job) = st.active_job.as_mut() {
                job.webview_visible = true;
                job.page_url = probe.url;
                job.last_trace = "phase=ConsentOrCaptcha".to_string();
            }
            if !st.host_visible_to_user {
                st.host_visible_to_user = true;
                drop(st);
                show_host_for_verification(host_hwnd);
            }
            return Ok(());
        }

        {
            let mut st = rc_ref.borrow_mut();
            if st.host_visible_to_user {
                st.host_visible_to_user = false;
                hide_host_window(host_hwnd);
            }
            if let Some(job) = st.active_job.as_mut() {
                job.page_url = probe.url.clone();
                job.last_trace = format!(
                    "url={} imgIn={} imgs={} blobs={} can={} dl={} sw={} clear={} prog={}",
                    probe.url,
                    probe.has_image_input,
                    probe.dynamic_image_count,
                    probe.non_input_blob_count,
                    probe.canvas_count,
                    probe.has_download_button,
                    probe.has_switch,
                    probe.has_clear_image,
                    probe.has_progress
                );
            }
        }

        let (current_phase, target_lang, renav_count, upload_elapsed_secs) = {
            let st = rc_ref.borrow();
            let Some(j) = st.active_job.as_ref() else {
                return Ok(());
            };
            (
                j.phase,
                j.target_language.clone(),
                j.renavigate_attempts,
                j.upload_at.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0),
            )
        };

        if current_phase == JobPhase::WaitReadyForUpload || current_phase == JobPhase::WaitNavigation
        {
            if probe.has_image_input {
                perform_upload(&rc_ref, &wv_clone, req_id);
            } else if !is_matching_translate_images_url(&probe.url, &target_lang) && renav_count < 2
            {
                if let Some(job) = rc_ref.borrow_mut().active_job.as_mut() {
                    job.renavigate_attempts += 1;
                    job.phase = JobPhase::WaitNavigation;
                }
                let url = build_translate_url(&target_lang);
                let url_w = to_wide_null(&url);
                unsafe {
                    let _ = wv_clone.Navigate(PCWSTR(url_w.as_ptr()));
                }
            }
        } else if current_phase == JobPhase::WaitResult {
            let has_rendered_visual = probe.non_input_dynamic_image_count > 0
                || probe.non_input_blob_count > 0
                || probe.has_blob_or_data_image
                || probe.canvas_count > 0
                || probe.dynamic_image_count > 0;
            let has_controls =
                probe.has_download_button || probe.has_copy_or_download || probe.has_switch;
            let finished = !probe.has_progress;
            let ready_controls = has_rendered_visual && has_controls && finished;
            let ready_no_text =
                has_rendered_visual && probe.has_clear_image && finished && upload_elapsed_secs > 5.5;

            if ready_controls || ready_no_text {
                let extract_now = {
                    let mut st = rc_ref.borrow_mut();
                    if let Some(job) = st.active_job.as_mut() {
                        job.stable_ready_hits += 1;
                        job.stable_ready_hits >= 2 || ready_no_text
                    } else {
                        false
                    }
                };
                if extract_now {
                    start_extraction(&rc_ref, &wv_clone, req_id);
                }
            } else if let Some(job) = rc_ref.borrow_mut().active_job.as_mut() {
                job.stable_ready_hits = 0;
            }
        }

        Ok(())
    }));

    if unsafe { wv.ExecuteScript(PCWSTR(script_w.as_ptr()), &handler) }.is_err() {
        if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
            job.in_flight_script = false;
        }
    }
}

fn perform_upload(inner_rc: &Rc<RefCell<Inner>>, wv: &ICoreWebView2, req_id: u64) {
    let source_png = {
        let mut st = inner_rc.borrow_mut();
        let Some(job) = st.active_job.as_mut() else {
            return;
        };
        if !job.trim_injected {
            job.trim_injected = true;
            let css_w = to_wide_null(TRIM_CHROME_CSS_SCRIPT);
            let noop = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
            unsafe {
                let _ = wv.ExecuteScript(PCWSTR(css_w.as_ptr()), &noop);
            }
        }
        let reset_script = build_reset_upload_state_script(job.source_png.len());
        let reset_w = to_wide_null(&reset_script);
        let noop = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            let _ = wv.ExecuteScript(PCWSTR(reset_w.as_ptr()), &noop);
        }
        job.phase = JobPhase::WaitUploadAck;
        job.in_flight_script = true;
        job.source_png.clone()
    };

    let b64 = base64_encode(&source_png);
    let upload_script = build_upload_image_script(&b64);
    let upload_w = to_wide_null(&upload_script);

    let weak = Rc::downgrade(inner_rc);
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw_json| {
        let Some(rc_ref) = weak.upgrade() else {
            return Ok(());
        };
        let raw_str = unquote_js_result(&raw_json);
        let mut st = rc_ref.borrow_mut();
        let Some(job) = st.active_job.as_mut() else {
            return Ok(());
        };
        if job.request_id != req_id {
            return Ok(());
        }
        job.in_flight_script = false;
        if hr.is_err() {
            drop(st);
            finish_with_error(&rc_ref, "Upload ExecuteScript failed".to_string());
            return Ok(());
        }
        if let Some(resp) = UploadResponse::from_json(&raw_str) {
            if !resp.ok {
                drop(st);
                finish_with_error(
                    &rc_ref,
                    format!("Google Translate upload rejected: {}", resp.reason),
                );
                return Ok(());
            }
        }
        job.upload_at = Some(Instant::now());
        job.stable_ready_hits = 0;
        job.phase = JobPhase::WaitResult;
        Ok(())
    }));

    if unsafe { wv.ExecuteScript(PCWSTR(upload_w.as_ptr()), &handler) }.is_err() {
        if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
            job.in_flight_script = false;
            job.phase = JobPhase::WaitReadyForUpload;
        }
    }
}

fn start_extraction(inner_rc: &Rc<RefCell<Inner>>, wv: &ICoreWebView2, req_id: u64) {
    {
        let mut st = inner_rc.borrow_mut();
        let Some(job) = st.active_job.as_mut() else {
            return;
        };
        if job.request_id != req_id {
            return;
        }
        job.phase = JobPhase::WaitExtractImage;
    }

    let img_w = to_wide_null(START_EXTRACT_TRANSLATED_IMAGE_SCRIPT);
    let txt_w = to_wide_null(START_EXTRACT_TRANSLATED_TEXT_SCRIPT);
    let noop1 = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    let noop2 = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = wv.ExecuteScript(PCWSTR(img_w.as_ptr()), &noop1);
        let _ = wv.ExecuteScript(PCWSTR(txt_w.as_ptr()), &noop2);
    }
}

fn poll_extract_image(inner_rc: &Rc<RefCell<Inner>>, wv: &ICoreWebView2, req_id: u64) {
    if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
        job.in_flight_script = true;
    }
    let weak = Rc::downgrade(inner_rc);
    let read_w = to_wide_null(READ_EXTRACTED_IMAGE_SCRIPT);

    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw_json| {
        let Some(rc_ref) = weak.upgrade() else {
            return Ok(());
        };
        let raw = unquote_js_result(&raw_json);
        {
            let mut st = rc_ref.borrow_mut();
            let Some(job) = st.active_job.as_mut() else {
                return Ok(());
            };
            if job.request_id != req_id {
                return Ok(());
            }
            job.in_flight_script = false;
        }

        if hr.is_err() || raw == "pending" || raw.is_empty() {
            return Ok(());
        }

        let Some(payload) = ExtractImagePayload::from_json(&raw) else {
            finish_with_error(&rc_ref, format!("Invalid extracted image JSON: {raw}"));
            return Ok(());
        };

        if !payload.ok || payload.data_url.is_empty() {
            let err = if payload.error.is_empty() {
                "Google Translate returned no image.".to_string()
            } else {
                payload.error
            };
            finish_with_error(&rc_ref, err);
            return Ok(());
        }

        let host_hwnd = rc_ref.borrow().host_hwnd;
        if let Some(job) = rc_ref.borrow_mut().active_job.as_mut() {
            job.phase = JobPhase::WaitExtractText;
            job.text_extract_at = Some(Instant::now());
        }

        let data_url = payload.data_url;
        let host_raw = host_hwnd.0 as usize;
        thread::spawn(move || {
            let decoded = decode_and_normalize_data_url(&data_url);
            let boxed = Box::new(NormalizedPayload {
                request_id: req_id,
                result: decoded,
            });
            let ptr = Box::into_raw(boxed) as isize;
            let hwnd = HWND(host_raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_IMAGE_NORMALIZED, WPARAM(0), LPARAM(ptr));
            }
        });

        Ok(())
    }));

    if unsafe { wv.ExecuteScript(PCWSTR(read_w.as_ptr()), &handler) }.is_err() {
        if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
            job.in_flight_script = false;
        }
    }
}

fn poll_extract_text(inner_rc: &Rc<RefCell<Inner>>, wv: &ICoreWebView2, req_id: u64) {
    if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
        if job.in_flight_script {
            return;
        }
        job.in_flight_script = true;
    }

    let weak = Rc::downgrade(inner_rc);
    let read_w = to_wide_null(READ_EXTRACTED_TEXT_SCRIPT);
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw_json| {
        let Some(rc_ref) = weak.upgrade() else {
            return Ok(());
        };
        let raw = unquote_js_result(&raw_json);
        let mut should_try_finish = false;
        {
            let mut st = rc_ref.borrow_mut();
            let Some(job) = st.active_job.as_mut() else {
                return Ok(());
            };
            if job.request_id != req_id {
                return Ok(());
            }
            job.in_flight_script = false;
            if hr.is_ok() {
                if let Some(parsed) = ExtractTextPayload::from_json(&raw) {
                    job.extracted_text = parsed.text;
                }
                job.phase = JobPhase::DecodingOffThread;
                should_try_finish = job.decoded_payload.is_some();
            }
        }
        if should_try_finish {
            try_complete_job(&rc_ref);
        }
        Ok(())
    }));

    if unsafe { wv.ExecuteScript(PCWSTR(read_w.as_ptr()), &handler) }.is_err() {
        if let Some(job) = inner_rc.borrow_mut().active_job.as_mut() {
            job.in_flight_script = false;
        }
    }
}

fn decode_and_normalize_data_url(data_url: &str) -> Result<(Vec<u8>, u32, u32), String> {
    let comma = data_url
        .find(',')
        .ok_or_else(|| "invalid data URL from Google Translate".to_string())?;
    let b64_part = data_url[comma + 1..].trim();
    let raw_bytes = base64_decode(b64_part)?;
    normalize_to_png(&raw_bytes)
}

fn try_complete_job(inner_rc: &Rc<RefCell<Inner>>) {
    let (host, should_hide, output_opt) = {
        let mut st = inner_rc.borrow_mut();
        let host = st.host_hwnd;
        let ready = st
            .active_job
            .as_ref()
            .is_some_and(|j| j.phase == JobPhase::DecodingOffThread && j.decoded_payload.is_some());
        if !ready {
            return;
        }
        let mut job = st.active_job.take().unwrap();
        let hide = st.host_visible_to_user;
        st.host_visible_to_user = false;
        let payload = job.decoded_payload.take().unwrap();
        let res = match payload.result {
            Ok((png, w, h)) => Some((
                st.notify_hwnd,
                st.notify_msg,
                TranslationOutput {
                    request_id: job.request_id,
                    success: true,
                    status: "Translated".to_string(),
                    target_language: job.target_language,
                    translated_png: png,
                    translated_width: w,
                    translated_height: h,
                    extracted_text: job.extracted_text,
                    page_url: job.page_url,
                    webview_visible: job.webview_visible,
                    error: None,
                },
            )),
            Err(err) => Some((
                st.notify_hwnd,
                st.notify_msg,
                TranslationOutput {
                    request_id: job.request_id,
                    success: false,
                    status: "Error".to_string(),
                    target_language: job.target_language,
                    translated_png: Vec::new(),
                    translated_width: 0,
                    translated_height: 0,
                    extracted_text: job.extracted_text,
                    page_url: job.page_url,
                    webview_visible: job.webview_visible,
                    error: Some(err),
                },
            )),
        };
        (host, hide, res)
    };

    let _ = unsafe { KillTimer(Some(host), TIMER_PROBE_ID) };
    if should_hide {
        hide_host_window(host);
    }

    if let Some((notify_hwnd, notify_msg, out)) = output_opt {
        inner_rc.borrow_mut().completed_result = Some(out);
        unsafe {
            let _ = PostMessageW(Some(notify_hwnd), notify_msg, WPARAM(0), LPARAM(0));
        }
    }
}

fn finish_with_error(inner_rc: &Rc<RefCell<Inner>>, error: String) {
    let (host, should_hide, notify_opt) = {
        let mut st = inner_rc.borrow_mut();
        st.initializing = false;
        let host = st.host_hwnd;
        let hide = st.host_visible_to_user;
        st.host_visible_to_user = false;
        let Some(job) = st.active_job.take() else {
            drop(st);
            let _ = unsafe { KillTimer(Some(host), TIMER_PROBE_ID) };
            if hide {
                hide_host_window(host);
            }
            return;
        };
        let out = TranslationOutput {
            request_id: job.request_id,
            success: false,
            status: "Error".to_string(),
            target_language: job.target_language,
            translated_png: Vec::new(),
            translated_width: 0,
            translated_height: 0,
            extracted_text: job.extracted_text,
            page_url: job.page_url,
            webview_visible: job.webview_visible,
            error: Some(error),
        };
        st.completed_result = Some(out);
        (host, hide, Some((st.notify_hwnd, st.notify_msg)))
    };

    let _ = unsafe { KillTimer(Some(host), TIMER_PROBE_ID) };
    if should_hide {
        hide_host_window(host);
    }

    if let Some((notify_hwnd, notify_msg)) = notify_opt {
        unsafe {
            let _ = PostMessageW(Some(notify_hwnd), notify_msg, WPARAM(0), LPARAM(0));
        }
    }
}

fn unquote_js_result(raw: &str) -> String {
    json_unquote(raw)
}

fn show_host_for_verification(hwnd: HWND) {
    let mon = unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (cx, cy) = if unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() } {
        let wa = mi.rcWork;
        (
            wa.left + (wa.right - wa.left - 960) / 2,
            wa.top + (wa.bottom - wa.top - 720) / 2,
        )
    } else {
        (120, 80)
    };
    let title = to_wide_null("lensFW — Complete Google Verification");
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            cx,
            cy,
            960,
            720,
            SET_WINDOW_POS_FLAGS(0),
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

fn hide_host_window(hwnd: HWND) {
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let _ = SetWindowPos(hwnd, None, -32000, -32000, 1280, 900, SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

fn register_host_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(host_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("lensFWWebViewHost"),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, CREATESTRUCTW, GWLP_USERDATA, WM_CLOSE, WM_CREATE,
    };

    if msg == WM_CREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return LRESULT(0);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Inner>;
    if !ptr.is_null() {
        let inner_rc: Rc<RefCell<Inner>> = Rc::from_raw(ptr);
        let keep_alive = inner_rc.clone();
        std::mem::forget(inner_rc);

        match msg {
            WM_TIMER => {
                if wparam.0 == TIMER_PROBE_ID {
                    on_probe_timer(&keep_alive);
                    return LRESULT(0);
                }
            }
            WM_SIZE => {
                if let Ok(st) = keep_alive.try_borrow() {
                    if let Some(ctrl) = st.controller.as_ref() {
                        let mut rc = RECT::default();
                        let _ = GetClientRect(hwnd, &mut rc);
                        let _ = ctrl.SetBounds(rc);
                    }
                }
                return LRESULT(0);
            }
            WM_CLOSE => {
                if let Ok(mut st) = keep_alive.try_borrow_mut() {
                    st.host_visible_to_user = false;
                }
                hide_host_window(hwnd);
                finish_with_error(
                    &keep_alive,
                    "Verification window closed before completion.".to_string(),
                );
                return LRESULT(0);
            }
            WM_APP_IMAGE_NORMALIZED => {
                let payload_ptr = lparam.0 as *mut NormalizedPayload;
                if !payload_ptr.is_null() {
                    let payload = Box::from_raw(payload_ptr);
                    let mut should_complete = false;
                    {
                        let mut st = keep_alive.borrow_mut();
                        if let Some(job) = st.active_job.as_mut() {
                            if job.request_id == payload.request_id {
                                job.decoded_payload = Some(*payload);
                                should_complete = job.phase == JobPhase::DecodingOffThread;
                            }
                        }
                    }
                    if should_complete {
                        try_complete_job(&keep_alive);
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

impl Drop for WebViewTranslator {
    fn drop(&mut self) {
        let host = self.inner.borrow().host_hwnd;
        if !host.is_invalid() && !host.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(host), TIMER_PROBE_ID);
                let _ = DestroyWindow(host);
            }
        }
    }
}
