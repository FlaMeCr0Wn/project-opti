//! opti-vicity: the performance overlay, in place of jaxe's stats panel (F3, `super::host::panel`,
//! now off unless `JAXE_PANEL=1`). A small rounded, translucent panel (per-pixel alpha through
//! `UpdateLayeredWindow`) in a click-through, topmost tool window at the game window's client-area
//! top-left, on a thread of its own, refreshed twice a second: the frame never waits for it.
//! `JAXE_OVERLAY=0`: hidden at the start. F10 changes it while one of this process's windows is in
//! front: the picked style (`JAXE_OVERLAY_STYLE`: panel, bar, detailed), then the others, in that
//! order round, then hidden. The detailed style ([`render_detailed`]) is the box with what the frame
//! costs: the frame times as a graph, the card's share of a frame, memory; its layout is after
//! Skunk's telemetry panel (Skunk, `host/ui/hud_view.rs`), GPL-3.0-or-later, drawn our way. Hidden
//! while the trainer menu is drawn (it stands in that corner). The window is borderless (no
//! exclusive fullscreen), so a topmost window above it is composed as usual. CPU and GPU
//! percentages are the whole system's, VRAM's second figure is the DXGI budget.
//!
//! Ported from Neptune by Dolberth (the overlay is zm0kie's), GPL-3.0-or-later, without its F12
//! screenshots; it was our previous engine's (`victory-gpu/src/overlay.rs`), here fed by jaxe's
//! frame meter (`super::host`) and its counters.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, Once, OnceLock};

use windows::Win32::Graphics::Dxgi::{
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3,
};
use windows_sys::Win32::Foundation::{FILETIME, HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetSystemTimes};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::pixels::{Bitmap, short_cpu, short_gpu};

/// Portuguese when Windows' display language is (as our launcher), else English.
fn portuguese() -> bool {
    static PT: OnceLock<bool> = OnceLock::new();
    // SAFETY: a plain query.
    *PT.get_or_init(|| unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff == 0x16)
}

fn t(pt: &'static str, en: &'static str) -> &'static str {
    if portuguese() { pt } else { en }
}

/// Frames per second and ms per frame, times 100, from the present path's one-second meter.
static FPS_X100: AtomicU64 = AtomicU64::new(0);
static MS_X100: AtomicU64 = AtomicU64::new(0);
static VISIBLE: AtomicBool = AtomicBool::new(true);
/// The styles: the box ([`render`]), one line across the top ([`render_bar`]), the box with
/// what the frame costs ([`render_detailed`]).
const BOX: u8 = 0;
const BAR: u8 = 1;
const DETAILED: u8 = 2;
const STYLES: u8 = 3;
/// The style drawn now.
static STYLE: AtomicU8 = AtomicU8::new(BOX);
/// The style picked in the options (`JAXE_OVERLAY_STYLE`, the F1 menu): F10 shows it
/// first, then the others, then hides the panel ([`f10_next`]).
static PICKED: AtomicU8 = AtomicU8::new(BOX);

/// The style named by a setting's value: "bar", "detailed", else the box ("panel").
pub(crate) fn style_of(value: &str) -> u8 {
    match value.trim().to_ascii_lowercase().as_str() {
        "bar" => BAR,
        "detailed" => DETAILED,
        _ => BOX,
    }
}

/// `JAXE_OVERLAY=0`: the panel hidden at the start (F10 and the F1 menu show it).
/// `JAXE_OVERLAY_STYLE=bar`: drawn as the bar at the top; `=detailed`: the detailed box.
/// The first-load session (`JAXE_PRIME=1`) shows its banner and black screen instead, and F10
/// does nothing then.
fn visible_at_start() {
    if std::env::var_os("JAXE_OVERLAY").is_some_and(|v| v == "0") || crate::prime::on() {
        VISIBLE.store(false, Ordering::Relaxed);
    }
    if let Ok(value) = std::env::var("JAXE_OVERLAY_STYLE") {
        set_style(style_of(&value));
    }
}

/// Whether the panel is shown (F10, the F1 menu, the trainer menu's switch).
pub(crate) fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

/// The style picked (the F1 menu shows it): "panel", "bar" or "detailed".
pub(crate) fn picked_name() -> &'static str {
    match PICKED.load(Ordering::Relaxed) {
        BAR => "bar",
        DETAILED => "detailed",
        _ => "",
    }
}

/// Draws the panel in style `style` ([`style_of`]; the F1 menu).
pub(crate) fn set_style(style: u8) {
    let style = style.min(STYLES - 1);
    STYLE.store(style, Ordering::Relaxed);
    PICKED.store(style, Ordering::Relaxed);
    CHANGED.store(true, Ordering::Relaxed);
}

/// The panel's look was changed from a menu: redrawn at the next key poll.
static CHANGED: AtomicBool = AtomicBool::new(false);

/// What F10 does to the panel, as (shown, style), from the panel as it is and the style picked
/// in the options: hidden, it shows in the picked style; shown, it changes to the next style,
/// round, and hides when that would be the picked one again (the next press starts from it).
fn f10_next(shown: bool, style: u8, picked: u8) -> (bool, u8) {
    let next = (style + 1) % STYLES;
    if !shown {
        (true, picked)
    } else if next == picked {
        (false, picked)
    } else {
        (true, next)
    }
}

const VK_F10: i32 = 0x79;
const REFRESH: usize = 1;
const KEYS: usize = 2;

/// What the panel shows.
#[derive(Clone, Default)]
pub(crate) struct Stats {
    fps: f64,
    ms: f64,
    cpu: f64,
    gpu: Option<f64>,
    /// This process's working set, system memory used and total, in GB.
    ram: (f64, f64, f64),
    /// Video memory used and budget, in GB.
    vram: Option<(f64, f64)>,
    cpu_name: String,
    gpu_name: String,
    /// Draws per frame, from the same meter.
    draws: f64,
    /// Of the last thirty seconds of that meter's frame rates: the highest, the lowest and the
    /// mean (none before there are two).
    half_minute: Option<(f64, f64, f64)>,
    /// The console, the render and output sizes, the upscaler, frame generation.
    picture: Picture,
    /// Frames shown a second (with frame generation, more than `fps`, the frames rendered).
    shown: f64,
    /// Pipelines still being made while the game runs (frames wait for them).
    making: u64,
    /// The detailed style's figures (read only while it is drawn).
    detail: Option<Detail>,
}

/// The picture as the panel shows it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Picture {
    console: &'static str,
    upscaler: String,
    render: Option<[u32; 2]>,
    output: Option<[u32; 2]>,
    /// Frame generation running: whose ("DLSS", "AMD"), and frames shown for each rendered.
    framegen: Option<&'static str>,
    per_frame: u32,
}

/// DLSS's mode by its render lines over its output lines (the modes' own ratios).
fn dlss_mode(render: u32, output: u32) -> &'static str {
    match f64::from(render) / f64::from(output.max(1)) {
        r if r >= 0.99 => "DLAA",
        r if r >= 0.62 => "Quality",
        r if r >= 0.54 => "Balanced",
        r if r >= 0.42 => "Performance",
        _ => "Ultra Performance",
    }
}

/// The picture now; `client`: the game window's client size, the output when no upscale said it.
fn picture(client: [u32; 2]) -> Picture {
    let (render, output, upscaler) = match crate::list::last_upscale() {
        Some((render, output, true)) => match dlss_mode(render[1], output[1]) {
            "DLAA" => (Some(render), Some(output), "DLAA".to_owned()),
            mode => (Some(render), Some(output), format!("DLSS {mode}")),
        },
        Some((render, output, false)) if render == output => (Some(render), Some(output), t("nenhum", "none").to_owned()),
        Some((render, output, false)) => (Some(render), Some(output), t("esticado", "stretch").to_owned()),
        None => (None, (client[1] > 0).then_some(client), "...".to_owned()),
    };
    let per_frame = crate::fg::shown_per_frame().max(1);
    let framegen = if crate::fsr::shown_per_frame().is_some() {
        Some("AMD")
    } else if per_frame > 1 {
        Some("DLSS")
    } else {
        None
    };
    Picture {
        console: match crate::console::current() {
            crate::console::Console::SeriesS => "Series S",
            crate::console::Console::SeriesX => "Series X",
        },
        upscaler,
        render,
        output,
        framegen,
        per_frame,
    }
}

