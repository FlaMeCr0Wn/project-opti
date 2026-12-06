// The simple and complete layouts are ported from opti-vicity's earlier engine overlay (itself ported
// from Neptune by Dolberth, its overlay by zm0kie; the complete layout after Skunk's telemetry
// panel), GPL-3.0-or-later.
//! opti-vicity's look for the performance panels and the pipelines' notice: the launcher's dark card
//! (#2a2833), Segoe UI, white figures over dimmed labels, the rate in pink; the notice is the
//! launcher's white pill, filled with its gradient as the pipelines are made.
//!
//! What a panel shows is described by its maker ([`Card`]) and painted here, on the painting
//! thread: drawn in reference pixels for a screen 941 high ([`super::small::scale`]) times the
//! menu's panel size.

use super::canvas::{Align, Canvas};

/// The card's colour (the launcher's settings card).
const CARD: [u8; 3] = [0x2a, 0x28, 0x33];
const WHITE: [u8; 3] = [255, 255, 255];
/// The launcher's pink, for the rate.
pub(crate) const PINK: [u8; 3] = [0xff, 0x5f, 0xa2];
/// A figure past a limit.
const WARN: [u8; 3] = [0xff, 0xcf, 0x5c];
/// A label is white at this opacity.
const LABEL: f32 = 0.6;
/// The pill's text.
const DARK: [u8; 3] = [0x22, 0x20, 0x2a];
/// The launcher's gradient, left to right.
const STOPS: [[u8; 3]; 4] = [[0xe9, 0x8c, 0x4c], [0xf1, 0x76, 0x73], [0xff, 0x4d, 0xb8], [0xc3, 0x5c, 0xf0]];

/// How a value is coloured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Tone {
    Value,
    Dim,
    Warn,
    Rgb([u8; 3]),
}

impl Tone {
    fn colour(self) -> ([u8; 3], f32) {
        match self {
            Tone::Value => (WHITE, 1.0),
            Tone::Dim => (WHITE, LABEL),
            Tone::Warn => (WARN, 1.0),
            Tone::Rgb(c) => (c, 1.0),
        }
    }
}

/// A row of a column panel.
#[derive(Clone, Debug)]
pub(crate) enum Item {
    /// The rate large, in pink; in brackets after it the rate shown with frame generation; the
    /// frame time at the right.
    Head { fps: String, shown: Option<String>, ms: String },
    /// The last frames' times (ms), oldest first.
    Graph(Vec<f32>),
    /// A label at the left, its value at the right.
    Line(String, String, Tone),
    /// A pool of the card's memory: its name in its colour, its size.
    Pool(String, [u8; 3], String),
    /// A bar of parts (share of the width, colour), a mark at a share, so thick.
    Meter { parts: Vec<(f32, [u8; 3])>, mark: Option<f32>, thick: f32 },
    /// A thin line across.
    Rule,
    /// A small dim line at the foot.
    Foot(String),
}

/// What a panel shows.
#[derive(Clone, Debug)]
pub(crate) enum Card {
    /// One bar across: the rate large, the frame time under "FPS", then cells of a label over its
    /// value.
    Bar { fps: String, shown: Option<String>, ms: String, cells: Vec<(String, String, Tone)> },
    /// Rows down a card at least `least` reference pixels wide.
    Column { items: Vec<Item>, least: f32 },
}

// Sizes, reference pixels.
const PAD: f32 = 14.0;
const BIG: f32 = 30.0;
const SMALL: f32 = 12.0;
const VALUE: f32 = 14.0;
const ROW: f32 = 13.0;
const FOOT: f32 = 11.0;
/// A text's cell is about this many times its size high (Segoe UI).
const CELL: f32 = 1.33;

/// The card's opacity: 92 % at the menu's default shade (50 %), more or less with it.
fn card_alpha() -> f32 {
    (0.42 + super::super::panels::opacity()).clamp(0.3, 1.0)
}

/// `card` painted at the scale `k` (pixels a reference pixel).
pub(crate) fn paint(card: &Card, k: f32) -> Canvas {
    match card {
        Card::Bar { fps, shown, ms, cells } => bar(fps, shown.as_deref(), ms, cells, k),
        Card::Column { items, least } => column(items, *least, k),
    }
}

