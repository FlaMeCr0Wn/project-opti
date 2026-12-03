//! upstream's time mod: `JAXE_TIME_OF_DAY=<hour>` (0-23), changed by the F1
//! menu's TIME OF DAY line (live), sets the title's clock to that hour, once
//! per change; the clock then runs on by itself. The value the run started
//! with is left alone, so a saved choice does not move the clock at boot.
//!
//! The clock (<title>.exe v1.0.2.1): int32 hour, minute and
//! second at image offset 0xab5cdd0, the year (1970) just before them. The
//! title copies them every frame to a mirror (0x74df898) that drives the sun,
//! so writing these moves the sun at once (found in jaxe-NVIDIA's F2 mod
//! menu, 2026-11-28).

use std::time::Duration;

/// Offset of the clock's hour (int32) in the title's image; minute and second follow.
const CLOCK: usize = 0xab5_cdd0;

/// The hour `text` asks for.
fn hour(text: &str) -> Option<i32> {
    text.trim().parse::<i32>().ok().filter(|h| (0..24).contains(h))
}

fn read(at: usize) -> Option<[i32; 4]> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut bytes = [0u8; 16];
    // SAFETY: the kernel copies at most 16 bytes into `bytes`, and fails where
    // there is nothing to read.
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), at as *const _, bytes.as_mut_ptr().cast(), 16, std::ptr::null_mut())
    };
    (ok != 0).then(|| std::array::from_fn(|i| i32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())))
}

fn write(at: usize, words: [i32; 3]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    // SAFETY: twelve bytes into the title's own data; the kernel fails where
    // the page cannot be written instead of faulting.
    unsafe { WriteProcessMemory(GetCurrentProcess(), at as *const _, bytes.as_ptr().cast(), 12, std::ptr::null_mut()) != 0 }
}

/// Whether the words before and at the hour look like the title's clock:
/// the year, then a time of day.
fn is_clock([year, h, m, s]: [i32; 4]) -> bool {
    (1900..2200).contains(&year) && (0..24).contains(&h) && (0..60).contains(&m) && (0..60).contains(&s)
}

/// Sets the clock of the image at `base` to `want` o'clock; false where the
/// clock is not there yet (boot) or the write failed.
fn set(base: usize, want: i32) -> bool {
    let at = base + CLOCK;
    match read(at - 4) {
        Some(words) if is_clock(words) => {
            let done = write(at, [want, 0, 0]);
            if done {
                tracing::info!("time of day set to {want:02}:00 (it was {:02}:{:02})", words[1], words[2]);
            }
            done
        }
        _ => false,
    }
}

/// Starts watching the menu's choice for the image at `base`.
pub(crate) fn start(base: usize) {
    if base == 0 {
        return;
    }
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("jaxe-time-of-day".into()).spawn(move || {
            let mut done = std::env::var("JAXE_TIME_OF_DAY").unwrap_or_default();
            loop {
                std::thread::sleep(Duration::from_millis(200));
                let now = std::env::var("JAXE_TIME_OF_DAY").unwrap_or_default();
                if now == done {
                    continue;
                }
                match hour(&now) {
                    // Not there yet: try again on the next turn.
                    Some(h) if !set(base, h) => continue,
                    _ => done = now,
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_read() {
        assert_eq!(hour("0"), Some(0));
        assert_eq!(hour(" 18 "), Some(18));
        assert_eq!(hour("24"), None);
        assert_eq!(hour(""), None);
    }

    #[test]
    fn the_clock_is_set() {
        // The image's words around the clock: year, hour, minute, second.
        let mut words = [1970i32, 7, 41, 12];
        let base = (&mut words[1] as *mut i32 as usize) - CLOCK;
        assert!(set(base, 22));
        assert_eq!(words, [1970, 22, 0, 0]);
        words[0] = 0;
        assert!(!set(base, 3));
        assert_eq!(words[1], 22);
    }
}
