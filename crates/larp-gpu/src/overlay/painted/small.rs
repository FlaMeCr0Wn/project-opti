//! The small performance panel: one line on opti-vicity's card ([`super::ours`]), the frame rate
//! (and with frame generation the rate shown), then unless hidden the frame time and the 1 % low.

use super::super::panels::{self, Part};
use super::canvas::Canvas;
use super::ours::{self, PINK, Tone};
use super::paint::Snapshot;

/// The reference's height: layouts are drawn for a screen of this many pixels and scaled to the
/// screen's own.
const REF_H: f32 = 941.0;

/// Reference units to pixels for a screen `height` high.
pub(super) fn scale(height: u32) -> f32 {
    (height as f32 / REF_H).max(0.5)
}

/// The small panel: the frame rate in pink (and with frame generation the rate shown), then
/// unless hidden the frame time and the 1 % low.
pub(super) fn paint(s: &Snapshot, height: u32) -> Canvas {
    let k = scale(height) * panels::scale();
    // (Text, weight, tone, the room before it.)
    let mut parts: Vec<(String, i32, Tone, f32)> =
        vec![(format!("{:.0}", s.fps), 700, Tone::Rgb(PINK), 0.0), ("FPS".into(), 400, Tone::Dim, 5.0)];
    if s.generation.0 > 1 {
        parts.push(("FG".into(), 400, Tone::Dim, 12.0));
        parts.push((format!("{:.0}", s.screen_fps), 600, Tone::Value, 5.0));
    }
    if panels::shows(Part::SmallDetail) {
        parts.push((format!("{:.1}", s.frame_ms), 600, Tone::Value, 14.0));
        parts.push(("ms".into(), 400, Tone::Dim, 4.0));
        if s.counted {
            parts.push(("1%".into(), 400, Tone::Dim, 14.0));
            parts.push((format!("{:.0}", s.low1_fps), 600, Tone::Value, 5.0));
        }
    }
    ours::line(&parts, k)
}