/// `text` drawn with its cell's middle at `mid` (pixels), from `x`; returns its width.
#[allow(clippy::too_many_arguments)]
fn at_middle(c: &mut Canvas, x: f32, mid: f32, size: f32, weight: i32, (colour, alpha): ([u8; 3], f32), text: &str) -> f32 {
    c.text(x, mid - size * CELL / 2.0, size, weight, colour, alpha, Align::Left, text)
}

fn bar(fps: &str, shown: Option<&str>, ms: &str, cells: &[(String, String, Tone)], k: f32) -> Canvas {
    let probe = Canvas::ours(1, 1);
    let m = |size: f32, weight: i32, t: &str| probe.measure(size * k, weight, t) / k;
    let label = match shown {
        Some(s) => format!("FPS  ·  FG {s}"),
        None => "FPS".to_owned(),
    };
    let (gap, line_gap) = (18.0, 26.0);
    let big_w = m(BIG, 700, fps);
    let side_w = m(SMALL, 400, &label).max(m(VALUE, 600, ms));
    let cell_w = |(name, value, _): &(String, String, Tone)| m(SMALL, 400, name).max(m(VALUE, 600, value));
    let cells_w: f32 = cells.iter().map(cell_w).sum::<f32>() + gap * cells.len().saturating_sub(1) as f32;
    let w_ref = PAD + big_w + 8.0 + side_w + if cells.is_empty() { 0.0 } else { line_gap + cells_w } + PAD;
    let h_ref = 56.0;
    let (w, h) = ((w_ref * k).ceil() as u32, (h_ref * k).ceil() as u32);
    let mut c = Canvas::ours(w, h);
    c.round_rect(0.0, 0.0, w as f32, h as f32, 10.0 * k, CARD, card_alpha());
    at_middle(&mut c, PAD * k, h as f32 / 2.0, BIG * k, 700, (PINK, 1.0), fps);
    // A label over its value, as each cell after.
    let (top, under) = (h_ref / 2.0 - 9.0, h_ref / 2.0 + 8.0);
    let mut x = PAD + big_w + 8.0;
    at_middle(&mut c, x * k, top * k, SMALL * k, 400, Tone::Dim.colour(), &label);
    at_middle(&mut c, x * k, under * k, VALUE * k, 600, Tone::Value.colour(), ms);
    x += side_w;
    if !cells.is_empty() {
        let line_x = x + line_gap / 2.0;
        c.round_rect(line_x * k, 12.0 * k, k.max(1.0), (h_ref - 24.0) * k, 0.0, WHITE, 0.14);
        x += line_gap;
        for (i, cell) in cells.iter().enumerate() {
            if i > 0 {
                x += gap;
            }
            at_middle(&mut c, x * k, top * k, SMALL * k, 400, Tone::Dim.colour(), &cell.0);
            at_middle(&mut c, x * k, under * k, VALUE * k, 600, cell.2.colour(), &cell.1);
            x += cell_w(cell);
        }
    }
    c
}

/// An item's height, reference pixels.
fn height(item: &Item) -> f32 {
    match item {
        Item::Head { .. } => 42.0,
        Item::Graph(_) => 50.0,
        Item::Line(..) => 21.0,
        Item::Pool(..) => 18.0,
        Item::Meter { thick, .. } => thick + 6.0,
        Item::Rule => 11.0,
        Item::Foot(_) => 16.0,
    }
}

/// The bars the graph has room for.
pub(crate) const GRAPH_BARS: usize = 120;

