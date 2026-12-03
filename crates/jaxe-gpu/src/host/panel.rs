//! opti-vicity: off unless `JAXE_PANEL=1`, our overlay (`crate::overlay`) in its place.
//! upstream the stats overlay on the picture (on by default; `JAXE_PANEL=0` off; F3 shows and hides
//! it while our window has the focus), laid out like a hardware monitor's: the CPU, the PC's memory and
//! the card with their loads and memory, the frame rate in pink, draws, frame generation, the render and
//! output sizes, the upscaler, and a frame-time graph. Made again every `JAXE_PANEL_MS` (50) ms;
//! loads and memory every half second. A frame itself only copies the box out of a buffer in the
//! card's memory onto the swap chain's buffer, behind the title's picture: saved frames and the frame
//! recorder see the title's own.

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F3};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::font::{glyph, pixel};
use super::{Host, HostList, transition};

/// How often the numbers change (`JAXE_PANEL_MS`, 50 by default, 16 to 2000).
fn every() -> Duration {
    static MS: OnceLock<u64> = OnceLock::new();
    Duration::from_millis(*MS.get_or_init(|| {
        std::env::var("JAXE_PANEL_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(1000).clamp(16, 2000)
    }))
}

/// How often the loads and memory are read.
const SLOW: Duration = Duration::from_millis(1000);

/// A character's dots, and with the space beside and below it.
const GLYPH: (u32, u32) = (5, 7);
const CELL: (u32, u32) = (6, 9);
/// Characters in a line, text lines, the graph's height and the box's rim in dots.
const COLUMNS: u32 = 58;
const LINES: u32 = 5;
const GRAPH: u32 = 18;
const RIM: u32 = 3;
/// Where the graph starts, in dots from the rim (after its label).
const GRAPH_X: u32 = 11 * CELL.0;
/// Frame times the graph shows: one a dot.
const SAMPLES: usize = (COLUMNS * CELL.0 - GRAPH_X) as usize;

/// The columns the four groups start at.
const COL: [usize; 4] = [0, 24, 31, 43];

/// The pictures are put into one of these in turn: the card reads the others.
const UPLOADS: usize = 8;

/// The panel's colours: background, name, value, unit, pink, white, green, graph grid.
const PALETTE: [[u8; 3]; 8] = [
    [10, 12, 20],
    [120, 205, 255],
    [255, 176, 48],
    [150, 160, 175],
    [255, 70, 140],
    [245, 245, 245],
    [90, 230, 120],
    [45, 50, 66],
];
const BG: u8 = 0;
const NAME: u8 = 1;
const VALUE: u8 = 2;
const UNIT: u8 = 3;
const PINK: u8 = 4;
const WHITE: u8 = 5;
const GREEN: u8 = 6;
const GRID: u8 = 7;

/// opti-vicity: off unless `JAXE_PANEL=1` (it was on unless `0`): our overlay (`crate::overlay`,
/// F10) is shown instead; this one stays to compare, F3 then showing and hiding it.
fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("JAXE_PANEL").is_ok_and(|v| v.trim() == "1"))
}

/// Whether it is shown now.
pub(super) fn shown() -> &'static AtomicBool {
    static SHOWN: OnceLock<AtomicBool> = OnceLock::new();
    SHOWN.get_or_init(|| AtomicBool::new(asked()))
}

