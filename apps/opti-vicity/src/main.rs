//! opti-vicity launcher: one window (a WebView2 page) to pick the game folder, choose the
//! options and start the game, with the engine (larp's) in this same exe.
//!
//! `opti-vicity.exe [--game <folder>] [--play] [--updated]`
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("opti-vicity runs on Windows only");
}

#[cfg(windows)]
mod crash;
#[cfg(windows)]
mod drivercache;
#[cfg(windows)]
mod diag;
#[cfg(windows)]
mod ram;
#[cfg(windows)]
mod saves;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod update;
#[cfg(windows)]
mod web;
#[cfg(windows)]
mod work;

#[cfg(windows)]
fn main() {
    // The engine lives in this exe: run with an engine command (as the
    // launcher starts it, and as the engine starts itself again) it is the
    // engine, the same as `larp.exe` with those arguments.
    if engine_command(std::env::args_os().nth(1).as_deref()) {
        std::process::exit(match larp::main() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Error: {e:?}");
                1
            }
        });
    }
    // One launcher at a time: a second start brings the first one's window up
    // and ends (on 2026-12-06 something started over a hundred at once).
    if !single_instance() {
        return;
    }
    // What an update left (the old exe).
    update::tidy();
    // The launcher's window is DPI-aware; the engine's (above) is not, as
    // `larp.exe` is not (its window's size and the title's input are
    // in unscaled pixels). So it is set here, not in the manifest.
    // SAFETY: a plain call, before any window.
    unsafe {
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
        );
    }
    // The page launcher (WebView2); a notice where WebView2 is missing.
    if !web::main() {
        no_webview();
    }
}

/// True for the first launcher; in a second one, writes down who started it
/// (`logs\launcher-starts.log`: its parent's id and program), brings the
/// first one's window up and returns false. The mutex lives for the process. Started by an update
/// (`--updated`), it first waits up to 10 s for the launcher it replaces to close.
#[cfg(windows)]
fn single_instance() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let name = wide("Local\\opti-vicity-launcher");
    let waits = if std::env::args().any(|a| a == update::UPDATED) { 50 } else { 0 };
    for attempt in 0..=waits {
        // SAFETY: a named mutex, kept (never closed) for the life of the process when it is ours;
        // another's handle is closed before trying again.
        let first = unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            let first = !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS;
            if !first && !handle.is_null() {
                CloseHandle(handle);
            }
            first
        };
        if first {
            return true;
        }
        if attempt < waits {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    let (parent, program) = parent_process();
    let line = format!(
        "{} second launcher stopped: pid {} parent {parent} ({program}) args {:?}\n",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        std::process::id(),
        std::env::args().skip(1).collect::<Vec<_>>(),
    );
    let logs = settings::logs_dir();
    let _ = std::fs::create_dir_all(&logs);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(logs.join("launcher-starts.log")) {
        use std::io::Write;
        let _ = f.write_all(line.as_bytes());
    }
    let class = wide("OptiVicityPage");
    // SAFETY: plain window calls on a window found by its class.
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
    false
}

/// This process' parent: its id and program name (0 and "?" if not found).
#[cfg(windows)]
fn parent_process() -> (u32, String) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let me = std::process::id();
    let mut entries = Vec::new();
    // SAFETY: a process snapshot read into our own struct, then closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return (0, "?".into());
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            entries.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    let parent = entries.iter().find(|(pid, _, _)| *pid == me).map_or(0, |(_, parent, _)| *parent);
    let program = entries.iter().find(|(pid, _, _)| *pid == parent).map_or_else(|| "?".into(), |(_, _, n)| n.clone());
    (parent, program)
}

/// Whether the first argument is one of the engine's (anything but none
/// and the launcher's own `--play` / `--game` / `--updated`).
#[cfg(windows)]
fn engine_command(first: Option<&std::ffi::OsStr>) -> bool {
    first.is_some_and(|a| a != "--play" && a != "--game" && a != update::UPDATED)
}

/// Where WebView2 is missing (Windows 11 ships it): the page cannot show, so a notice says where
/// to get Microsoft's runtime.
#[cfg(windows)]
fn no_webview() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let text = settings::t(
        "O opti-vicity precisa do Microsoft Edge WebView2 Runtime, que vem com o Windows 11.\n\nInstale-o pelo site da Microsoft (procure \"WebView2 Runtime\") e abra o opti-vicity de novo.",
        "opti-vicity needs the Microsoft Edge WebView2 Runtime, which comes with Windows 11.\n\nInstall it from Microsoft's site (search for \"WebView2 Runtime\") and start opti-vicity again.",
    );
    // SAFETY: a plain message box with no owner.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("opti vicity").as_ptr(), MB_OK | MB_ICONWARNING);
    }
}
