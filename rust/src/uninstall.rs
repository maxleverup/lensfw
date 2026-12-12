// D:\Codex Project\QuickLensTranslate\rust\src\uninstall.rs
// Language: Rust | File: rust/src/uninstall.rs | Runtime: Win32 Native | Target: lensFW

use crate::config::{apply_startup_registry, get_current_exe_path, to_wide_null};
use crate::ipc::try_signal_existing_fast;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
use windows::Win32::UI::Shell::{SHGetFolderPathW, CSIDL_DESKTOPDIRECTORY, CSIDL_PROGRAMS};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UNINSTALL_REG_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\lensFW";

pub fn run_uninstall(silent: bool) -> i32 {
    let Some(self_exe) = get_current_exe_path() else {
        return 1;
    };
    let self_path = PathBuf::from(&self_exe);
    let Some(install_dir) = self_path.parent().map(Path::to_path_buf) else {
        return 1;
    };
    let install_dir_str = install_dir.to_string_lossy().to_string();

    if !silent {
        let prompt = format!(
            "Are you sure you want to uninstall lensFW from:\n{install_dir_str}?"
        );
        let prompt_w = to_wide_null(&prompt);
        let title_w = to_wide_null("Uninstall lensFW");
        let res = unsafe {
            MessageBoxW(
                None,
                PCWSTR(prompt_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        if res != IDYES {
            return 0;
        }
    }

    if try_signal_existing_fast("EXIT") {
        thread::sleep(Duration::from_millis(350));
    }

    remove_shortcut(CSIDL_DESKTOPDIRECTORY as i32, "lensFW.lnk");
    remove_shortcut(CSIDL_PROGRAMS as i32, "lensFW.lnk");

    apply_startup_registry(false);
    let reg_w = to_wide_null(UNINSTALL_REG_PATH);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(reg_w.as_ptr()));
    }

    cleanup_other_files(&install_dir, &self_path);

    let trimmed = install_dir_str.trim_end_matches(['\\', '/']);
    if trimmed.len() >= 4 {
        let work_dir = install_dir
            .parent()
            .filter(|p| p.exists())
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir);
        let raw = format!("/c ping 127.0.0.1 -n 3 >nul & rmdir /s /q \"{trimmed}\"");
        let _ = Command::new("cmd.exe")
            .current_dir(work_dir)
            .raw_arg(raw)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }

    if !silent {
        let body_w = to_wide_null("lensFW has been uninstalled.");
        let title_w = to_wide_null("lensFW");
        unsafe {
            let _ = MessageBoxW(
                None,
                PCWSTR(body_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    0
}

fn remove_shortcut(csidl: i32, name: &str) {
    let mut buf = [0u16; 260];
    let hr = unsafe { SHGetFolderPathW(None, csidl, None, 0, &mut buf) };
    if hr.is_err() {
        return;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let dir = String::from_utf16_lossy(&buf[..end]);
    let lnk = PathBuf::from(dir).join(name);
    if lnk.exists() {
        let _ = fs::remove_file(lnk);
    }
}

fn cleanup_other_files(dir: &Path, self_exe: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p == self_exe {
            continue;
        }
        if p.is_dir() {
            let _ = fs::remove_dir_all(&p);
        } else {
            let _ = fs::remove_file(&p);
        }
    }
}