/// F3 was pressed since the last call, with one of our windows in front.
fn pressed() -> bool {
    static DOWN: AtomicBool = AtomicBool::new(false);
    if !asked() {
        return false;
    }
    // SAFETY: a plain query.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_F3)) } < 0;
    if DOWN.swap(down, Ordering::Relaxed) || !down {
        return false;
    }
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// The box's size in dots.
const fn dots() -> (u32, u32) {
    (COLUMNS * CELL.0 + 2 * RIM, LINES * CELL.1 + GRAPH + 2 + 2 * RIM)
}

/// The box's size in pixels, a dot being `scale` of them each way.
const fn size(scale: u32) -> (u32, u32) {
    (dots().0 * scale, dots().1 * scale)
}

/// Pixels to a dot for a picture that high.
fn scale(height: u32) -> u32 {
    (height / 540).max(1)
}

/// jaxe: how many lines of a picture `height` lines high the box takes
/// while it is shown (0 while hidden), for what stands below it (the
/// trainer menu, `super::trainer`).
pub(super) fn lines_taken(height: u32) -> u32 {
    if shown().load(Ordering::Relaxed) { size(scale(height)).1 } else { 0 }
}

/// A piece of text: where (line, column), what, in which colour.
#[derive(Clone, Debug, PartialEq)]
struct Span {
    line: usize,
    column: usize,
    text: String,
    colour: u8,
}

/// What the box shows: its text and the frame times of the graph (ms, oldest first).
#[derive(Clone, Default)]
struct Picture {
    spans: Vec<Span>,
    graph: Vec<f32>,
}

/// Puts a character's dots into `out` (a box of `w` dots a row), its top left at `x`, `y`.
fn letter(out: &mut [u8], w: u32, x: u32, y: u32, ch: u8, colour: u8) {
    for (dy, row) in glyph(ch.to_ascii_uppercase()).iter().enumerate() {
        for dx in 0..GLYPH.0 {
            if (row >> (GLYPH.0 - 1 - dx)) & 1 != 0 {
                if let Some(at) = out.get_mut(((y + dy as u32) * w + x + dx) as usize) {
                    *at = colour;
                }
            }
        }
    }
}

/// The box as palette entries, a dot each.
fn dotted(picture: &Picture) -> Vec<u8> {
    let (w, h) = dots();
    let mut out = vec![BG; (w * h) as usize];
    for span in &picture.spans {
        for (i, ch) in span.text.bytes().enumerate() {
            let column = (span.column + i) as u32;
            if column >= COLUMNS {
                break;
            }
            letter(&mut out, w, RIM + column * CELL.0, RIM + span.line as u32 * CELL.1, ch, span.colour);
        }
    }
    // The graph: its label, grid lines at its middle and foot, the frame times as a line.
    let top = RIM + LINES * CELL.1 + 1;
    for (i, ch) in b"FRAMETIME".iter().enumerate() {
        letter(&mut out, w, RIM + i as u32 * CELL.0, top + (GRAPH - GLYPH.1) / 2, *ch, PINK);
    }
    let left = RIM + GRAPH_X;
    for x in left..w - RIM {
        out[((top + GRAPH / 2) * w + x) as usize] = GRID;
        out[((top + GRAPH - 1) * w + x) as usize] = GRID;
    }
    let g = &picture.graph[picture.graph.len().saturating_sub(SAMPLES)..];
    if !g.is_empty() {
        let mean = g.iter().sum::<f32>() / g.len() as f32;
        let most = g.iter().copied().fold(0.0f32, f32::max).max(mean * 2.0).max(1.0);
        let y_of = |ms: f32| top + GRAPH - 1 - ((ms / most).clamp(0.0, 1.0) * (GRAPH - 1) as f32).round() as u32;
        let first = (SAMPLES - g.len()) as u32;
        let mut last: Option<u32> = None;
        for (i, &ms) in g.iter().enumerate() {
            let x = left + first + i as u32;
            let y = y_of(ms);
            let (a, b) = last.map_or((y, y), |l| (l.min(y), l.max(y)));
            for yy in a..=b {
                out[(yy * w + x) as usize] = WHITE;
            }
            last = Some(y);
        }
    }
    debug_assert!(top + GRAPH <= h);
    out
}

/// The box as rows of `pitch` bytes of `format`.
fn painted(picture: &Picture, scale: u32, format: DXGI_FORMAT, pitch: usize) -> Option<Vec<u8>> {
    let colours = PALETTE.iter().map(|&c| pixel(format, c)).collect::<Option<Vec<_>>>()?;
    let (w, h) = dots();
    let bytes = colours[0].len();
    let dots = dotted(picture);
    let mut out = vec![0; pitch * (h * scale) as usize];
    for y in 0..h {
        let top = pitch * (y * scale) as usize;
        for x in 0..w {
            let colour = &colours[usize::from(dots[(y * w + x) as usize])];
            for i in 0..scale {
                let at = top + (x * scale + i) as usize * bytes;
                out[at..at + bytes].copy_from_slice(colour);
            }
        }
        for i in 1..scale as usize {
            out.copy_within(top..top + pitch, top + i * pitch);
        }
    }
    Some(out)
}

/// The names of the CPU, the PC's memory and the card, read once.
struct Names {
    cpu: String,
    ram: String,
    gpu: String,
}

/// A name in capitals, without the words that only make it long, at most `n` characters.
fn short(name: &str, n: usize) -> String {
    let mut s = name.to_ascii_uppercase();
    for cut in ["(R)", "(TM)", " PROCESSOR", " CPU", "GEFORCE ", " LAPTOP GPU", " GRAPHICS"] {
        s = s.replace(cut, "");
    }
    // "16-CORE" and anything from "@" on go.
    let mut words: Vec<&str> = s.split_whitespace().take_while(|w| !w.starts_with('@')).collect();
    words.retain(|w| !w.ends_with("-CORE"));
    let mut s = words.join(" ");
    s.retain(|c| c.is_ascii_alphanumeric() || " .-/".contains(c));
    s.truncate(n);
    s
}

fn cpu_name() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        let mut bytes = Vec::with_capacity(48);
        for leaf in 0x8000_0002u32..=0x8000_0004 {
            // (The brand string leaves exist on every x86-64 CPU that runs us.)
            let r = std::arch::x86_64::__cpuid(leaf);
            for v in [r.eax, r.ebx, r.ecx, r.edx] {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
        }
        let name = String::from_utf8_lossy(&bytes).trim_matches(char::from(0)).trim().to_owned();
        if !name.is_empty() {
            return name;
        }
    }
    "CPU".to_owned()
}