/// Frame times kept for the detailed style's graph.
const HISTORY: usize = 120;
/// The last frames' times in milliseconds as `f32` bits, round ([`TIMES_NEXT`] the next slot,
/// counted from the start).
static TIMES: [AtomicU32; HISTORY] = [const { AtomicU32::new(0) }; HISTORY];
static TIMES_NEXT: AtomicU64 = AtomicU64::new(0);

/// A frame was presented (the frame meter, every frame: a clock read, one relaxed add and one
/// store). The first frame only starts the clock.
pub(crate) fn presented() {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let was = LAST.lock().unwrap_or_else(|e| e.into_inner()).replace(now);
    if let Some(was) = was {
        let at = TIMES_NEXT.fetch_add(1, Ordering::Relaxed);
        TIMES[(at % HISTORY as u64) as usize].store(((now - was).as_secs_f32() * 1e3).to_bits(), Ordering::Relaxed);
    }
}

/// The last frames' times, the newest last, and how many frames came since `seen` (then set to
/// the count now).
fn frame_times(seen: &mut u64) -> (Vec<f32>, usize) {
    let next = TIMES_NEXT.load(Ordering::Relaxed);
    let kept = next.min(HISTORY as u64);
    let times = (next - kept..next).map(|i| f32::from_bits(TIMES[(i % HISTORY as u64) as usize].load(Ordering::Relaxed))).collect();
    let new = next.saturating_sub(*seen).min(kept) as usize;
    *seen = next;
    (times, new)
}

/// What the detailed style shows beyond the box's figures.
#[derive(Clone, Default)]
pub(crate) struct Detail {
    /// The last frames' times in milliseconds, the newest last, and the longest of those since
    /// the last refresh.
    history: Vec<f32>,
    worst: f64,
    /// The 1% low of those frames, as a frame rate.
    low: f64,
    /// The card at work for a frame since the last refresh: the time less the time it had
    /// nothing of ours queued (jaxe's count), ms.
    card_ms: f64,
    /// This process's committed memory, the PC's memory shared with the card in use, and the
    /// system's memory free, in GB.
    committed: f64,
    shared: Option<f64>,
    free: f64,
    /// The system's committed memory and its limit, in GB.
    commit: (f64, f64),
    /// What the last refresh of the panel took on this thread (sampling, drawing, showing), ms.
    cost_ms: f64,
}

/// What the detailed style keeps between refreshes.
#[derive(Default)]
struct Since {
    frames: u64,
    at: Option<std::time::Instant>,
    idle_us: u64,
    cost_ms: f64,
}

/// Draws per frame, times 100, and the meter's last thirty frame rates (one a second).
static DRAWS_X100: AtomicU64 = AtomicU64::new(0);
static RATES: Mutex<std::collections::VecDeque<f64>> = Mutex::new(std::collections::VecDeque::new());

/// Called once a second by the present path's meter.
pub(crate) fn set_frame(fps: f64, ms: f64, draws: f64) {
    FPS_X100.store((fps * 100.0) as u64, Ordering::Relaxed);
    MS_X100.store((ms * 100.0) as u64, Ordering::Relaxed);
    DRAWS_X100.store((draws * 100.0) as u64, Ordering::Relaxed);
    crate::prime::frame(draws);
    let mut rates = RATES.lock().unwrap_or_else(|e| e.into_inner());
    rates.push_back(fps);
    while rates.len() > 30 {
        rates.pop_front();
    }
}

/// Draws per frame, and the highest, lowest and mean of the last thirty seconds' frame rates.
fn more_figures() -> (f64, Option<(f64, f64, f64)>) {
    let rates = RATES.lock().unwrap_or_else(|e| e.into_inner());
    let half_minute = (rates.len() >= 2).then(|| {
        let (high, low) = rates.iter().fold((f64::MIN, f64::MAX), |(h, l), &r| (h.max(r), l.min(r)));
        (high, low, rates.iter().sum::<f64>() / rates.len() as f64)
    });
    (DRAWS_X100.load(Ordering::Relaxed) as f64 / 100.0, half_minute)
}

/// Shows or hides the panel (the F1 menu, the trainer menu).
pub(crate) fn set_visible(on: bool) {
    VISIBLE.store(on, Ordering::Relaxed);
    STYLE.store(PICKED.load(Ordering::Relaxed), Ordering::Relaxed);
    CHANGED.store(true, Ordering::Relaxed);
}

fn frame_figures() -> (f64, f64) {
    (FPS_X100.load(Ordering::Relaxed) as f64 / 100.0, MS_X100.load(Ordering::Relaxed) as f64 / 100.0)
}

/// Starts the overlay thread for the game window `hwnd` (the first call only).
pub(crate) fn start(hwnd: windows::Win32::Foundation::HWND, adapter: Option<IDXGIAdapter3>) {
    static ONCE: Once = Once::new();
    let game = hwnd.0 as usize;
    // The first-load session's watcher, if it is not running yet.
    crate::prime::on();
    ONCE.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("opti-overlay".into())
            .spawn(move || run(game as HWND, adapter));
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "overlay thread not started");
        }
    });
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn ft(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

/// System CPU load since the last call, in percent.
struct Cpu(u64, u64);
impl Cpu {
    fn read() -> (u64, u64) {
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut idle, mut kernel, mut user) = (z, z, z);
        // SAFETY: plain out-parameters.
        unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        // Kernel time includes idle.
        (ft(idle), ft(kernel) + ft(user))
    }
    fn percent(&mut self) -> f64 {
        let (idle, total) = Cpu::read();
        let (di, dt) = (idle.saturating_sub(self.0), total.saturating_sub(self.1));
        *self = Cpu(idle, total);
        if dt == 0 { 0.0 } else { (dt - di.min(dt)) as f64 * 100.0 / dt as f64 }
    }
}

/// The 3D engines' load summed over the instances (PDH, English names so any Windows language works).
struct Gpu3d(*mut std::ffi::c_void, *mut std::ffi::c_void);
impl Gpu3d {
    fn new() -> Option<Self> {
        use windows_sys::Win32::System::Performance::*;
        let (mut query, mut counter) = (std::ptr::null_mut(), std::ptr::null_mut());
        let path = wide(r"\GPU Engine(*engtype_3D)\Utilization Percentage");
        // SAFETY: out handles and a NUL-terminated path.
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
        }
        Some(Gpu3d(query, counter))
    }
    fn percent(&self) -> Option<f64> {
        use windows_sys::Win32::System::Performance::*;
        // SAFETY: the sizing call, then a buffer of the size it named (8-aligned).
        unsafe {
            if PdhCollectQueryData(self.0) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(self.1, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut());
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.1, PDH_FMT_DOUBLE, &mut size, &mut count, items) != 0 {
                return None;
            }
            let sum = (0..count as usize)
                .map(|i| &*items.add(i))
                .filter(|item| item.FmtValue.CStatus == 0 || item.FmtValue.CStatus == 1)
                .map(|item| item.FmtValue.Anonymous.doubleValue)
                .sum::<f64>();
            Some(sum.clamp(0.0, 100.0))
        }
    }
}