fn column(items: &[Item], least: f32, k: f32) -> Canvas {
    let probe = Canvas::ours(1, 1);
    let m = |size: f32, weight: i32, t: &str| probe.measure(size * k, weight, t) / k;
    let head = |fps: &str, shown: Option<&str>| {
        m(BIG, 700, fps) + 6.0 + shown.map_or(0.0, |s| m(VALUE, 600, &format!("({s})")) + 6.0) + m(SMALL, 400, "FPS")
    };
    let inner = items
        .iter()
        .map(|item| match item {
            Item::Head { fps, shown, ms } => head(fps, shown.as_deref()) + 20.0 + m(15.0, 600, ms),
            Item::Line(label, value, _) => m(ROW, 400, label) + 16.0 + m(ROW, 600, value),
            Item::Pool(name, _, value) => 12.0 + m(SMALL, 400, name) + 16.0 + m(SMALL, 600, value),
            Item::Foot(text) => m(FOOT, 400, text),
            Item::Graph(_) | Item::Meter { .. } | Item::Rule => 0.0,
        })
        .fold(least - 2.0 * PAD, f32::max);
    let h_ref = 2.0 * PAD - 4.0 + items.iter().map(height).sum::<f32>();
    let w_ref = inner + 2.0 * PAD;
    let (w, h) = ((w_ref * k).ceil() as u32, (h_ref * k).ceil() as u32);
    let mut c = Canvas::ours(w, h);
    c.round_rect(0.0, 0.0, w as f32, h as f32, 12.0 * k, CARD, card_alpha());
    let right = |c: &Canvas, size: f32, weight: i32, t: &str| (w_ref - PAD) * k - c.measure(size * k, weight, t);
    let mut y = PAD - 2.0;
    for item in items {
        let row = height(item);
        let mid = (y + row / 2.0) * k;
        match item {
            Item::Head { fps, shown, ms } => {
                let mut x = PAD * k;
                x += at_middle(&mut c, x, mid, BIG * k, 700, (PINK, 1.0), fps) + 6.0 * k;
                let low = mid + 5.0 * k;
                if let Some(s) = shown {
                    x += at_middle(&mut c, x, low, VALUE * k, 600, Tone::Value.colour(), &format!("({s})")) + 6.0 * k;
                }
                at_middle(&mut c, x, low, SMALL * k, 400, Tone::Dim.colour(), "FPS");
                let rx = right(&c, 15.0, 600, ms);
                at_middle(&mut c, rx, low, 15.0 * k, 600, Tone::Value.colour(), ms);
            }
            Item::Graph(times) => graph(&mut c, (PAD * k, (y + 2.0) * k, inner * k, (row - 8.0) * k), times, k),
            Item::Line(label, value, tone) => {
                at_middle(&mut c, PAD * k, mid, ROW * k, 400, Tone::Dim.colour(), label);
                let rx = right(&c, ROW, 600, value);
                at_middle(&mut c, rx, mid, ROW * k, 600, tone.colour(), value);
            }
            Item::Pool(name, colour, value) => {
                c.round_rect((PAD + 1.0) * k, mid - 3.5 * k, 7.0 * k, 7.0 * k, 3.5 * k, *colour, 1.0);
                at_middle(&mut c, (PAD + 12.0) * k, mid, SMALL * k, 400, (*colour, 0.95), name);
                let rx = right(&c, SMALL, 600, value);
                at_middle(&mut c, rx, mid, SMALL * k, 600, Tone::Value.colour(), value);
            }
            Item::Meter { parts, mark, thick } => {
                let (x0, top, th) = (PAD * k, (y + 3.0) * k, (thick * k).max(1.0));
                let full = inner * k;
                c.round_rect(x0, top, full, th, th / 2.0, WHITE, 0.10);
                let mut x = x0;
                for &(share, colour) in parts {
                    let wide = share.clamp(0.0, 1.0) * full;
                    if wide > 0.0 {
                        c.round_rect(x, top, wide.min(x0 + full - x), th, 0.0, colour, 0.95);
                        x += wide;
                    }
                }
                if let Some(at) = mark {
                    c.round_rect(x0 + at.clamp(0.0, 1.0) * full - k * 0.75, top - 2.0 * k, (1.5 * k).max(1.0), th + 4.0 * k, 0.0, WHITE, 0.85);
                }
            }
            Item::Rule => c.round_rect(PAD * k, mid, inner * k, k.max(1.0), 0.0, WHITE, 0.10),
            Item::Foot(text) => {
                at_middle(&mut c, PAD * k, mid, FOOT * k, 400, (WHITE, 0.5), text);
            }
        }
        y += row;
    }
    c
}