fn names(host: &Host) -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| {
        let gpu = host
            .adapter
            .as_ref()
            // SAFETY: a plain query.
            .and_then(|a| unsafe { a.GetDesc1() }.ok())
            .map(|d| {
                let n = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
                String::from_utf16_lossy(&d.Description[..n])
            })
            .unwrap_or_else(|| "GPU".to_owned());
        let total = memory().map_or(0, |m| m.ullTotalPhys);
        Names {
            cpu: short(&cpu_name(), 23),
            ram: format!("{}GB RAM", (total as f64 / (1u64 << 30) as f64).round()),
            gpu: short(&gpu, 23),
        }
    })
}

fn memory() -> Option<windows_sys::Win32::System::SystemInformation::MEMORYSTATUSEX> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m)
}

/// The CPU's idle and all time so far, in 100 ns.
fn cpu_times() -> (u64, u64) {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: three structures the call fills.
    unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    let v = |f: &FILETIME| u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime);
    // (Kernel time includes idle time.)
    (v(&idle), v(&kernel) + v(&user))
}

/// The loads and memory, read every [`SLOW`].
#[derive(Clone, Copy, Default)]
struct Slow {
    cpu: f64,
    ram_used: f64,
    ram_load: f64,
    game: f64,
    commit: f64,
    gpu: f64,
    gpu_ms: f64,
    vram: f64,
    shared: f64,
}

/// One text and graph from the numbers.
#[allow(clippy::too_many_arguments)]
fn layout(names: &Names, slow: &Slow, fps: f64, low: f64, ms: f64, worst: f64, draws: f64, graph: Vec<f32>) -> Picture {
    let mut spans = Vec::new();
    let mut add = |line: usize, column: usize, text: String, colour: u8| spans.push(Span { line, column, text, colour });
    let mut pair = |line: usize, column: usize, value: String, unit: &str, colour: u8| {
        let n = value.len();
        add(line, column, value, colour);
        add(line, column + n, unit.to_owned(), UNIT);
    };
    pair(0, COL[1], format!("{:.0}", slow.cpu), "%", VALUE);
    pair(0, COL[2], format!("{:.1}", slow.ram_used), " GB", VALUE);
    pair(0, COL[3], format!("{ms:.1}"), " MS", VALUE);
    pair(1, COL[1], format!("{:.0}", slow.ram_load), "%", VALUE);
    pair(1, COL[2], format!("{:.1}", slow.game), " GAME", VALUE);
    pair(1, COL[3], format!("{:.1}", slow.commit), " CMT", VALUE);
    pair(2, COL[1], format!("{:.0}", slow.gpu), "%", VALUE);
    pair(2, COL[2], format!("{:.1}", slow.vram), " GB", VALUE);
    pair(2, COL[3], format!("{:.1}", slow.shared), " SH", VALUE);
    pair(3, 5, format!("{fps:.0}"), " FPS", WHITE);
    pair(3, COL[1], format!("{low:.0}"), " LOW", WHITE);
    pair(3, COL[2], format!("{:.1}", slow.gpu_ms), " GPU", WHITE);
    pair(3, COL[3], format!("{worst:.1}"), " MAX", WHITE);
    pair(4, 0, format!("{draws:.0}"), " DRAWS", WHITE);
    add(0, 0, names.cpu.clone(), NAME);
    add(1, 0, names.ram.clone(), NAME);
    add(2, 0, names.gpu.clone(), NAME);
    add(3, 0, "FPS".to_owned(), PINK);
    let fg = crate::fg::shown_per_frame();
    if fg > 1 {
        add(4, 13, format!("FG X{fg} {:.0}", fps * f64::from(fg)), GREEN);
    } else {
        add(4, 13, "FG OFF".to_owned(), UNIT);
    }
    if let Some((render, output, dlss)) = crate::list::last_upscale() {
        add(4, COL[1], format!("{}X{}>{}X{}", render[0], render[1], output[0], output[1]), UNIT);
        let ratio = f64::from(render[1]) / f64::from(output[1].max(1));
        let mode = match ratio {
            r if r >= 0.99 => "DLAA",
            r if r >= 0.62 => "QUALITY",
            r if r >= 0.54 => "BALANCED",
            r if r >= 0.42 => "PERF",
            _ => "ULTRA PERF",
        };
        let text = match (dlss, mode) {
            (true, "DLAA") => "DLAA".to_owned(),
            (true, m) => format!("DLSS {m}"),
            (false, _) => "STRETCH".to_owned(),
        };
        add(4, COL[3], text, VALUE);
    }
    Picture { spans, graph }
}

