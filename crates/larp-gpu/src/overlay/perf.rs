//! The performance panel, in a corner of the output: the title's frame rate and frame time over
//! the last second (with the rate frame generation presents at, while it runs, in brackets after
//! the title's) and a graph of the last frames' times, the same pair for the slowest hundredth and
//! thousandth of the last minute's frames and for its longest frame, how busy the card is and what
//! a frame copies, the process's and the card's memory (the card's as use / the limit of the kept
//! textures / budget), what of the card's memory each of the layer's pools holds
//! (`crate::hostmem`), and the host pipelines made and being made. F9 (`larp_hle`'s gameinput)
//! goes through its sizes: small (one line: the rate, the frame time and the 1 % low), simple
//! (opti-vicity's bar: the rate, the frame time, the 1 % low, the card's busy share, the memory),
//! medium (this panel), complete (opti-vicity's panel: the picture's settings, the processor, the
//! memory, the names of the parts) and off; all painted in opti-vicity's look by
//! [`super::painted`]. Shown from the start with `LARP_PERF_OVERLAY` (`mini`, `simple`, `1` or
//! `medium`, `full`). The settings menu, in the middle, shows
//! beside it.
//!
//! Hidden, a present reads one atomic here (and, at most every 50 ms, F9: [`poll_key`]). Shown, each of the title's frames at the host's present
//! notes its time ([`frame`]), and four times a second the panel is made anew from counts kept
//! elsewhere: atomics, the frame line's per-second figures ([`second`]) and the system's memory
//! queries; no lock of the submission path is taken.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// The panel's size: off, small, simple (opti-vicity's bar), medium or complete (opti-vicity's
/// panel), in the order F9 goes through them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Off = 0,
    Small = 1,
    Simple = 2,
    Medium = 3,
    Full = 4,
}

/// The sizes F9 goes through.
const SIZES: u32 = 5;

impl Size {
    pub fn of(n: u32) -> Size {
        match n % SIZES {
            1 => Size::Small,
            2 => Size::Simple,
            3 => Size::Medium,
            4 => Size::Full,
            _ => Size::Off,
        }
    }

    /// The size `LARP_PERF_OVERLAY` names: `mini`/`small`, `simple`, `full`/`complete`, off, else
    /// medium.
    pub fn named(name: &str) -> Size {
        match name.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "off" => Size::Off,
            "mini" | "small" => Size::Small,
            "simple" | "bar" => Size::Simple,
            "full" | "complete" => Size::Full,
            _ => Size::Medium,
        }
    }
}

/// Presses of F9 so far (the size is this modulo [`SIZES`], [`Size::of`]), with the environment's
/// start size; [`UNREAD`] until the environment was read.
static TOGGLES: AtomicU32 = AtomicU32::new(UNREAD);
const UNREAD: u32 = u32::MAX;

/// [`TOGGLES`], read from the environment the first time.
fn toggles() -> u32 {
    let t = TOGGLES.load(Ordering::Acquire);
    if t != UNREAD {
        return t;
    }
    let start = Size::named(&std::env::var("LARP_PERF_OVERLAY").unwrap_or_default());
    let _ = TOGGLES.compare_exchange(UNREAD, start as u32, Ordering::AcqRel, Ordering::Acquire);
    TOGGLES.load(Ordering::Acquire)
}

/// The panel's size now.
pub fn size() -> Size {
    Size::of(toggles())
}

/// Whether F9 is held, as last seen.
static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// F9 seen held or not (by the title's input or by [`poll_key`]): a press shows the next size.
pub fn key(held: bool) {
    if HELD.swap(held, Ordering::AcqRel) != held && held {
        toggle();
    }
}

/// F9 read while the game's window has the focus, at most every [`POLL_EVERY_MS`]: the title does not
/// poll its input at every moment (at the start, while it loads), and a press then was lost. (A
/// press is held for longer than that, and the queries are system calls: not made at each present.)
fn poll_key() {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1;
    let last = LAST.load(Ordering::Relaxed);
    if last != 0 && now - last < POLL_EVERY_MS {
        return;
    }
    LAST.store(now, Ordering::Relaxed);
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    // SAFETY: plain queries of the foreground window and the key's state.
    let ours = unsafe {
        let window = GetForegroundWindow();
        !window.is_invalid() && GetWindowThreadProcessId(window, Some(&mut pid)) != 0 && pid == std::process::id()
    };
    if ours {
        // SAFETY: as above.
        key(unsafe { GetAsyncKeyState(0x78) } as u16 & 0x8000 != 0);
    }
}

