//! A title bar that follows the Windows dark/light system theme.
//!
//! `LARP_DARK_TITLE`: unset or `auto` follows the system theme, `1` is always
//! dark, `0` leaves the window alone. Ported from Darner (`theme.rs`, GPL-3.0-or-later).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Auto,
    Dark,
    Off,
}

impl Mode {
    fn parse(text: Option<&str>) -> Mode {
        match text.map(str::trim) {
            Some("1") => Mode::Dark,
            Some("0") => Mode::Off,
            _ => Mode::Auto,
        }
    }
}

fn wants_dark(mode: Mode, apps_use_light_theme: Option<u32>) -> Option<bool> {
    match mode {
        Mode::Off => None,
        Mode::Dark => Some(true),
        Mode::Auto => Some(apps_use_light_theme == Some(0)),
    }
}

#[cfg(windows)]
pub(crate) use imp::{apply, apply_for_setting};

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    use windows_sys::core::w;

    fn apps_use_light_theme() -> Option<u32> {
        let mut value = 0u32;
        let mut size = 4u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                std::ptr::addr_of_mut!(value).cast(),
                &mut size,
            )
        };
        (status == 0).then_some(value)
    }

    pub(crate) fn apply(hwnd: HWND) {
        icons(hwnd);
        let setting = std::env::var("LARP_DARK_TITLE")
            .or_else(|_| std::env::var("DARNER_DARK_TITLE"))
            .ok();
        let Some(dark) = wants_dark(Mode::parse(setting.as_deref()), apps_use_light_theme()) else {
            return;
        };
        let value = i32::from(dark);
        let ok = unsafe {
            let set = |attribute: u32| {
                DwmSetWindowAttribute(hwnd, attribute, std::ptr::addr_of!(value).cast(), 4) >= 0
            };
            set(DWMWA_USE_IMMERSIVE_DARK_MODE as u32) || set(19)
        };
        if !ok {
            return;
        }
        unsafe {
            wm::SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                wm::SWP_FRAMECHANGED
                    | wm::SWP_NOMOVE
                    | wm::SWP_NOSIZE
                    | wm::SWP_NOZORDER
                    | wm::SWP_NOACTIVATE,
            );
        }
        tracing::debug!(dark, "title bar theme applied");
    }

    /// opti-vicity: the exe's own icons on a title's top-level window (opti vicity's mark, resource 1
    /// of `opti-vicity.exe`; an exe without one, as `larp.exe`, leaves the window's).
    fn icons(hwnd: HWND) {
        // SAFETY: plain queries; the icons are shared (freed with the module), so the window may
        // keep them however long it lives; posted, as the window's thread is the caller's.
        unsafe {
            if !wm::GetParent(hwnd).is_null() {
                return;
            }
            let module = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
            for (which, metric) in [(wm::ICON_SMALL, wm::SM_CXSMICON), (wm::ICON_BIG, wm::SM_CXICON)] {
                let size = wm::GetSystemMetrics(metric);
                // (Resource 1, as MAKEINTRESOURCE: the id in the pointer.)
                let icon = wm::LoadImageW(module, 1 as *const u16, wm::IMAGE_ICON, size, size, wm::LR_DEFAULTCOLOR | wm::LR_SHARED);
                if icon.is_null() {
                    return;
                }
                wm::PostMessageW(hwnd, wm::WM_SETICON, which as usize, icon as isize);
            }
        }
    }

    pub(crate) fn apply_for_setting(hwnd: HWND, lparam: LPARAM) {
        if lparam == 0 {
            return;
        }
        let ptr = lparam as *const u16;
        let mut len = 0usize;
        unsafe {
            while len < 64 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            if slice.iter().copied().eq("ImmersiveColorSet".encode_utf16()) {
                apply(hwnd);
            }
        }
    }
}