/// The buffers of a box that size and format.
struct Buffers {
    format: DXGI_FORMAT,
    scale: u32,
    pitch: u32,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    card: ID3D12Resource,
    /// The upload written last.
    turn: usize,
    /// It is not in the card's buffer yet.
    fresh: bool,
}

// SAFETY: free-threaded resources, and memory only written under the presenter's lock.
unsafe impl Send for Buffers {}

impl Buffers {
    fn new(host: &Host, format: DXGI_FORMAT, scale: u32) -> Option<Buffers> {
        let (width, height) = size(scale);
        let pitch = (width * pixel(format, PALETTE[0])?.len() as u32).next_multiple_of(256);
        let bytes = u64::from(pitch) * u64::from(height);
        let uploads = (0..UPLOADS).map(|_| host.upload_buffer(bytes)).collect::<Option<Vec<_>>>()?;
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut card: Option<ID3D12Resource> = None;
        // SAFETY: plain creation of a buffer.
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut card)
                .ok()?;
        }
        Some(Buffers { format, scale, pitch, uploads, card: card?, turn: 0, fresh: false })
    }

    fn write(&mut self, picture: &Picture) {
        let Some(bytes) = painted(picture, self.scale, self.format, self.pitch as usize) else { return };
        self.turn = (self.turn + 1) % UPLOADS;
        // SAFETY: a mapped upload buffer of the picture's size, which the card read frames ago.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.uploads[self.turn].1, bytes.len()) };
        self.fresh = true;
    }
}

/// The panel of a presenter.
pub(super) struct Panel {
    /// The last frame's present, and the frame times since (ms, oldest first, at most [`SAMPLES`]).
    last: Instant,
    times: VecDeque<f32>,
    /// When the text is made next, and the frames and draws since the last one.
    next: Instant,
    frames: u32,
    drawn: u64,
    /// The loads and memory, when read last, and the counters they count from.
    slow: Slow,
    slow_at: Instant,
    slow_frames: u32,
    cpu_before: (u64, u64),
    idle_before: u64,
    picture: Picture,
    changed: bool,
    buffers: Option<Buffers>,
    failed: bool,
}

impl Panel {
    pub(super) fn new() -> Panel {
        let now = Instant::now();
        Panel {
            last: now,
            times: VecDeque::with_capacity(SAMPLES + 1),
            next: now,
            frames: 0,
            drawn: crate::draw::drawn(),
            slow: Slow::default(),
            slow_at: now,
            slow_frames: 0,
            cpu_before: cpu_times(),
            idle_before: super::CARD_IDLE_TOTAL_US.load(Ordering::Relaxed),
            picture: Picture::default(),
            changed: false,
            buffers: None,
            failed: false,
        }
    }