/// The time between two readings of F9 by [`poll_key`].
const POLL_EVERY_MS: u64 = 50;

/// The next size: small, simple, medium, complete, off, and small again.
pub fn toggle() {
    toggles();
    // Under the sampler's lock, so that a panel being made as it is hidden
    // is not shown after.
    let _sampler = sampler::lock();
    let now = Size::of(TOGGLES.fetch_add(1, Ordering::AcqRel).wrapping_add(1));
    if now == Size::Off {
        super::hide_corner();
    }
    super::painted::sized(now);
}

/// Shows the panel at `size` from now on (the settings menu): as F9 would after enough presses.
pub fn set_size(size: Size) {
    let t = toggles();
    let _sampler = sampler::lock();
    let ahead = (size as u32 + SIZES - t % SIZES) % SIZES;
    if ahead == 0 {
        return;
    }
    TOGGLES.store(t + ahead, Ordering::Release);
    if size == Size::Off {
        super::hide_corner();
    }
    super::painted::sized(size);
}

/// Sessions of the panel so far: one more each time it shows after being off, so that its history
/// starts anew then but not from size to size.
fn session(t: u32) -> u32 {
    // Each round of presses is one session; the start size counts as the first round's.
    t / SIZES
}

/// The sampler's lock, held by the painting thread as it shows a panel: a change of size takes it
/// too, so a panel painted for the size left is not shown after.
pub(super) fn guard() -> impl Sized {
    sampler::lock()
}