fn cpu_name() -> String {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key = wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let value = wide("ProcessorNameString");
    let mut buf = [0u16; 128];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    // SAFETY: a buffer of the size passed.
    let rc = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes)
    };
    if rc != 0 {
        return "CPU".into();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

const MB: f64 = 1024.0 * 1024.0;
const GB: f64 = MB * 1024.0;

/// The panel's figures; `since`: the detailed style's are read too (it is the one drawn).
/// `client`: the game window's client size.
fn sample(
    cpu: &mut Cpu,
    gpu: Option<&Gpu3d>,
    adapter: Option<&IDXGIAdapter3>,
    names: &(String, String),
    since: Option<&mut Since>,
    client: [u32; 2],
) -> Stats {
    // SAFETY: plain structs filled by the calls.
    let (working, used, total, committed, free, commit) = unsafe {
        let mut pm = std::mem::zeroed::<PROCESS_MEMORY_COUNTERS_EX>();
        pm.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        GetProcessMemoryInfo(GetCurrentProcess(), std::ptr::from_mut(&mut pm).cast(), pm.cb);
        let mut ms = std::mem::zeroed::<MEMORYSTATUSEX>();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut ms);
        (
            pm.WorkingSetSize as f64,
            ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys) as f64,
            ms.ullTotalPhys as f64,
            pm.PrivateUsage as f64,
            ms.ullAvailPhys as f64,
            (ms.ullTotalPageFile.saturating_sub(ms.ullAvailPageFile) as f64, ms.ullTotalPageFile as f64),
        )
    };
    let mut vram = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: a plain query filling our struct.
    let vram = match adapter.map(|a| unsafe { a.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut vram) }) {
        Some(Ok(())) => Some((vram.CurrentUsage as f64 / GB, vram.Budget as f64 / GB)),
        _ => None,
    };
    let (fps, ms) = frame_figures();
    let (draws, half_minute) = more_figures();
    let detail = since.map(|since| {
        let (history, new) = frame_times(&mut since.frames);
        let recent = &history[history.len() - new..];
        let worst = recent.iter().copied().fold(0.0f32, f32::max);
        let mut sorted = history.clone();
        sorted.sort_by(f32::total_cmp);
        let p99 = sorted.get(sorted.len().saturating_sub(1) * 99 / 100).copied().unwrap_or(0.0);
        let low = if p99 > 0.0 { 1e3 / f64::from(p99) } else { 0.0 };
        let mut shared = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        // SAFETY: a plain query filling our struct.
        let shared = match adapter.map(|a| unsafe { a.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &mut shared) }) {
            Some(Ok(())) => Some(shared.CurrentUsage as f64 / GB),
            _ => None,
        };
        // The card's busy time a frame: the time since the last refresh less its idle time, over the frames.
        let now = std::time::Instant::now();
        let idle_us = crate::host::CARD_IDLE_TOTAL_US.load(Ordering::Relaxed);
        let card_ms = since.at.map_or(0.0, |at| {
            let d_us = (now - at).as_secs_f64() * 1e6;
            let d_idle = idle_us.saturating_sub(since.idle_us) as f64;
            (d_us - d_idle).max(0.0) / 1e3 / new.max(1) as f64
        });
        (since.at, since.idle_us) = (Some(now), idle_us);
        Detail {
            history,
            worst: f64::from(worst),
            low,
            card_ms,
            committed: committed / GB,
            shared,
            free: free / GB,
            commit: (commit.0 / GB, commit.1 / GB),
            cost_ms: since.cost_ms,
        }
    });
    let picture = picture(client);
    let shown = fps * f64::from(picture.per_frame);
    Stats {
        detail,
        draws,
        half_minute,
        fps,
        ms,
        cpu: cpu.percent(),
        gpu: gpu.and_then(Gpu3d::percent),
        ram: (working / GB, used / GB, total / GB),
        vram,
        cpu_name: names.0.clone(),
        gpu_name: names.1.clone(),
        picture,
        shown,
        making: crate::pipeline::making(),
    }
}

/// "960x540 → 1920x1080", or the one size when they are the same.
fn sizes(p: &Picture) -> String {
    match (p.render, p.output) {
        (Some(r), Some(o)) if r != o => format!("{}x{} \u{2192} {}x{}", r[0], r[1], o[0], o[1]),
        (_, Some(o)) => format!("{}x{}", o[0], o[1]),
        (Some(r), None) => format!("{}x{}", r[0], r[1]),
        (None, None) => "...".into(),
    }
}

/// "AMD FSR 3 · 2x", "DLSS · 4x" or off.
fn framegen_text(p: &Picture) -> String {
    match p.framegen {
        Some("DLSS") => format!("DLSS \u{b7} {}x", p.per_frame),
        Some(maker) => format!("{maker} FSR 3 \u{b7} {}x", p.per_frame),
        None => t("desligada", "off").into(),
    }
}

/// The row that says pipelines are still being made, while there are.
fn making_text(making: u64) -> Option<String> {
    (making > 0).then(|| format!("{making} {}", t("compilando", "compiling")))
}

/// Whether a window of this process is in front.
fn ours_in_front() -> bool {
    let mut pid = 0u32;
    // SAFETY: plain queries.
    unsafe {
        let front = GetForegroundWindow();
        GetWindowThreadProcessId(front, &mut pid);
        !front.is_null() && pid == GetCurrentProcessId()
    }
}

/// The panel's gap to the window corner, and its scale, for a frame `h` pixels tall (the design is
/// made for 1080).
pub(crate) fn scale(h: usize) -> f32 {
    (h as f32 / 1080.0).clamp(0.75, 4.0)
}

pub(crate) fn margin(h: usize) -> usize {
    (8.0 * scale(h)).round() as usize
}

const FACE: &str = "Segoe UI";
const BG: [u8; 3] = [12, 13, 16];
const DIM: [u8; 3] = [140, 146, 158];
const DIMMER: [u8; 3] = [104, 110, 122];
const WHITE: [u8; 3] = [240, 242, 246];
/// Font slots: big number, semibold value, regular row, small hardware line.
const BIG: usize = 0;
const VALUE: usize = 1;
const ROW: usize = 2;
const SMALL: usize = 3;

/// GDI as a glyph rasteriser only: each run is drawn white on black, without smoothing, at
/// [`SS`] times the size into a scratch DIB, and each pixel's share of lit samples becomes the
/// coverage the pure canvas blends in the run's colour. (GDI's own grey-scale smoothing gave
/// some runs a heavier weight than others of the same font, run to run.)
struct Gdi {
    dc: HDC,
    fonts: [HFONT; 4],
    /// Ascent of each font, in pixels.
    ascent: [i32; 4],
}

/// Samples per pixel on each axis.
const SS: i32 = 4;

impl Gdi {
    fn new(s: f32) -> Option<Gdi> {
        let face = wide(FACE);
        let make = |px: f32, weight: i32| {
            // SAFETY: a plain font creation.
            unsafe {
                CreateFontW(-(px * s * SS as f32).round() as i32, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, NONANTIALIASED_QUALITY as u32, 0, face.as_ptr())
            }
        };
        // SAFETY: a memory DC compatible with the screen.
        let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        let fonts = [make(34.0, 600), make(15.0, 600), make(14.0, 400), make(12.5, 400)];
        let mut g = Gdi { dc, fonts, ascent: [0; 4] };
        if dc.is_null() || fonts.iter().any(|f| f.is_null()) {
            return None; // Drop frees what exists.
        }
        for i in 0..4 {
            // SAFETY: live DC and font; a plain struct filled by the call.
            unsafe {
                SelectObject(dc, g.fonts[i]);
                let mut tm = std::mem::zeroed::<TEXTMETRICW>();
                GetTextMetricsW(dc, &mut tm);
                g.ascent[i] = (tm.tmAscent + SS / 2) / SS;
            }
        }
        Some(g)
    }

    /// The run's size at [`SS`] times.
    fn extent(&self, font: usize, t: &[u16]) -> (i32, i32) {
        let mut size = SIZE { cx: 0, cy: 0 };
        // SAFETY: live DC and font, a slice and its length.
        unsafe {
            SelectObject(self.dc, self.fonts[font]);
            GetTextExtentPoint32W(self.dc, t.as_ptr(), t.len() as i32, &mut size);
        }
        (size.cx, size.cy)
    }

    fn measure(&self, font: usize, text: &str) -> (i32, i32) {
        let t: Vec<u16> = text.encode_utf16().collect();
        let (w, h) = self.extent(font, &t);
        ((w + SS - 1) / SS, (h + SS - 1) / SS)
    }

    /// Draws `text` with its top-left at (x, y) in `rgb`.
    fn draw(&self, canvas: &mut Bitmap, font: usize, text: &str, x: i32, y: i32, rgb: [u8; 3]) {
        let t: Vec<u16> = text.encode_utf16().collect();
        let (big_w, big_h) = self.extent(font, &t);
        // A pixel of room on the right for overhanging glyphs.
        let (w, h) = ((big_w + SS - 1) / SS + 1, (big_h + SS - 1) / SS);
        if big_w <= 0 || h <= 0 {
            return;
        }
        let (dw, dh) = (w * SS, h * SS);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dw,
                biHeight: -dh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }],
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: a DIB section of dw x dh x 4 bytes (zeroed: black) selected for the text, read
        // after GdiFlush, and freed here.
        unsafe {
            let dib = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if dib.is_null() || bits.is_null() {
                return;
            }
            let old = SelectObject(self.dc, dib);
            SelectObject(self.dc, self.fonts[font]);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, 0x00ff_ffff);
            TextOutW(self.dc, 0, 0, t.as_ptr(), t.len() as i32);
            GdiFlush();
            let samples = std::slice::from_raw_parts(bits.cast::<u8>(), (dw * dh) as usize * 4);
            let full = (SS * SS) as u32;
            for row in 0..h {
                for col in 0..w {
                    let (px, py) = (x + col, y + row);
                    if px < 0 || py < 0 {
                        continue;
                    }
                    let mut lit = 0;
                    for sy in row * SS..(row + 1) * SS {
                        let line = (sy * dw) as usize * 4;
                        for sx in col * SS..(col + 1) * SS {
                            lit += u32::from(samples[line + sx as usize * 4 + 1] > 127);
                        }
                    }
                    if lit > 0 {
                        canvas.over(px as usize, py as usize, rgb, (lit * 255 + full / 2) / full);
                    }
                }
            }
            SelectObject(self.dc, old);
            DeleteObject(dib);
        }
    }
}