    /// A frame was presented. (Not shown it asks for the key's state and no more.)
    pub(super) fn frame(&mut self, _line: bool) {
        if pressed() {
            shown().fetch_xor(true, Ordering::Relaxed);
        }
        let now = Instant::now();
        let since = now - std::mem::replace(&mut self.last, now);
        if !shown().load(Ordering::Relaxed) {
            return;
        }
        if since < Duration::from_secs(2) {
            self.times.push_back(since.as_secs_f32() * 1e3);
            if self.times.len() > SAMPLES {
                self.times.pop_front();
            }
        }
        self.frames += 1;
        self.slow_frames += 1;
        if now < self.next {
            return;
        }
        self.next = now + every();
        let Some(host) = super::host() else { return };
        if now - self.slow_at >= SLOW {
            self.read_slow(host, now);
        }
        // The frame rate of the last half second, the longest frame of the last second, the 1% low of the graph's.
        let (mut sum, mut n, mut total, mut worst) = (0.0f32, 0u32, 0.0f32, 0.0f32);
        for &ms in self.times.iter().rev() {
            if total >= 1000.0 {
                break;
            }
            if sum < 500.0 {
                n += 1;
                sum += ms;
            }
            total += ms;
            worst = worst.max(ms);
        }
        let fps = if sum > 0.0 { f64::from(n) * 1e3 / f64::from(sum) } else { 0.0 };
        let ms = if n > 0 { f64::from(sum) / f64::from(n) } else { 0.0 };
        let mut sorted: Vec<f32> = self.times.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        let p99 = sorted.get(sorted.len().saturating_sub(1) * 99 / 100).copied().unwrap_or(0.0);
        let low = if p99 > 0.0 { 1e3 / f64::from(p99) } else { 0.0 };
        let drawn = crate::draw::drawn();
        let draws = drawn.saturating_sub(self.drawn) as f64 / f64::from(self.frames.max(1));
        (self.drawn, self.frames) = (drawn, 0);
        self.picture = layout(names(host), &self.slow, fps, low, ms, f64::from(worst), draws, sorted_back(&self.times));
        self.changed = true;
    }

    /// The loads and memory, over the time since the last look.
    fn read_slow(&mut self, host: &Host, now: Instant) {
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        let (idle, all) = cpu_times();
        let (was_idle, was_all) = std::mem::replace(&mut self.cpu_before, (idle, all));
        let d_all = all.saturating_sub(was_all);
        self.slow.cpu =
            if d_all > 0 { 100.0 * (1.0 - idle.saturating_sub(was_idle) as f64 / d_all as f64) } else { 0.0 };
        if let Some(m) = memory() {
            self.slow.ram_used = gb(m.ullTotalPhys.saturating_sub(m.ullAvailPhys));
            self.slow.ram_load = f64::from(m.dwMemoryLoad);
            self.slow.commit = gb(m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile));
        }
        self.slow.game = gb(crate::copystat::process_memory().1);
        let card_idle = super::CARD_IDLE_TOTAL_US.load(Ordering::Relaxed);
        let d_idle = card_idle.saturating_sub(std::mem::replace(&mut self.idle_before, card_idle)) as f64;
        let d_us = (now - self.slow_at).as_secs_f64() * 1e6;
        self.slow.gpu = (100.0 * (1.0 - d_idle / d_us.max(1.0))).clamp(0.0, 100.0);
        self.slow.gpu_ms = (d_us - d_idle).max(0.0) / 1e3 / f64::from(self.slow_frames.max(1));
        if let Some([_, used, _, shared]) = host.video_memory() {
            self.slow.vram = gb(used);
            self.slow.shared = gb(shared);
        }
        (self.slow_at, self.slow_frames) = (now, 0);
    }

    /// Records the copy of the box onto `back`, a buffer of the swap chain of
    /// that size and format in the state to be copied into.
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
    ) {
        if !shown().load(Ordering::Relaxed) || self.picture.spans.is_empty() || self.failed {
            return;
        }
        // Not the title's: the frame recorder leaves it out.
        let _ours = crate::replay::record::unrecorded();
        let scale = scale(height);
        if self.buffers.as_ref().is_none_or(|b| (b.format, b.scale) != (format, scale)) {
            // (What the card may still read stays: a picture's size changes once or twice in a run.)
            std::mem::forget(self.buffers.take());
            self.buffers = Buffers::new(host, format, scale);
            self.failed = self.buffers.is_none();
            self.changed = true;
        }
        let Some(buffers) = &mut self.buffers else { return };
        if std::mem::take(&mut self.changed) {
            buffers.write(&self.picture);
        }
        let (w, h) = size(scale);
        let list = &list.list;
        // SAFETY: an open list and live resources; the box lies within both.
        unsafe {
            if std::mem::take(&mut buffers.fresh) {
                list.CopyResource(&buffers.card, &buffers.uploads[buffers.turn].0);
                list.ResourceBarrier(&[transition(
                    &buffers.card,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
            }
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffers.card),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: format,
                            Width: w,
                            Height: h,
                            Depth: 1,
                            RowPitch: buffers.pitch,
                        },
                    },
                },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let part = D3D12_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: w.min(width),
                bottom: h.min(height),
                back: 1,
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&part));
        }
    }
}

