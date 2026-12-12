// D:\Codex Project\QuickLensTranslate\rust\src\ipc.rs
// Language: Rust | File: rust/src/ipc.rs | Runtime: Win32 Native | Target: lensFW

use crate::config::to_wide_null;
use std::thread;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, HANDLE, HWND, LPARAM,
    WPARAM,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW,
    PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const PIPE_NAME: &str = r"\\.\pipe\lensFW.Trigger.v1";
pub const MUTEX_NAME: &str = r"Local\lensFW.SingleInstance.Mutex";
pub const WM_APP_TRIGGER_SNIP: u32 = WM_APP + 101;
pub const WM_APP_EXIT: u32 = WM_APP + 105;

pub struct SingleInstanceGuard {
    handle: HANDLE,
    pub already_running: bool,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Self {
        let wide = to_wide_null(MUTEX_NAME);
        let handle = unsafe { CreateMutexW(None, true, PCWSTR(wide.as_ptr())) };
        match handle {
            Ok(h) => {
                let err = unsafe { GetLastError() };
                Self {
                    handle: h,
                    already_running: err == ERROR_ALREADY_EXISTS,
                }
            }
            Err(_) => Self {
                handle: HANDLE::default(),
                already_running: false,
            },
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() && !self.handle.0.is_null() {
            let _ = unsafe { CloseHandle(self.handle) };
            self.handle = HANDLE::default();
        }
    }
}

pub fn try_signal_existing_fast(command: &str) -> bool {
    let pipe_wide = to_wide_null(PIPE_NAME);
    if unsafe { !WaitNamedPipeW(PCWSTR(pipe_wide.as_ptr()), 150).as_bool() } {
        return false;
    }

    let handle = unsafe {
        CreateFileW(
            PCWSTR(pipe_wide.as_ptr()),
            (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };

    let Ok(handle) = handle else {
        return false;
    };

    let mut payload = command.as_bytes().to_vec();
    if !payload.ends_with(b"\n") {
        payload.push(b'\n');
    }

    let mut written = 0u32;
    let ok = unsafe { WriteFile(handle, Some(&payload), Some(&mut written), None) }.is_ok();
    if ok {
        let _ = unsafe { FlushFileBuffers(handle) };
        if command.eq_ignore_ascii_case("PING") || command.eq_ignore_ascii_case("EXIT") {
            let mut reply = [0u8; 32];
            let mut read = 0u32;
            let _ = unsafe { ReadFile(handle, Some(&mut reply), Some(&mut read), None) };
        }
    }

    let _ = unsafe { CloseHandle(handle) };
    ok
}

pub fn start_pipe_server(tray_hwnd_raw: usize) {
    thread::spawn(move || {
        let pipe_wide = to_wide_null(PIPE_NAME);
        let hwnd = HWND(tray_hwnd_raw as *mut core::ffi::c_void);

        loop {
            let pipe = unsafe {
                CreateNamedPipeW(
                    PCWSTR(pipe_wide.as_ptr()),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    PIPE_UNLIMITED_INSTANCES,
                    256,
                    256,
                    0,
                    None,
                )
            };

            if pipe.is_invalid() || pipe.0.is_null() {
                thread::sleep(std::time::Duration::from_millis(200));
                continue;
            }

            let connected = unsafe { ConnectNamedPipe(pipe, None) };
            let is_connected =
                connected.is_ok() || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;

            if is_connected {
                let mut buf = [0u8; 128];
                let mut bytes_read = 0u32;
                if unsafe { ReadFile(pipe, Some(&mut buf), Some(&mut bytes_read), None) }.is_ok()
                    && bytes_read > 0
                {
                    let cmd = String::from_utf8_lossy(&buf[..bytes_read as usize])
                        .trim()
                        .to_ascii_uppercase();
                    if cmd == "PING" {
                        let mut written = 0u32;
                        let _ =
                            unsafe { WriteFile(pipe, Some(b"PONG\n"), Some(&mut written), None) };
                        let _ = unsafe { FlushFileBuffers(pipe) };
                    } else if cmd == "EXIT" {
                        let _ = unsafe {
                            PostMessageW(Some(hwnd), WM_APP_EXIT, WPARAM(0), LPARAM(0))
                        };
                        let mut written = 0u32;
                        let _ =
                            unsafe { WriteFile(pipe, Some(b"OK\n"), Some(&mut written), None) };
                        let _ = unsafe { FlushFileBuffers(pipe) };
                    } else if cmd == "TRIGGER" || cmd.is_empty() {
                        let _ = unsafe {
                            PostMessageW(Some(hwnd), WM_APP_TRIGGER_SNIP, WPARAM(0), LPARAM(0))
                        };
                    }
                }
                let _ = unsafe { DisconnectNamedPipe(pipe) };
            }

            let _ = unsafe { CloseHandle(pipe) };
        }
    });
}
