//! opti-vicity: how the game's window looks, as in our previous engine (`victory-gpu/src/shell.rs`):
//! named "opti vicity" from its creation (`jaxe-hle`'s `CreateWindowExW`; it was the title's
//! "Americas"), its caption our name with the frame rate (`JAXE_CAPTION_GAME=1`: the title's
//! caption first, as jaxe's), its icons the exe's own and its title bar dark
//! (`JAXE_DARK_CAPTION=0`: the system's).

use std::sync::OnceLock;

/// The product's name, the window's and first in its caption.
pub const PRODUCT: &str = "opti vicity";

/// Whether the caption keeps the title's name before ours (`JAXE_CAPTION_GAME=1`); off, the
/// title's windows get our name from their creation.
pub fn caption_game() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("JAXE_CAPTION_GAME").is_some_and(|v| v == "1"))
}

/// The frame figures of the caption: `F FPS | M ms | D draws`, with frame generation `F FPS (FG S)`.
pub(crate) fn figures(fps: f64, ms: f64, draws: f64, shown_per_frame: u32) -> String {
    let rate = if shown_per_frame > 1 {
        format!("{fps:.0} FPS (FG {:.0})", fps * f64::from(shown_per_frame))
    } else {
        format!("{fps:.0} FPS")
    };
    format!("{rate} | {ms:.1} ms | {draws:.0} draws")
}

/// The window's caption from the title's (`first`): ours with the figures, or with
/// [`caption_game`] the title's text, then ours.
pub(crate) fn caption(first: &[u16], fps: f64, ms: f64, draws: f64, shown_per_frame: u32) -> String {
    let figures = figures(fps, ms, draws, shown_per_frame);
    if caption_game() {
        let title = String::from_utf16_lossy(first);
        let title = title.split(" | ").next().unwrap_or("").trim();
        if !title.is_empty() && title != PRODUCT {
            return format!("{title} | {PRODUCT} | {figures}");
        }
    }
    format!("{PRODUCT} | {figures}")
}

/// Gives the game's window a dark title bar (`JAXE_DARK_CAPTION=0`: the system's) and the exe's
/// icons (opti-vicity's mark; an exe without an icon, as `jaxe.exe`, keeps the window's own), on a
/// thread of its own: the window's thread is the title's, which may not pump for a while, and
/// neither presenting nor the window waits for it.
pub(crate) fn dress(hwnd: windows::Win32::Foundation::HWND) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let hwnd = hwnd.0 as usize;
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("opti-window".into()).spawn(move || {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, LoadImageW, PostMessageW,
                SM_CXICON, SM_CXSMICON, WM_SETICON,
            };
            let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
            if std::env::var_os("JAXE_DARK_CAPTION").is_none_or(|v| v != "0") {
                use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
                let dark: i32 = 1;
                // SAFETY: a window handle (a stale one fails) and a BOOL of its size.
                unsafe {
                    DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), size_of::<i32>() as u32)
                };
            }
            // SAFETY: plain queries and loads from this process's module; the icons are shared
            // (freed with the module), so the window may keep them however long it lives.
            unsafe {
                let module = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
                for (which, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
                    let size = GetSystemMetrics(metric);
                    // (Resource 1, as MAKEINTRESOURCE: the id in the pointer.)
                    let icon = LoadImageW(module, 1 as *const u16, IMAGE_ICON, size, size, LR_DEFAULTCOLOR | LR_SHARED);
                    if icon.is_null() {
                        tracing::info!("the window keeps its icon: the exe has none");
                        return;
                    }
                    // Posted, not sent: the window's thread may not pump for a while.
                    PostMessageW(hwnd, WM_SETICON, which as usize, icon as isize);
                }
            }
            tracing::info!("the window's icons are opti vicity's");
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions() {
        assert_eq!(figures(30.4, 32.9, 5123.0, 1), "30 FPS | 32.9 ms | 5123 draws");
        assert_eq!(figures(30.0, 33.3, 10.0, 2), "30 FPS (FG 60) | 33.3 ms | 10 draws");
        let first: Vec<u16> = "Americas".encode_utf16().collect();
        assert!(caption(&first, 30.0, 33.3, 10.0, 1).starts_with("opti vicity | 30 FPS"));
    }
}