/// The frame times in order, oldest first, for the graph.
fn sorted_back(times: &VecDeque<f32>) -> Vec<f32> {
    times.iter().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character the panel uses has its own picture, and no two look alike.
    #[test]
    fn characters_differ() {
        let used: Vec<u8> = (b'0'..=b'9').chain(b'A'..=b'Z').chain(*b"./-%> ").collect();
        for (i, a) in used.iter().enumerate() {
            assert_ne!(glyph(*a), glyph(b'#'), "{} has a picture", *a as char);
            assert!(glyph(*a).iter().all(|row| row >> GLYPH.0 == 0));
            for b in &used[i + 1..] {
                assert_ne!(glyph(*a), glyph(*b), "{} {}", *a as char, *b as char);
            }
        }
    }

    #[test]
    fn names_are_short_capitals() {
        assert_eq!(short("AMD Ryzen 9 9950X3D 16-Core Processor", 23), "AMD RYZEN 9 9950X3D");
        assert_eq!(short("NVIDIA GeForce RTX 5080", 23), "NVIDIA RTX 5080");
        assert_eq!(short("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz", 23), "INTEL CORE I7-9700K");
    }

    #[test]
    fn a_box_is_painted_in_its_colours() {
        let names = Names { cpu: "CPU".into(), ram: "32GB RAM".into(), gpu: "GPU".into() };
        let picture = layout(&names, &Slow::default(), 30.0, 25.0, 33.3, 40.0, 5000.0, vec![33.3; SAMPLES + 5]);
        assert!(picture.spans.iter().all(|s| s.column + s.text.len() <= COLUMNS as usize), "{:?}", picture.spans);
        let d = dotted(&picture);
        let (w, h) = dots();
        assert_eq!(d.len(), (w * h) as usize);
        // The rim is background, the C of CPU's top row lit in the name's colour, the graph drawn.
        assert_eq!(d[0], BG);
        assert_eq!(d[(RIM * w + RIM + 1) as usize], NAME);
        assert!(d.contains(&WHITE) && d.contains(&PINK) && d.contains(&GRID));
        for scale in [1, 2] {
            let (pw, ph) = size(scale);
            let pitch = (pw * 4).next_multiple_of(256) as usize;
            let bytes = painted(&picture, scale, DXGI_FORMAT_B8G8R8A8_UNORM, pitch).unwrap();
            assert_eq!(bytes.len(), pitch * ph as usize);
        }
    }

    /// A look at the box (`JAXE_PANEL_PREVIEW=<file>`): writes it as a PPM picture.
    #[test]
    #[ignore]
    fn preview() {
        let Ok(path) = std::env::var("JAXE_PANEL_PREVIEW") else { return };
        let names = Names { cpu: "AMD RYZEN 9 9950X3D".into(), ram: "64GB RAM".into(), gpu: "NVIDIA RTX 5080".into() };
        let slow = Slow { cpu: 37.0, ram_used: 21.8, ram_load: 34.0, game: 9.6, commit: 31.0, gpu: 88.0, gpu_ms: 23.8, vram: 10.5, shared: 1.2 };
        let graph: Vec<f32> = (0..SAMPLES).map(|i| 33.3 + ((i * 7919) % 13) as f32 - 6.0 + if i % 97 == 0 { 25.0 } else { 0.0 }).collect();
        let picture = layout(&names, &slow, 30.0, 24.0, 33.3, 58.1, 5439.0, graph);
        let (w, h) = size(2);
        let pitch = (w * 4) as usize;
        let bytes = painted(&picture, 2, DXGI_FORMAT_R8G8B8A8_UNORM, pitch).unwrap();
        let mut ppm = format!("P6 {w} {h} 255
").into_bytes();
        for px in bytes.chunks(4) {
            ppm.extend_from_slice(&px[..3]);
        }
        std::fs::write(path, ppm).unwrap();
    }
}