/// Frame generation now: frames shown for each of the title's (0: off), its name, whether it is
/// AMD's (one added to each), and whether Streamline presents the generated frames (our presents
/// then count only the title's).
pub(crate) fn generation() -> (u32, &'static str, bool, bool) {
    if crate::slfg::live() {
        let n = crate::slfg::shown_per_frame();
        return if n > 1 { (n, "DLSS", false, true) } else { (0, "", false, true) };
    }
    match crate::dlssfg::running() {
        Some(g) => (
            crate::dlssfg::generated_each() + 1,
            g.name(),
            matches!(g, crate::dlssfg::Generator::Fsr | crate::dlssfg::Generator::Ditto),
            false,
        ),
        None => (0, "", false, false),
    }
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// The frame line's figures of its last second, as f32 bits (NaN before
/// the first): the card's busy share in percent (NaN too while it is not
/// known), and the megabytes of title memory a frame copied.
static BUSY: AtomicU32 = AtomicU32::new(u32::MAX);
static COPIED: AtomicU32 = AtomicU32::new(u32::MAX);

/// The frame line's figures of the second just counted (`host`'s meter).
pub(crate) fn second(busy_percent: Option<f64>, copied_mb: f64) {
    BUSY.store(
        (busy_percent.unwrap_or(f64::NAN) as f32).to_bits(),
        Ordering::Relaxed,
    );
    COPIED.store((copied_mb as f32).to_bits(), Ordering::Relaxed);
}

pub(crate) use sampler::frame;

/// Frame times (ms) for the 1% low, 0.1% low, and longest frame. Both F9
/// panels use the mean duration of the slowest fraction of title frames.
pub(super) fn frame_lows(times: impl ExactSizeIterator<Item = f32>) -> Option<[f32; 3]> {
    let count = times.len();
    if count < 100 {
        return None;
    }
    let mut samples: Vec<_> = times.collect();
    let one = count.div_ceil(100);
    let tenth = count.div_ceil(1000);
    let descending = |a: &f32, b: &f32| b.total_cmp(a);
    samples.select_nth_unstable_by(one - 1, descending);
    let tail = &mut samples[..one];
    tail.sort_unstable_by(descending);
    Some([tail.iter().sum::<f32>() / one as f32, tail[..tenth].iter().sum::<f32>() / tenth as f32, tail[0]])
}

#[cfg(test)]
#[test]
fn frame_lows_match_the_sorted_tail_across_cutoffs_and_ties() {
    for n in [0usize, 99, 100, 101, 200, 999, 1000, 1001, 3600] {
        let mut times: Vec<_> = (0..n).map(|i| (i * 37 % 53 + 5) as f32).collect();
        let got = frame_lows(times.iter().copied());
        if n < 100 {
            assert_eq!(got, None);
            continue;
        }
        times.sort_by(|a, b| b.total_cmp(a));
        let mean = |k: usize| times[..k].iter().sum::<f32>() / k as f32;
        assert_eq!(got, Some([mean(n.div_ceil(100)), mean(n.div_ceil(1000)), times[0]]));
    }
}

mod sampler {
    use std::collections::VecDeque;
    use std::sync::{Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use super::super::painted::{Card, GRAPH_BARS, Item, Tone};
    use super::{BUSY, COPIED, Ordering, PRESENTS, Size, TOGGLES, machine, session, toggles};
    use crate::hostmem::{Place, Pool};

    /// How often the panel is made anew.
    const REFRESH: Duration = Duration::from_millis(250);
    /// The frames the rate and the time are of: the last second's.
    const RATE_OVER_MS: f32 = 1000.0;
    /// The frames the lows and the longest frame are of: the last minute's.
    const LOWS_OVER_MS: f32 = 60_000.0;
    /// The samples of the presents' count the presented rate is over (the
    /// last second's, at [`REFRESH`]).
    const PRESENT_SAMPLES: usize = 5;

    /// What the panel is made from, kept while it shows.
    pub(super) struct Sampler {
        /// The [`session`] it was started in: shown again, it starts anew.
        session: u32,
        last: Instant,
        /// The last frames' times, milliseconds, oldest first.
        times: VecDeque<f32>,
        /// The times of the last [`LOWS_OVER_MS`] of frames, oldest first,
        /// and their sum.
        minute: VecDeque<f32>,
        minute_ms: f32,
        refreshed: Option<Instant>,
        /// The presents' count at the last refreshes, oldest first.
        presents: VecDeque<(Instant, u64)>,
    }

    static SAMPLER: Mutex<Option<Sampler>> = Mutex::new(None);

    pub(super) fn lock() -> MutexGuard<'static, Option<Sampler>> {
        SAMPLER.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One of the title's frames reached the host's present (on either
    /// path).
    pub(crate) fn frame() {
        super::poll_key();
        let size = Size::of(toggles());
        if size == Size::Off {
            return;
        }
        if size == Size::Small {
            // (The small panel is painted: its record is `painted`'s.)
            super::super::painted::frame(PRESENTS.load(Ordering::Relaxed));
            return;
        }
        let mut held = lock();
        let t = TOGGLES.load(Ordering::Acquire);
        let size = Size::of(t);
        if matches!(size, Size::Off | Size::Small) {
            return;
        }
        let now = Instant::now();
        if held.as_ref().is_none_or(|s| s.session != session(t)) {
            *held = Some(Sampler {
                session: session(t),
                last: now,
                times: VecDeque::with_capacity(GRAPH_BARS + 1),
                minute: VecDeque::new(),
                minute_ms: 0.0,
                refreshed: None,
                presents: VecDeque::with_capacity(PRESENT_SAMPLES + 1),
            });
        }
        let s = held.as_mut().expect("made above");
        if s.refreshed.is_some() {
            let ms = now.duration_since(s.last).as_secs_f32() * 1000.0;
            s.times.push_back(ms);
            while s.times.len() > GRAPH_BARS {
                s.times.pop_front();
            }
            s.minute.push_back(ms);
            s.minute_ms += ms;
            while s.minute.len() > 1 && s.minute_ms - s.minute[0] >= LOWS_OVER_MS {
                s.minute_ms -= s.minute.pop_front().unwrap_or(0.0);
            }
        }
        s.last = now;
        if s.refreshed.is_some_and(|at| now.duration_since(at) < REFRESH) {
            return;
        }
        s.refreshed = Some(now);
        s.presents.push_back((now, PRESENTS.load(Ordering::Relaxed)));
        if s.presents.len() > PRESENT_SAMPLES {
            s.presents.pop_front();
        }
        let card = match size {
            Size::Simple => s.simple(),
            Size::Full => Card::Column { items: s.full(), least: 320.0 },
            _ => Card::Column { items: s.medium(), least: 290.0 },
        };
        super::super::painted::card(card, size);
    }

    /// A frame time as the rate it makes and itself: "<rate> fps  <time> ms", the time with a
    /// decimal under 100 ms.
    fn rate_and_time(ms: f32) -> String {
        let time = if ms < 99.95 { format!("{ms:.1}") } else { format!("{ms:.0}") };
        format!("{:.0} fps  {time} ms", 1000.0 / ms.max(0.001))
    }

    fn gb(bytes: u64) -> f64 {
        bytes as f64 / f64::from(1u32 << 30)
    }

    /// A size as the pools' rows give it: GB with a decimal from 1 GB on,
    /// else MB.
    fn size(bytes: u64) -> String {
        if bytes >= 1 << 30 { format!("{:.1} GB", gb(bytes)) } else { format!("{} MB", bytes >> 20) }
    }

    fn text(key: &str) -> String {
        larp_core::i18n::text(key).to_owned()
    }

    fn line(label: impl Into<String>, value: impl Into<String>, tone: Tone) -> Item {
        Item::Line(label.into(), value.into(), tone)
    }

    /// A pool's colour, distinct from the others' on the panel's dark
    /// ground.
    fn colour(pool: Pool) -> [u8; 3] {
        match pool {
            Pool::Streamed => [86, 156, 255],
            Pool::Textures => [255, 146, 72],
            Pool::Copies => [96, 206, 124],
            Pool::FedHeap => [236, 206, 76],
            Pool::Geometry => [184, 124, 255],
            Pool::RayTracing => [255, 98, 124],
            Pool::Bind => [80, 214, 214],
            Pool::FrameGen => [244, 124, 206],
            Pool::Sharpen => [140, 232, 176],
            Pool::Upload => [168, 196, 92],
            Pool::ReadBack => [204, 164, 126],
            Pool::Diagnostics => [164, 164, 196],
            Pool::AliasPool => [226, 232, 120],
        }
    }

    /// The free space of the layer's heaps, what is under [`ROW_LEAST`]
    /// together, and the card's memory no pool names.
    const FREE: [u8; 3] = [112, 132, 162];
    const OTHER: [u8; 3] = [136, 140, 150];
    const UNNAMED: [u8; 3] = [84, 92, 110];

    /// A pool with less than this on the card has no row of its own.
    const ROW_LEAST: u64 = 64 << 20;

    /// The card's memory by the layer's pools, under the `VRAM` row: a bar
    /// of the pools and the free space of the layer's heaps stacked,
    /// largest first, and the memory no pool names after them, on a scale
    /// whose whole width is the larger of `budget` and `used` (or of what
    /// the pools hold), with a mark at the budget; then, largest first, a
    /// row for each of these of [`ROW_LEAST`] or more, its name in its
    /// colour and its size, with a bar of its share of the same scale
    /// under it; the smaller ones, whatever they are, in one row.
    fn memory(items: &mut Vec<Item>, budget: u64, used: u64) {
        let a = crate::hostmem::now();
        let mut parts: Vec<(String, u64, [u8; 3])> =
            a.largest(Place::Card).into_iter().map(|(p, bytes)| (p.name().to_owned(), bytes, colour(p))).collect();
        if a.free[Place::Card as usize] > 0 {
            parts.push((text("perf.heaps_free"), a.free[Place::Card as usize], FREE));
        }
        parts.sort_by_key(|p| std::cmp::Reverse(p.1));
        let named = a.total(Place::Card);
        let unnamed = used.saturating_sub(named);
        let scale = budget.max(used).max(named).max(1);
        let share = |bytes: u64| (bytes as f64 / scale as f64) as f32;
        let stacked = parts.iter().map(|p| (share(p.1), p.2)).chain([(share(unnamed), UNNAMED)]).collect();
        items.push(Item::Meter { parts: stacked, mark: Some(share(budget)), thick: 5.0 });
        if unnamed > 0 {
            let at = parts.iter().position(|p| p.1 < unnamed).unwrap_or(parts.len());
            parts.insert(at, (text("perf.unnamed_vram"), unnamed, UNNAMED));
        }
        let small: u64 = parts.iter().filter(|p| p.1 < ROW_LEAST).map(|p| p.1).sum();
        parts.retain(|p| p.1 >= ROW_LEAST);
        if small > 0 {
            parts.push((text("perf.smaller_pools"), small, OTHER));
        }
        for (name, bytes, c) in parts {
            items.push(Item::Pool(name, c, size(bytes)));
            items.push(Item::Meter { parts: vec![(share(bytes), c)], mark: None, thick: 2.0 });
        }
    }

    impl Sampler {
        /// The last second's rate and frame time, and the rate frame generation presents at
        /// while it runs.
        fn rates(&self) -> Option<(f32, f32, Option<f64>)> {
            let (mut n, mut sum) = (0u32, 0.0f32);
            for &ms in self.times.iter().rev() {
                if sum >= RATE_OVER_MS {
                    break;
                }
                (n, sum) = (n + 1, sum + ms);
            }
            if n == 0 {
                return None;
            }
            let (each, _, _, streamline) = super::generation();
            let shown = if streamline {
                // (Streamline presents the generated frames itself: the title's rate times them.)
                (each > 1).then(|| f64::from(n) * 1000.0 / f64::from(sum) * f64::from(each))
            } else {
                match (self.presents.front(), self.presents.back()) {
                    (Some(&(t0, c0)), Some(&(t1, c1))) if each > 0 && t1 > t0 => {
                        Some((c1 - c0) as f64 / t1.duration_since(t0).as_secs_f64())
                    }
                    _ => None,
                }
            };
            Some((n as f32 * 1000.0 / sum, sum / n as f32, shown))
        }

        /// The last minute's frames: the slowest hundredth and the slowest thousandth of them,
        /// each as the mean of those frames' times (at least one frame), and the longest; none
        /// before 100 frames (`super::frame_lows`).
        fn lows(&self) -> Option<[f32; 3]> {
            super::frame_lows(self.minute.iter().copied())
        }

        fn head(&self) -> Item {
            match self.rates() {
                Some((fps, ms, shown)) => Item::Head {
                    fps: format!("{fps:.0}"),
                    shown: shown.map(|s| format!("{s:.0}")),
                    ms: format!("{ms:.1} ms"),
                },
                None => Item::Head { fps: "-".into(), shown: None, ms: String::new() },
            }
        }

        fn lows_lines(&self, items: &mut Vec<Item>) {
            let keys = ["perf.1pct_low", "perf.01pct_low", "perf.longest"];
            match self.lows() {
                Some(lows) => {
                    for (i, (key, ms)) in keys.iter().zip(lows).enumerate() {
                        items.push(line(text(key), rate_and_time(ms), if i == 2 { Tone::Dim } else { Tone::Value }));
                    }
                }
                None => items.extend(keys.iter().map(|key| line(text(key), "-", Tone::Dim))),
            }
        }

        /// The card's busy share of the last second (the frame line's), and what a frame copied.
        fn card_second() -> Option<(String, f32)> {
            let [busy, copied] = [&BUSY, &COPIED].map(|v| f32::from_bits(v.load(Ordering::Relaxed)));
            (!copied.is_nan()).then(|| (if busy.is_nan() { "-".to_owned() } else { format!("{busy:.0}%") }, copied))
        }

        /// The pipelines made and loaded, and while any is being made, those being made now and
        /// those queued behind them (the queue's count holds both).
        fn pipelines(items: &mut Vec<Item>) {
            let [made, loaded, making, waiting] = crate::pipeline::host_counts();
            items.push(line(text("perf.pipelines"), format!("{}", made + loaded), Tone::Value));
            if waiting > 0 {
                let queued = waiting.saturating_sub(making);
                items.push(line(
                    text("perf.compiling"),
                    larp_core::i18n::format("perf.compiling_detail", &[&making, &queued]),
                    Tone::Warn,
                ));
            }
        }

        /// The card's memory in use, the target the layer aims to stay under (`crate::cardmem`)
        /// and the budget, and the PC's memory shared with the card: `[[budget, used]; 2]`.
        fn vram() -> Option<([[u64; 4]; 2], u64)> {
            let g = crate::host::host().and_then(|h| h.video_memory_groups())?;
            let target = crate::cardmem::figures().map_or(g[0][0], |f| f.target());
            Some(([g[0], g[1]], target))
        }

        fn over(group: [u64; 4]) -> Tone {
            if group[1] > group[0] { Tone::Warn } else { Tone::Value }
        }

        /// larp's medium panel: the rate and the frame time, the graph of the last frames, the
        /// lows, the card's busy share and copies, the process's committed memory, the card's
        /// memory by the layer's pools, the shared memory, the pipelines.
        pub(super) fn medium(&self) -> Vec<Item> {
            let mut items = vec![self.head(), Item::Graph(self.times.iter().copied().collect())];
            self.lows_lines(&mut items);
            if let Some((busy, copied)) = Self::card_second() {
                items.push(line("GPU", format!("{busy}  ·  {copied:.0} MB/frame"), Tone::Value));
            }
            // (Commit, not RAM: pages committed whether in the PC's memory or not,
            // `crate::host::private_bytes`.)
            items.push(line("Commit", format!("{:.1} GB", gb(crate::host::private_bytes())), Tone::Value));
            if let Some((g, target)) = Self::vram() {
                items.push(line("VRAM", format!("{:.1} / {:.1} / {:.1} GB", gb(g[0][1]), gb(target), gb(g[0][0])), Self::over(g[0])));
                memory(&mut items, g[0][0], g[0][1]);
                if g[1][1] >= 1 << 29 {
                    items.push(line(text("perf.shared"), format!("{:.1} / {:.1} GB", gb(g[1][1]), gb(g[1][0])), Self::over(g[1])));
                }
            }
            Self::pipelines(&mut items);
            items
        }

        /// opti-vicity's bar: the rate, the frame time, the 1 % low, the card's busy share, the
        /// process's memory in use and the card's.
        pub(super) fn simple(&self) -> Card {
            let (fps, ms, shown) = match self.rates() {
                Some((fps, ms, shown)) => (format!("{fps:.0}"), format!("{ms:.1} ms"), shown.map(|s| format!("{s:.0}"))),
                None => ("-".into(), "-".into(), None),
            };
            let mut cells = vec![(
                text("perf.1pct_low"),
                self.lows().map_or("-".into(), |l| format!("{:.0}", 1000.0 / l[0].max(0.001))),
                Tone::Value,
            )];
            if let Some((busy, _)) = Self::card_second() {
                cells.push(("GPU".into(), busy, Tone::Value));
            }
            cells.push(("RAM".into(), format!("{:.1} GB", gb(machine::ram().0)), Tone::Value));
            if let Some((g, _)) = Self::vram() {
                cells.push(("VRAM".into(), format!("{:.1} / {:.1} GB", gb(g[0][1]), gb(g[0][0])), Self::over(g[0])));
            }
            Card::Bar { fps, shown, ms, cells }
        }

        /// opti-vicity's complete panel: the rate and the frame time with the graph, then the
        /// console, the picture (render size to output, upscaler, frame generation), the lows,
        /// the processor's and the card's busy shares, the memory, the pipelines; at the foot the
        /// processor, the card and the PC's memory.
        pub(super) fn full(&self) -> Vec<Item> {
            let mut items = vec![self.head(), Item::Graph(self.times.iter().copied().collect())];
            items.push(line(text("perf.console"), crate::console::current().name(), Tone::Value));
            let (w, h) = super::super::painted::output();
            let upscaler = crate::dlss::upscaler();
            let resolution = if upscaler == crate::dlss::OWN {
                format!("{w}×{h}")
            } else {
                let (rw, rh) = crate::dlss::render_size(w as i32, h as i32);
                format!("{rw}×{rh} → {w}×{h}")
            };
            items.push(line(text("perf.resolution"), resolution, Tone::Value));
            let name = match upscaler {
                crate::dlss::DLSS => "DLSS".to_owned(),
                crate::dlss::FSR => "FSR".to_owned(),
                crate::dlss::DITTO => "DittoSR".to_owned(),
                _ => text("perf.upscaler_game"),
            };
            items.push(line("Upscaler", name, Tone::Value));
            let (each, generator, _, _) = super::generation();
            let generation = if each > 1 { format!("{generator} {each}×") } else { text("perf.off") };
            items.push(line(text("perf.frame_generation"), generation, Tone::Value));
            items.push(Item::Rule);
            self.lows_lines(&mut items);
            items.push(line("CPU", machine::cpu_percent().map_or("-".into(), |p| format!("{p:.0}%")), Tone::Value));
            if let Some((busy, _)) = Self::card_second() {
                items.push(line("GPU", busy, Tone::Value));
            }
            let (resident, used, total) = machine::ram();
            items.push(line("RAM", format!("{:.1} GB  ·  {:.1} / {:.0} GB", gb(resident), gb(used), gb(total)), Tone::Value));
            if let Some((g, _)) = Self::vram() {
                items.push(line("VRAM", format!("{:.1} / {:.1} GB", gb(g[0][1]), gb(g[0][0])), Self::over(g[0])));
            }
            Self::pipelines(&mut items);
            items.push(Item::Rule);
            if let Some(cpu) = machine::cpu_name() {
                items.push(Item::Foot(cpu.to_owned()));
            }
            if let Some(gpu) = machine::gpu_name() {
                items.push(Item::Foot(gpu.to_owned()));
            }
            let memory = format!("{:.0} GB RAM", gb(total));
            items.push(Item::Foot(match machine::version() {
                Some(v) => format!("{memory}  ·  opti-vicity {v}"),
                None => memory,
            }));
            items
        }
    }
}

/// The PC's figures for opti-vicity's panels: the processor's busy share, the memory, the names.
mod machine {
    use std::sync::{Mutex, OnceLock};

    /// The processor's busy share since the last call, in percent (none at the first).
    pub(super) fn cpu_percent() -> Option<f64> {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::GetSystemTimes;
        static LAST: Mutex<Option<[u64; 3]>> = Mutex::new(None);
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: three times to fill.
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
            return None;
        }
        let v = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        let now = [v(idle), v(kernel), v(user)];
        let before = LAST.lock().unwrap_or_else(|e| e.into_inner()).replace(now)?;
        // (The kernel's time holds the idle time.)
        let total = (now[1] - before[1]) + (now[2] - before[2]);
        let idle = now[0] - before[0];
        (total > 0).then(|| (1.0 - idle as f64 / total as f64).clamp(0.0, 1.0) * 100.0)
    }

    /// The process's memory in the PC's (its working set), the PC's memory in use, and its whole.
    pub(super) fn ram() -> (u64, u64, u64) {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        // SAFETY: our own process and a sized structure.
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: a sized structure.
        unsafe { GlobalMemoryStatusEx(&mut m) };
        (c.WorkingSetSize as u64, m.ullTotalPhys.saturating_sub(m.ullAvailPhys), m.ullTotalPhys)
    }

    /// The processor's name, as Windows keeps it.
    pub(super) fn cpu_name() -> Option<&'static str> {
        static NAME: OnceLock<Option<String>> = OnceLock::new();
        NAME.get_or_init(|| {
            crate::dlss::registry_text(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
                .map(|n| n.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|n| !n.is_empty())
        })
        .as_deref()
    }

    /// The card's name, as DXGI gives it.
    pub(super) fn gpu_name() -> Option<&'static str> {
        static NAME: OnceLock<Option<String>> = OnceLock::new();
        if NAME.get().is_none() {
            // (Not kept until the host is up.)
            let name = crate::host::host().map(|h| h.adapter_name())?;
            let _ = NAME.set(name);
        }
        NAME.get().and_then(|n| n.as_deref())
    }

    /// opti-vicity's version, as its launcher passes it.
    pub(super) fn version() -> Option<&'static str> {
        static VERSION: OnceLock<Option<String>> = OnceLock::new();
        VERSION.get_or_init(|| std::env::var("OPTI_VERSION").ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())).as_deref()
    }
}