impl Drop for Gdi {
    fn drop(&mut self) {
        // SAFETY: objects this value made.
        unsafe {
            for f in self.fonts {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

fn fps_colour(fps: f64) -> [u8; 3] {
    if fps >= 55.0 {
        [96, 220, 130]
    } else if fps >= 30.0 {
        [250, 204, 70]
    } else {
        [255, 98, 88]
    }
}

/// Draws the panel for a frame `frame_h` pixels tall: a premultiplied RGBA bitmap, sized to its
/// content.
pub(crate) fn render(stats: &Stats, frame_h: usize) -> Option<Bitmap> {
    let s = scale(frame_h);
    let px = |v: f32| (v * s).round() as i32;
    let g = Gdi::new(s)?;
    let (pad, gap) = (px(12.0), px(10.0));
    let pct = |p: f64| format!("{p:.0}%");
    let rate = |r: f64| if r < 10.0 { format!("{r:.1} fps") } else { format!("{r:.0} fps") };
    let fg_on = stats.picture.framegen.is_some();
    let mut rows: Vec<(&str, String)> = vec![
        ("Console", stats.picture.console.to_owned()),
        (t("Resolução", "Resolution"), sizes(&stats.picture)),
        ("Upscaler", stats.picture.upscaler.to_owned()),
        (t("Geração de quadros", "Frame generation"), framegen_text(&stats.picture)),
    ];
    if fg_on {
        rows.push((t("Quadros reais", "Real frames"), rate(stats.fps)));
    }
    rows.extend([
        ("30 s high", stats.half_minute.map_or("...".into(), |(high, _, _)| rate(high))),
        ("30 s low", stats.half_minute.map_or("...".into(), |(_, low, _)| rate(low))),
        ("30 s avg", stats.half_minute.map_or("...".into(), |(_, _, mean)| format!("{mean:.1} fps"))),
        ("Draws", format!("{:.0} / frame", stats.draws)),
        ("CPU", pct(stats.cpu)),
        ("GPU", stats.gpu.map_or("n/a".into(), pct)),
        ("RAM", format!("{:.1} GB  \u{b7}  {:.1} / {:.0} GB", stats.ram.0, stats.ram.1, stats.ram.2)),
        ("VRAM", stats.vram.map_or("n/a".into(), |(u, b)| format!("{u:.1} / {b:.1} GB"))),
    ]);
    if let Some(making) = making_text(stats.making) {
        rows.push(("Pipelines", making));
    }
    let hardware = [
        short_cpu(&stats.cpu_name),
        short_gpu(&stats.gpu_name),
        format!("{:.0} GB RAM  \u{b7}  opti-vicity", stats.ram.2.round()),
    ];
    // With frame generation, the frames shown (the real ones have a row of their own).
    let fps_text = format!("{:.0}", stats.shown);
    let ms_text = format!("{:.1} ms", stats.ms);
    // Width: the widest line, with at least a comfortable minimum.
    let top = g.measure(BIG, &fps_text).0 + px(6.0) + g.measure(SMALL, "FPS").0 + gap * 2 + g.measure(VALUE, &ms_text).0;
    let body = rows.iter().map(|(l, v)| g.measure(ROW, l).0 + gap * 2 + g.measure(ROW, v).0);
    let foot = hardware.iter().map(|t| g.measure(SMALL, t).0);
    let inner = body.chain(foot).chain([top]).max().unwrap_or(0).max(px(190.0));
    let (w, row_h) = (inner + 2 * pad, g.measure(ROW, "Ag").1 + px(3.0));
    let big_h = g.measure(BIG, "0").1;
    let small_h = g.measure(SMALL, "Ag").1 + px(1.0);
    let sep = px(9.0);
    let h = pad + big_h + sep + rows.len() as i32 * row_h + sep + hardware.len() as i32 * small_h + pad - px(1.0);
    let mut bm = Bitmap::new(w as usize, h as usize);
    bm.fill_round((0, 0, w as usize, h as usize), 10.0 * s, BG, 218);

    let right = |font, text: &str| w - pad - g.measure(font, text).0;
    let mut y = pad;
    // The big number with FPS beside it on the same baseline; the frame time at the right edge.
    g.draw(&mut bm, BIG, &fps_text, pad, y, fps_colour(stats.shown));
    let nx = pad + g.measure(BIG, &fps_text).0 + px(6.0);
    g.draw(&mut bm, SMALL, if fg_on { "FPS (FG)" } else { "FPS" }, nx, y + g.ascent[BIG] - g.ascent[SMALL], DIM);
    g.draw(&mut bm, VALUE, &ms_text, right(VALUE, &ms_text), y + g.ascent[BIG] - g.ascent[VALUE], WHITE);
    y += big_h + sep / 2;
    let line = |bm: &mut Bitmap, y: i32| {
        for x in pad..w - pad {
            bm.over(x as usize, y as usize, [255, 255, 255], 24);
        }
    };
    line(&mut bm, y);
    y += sep - sep / 2;
    for (label, value) in &rows {
        g.draw(&mut bm, ROW, label, pad, y, DIM);
        g.draw(&mut bm, ROW, value, right(ROW, value), y, WHITE);
        y += row_h;
    }
    y += sep / 2 - 1;
    line(&mut bm, y);
    y += sep - sep / 2 + 1;
    for (i, t) in hardware.iter().enumerate() {
        g.draw(&mut bm, SMALL, t, pad, y, if i < 2 { DIM } else { DIMMER });
        y += small_h;
    }
    Some(bm)
}

/// Draws the panel as one line for the top of a frame `frame_h` pixels tall: the frame rate large
/// at the left with its frame time under "FPS", then each figure as a small grey name over its
/// value, left to right, split into groups by thin lines. A premultiplied RGBA bitmap, sized to
/// its content.
pub(crate) fn render_bar(stats: &Stats, frame_h: usize) -> Option<Bitmap> {
    let s = scale(frame_h);
    let px = |v: f32| (v * s).round() as i32;
    let g = Gdi::new(s)?;
    let (pad_x, pad_y, gap, group_gap) = (px(14.0), px(6.0), px(18.0), px(26.0));
    let pct = |p: f64| format!("{p:.0}%");
    let rate = |r: f64| if r < 10.0 { format!("{r:.1}") } else { format!("{r:.0}") };
    let fg_on = stats.picture.framegen.is_some();
    // Groups of (name, value): the frame rates, the machine, the picture.
    let mut rates: Vec<(&str, String)> = Vec::new();
    if fg_on {
        rates.push((t("Reais", "Real"), rate(stats.fps)));
    }
    rates.extend([
        (t("30 s mín", "30 s low"), stats.half_minute.map_or("...".into(), |(_, low, _)| rate(low))),
        (t("30 s méd", "30 s avg"), stats.half_minute.map_or("...".into(), |(_, _, mean)| format!("{mean:.1}"))),
    ]);
    let machine: Vec<(&str, String)> = vec![
        ("CPU", pct(stats.cpu)),
        ("GPU", stats.gpu.map_or("n/a".into(), pct)),
        ("RAM", format!("{:.1} GB", stats.ram.0)),
        ("VRAM", stats.vram.map_or("n/a".into(), |(u, b)| format!("{u:.1} / {b:.1} GB"))),
    ];
    let mut picture: Vec<(&str, String)> = vec![
        (t("Resolução", "Resolution"), sizes(&stats.picture)),
        ("Upscaler", stats.picture.upscaler.clone()),
        ("FG", framegen_text(&stats.picture)),
    ];
    if let Some(making) = making_text(stats.making) {
        picture.push(("Pipelines", making));
    }
    let groups = [rates, machine, picture];
    let fps_text = format!("{:.0}", stats.shown);
    let fps_label = if fg_on { "FPS (FG)" } else { "FPS" };
    let ms_text = format!("{:.1} ms", stats.ms);
    let big_w = g.measure(BIG, &fps_text).0;
    let side_w = g.measure(SMALL, fps_label).0.max(g.measure(SMALL, &ms_text).0);
    let cell_w = |(name, value): &(&str, String)| g.measure(SMALL, name).0.max(g.measure(VALUE, value).0);
    let cells: i32 = groups.iter().map(|group| group.iter().map(cell_w).sum::<i32>() + gap * (group.len() as i32 - 1).max(0)).sum();
    let w = pad_x + big_w + px(6.0) + side_w + groups.len() as i32 * group_gap + cells + pad_x;
    let (big_h, small_h, value_h) = (g.measure(BIG, "0").1, g.measure(SMALL, "Ag").1, g.measure(VALUE, "Ag").1);
    let h = pad_y + big_h.max(small_h + value_h) + pad_y;
    let mut bm = Bitmap::new(w as usize, h as usize);
    bm.fill_round((0, 0, w as usize, h as usize), 8.0 * s, BG, 218);
    let big_y = (h - big_h) / 2;
    g.draw(&mut bm, BIG, &fps_text, pad_x, big_y, fps_colour(stats.shown));
    // "FPS" level with the top of the number, the frame time under it.
    let mut x = pad_x + big_w + px(6.0);
    let pair_y = (h - small_h - value_h) / 2;
    g.draw(&mut bm, SMALL, fps_label, x, pair_y, DIM);
    g.draw(&mut bm, SMALL, &ms_text, x, pair_y + small_h, WHITE);
    x += side_w;
    for group in &groups {
        // A thin line between groups.
        let line_x = x + group_gap / 2;
        for y in pad_y + px(2.0)..h - pad_y - px(2.0) {
            bm.over(line_x as usize, y as usize, [255, 255, 255], 36);
        }
        x += group_gap;
        for (i, cell) in group.iter().enumerate() {
            if i > 0 {
                x += gap;
            }
            g.draw(&mut bm, SMALL, cell.0, x, pair_y, DIM);
            g.draw(&mut bm, VALUE, &cell.1, x, pair_y + small_h, WHITE);
            x += cell_w(cell);
        }
    }
    Some(bm)
}

const ACCENT: [u8; 3] = [90, 160, 255];
const GREEN: [u8; 3] = [96, 220, 130];
const YELLOW: [u8; 3] = [250, 204, 70];
const RED: [u8; 3] = [255, 98, 88];

/// The colour of a frame's time: within 60 a second, within 30, slower.
fn time_colour(ms: f32) -> [u8; 3] {
    if ms <= 17.5 {
        GREEN
    } else if ms <= 34.5 {
        YELLOW
    } else {
        RED
    }
}

/// The colour of a share of something limited: fine, near the limit (`near`), at it (`at`).
fn part_colour(part: f64, near: f64, at: f64) -> [u8; 3] {
    if part >= at {
        RED
    } else if part >= near {
        YELLOW
    } else {
        GREEN
    }
}

/// A count as it is read at a glance: 5210, 12.4K, 1.2M.
fn count(n: f64) -> String {
    if n >= 999_500.0 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 10_000.0 {
        format!("{:.1}K", n / 1e3)
    } else {
        format!("{n:.0}")
    }
}

/// A plain rectangle of `rgb` at opacity `a`.
fn rect(bm: &mut Bitmap, x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3], a: u32) {
    for py in y.max(0)..y + h {
        for px in x.max(0)..x + w {
            bm.over(px as usize, py as usize, rgb, a);
        }
    }
}

/// The last frames' times as bars from the bottom of a box `w` x `h` at (x, y), the box as
/// high as 33.3 ms (30 a second), or more where frames are longer, with lines at 16.7 and
/// 33.3 ms (after Skunk's graph).
fn graph(bm: &mut Bitmap, (x, y, w, h): (i32, i32, i32, i32), history: &[f32], s: f32) {
    bm.fill_round((x as usize, y as usize, w as usize, h as usize), 3.0 * s, [0, 0, 0], 110);
    let longest = history.iter().copied().fold(0.0f32, f32::max);
    let top_ms = if longest <= 33.4 { 33.4 } else if longest <= 66.7 { 66.7 } else { (longest / 50.0).ceil() * 50.0 };
    for mark in [16.67f32, 33.33] {
        if mark < top_ms {
            rect(bm, x + 1, y + h - 1 - (mark / top_ms * (h - 2) as f32) as i32, w - 2, 1, [255, 255, 255], 40);
        }
    }
    let each = (w - 2) as f32 / HISTORY as f32;
    let shown = history.len().min(HISTORY);
    for (i, &ms) in history[history.len() - shown..].iter().enumerate() {
        let slot = HISTORY - shown + i;
        let bx = x + 1 + (slot as f32 * each) as i32;
        let bw = (x + 1 + ((slot + 1) as f32 * each) as i32 - bx).max(1);
        let bh = ((ms / top_ms).min(1.0) * (h - 2) as f32).round().max(1.0) as i32;
        rect(bm, bx, y + h - 1 - bh, bw, bh, time_colour(ms), 230);
    }
}

/// Draws the detailed style for a frame `frame_h` pixels tall: the box's family (dark
/// translucent rounded panel, the same fonts and colours) with what the frame costs, top to
/// bottom: the frame rates, the frame's time and the longest's with the last frames' times as a
/// graph; bars for the card's share of a frame and how full the PC's and the card's memory are;
/// memory; the frame and the loads; what this panel takes. Layout after Skunk's telemetry panel
/// (`host/ui/hud_view.rs`), GPL-3.0-or-later. A premultiplied RGBA bitmap, sized to its content.
pub(crate) fn render_detailed(stats: &Stats, frame_h: usize) -> Option<Bitmap> {
    let d = stats.detail.clone().unwrap_or_default();
    let s = scale(frame_h);
    let px = |v: f32| (v * s).round() as i32;
    let g = Gdi::new(s)?;
    let fg_on = stats.picture.framegen.is_some();
    let pad = px(14.0);
    let pct = |p: f64| format!("{p:.0}%");

    // The bars: how busy, how full.
    let frame = stats.ms.max(0.001);
    let card = (d.card_ms / frame).clamp(0.0, 1.0);
    let vram = stats.vram.map_or(0.0, |(u, b)| if b > 0.0 { u / b } else { 0.0 });
    let ram = if stats.ram.2 > 0.0 { stats.ram.1 / stats.ram.2 } else { 0.0 };
    let bars: [(&str, f64, String, [u8; 3]); 3] = [
        (t("PLACA (GPU)", "CARD (GPU)"), card, format!("{:.0}%  {:.1} ms", card * 100.0, d.card_ms), part_colour(card, 0.85, 0.97)),
        ("VRAM", vram, stats.vram.map_or("n/a".into(), |(u, b)| format!("{u:.1} / {b:.1} GB")), part_colour(vram, 0.85, 0.95)),
        ("RAM", ram, format!("{:.1} / {:.0} GB", stats.ram.1, stats.ram.2), part_colour(ram, 0.85, 0.93)),
    ];
    // The counts, two in a line: memory, then the frame and the loads.
    let held: Vec<(&str, String, [u8; 3])> = vec![
        (t("RAM do processo", "Process RAM"), format!("{:.1} GB", d.committed), WHITE),
        (t("Em uso (working set)", "Working set"), format!("{:.1} GB", stats.ram.0), WHITE),
        (
            t("RAM livre", "Free RAM"),
            format!("{:.1} GB", d.free),
            if d.free < 2.0 { RED } else if d.free < 4.0 { YELLOW } else { WHITE },
        ),
        (
            t("VRAM compartilhada", "Shared VRAM"),
            d.shared.map_or("n/a".into(), |gb| format!("{gb:.1} GB")),
            if d.shared.is_some_and(|gb| gb >= 1.0) { YELLOW } else { WHITE },
        ),
        (
            t("Commit do sistema", "System commit"),
            format!("{:.1} / {:.0} GB", d.commit.0, d.commit.1),
            if d.commit.1 > 0.0 && d.commit.1 - d.commit.0 < 4.0 { YELLOW } else { WHITE },
        ),
        (
            t("Pipelines", "Pipelines"),
            making_text(stats.making).unwrap_or_else(|| t("prontos", "ready").into()),
            if stats.making > 0 { YELLOW } else { WHITE },
        ),
    ];
    let per_frame: Vec<(&str, String, [u8; 3])> = vec![
        ("Draws", count(stats.draws), WHITE),
        (t("1% mais lentos", "1% low"), if d.low > 0.0 { format!("{:.0} fps", d.low) } else { "...".into() }, WHITE),
        ("CPU", pct(stats.cpu), WHITE),
        ("GPU", stats.gpu.map_or("n/a".into(), pct), WHITE),
    ];
    let captions = [t("MEMÓRIA", "MEMORY"), t("QUADRO E CARGA", "FRAME AND LOAD")];
    let footer = [
        format!("{}  \u{b7}  {}  \u{b7}  {}", stats.picture.console, sizes(&stats.picture), stats.picture.upscaler),
        format!(
            "{} {:.1} ms {}  \u{b7}  opti-vicity",
            t("este painel", "this panel"),
            d.cost_ms,
            t("por atualização (thread próprio)", "a refresh (own thread)"),
        ),
    ];

    // The top: the frames rendered large; at the right half those shown with frame
    // generation, or that it is off.
    let real_text = format!("{:.0}", stats.fps);
    let shown_text = format!("{:.0}", stats.shown);
    let fg_text = framegen_text(&stats.picture);
    let frame_line = format!("{} {:.1} ms  \u{b7}  {} {:.0} ms", t("quadro", "frame"), stats.ms, t("pior", "worst"), d.worst);

    // Width: the widest of what is drawn, with at least a comfortable minimum.
    let stack = |a: &str, b: &str| g.measure(SMALL, a).0.max(g.measure(SMALL, b).0);
    let top_half = g.measure(BIG, &real_text).0 + px(6.0) + stack("FPS", t("reais", "real"));
    let top_right = if fg_on {
        g.measure(BIG, &shown_text).0 + px(6.0) + stack("FPS", &fg_text)
    } else {
        stack(t("Geração de quadros", "Frame generation"), &fg_text)
    };
    let cell_w = |(name, value, _): &(&str, String, [u8; 3])| g.measure(SMALL, name).0.max(g.measure(VALUE, value).0) + px(10.0);
    let column = held.iter().chain(per_frame.iter()).map(cell_w).max().unwrap_or(0);
    let bar_w = bars.iter().map(|(n, _, v, _)| g.measure(SMALL, n).0 + px(16.0) + g.measure(VALUE, v).0).max().unwrap_or(0);
    let inner = [px(372.0), 2 * top_half.max(top_right) + px(12.0), 2 * column, bar_w, g.measure(ROW, &frame_line).0]
        .into_iter()
        .chain(footer.iter().map(|f| g.measure(SMALL, f).0))
        .max()
        .unwrap_or(0);
    let w = inner + 2 * pad;
    let column = inner / 2;
    let rows = |list: &[(&str, String, [u8; 3])]| list.len().div_ceil(2) as i32;

    // Height, as drawn below.
    let big_h = g.measure(BIG, "0").1;
    let row_h = g.measure(ROW, "Ag").1 + px(3.0);
    let small_h = g.measure(SMALL, "Ag").1 + px(1.0);
    let value_h = g.measure(VALUE, "Ag").1;
    let graph_h = px(54.0);
    let bar_th = px(7.0);
    let bar_h = small_h.max(value_h) + px(3.0) + bar_th + px(9.0);
    let cell_h = small_h + value_h + px(6.0);
    let sep = px(9.0);
    let caption_h = small_h + px(2.0);
    let h = pad + big_h + px(6.0) + row_h + px(2.0) + graph_h + px(12.0) + bars.len() as i32 * bar_h + sep - px(4.0)
        + caption_h
        + rows(&held) * cell_h
        + px(4.0)
        + caption_h
        + rows(&per_frame) * cell_h
        + sep
        + footer.len() as i32 * small_h
        + pad;
    let mut bm = Bitmap::new(w as usize, h as usize);
    bm.fill_round((0, 0, w as usize, h as usize), 10.0 * s, BG, 218);
    let right = |font, text: &str| w - pad - g.measure(font, text).0;
    let line = |bm: &mut Bitmap, y: i32| rect(bm, pad, y, w - 2 * pad, 1, [255, 255, 255], 24);

    let mut y = pad;
    // The rates, each number with "FPS" and what it counts stacked beside it.
    let pair = |bm: &mut Bitmap, x: i32, top: &str, under: &str, colour: [u8; 3]| {
        let top_y = y + g.ascent[BIG] - g.ascent[SMALL] - small_h;
        g.draw(bm, SMALL, top, x, top_y, colour);
        g.draw(bm, SMALL, under, x, top_y + small_h, DIM);
    };
    g.draw(&mut bm, BIG, &real_text, pad, y, fps_colour(stats.fps));
    pair(&mut bm, pad + g.measure(BIG, &real_text).0 + px(6.0), "FPS", t("reais", "real"), DIM);
    let half = pad + column + px(6.0);
    if fg_on {
        g.draw(&mut bm, BIG, &shown_text, half, y, ACCENT);
        pair(&mut bm, half + g.measure(BIG, &shown_text).0 + px(6.0), "FPS", &fg_text, ACCENT);
    } else {
        pair(&mut bm, half, t("Geração de quadros", "Frame generation"), &fg_text, DIM);
    }
    y += big_h + px(6.0);
    g.draw(&mut bm, ROW, &frame_line, pad, y, DIM);
    y += row_h + px(2.0);
    graph(&mut bm, (pad, y, w - 2 * pad, graph_h), &d.history, s);
    y += graph_h + px(12.0);

    for (name, part, value, colour) in &bars {
        g.draw(&mut bm, SMALL, name, pad, y + small_h.max(value_h) - small_h, DIM);
        g.draw(&mut bm, VALUE, value, right(VALUE, value), y, if *colour == GREEN { WHITE } else { *colour });
        let track_y = y + small_h.max(value_h) + px(3.0);
        bm.fill_round((pad as usize, track_y as usize, (w - 2 * pad) as usize, bar_th as usize), bar_th as f32 / 2.0, [255, 255, 255], 28);
        let filled = ((w - 2 * pad) as f64 * part.clamp(0.0, 1.0)).round() as i32;
        if filled > 0 {
            bm.fill_round((pad as usize, track_y as usize, filled.max(bar_th) as usize, bar_th as usize), bar_th as f32 / 2.0, *colour, 235);
        }
        y += bar_h;
    }

    line(&mut bm, y - px(4.0));
    y += sep - px(4.0);
    let cells = |bm: &mut Bitmap, y: i32, list: &[(&str, String, [u8; 3])]| {
        for (i, (name, value, colour)) in list.iter().enumerate() {
            let (cx, cy) = (pad + (i as i32 % 2) * column, y + (i as i32 / 2) * cell_h);
            g.draw(bm, SMALL, name, cx, cy, DIMMER);
            g.draw(bm, VALUE, value, cx, cy + small_h, *colour);
        }
    };
    g.draw(&mut bm, SMALL, captions[0], pad, y, ACCENT);
    y += caption_h;
    cells(&mut bm, y, &held);
    y += rows(&held) * cell_h + px(4.0);
    g.draw(&mut bm, SMALL, captions[1], pad, y, ACCENT);
    y += caption_h;
    cells(&mut bm, y, &per_frame);
    y += rows(&per_frame) * cell_h;
    y += sep / 2 - 1;
    line(&mut bm, y);
    y += sep - sep / 2 + 1;
    for (i, text) in footer.iter().enumerate() {
        g.draw(&mut bm, SMALL, text, pad, y, if i == 0 { DIM } else { DIMMER });
        y += small_h;
    }
    Some(bm)
}


/// The first-load session's phase in words.
fn phase_text(phase: crate::prime::Phase) -> &'static str {
    use crate::prime::Phase;
    match phase {
        Phase::Loading => t("Carregando\u{2026}", "Loading\u{2026}"),
        Phase::World | Phase::Settling => t("Mundo carregado, anotando o que ele usa\u{2026}", "World loaded, noting what it uses\u{2026}"),
        Phase::Done => t("Pronto, reiniciando\u{2026}", "Done, restarting\u{2026}"),
    }
}

/// Draws the first-load session's banner (`JAXE_PRIME=1`, before the world is drawn) for a frame
/// `frame_h` pixels tall: what the player is to do and what happens next, in the panel's style,
/// sized to its content, for the top of the game window.
pub(crate) fn render_prime_banner(frame_h: usize) -> Option<Bitmap> {
    let s = scale(frame_h.max(1));
    let px = |v: f32| (v * s).round() as i32;
    let g = Gdi::new(s)?;
    let first = t(
        "Primeira carregada desta vers\u{e3}o: entre no jogo (A / Espa\u{e7}o).",
        "First load of this version: enter the game (A / Space).",
    );
    let second = t(
        "Depois ele termina de preparar tudo e reinicia sozinho, j\u{e1} pronto.",
        "Then it finishes preparing everything and restarts by itself, ready.",
    );
    let (pad_x, pad_y, gap) = (px(18.0), px(10.0), px(4.0));
    let (w1, h1) = g.measure(VALUE, first);
    let (w2, h2) = g.measure(ROW, second);
    let (w, h) = (w1.max(w2) + 2 * pad_x, pad_y + h1 + gap + h2 + pad_y);
    let mut bm = Bitmap::new(w as usize, h as usize);
    bm.fill_round((0, 0, w as usize, h as usize), 10.0 * s, BG, 228);
    // A thin accent line along the left edge.
    bm.fill_round((px(6.0) as usize, pad_y as usize, px(3.0) as usize, (h - 2 * pad_y) as usize), 1.5 * s, ACCENT, 255);
    g.draw(&mut bm, VALUE, first, (w - w1) / 2, pad_y, WHITE);
    g.draw(&mut bm, ROW, second, (w - w2) / 2, pad_y + h1 + gap, DIM);
    Some(bm)
}

/// Draws the first-load session's screen (`JAXE_PRIME=1`, from the world on) for a client area
/// `w` x `h`: opaque black over the whole of it, the session's progress centred, so that the
/// title's own picture never shows while it loads the world unattended.
pub(crate) fn render_prime(shown: &crate::prime::Shown, w: usize, h: usize) -> Option<Bitmap> {
    let (w, h) = (w.max(1), h.max(1));
    let s = scale(h) * 1.25;
    let px = |v: f32| (v * s).round() as i32;
    let g = Gdi::new(s)?;
    let mut bm = Bitmap::new(w, h);
    for p in bm.px.chunks_exact_mut(4) {
        p.copy_from_slice(&[0, 0, 0, 255]);
    }
    let secs = shown.elapsed.as_secs();
    let elapsed = format!("{}:{:02}", secs / 60, secs % 60);
    // Only what is made, and what waits: the world keeps asking for more as it loads, so an "of
    // how many" would grow under the player's eyes and read as a false total.
    let mut counts = format!(
        "{} {}  \u{b7}  {} {}",
        shown.translated,
        t("shaders traduzidos", "shaders translated"),
        shown.made,
        t("pipelines prontos", "pipelines ready"),
    );
    if shown.waiting > 0 {
        counts.push_str(&format!("  \u{b7}  {} {}", shown.waiting, t("na fila", "queued")));
    }
    let done = shown.phase == crate::prime::Phase::Done;
    let lines: [(usize, &str, [u8; 3], i32); 5] = [
        (BIG, t("Preparando o jogo pela primeira vez", "Preparing the game for the first time"), WHITE, px(14.0)),
        (
            ROW,
            t(
                "O jogo carrega o mundo uma vez para ficar pronto e depois reinicia sozinho",
                "The game loads the world once to get ready, then restarts by itself",
            ),
            DIM,
            px(34.0),
        ),
        (VALUE, phase_text(shown.phase), if done { GREEN } else { ACCENT }, px(10.0)),
        (BIG, &elapsed, WHITE, px(12.0)),
        (ROW, &counts, DIMMER, 0),
    ];
    let height: i32 = lines.iter().map(|&(font, text, _, after)| g.measure(font, text).1 + after).sum();
    let mut y = (h as i32 - height) / 2;
    for &(font, text, colour, after) in &lines {
        let (tw, th) = g.measure(font, text);
        g.draw(&mut bm, font, text, (w as i32 - tw) / 2, y, colour);
        y += th + after;
    }
    Some(bm)
}

/// Sets the layered window's picture and position in one go.
///
/// # Safety
/// `window` is a live layered window of this thread.
unsafe fn present(window: HWND, bm: &Bitmap, at: POINT) {
    // SAFETY: a 32-bit top-down DIB the size of the bitmap, filled with its premultiplied pixels
    // as BGRA, handed to UpdateLayeredWindow, then freed.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bm.w as i32,
                biHeight: -(bm.h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }],
        };
        let mut bits = std::ptr::null_mut();
        let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if !dib.is_null() && !bits.is_null() {
            let dst = std::slice::from_raw_parts_mut(bits.cast::<u8>(), bm.px.len());
            for (d, s) in dst.chunks_exact_mut(4).zip(bm.px.chunks_exact(4)) {
                d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
            }
            let old = SelectObject(dc, dib);
            let size = SIZE { cx: bm.w as i32, cy: bm.h as i32 };
            let from = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(window, screen, &at, &size, dc, &from, 0, &blend, ULW_ALPHA);
            SelectObject(dc, old);
            DeleteObject(dib);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    // SAFETY: the standard handlers; the picture is set by `present`, not by painting.
    unsafe {
        match msg {
            WM_NCHITTEST => HTTRANSPARENT as isize,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn run(game: HWND, adapter: Option<IDXGIAdapter3>) {
    let gpu_name = adapter
        .as_ref()
        // SAFETY: a plain query.
        .and_then(|a| unsafe { a.GetDesc().ok() })
        .map(|d| String::from_utf16_lossy(&d.Description).trim_end_matches('\0').trim().to_string())
        .unwrap_or_else(|| "GPU".into());
    let names = (cpu_name(), gpu_name.clone());
    let class = wide("OptiVicityOverlay");
    // SAFETY: window class and window made and used on this thread only.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if window.is_null() {
            tracing::warn!("overlay window not created");
            return;
        }
        // The first-load session's black screen, over the game's whole client area: owned by the
        // game's window and not topmost, so that it stays over the game when another program is
        // in front (the player still sees no picture) and never covers that program.
        let prime = crate::prime::on();
        let prime_window = if prime {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                game,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        } else {
            std::ptr::null_mut()
        };
        // Shown whether or not the game is in front: owned by the game's window, it stays just
        // above it in the order of windows and goes behind whatever the player switched to.
        let draw_prime = || {
            if prime_window.is_null() {
                return;
            }
            let mut client = std::mem::zeroed::<RECT>();
            let mut origin = POINT { x: 0, y: 0 };
            let show = IsWindow(game) != 0
                && IsIconic(game) == 0
                && IsWindowVisible(game) != 0
                && GetClientRect(game, &mut client) != 0
                && ClientToScreen(game, &mut origin) != 0
                && client.right > 0
                && client.bottom > 0;
            // Before the world: the banner at the top, the game playable. From the world on: the
            // black screen over all of it.
            let black = crate::prime::blocking();
            let drawn = || {
                if black {
                    render_prime(&crate::prime::shown(), client.right as usize, client.bottom as usize)
                } else {
                    render_prime_banner(client.bottom as usize)
                }
            };
            let Some(bm) = show.then(drawn).flatten() else {
                ShowWindow(prime_window, SW_HIDE);
                return;
            };
            let at = if black {
                origin
            } else {
                POINT {
                    x: origin.x + (client.right - bm.w as i32).max(0) / 2,
                    y: origin.y + margin(client.bottom as usize) as i32 * 2,
                }
            };
            present(prime_window, &bm, at);
            // (Its place in the order of windows is the owner's business: not touched.)
            SetWindowPos(prime_window, std::ptr::null_mut(), at.x, at.y, bm.w as i32, bm.h as i32, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
        };
        visible_at_start();
        tracing::info!(gpu = %gpu_name, panel = VISIBLE.load(Ordering::Relaxed), "overlay on (F10: panel style, then hidden)");
        let mut cpu = Cpu(0, 0);
        cpu.percent();
        let mut since = Since::default();
        let gpu = Gpu3d::new();
        let mut f10 = false;
        SetTimer(window, REFRESH, 500, None);
        // Often enough for a short press to be seen (frames last 50 ms and more).
        SetTimer(window, KEYS, 12, None);
        let mut shown_before = false;
        let mut refresh = |cpu: &mut Cpu, since: &mut Since| {
            let began = std::time::Instant::now();
            let style = STYLE.load(Ordering::Relaxed);
            let mut client = std::mem::zeroed::<RECT>();
            let mut origin = POINT { x: 0, y: 0 };
            // The trainer menu stands in the same corner: hidden while it is drawn.
            let show = VISIBLE.load(Ordering::Relaxed)
                && jaxe_menu::work() & jaxe_menu::DRAW == 0
                && IsWindow(game) != 0
                && IsIconic(game) == 0
                && IsWindowVisible(game) != 0
                && ours_in_front()
                && GetClientRect(game, &mut client) != 0
                && ClientToScreen(game, &mut origin) != 0;
            if !show {
                if shown_before {
                    ShowWindow(window, SW_HIDE);
                    shown_before = false;
                }
                return;
            }
            let size = [client.right.max(0) as u32, client.bottom.max(0) as u32];
            let stats = sample(cpu, gpu.as_ref(), adapter.as_ref(), &names, (style == DETAILED).then_some(&mut *since), size);
            let frame_h = client.bottom.max(1) as usize;
            let drawn = match style {
                BAR => render_bar(&stats, frame_h),
                DETAILED => render_detailed(&stats, frame_h),
                _ => render(&stats, frame_h),
            };
            let Some(bm) = drawn else {
                ShowWindow(window, SW_HIDE);
                shown_before = false;
                return;
            };
            let m = margin(frame_h) as i32;
            let at = POINT { x: origin.x + m, y: origin.y + m };
            present(window, &bm, at);
            SetWindowPos(window, HWND_TOPMOST, at.x, at.y, bm.w as i32, bm.h as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            shown_before = true;
            // Shown by the next refresh: what this one took, sampling, drawing and showing.
            since.cost_ms = began.elapsed().as_secs_f64() * 1e3;
        };
        refresh(&mut cpu, &mut since);
        draw_prime();
        let mut msg = std::mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER && msg.hwnd == window {
                if msg.wParam == REFRESH {
                    refresh(&mut cpu, &mut since);
                    draw_prime();
                } else if !prime {
                    // Edge-triggered: acts on the press, not the hold.
                    let d10 = GetAsyncKeyState(VK_F10) < 0;
                    if d10 && !f10 && ours_in_front() {
                        let (shown, style) =
                            f10_next(VISIBLE.load(Ordering::Relaxed), STYLE.load(Ordering::Relaxed), PICKED.load(Ordering::Relaxed));
                        VISIBLE.store(shown, Ordering::Relaxed);
                        STYLE.store(style, Ordering::Relaxed);
                        refresh(&mut cpu, &mut since);
                    }
                    f10 = d10;
                    // A change from the F1 menu or the trainer menu shows at once.
                    if CHANGED.swap(false, Ordering::Relaxed) {
                        refresh(&mut cpu, &mut since);
                    }
                }
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f10_shows_the_picked_style_then_the_others_then_hides() {
        // Picked the box: box, bar, detailed, hidden, box again.
        assert_eq!(f10_next(true, BOX, BOX), (true, BAR));
        assert_eq!(f10_next(true, BAR, BOX), (true, DETAILED));
        assert_eq!(f10_next(true, DETAILED, BOX), (false, BOX));
        assert_eq!(f10_next(false, BOX, BOX), (true, BOX));
        // Picked the bar: bar, detailed, box, hidden, bar again.
        assert_eq!(f10_next(true, BAR, BAR), (true, DETAILED));
        assert_eq!(f10_next(true, DETAILED, BAR), (true, BOX));
        assert_eq!(f10_next(true, BOX, BAR), (false, BAR));
        assert_eq!(f10_next(false, BAR, BAR), (true, BAR));
        // Picked the detailed: detailed, box, bar, hidden.
        assert_eq!(f10_next(true, DETAILED, DETAILED), (true, BOX));
        assert_eq!(f10_next(true, BOX, DETAILED), (true, BAR));
        assert_eq!(f10_next(true, BAR, DETAILED), (false, DETAILED));
        assert_eq!(f10_next(false, BAR, DETAILED), (true, DETAILED));
    }

    #[test]
    fn styles_by_name() {
        assert_eq!(style_of("bar"), BAR);
        assert_eq!(style_of(" Detailed "), DETAILED);
        assert_eq!(style_of("panel"), BOX);
        assert_eq!(style_of(""), BOX);
    }

    #[test]
    fn dlss_modes_by_their_ratios() {
        assert_eq!(dlss_mode(720, 1080), "Quality");
        assert_eq!(dlss_mode(1440, 2160), "Quality");
        assert_eq!(dlss_mode(1253, 2160), "Balanced");
        assert_eq!(dlss_mode(1080, 2160), "Performance");
        assert_eq!(dlss_mode(720, 2160), "Ultra Performance");
        assert_eq!(dlss_mode(1080, 1080), "DLAA");
    }

    fn example() -> Stats {
        Stats {
            fps: 21.7,
            ms: 46.1,
            cpu: 34.0,
            gpu: Some(61.0),
            ram: (9.2, 21.0, 31.9),
            vram: Some((7.9, 11.1)),
            cpu_name: "AMD Ryzen 7 5800X3D 8-Core Processor".into(),
            gpu_name: "NVIDIA GeForce RTX 3080 Ti".into(),
            draws: 4872.0,
            half_minute: Some((22.5, 17.2, 20.9)),
            picture: Picture {
                console: "Series S",
                upscaler: "DLSS Quality".into(),
                render: Some([1280, 720]),
                output: Some([1920, 1080]),
                framegen: Some("DLSS"),
                per_frame: 2,
            },
            shown: 43.4,
            making: 214,
            detail: Some(Detail {
                history: (0..120).map(|i| 42.0 + ((i * 7) % 13) as f32 - if i % 37 == 0 { -30.0 } else { 0.0 }).collect(),
                worst: 74.0,
                low: 14.0,
                card_ms: 24.7,
                committed: 14.2,
                shared: Some(0.4),
                free: 9.8,
                commit: (28.4, 36.0),
                cost_ms: 1.6,
            }),
        }
    }

    #[test]
    fn every_style_draws_with_and_without_figures() {
        let bare = Stats { ms: 33.0, fps: 30.0, shown: 30.0, ..Stats::default() };
        for stats in [bare, example()] {
            for h in [720, 1080, 2160] {
                assert!(render(&stats, h).is_some());
                assert!(render_bar(&stats, h).is_some());
                assert!(render_detailed(&stats, h).is_some());
            }
        }
    }

    #[test]
    fn the_first_load_screens_draw_opaque_and_sized() {
        use crate::prime::{Phase, Shown};
        for (w, h) in [(1280, 720), (1920, 1080), (3840, 2160)] {
            assert!(render_prime_banner(h).is_some_and(|b| b.w < w && b.h < h / 4));
            for phase in [Phase::World, Phase::Settling, Phase::Done] {
                let shown = Shown { phase, elapsed: std::time::Duration::from_secs(75), translated: 1200, made: 3400, waiting: 12 };
                let bm = render_prime(&shown, w, h).expect("drawn");
                assert_eq!((bm.w, bm.h), (w, h));
                assert!(bm.px.chunks_exact(4).all(|p| p[3] == 255), "the black screen hides the whole picture");
            }
        }
    }

    /// Writes a bitmap over the game-ish dark grey as a 24-bit BMP.
    fn save_bmp(bm: &Bitmap, path: &std::path::Path) {
        let row = (bm.w * 3).next_multiple_of(4);
        let mut out = Vec::with_capacity(54 + row * bm.h);
        let size = (54 + row * bm.h) as u32;
        out.extend(b"BM");
        out.extend(size.to_le_bytes());
        out.extend([0u8; 4]);
        out.extend(54u32.to_le_bytes());
        out.extend(40u32.to_le_bytes());
        out.extend((bm.w as i32).to_le_bytes());
        out.extend((bm.h as i32).to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(24u16.to_le_bytes());
        out.extend([0u8; 24]);
        for y in (0..bm.h).rev() {
            let start = out.len();
            for x in 0..bm.w {
                let p = &bm.px[(y * bm.w + x) * 4..][..4];
                let under = 70u32;
                let mix = |c: u8| (u32::from(c) + under * (255 - u32::from(p[3])) / 255).min(255) as u8;
                out.extend([mix(p[2]), mix(p[1]), mix(p[0])]);
            }
            out.resize(start + row, 0);
        }
        std::fs::write(path, out).unwrap();
    }

    /// `JAXE_OVERLAY_SNAPSHOT_DIR=<folder>`: draws the three styles (frame generation on) at
    /// 1080p into BMP files there, to look at.
    #[test]
    #[ignore]
    fn snapshot_styles() {
        let Some(dir) = std::env::var_os("JAXE_OVERLAY_SNAPSHOT_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        let stats = example();
        save_bmp(&render(&stats, 1080).unwrap(), &dir.join("panel.bmp"));
        save_bmp(&render_bar(&stats, 1080).unwrap(), &dir.join("bar.bmp"));
        save_bmp(&render_detailed(&stats, 1080).unwrap(), &dir.join("detailed.bmp"));
    }
}