/// The last frames' times as bars from the bottom of the box (x, y, w, h), the box as high as
/// 33.3 ms (30 a second) or more where frames are longer, with lines at 16.7 and 33.3 ms; a frame
/// half again as long as the median is a hitch, in yellow.
fn graph(c: &mut Canvas, (x, y, w, h): (f32, f32, f32, f32), times: &[f32], k: f32) {
    c.round_rect(x, y, w, h, 4.0 * k, [0, 0, 0], 0.30);
    let longest = times.iter().copied().fold(0.0f32, f32::max);
    let top = if longest <= 33.4 {
        33.4
    } else if longest <= 66.7 {
        66.7
    } else {
        (longest / 50.0).ceil() * 50.0
    };
    let inner_h = h - 2.0 * k;
    for mark in [16.67f32, 33.33] {
        if mark < top {
            c.round_rect(x + k, y + h - k - mark / top * inner_h, w - 2.0 * k, k.max(1.0), 0.0, WHITE, 0.12);
        }
    }
    let mut sorted = times.to_vec();
    sorted.sort_by(f32::total_cmp);
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let each = (w - 2.0 * k) / GRAPH_BARS as f32;
    let shown = times.len().min(GRAPH_BARS);
    for (i, &ms) in times[times.len() - shown..].iter().enumerate() {
        let slot = (GRAPH_BARS - shown + i) as f32;
        let bx = x + k + slot * each;
        let bh = ((ms / top).min(1.0) * inner_h).max(k);
        let colour = if ms > 1.5 * median { WARN } else { PINK };
        c.round_rect(bx, y + h - k - bh, (each - k * 0.5).max(1.0), bh, 0.0, colour, 0.9);
    }
}

/// The small panel's line in our look: (text, weight, tone) parts on a small card.
pub(crate) fn line(parts: &[(String, i32, Tone, f32)], k: f32) -> Canvas {
    let probe = Canvas::ours(1, 1);
    let size = 16.0;
    let pad = 12.0;
    let w_ref = pad + parts.iter().map(|p| p.3 + probe.measure(size * k, p.1, &p.0) / k).sum::<f32>() + pad;
    let h_ref = 32.0;
    let (w, h) = ((w_ref * k).ceil() as u32, (h_ref * k).ceil() as u32);
    let mut c = Canvas::ours(w, h);
    c.round_rect(0.0, 0.0, w as f32, h as f32, 9.0 * k, CARD, card_alpha());
    let mut x = pad * k;
    for (text, weight, tone, gap) in parts {
        x += gap * k;
        x += at_middle(&mut c, x, h as f32 / 2.0, size * k, *weight, tone.colour(), text);
    }
    c
}

/// The launcher's gradient at `f` (0 at the left, 1 at the right).
fn gradient(f: f32) -> [u8; 3] {
    let at = f.clamp(0.0, 1.0) * (STOPS.len() - 1) as f32;
    let i = (at.floor() as usize).min(STOPS.len() - 2);
    let t = at - i as f32;
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    [0, 1, 2].map(|n| (f32::from(a[n]) + (f32::from(b[n]) - f32::from(a[n])) * t).round() as u8)
}

/// The pipelines' notice: the launcher's white pill, filled from the left with its gradient to
/// `done` (0 to 1), `title` and `count` on it in dark letters.
pub(crate) fn pill(title: &str, count: &str, done: f32, k: f32) -> Canvas {
    let probe = Canvas::ours(1, 1);
    let size = 15.0;
    let text_w = (probe.measure(size * k, 600, title) + probe.measure(size * k, 400, count)) / k + 14.0;
    let w_ref = (text_w + 2.0 * 28.0).max(380.0);
    let h_ref = 44.0;
    let (w, h) = ((w_ref * k).ceil() as u32, (h_ref * k).ceil() as u32);
    let (wf, hf) = (w as f32, h as f32);
    let mut c = Canvas::ours(w, h);
    c.round_rect(0.0, 0.0, wf, hf, hf / 2.0, WHITE, 0.97);
    let filled = done.clamp(0.0, 1.0) * wf;
    if filled > 0.0 {
        // (The fill keeps the pill's rounded ends: drawn as a pill as wide as the part made, at
        // least as wide as high.)
        c.shape(0.0, 0.0, filled.max(hf), hf, hf / 2.0, |f| gradient(f * filled.max(hf) / wf), 1.0);
    }
    let mut x = (wf - text_w * k) / 2.0;
    x += at_middle(&mut c, x, hf / 2.0, size * k, 600, (DARK, 1.0), title) + 14.0 * k;
    at_middle(&mut c, x, hf / 2.0, size * k, 400, (DARK, 0.85), count);
    c
}
