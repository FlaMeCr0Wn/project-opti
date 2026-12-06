//! What the launcher remembers, where things are, and the settings the game
//! runs with (the `LARP_*` switches larp reads; our changes to it go in one by one, measured).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The title's executable in a dump's folder.
pub const TITLE_EXE: &str = "game_scarlett_master.exe";

/// The user interface in Portuguese (the system's language) or English.
pub fn portuguese() -> bool {
    static PT: OnceLock<bool> = OnceLock::new();
    *PT.get_or_init(|| {
        // SAFETY: a plain query.
        let lang = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        lang & 0x3ff == 0x16
    })
}

/// `pt` in Portuguese, else `en`.
pub fn t(pt: &'static str, en: &'static str) -> &'static str {
    if portuguese() { pt } else { en }
}

/// The launcher's settings, kept in `%LOCALAPPDATA%\opti-vicity\launcher.ini`. Each one becomes
/// an engine switch ([`environment`]); what the launcher has no row for stays the engine's own (its
/// F10 menu).
#[derive(Clone, Debug)]
pub struct Config {
    pub game: Option<PathBuf>,
    /// The console the title runs as (`--console series-x` or `series-s`).
    pub series_x: bool,
    /// The engine's performance panel from the start (`LARP_PERF_OVERLAY`; F9 goes through its
    /// sizes): "off", "small", "simple", "medium" or "full".
    pub overlay: String,
    /// An 8 GB card: the top texture level dropped (`LARP_TEXTURE_DETAIL`).
    pub small_card: bool,
    /// Mouse look speed (`LARP_MOUSE_SENS`).
    pub mouse: f32,
    /// Diagnostic mode: a sample a second of memory and disk, with F8 marking the hitches felt
    /// (`logs\diag\<date_time>\`).
    pub diagnostic: bool,
    /// Who upscales: "game" (automatic: the engine's default, DLSS on a card that has it, else
    /// FSR, where their files are, its F10 menu free), "fsr" (AMD FSR) or "dlss" (NVIDIA DLSS, RTX
    /// cards, with NVIDIA's files), fixed for the run (`LARP_UPSCALER`).
    pub upscaler: String,
    /// The upscaler's mode with "fsr" or "dlss" (`LARP_UPSCALER_SCALE`): native, quality,
    /// balanced, performance, ultraperformance.
    pub render_scale: String,
    /// Frame generation: "0" (off), "amd" (AMD FSR, 2x) or "2" to "6" (DLSS, RTX 40 and later; the
    /// engine goes to 4x) (`LARP_FRAME_GENERATOR`, `LARP_FRAME_GENERATION`).
    pub framegen: String,
    /// The game's ray tracing: "hardware" (on, the default) or "off" (`LARP_RT=off`, our switch:
    /// the rays' part of the picture goes, for frames).
    pub ray_tracing: String,
    /// NVIDIA Reflex (`LARP_REFLEX=off` when off).
    pub reflex: bool,
    /// A window with a border instead of borderless over the whole screen (`LARP_DISPLAY_MODE`).
    pub windowed: bool,
    /// The game's frame-rate cap (`LARP_FRAME_RATE`): "60" (the default) or "30".
    pub frame_rate: String,
    /// The button prompts on screen (`LARP_PROMPTS`): "auto" (by what is plugged in, the default),
    /// "xbox", "playstation" or "keys" (the PC keyboard's).
    pub prompts: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            game: None,
            series_x: false,
            overlay: "medium".into(),
            small_card: false,
            mouse: 1.0,
            diagnostic: false,
            upscaler: "game".into(),
            render_scale: "quality".into(),
            framegen: "0".into(),
            ray_tracing: "hardware".into(),
            reflex: true,
            windowed: false,
            frame_rate: "60".into(),
            prompts: "auto".into(),
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let mut cfg = Self::default();
        let Ok(text) = std::fs::read_to_string(config_file()) else {
            return cfg;
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let on = value == "1";
            match key {
                "game" if !value.is_empty() => cfg.game = Some(PathBuf::from(value)),
                "series_x" => cfg.series_x = on,
                "small_card" => cfg.small_card = on,
                "mouse" => cfg.mouse = value.parse().unwrap_or(1.0),
                "diagnostic" => cfg.diagnostic = on,
                "upscaler" if !value.is_empty() => cfg.upscaler = value.to_ascii_lowercase(),
                "render_scale" if !value.is_empty() => cfg.render_scale = value.to_ascii_lowercase(),
                "framegen" if !value.is_empty() => cfg.framegen = value.to_ascii_lowercase(),
                _ => {
                    cfg.choose(key, value);
                }
            }
        }
        cfg
    }

    /// Sets one of the options (the settings card, the file); a value it does not know leaves the
    /// option as it is. Whether it was one.
    pub fn choose(&mut self, key: &str, value: &str) -> bool {
        let value = value.trim().to_ascii_lowercase();
        let on = value == "1";
        match key {
            // (Before 2.0.1 a switch: 1 was larp's medium panel.)
            "overlay" if matches!(value.as_str(), "0" | "1") => self.overlay = if on { "medium" } else { "off" }.into(),
            "overlay" if matches!(value.as_str(), "off" | "small" | "simple" | "medium" | "full") => self.overlay = value,
            "ray_tracing" if matches!(value.as_str(), "off" | "hardware") => self.ray_tracing = value,
            "reflex" => self.reflex = on,
            "windowed" => self.windowed = on,
            "frame_rate" if matches!(value.as_str(), "30" | "60") => self.frame_rate = value,
            "prompts" if matches!(value.as_str(), "auto" | "xbox" | "playstation" | "keys") => self.prompts = value,
            _ => return false,
        }
        true
    }

    pub fn save(&self) {
        let game = self.game.as_ref().map(|g| g.display().to_string()).unwrap_or_default();
        let lines = [
            format!("game={game}"),
            format!("series_x={}", u8::from(self.series_x)),
            format!("overlay={}", self.overlay),
            format!("small_card={}", u8::from(self.small_card)),
            format!("mouse={}", self.mouse),
            format!("diagnostic={}", u8::from(self.diagnostic)),
            format!("upscaler={}", self.upscaler),
            format!("render_scale={}", self.render_scale),
            format!("framegen={}", self.framegen),
            format!("ray_tracing={}", self.ray_tracing),
            format!("reflex={}", u8::from(self.reflex)),
            format!("windowed={}", u8::from(self.windowed)),
            format!("frame_rate={}", self.frame_rate),
            format!("prompts={}", self.prompts),
        ];
        let _ = std::fs::create_dir_all(local_dir());
        let _ = std::fs::write(config_file(), lines.join("\n") + "\n");
    }
}

/// `%LOCALAPPDATA%\opti-vicity`: settings, cache and logs.
pub fn local_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("opti-vicity")
}

pub fn config_file() -> PathBuf {
    local_dir().join("launcher.ini")
}

pub fn logs_dir() -> PathBuf {
    local_dir().join("logs")
}

/// Translated shaders, the list of the pipelines the game created and their
/// blobs, of larp's engine: `cache-larp`.
pub fn cache_dir() -> PathBuf {
    let cache = local_dir().join("cache-larp");
    let _ = std::fs::create_dir_all(&cache);
    cache
}

/// The compiled replacement shaders of the engine that runs: the AMD engine's own in `amd\` when
/// that one runs ([`amd_engine`]), else this exe's (`shader-replace` beside it, as the launcher
/// fetches them, or a build's `target\shader-replace` a few folders up).
pub fn shader_replace_dir() -> Option<PathBuf> {
    if amd_engine().is_some() {
        return amd_dir().map(|d| d.join("shader-replace"));
    }
    near().into_iter().map(|d| d.join("shader-replace")).find(|d| has_shaders(d))
}

/// Whether `dir` holds compiled shaders.
pub fn has_shaders(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| e.path().extension().is_some_and(|x| x == "dxil"))
}

/// The folder of the AMD engine beside the launcher (`amd\`: its exe, its shaders and its own
/// `D3D12\`, as `work::fetch_engine_amd` lays them).
pub fn amd_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("amd")))
}

/// The AMD engine's exe in [`amd_dir`].
pub const AMD_ENGINE_EXE: &str = "opti-vicity-amd.exe";

/// Whether the engine for AMD cards is the one to run: an AMD card ([`amd_card`]) and larp's AMD
/// build fetched into `amd\` (its exe, shaders and Direct3D 12). Its exe, then.
pub fn amd_engine() -> Option<PathBuf> {
    if !amd_card() {
        return None;
    }
    let dir = amd_dir()?;
    let exe = dir.join(AMD_ENGINE_EXE);
    (exe.is_file() && has_shaders(&dir.join("shader-replace")) && dir.join(r"D3D12\D3D12Core.dll").is_file()).then_some(exe)
}

/// Whether the card the engine runs on is AMD's, so the engine made for AMD cards runs (larp keeps
/// it on a branch of its own). `OPTI_ENGINE=amd` or `nvidia` in the launcher's environment says
/// which, for a test.
pub fn amd_card() -> bool {
    static AMD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AMD.get_or_init(|| match std::env::var("OPTI_ENGINE").map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Ok("amd") => true,
        Ok("nvidia") => false,
        _ => first_card().0,
    })
}

/// Whether Microsoft's Direct3D 12 runtime is in `D3D12\` beside this exe, where the engine asks
/// Windows to load it from (`work::fetch_d3d12` puts it there).
pub fn d3d12_ready() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(r"D3D12\D3D12Core.dll")))
        .is_some_and(|p| p.is_file())
}

/// The engine: this exe itself (it runs the engine when given an engine
/// command; `main::engine_command`), or on an AMD card the AMD engine once fetched
/// ([`amd_engine`]). `LARP_ENGINE` names another (a `larp.exe` under test).
pub fn engine() -> Option<PathBuf> {
    if let Some(other) = std::env::var_os("LARP_ENGINE").map(PathBuf::from)
        && other.is_file()
    {
        return Some(other);
    }
    amd_engine().or_else(|| std::env::current_exe().ok())
}

/// A dump's folder from a dropped or picked path: the folder itself, or the
/// folder of its `game_scarlett_master.exe`.
pub fn game_folder(path: &Path) -> Option<PathBuf> {
    let folder = if path.is_file() {
        path.parent()?.to_path_buf()
    } else {
        path.to_path_buf()
    };
    folder.join(TITLE_EXE).is_file().then_some(folder)
}

/// The settings larp's `bin\launch.ps1` starts the game with (the same in v1.1.2 and v1.1.8): its
/// frame rate from `options.ini` (60), DualSense triggers, the prompts picked by what is
/// plugged in, and the trainer page for mods. The rest is larp's own default, or its F10
/// menu's choice (kept in `settings.ini` beside the saves).
const PLAY: &[(&str, &str)] = &[
    ("LARP_DS_TRIGGERS", "1"),
    ("LARP_TRAINER", "1"),
    // The game's window as ours: a dark title bar whatever the system's theme (larp's follows it).
    ("LARP_DARK_TITLE", "1"),
    // The launcher's version, for the complete performance panel's last line.
    ("OPTI_VERSION", env!("CARGO_PKG_VERSION")),
];

/// The environment the engine runs with: larp's play set ([`PLAY`]), the launcher's
/// choices, and a test's (`test-env.txt`) last. A variable set here wins over larp's F10
/// menu for that option, so only what the launcher has a choice for is set.
pub fn environment(cfg: &Config, game: &Path, cache: &Path) -> Vec<(String, String)> {
    let mut set: Vec<(String, String)> = vec![
        ("LARP_GAME_DIR".into(), game.display().to_string()),
        ("LARP_CACHE_DIR".into(), cache.display().to_string()),
        // The launcher's own data folder: the saves it always played with.
        ("LARP_DATA_DIR".into(), crate::saves::data_dir().display().to_string()),
    ];
    set.extend(PLAY.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())));
    let put = |set: &mut Vec<(String, String)>, key: &str, value: Option<String>| {
        set.retain(|(k, _)| k != key);
        if let Some(value) = value {
            set.push((key.to_owned(), value));
        }
    };
    // NVIDIA's model files (nvngx_dlss.dll, and nvngx_dlssg.dll for its frame generation) and
    // AMD's FidelityFX, as the launcher's buttons fetch them; larp loads DLSS's core from the driver.
    put(&mut set, "LARP_DLSS_PATH", dlss_dir().map(|d| d.display().to_string()));
    put(&mut set, "LARP_FSR_PATH", fidelityfx_dir().map(|d| d.display().to_string()));
    put(&mut set, "LARP_SHADER_REPLACE", shader_replace_dir().map(|d| d.display().to_string()));
    put(&mut set, "LARP_FRAME_RATE", Some(cfg.frame_rate.clone()));
    put(&mut set, "LARP_PROMPTS", Some(cfg.prompts.clone()));
    // The upscaler: the launcher's "game" leaves larp's own default (DLSS where the card has it,
    // else FSR, where their files are; mode performance, 0.5) and its F10 menu free, as larp's
    // package plays. DLSS or FSR picked here is fixed for the run, with the launcher's mode.
    let (upscaler, framegen) = resolved(cfg);
    if matches!(upscaler, "dlss" | "fsr") {
        put(&mut set, "LARP_UPSCALER", Some(upscaler.into()));
        // larp reads this variable as a number only (0.33 to 1, each side of the render as a part
        // of the output's; `larp-hle` settings `env`): a mode's name was ignored, and the run
        // stayed at larp's default, performance. The values of its F10 menu's modes.
        put(&mut set, "LARP_UPSCALER_SCALE", upscaler_scale(&cfg.render_scale).map(str::to_owned));
    }
    match framegen.as_str() {
        "amd" => {
            put(&mut set, "LARP_FRAME_GENERATOR", Some("fsr".into()));
            put(&mut set, "LARP_FRAME_GENERATION", Some("2x".into()));
        }
        // larp's DLSS frame generation goes to 4x.
        "2" | "3" | "4" | "5" | "6" => {
            put(&mut set, "LARP_FRAME_GENERATOR", Some("dlss".into()));
            put(&mut set, "LARP_FRAME_GENERATION", Some(format!("{}x", framegen.as_str().min("4"))));
        }
        _ => {}
    }
    if !cfg.reflex {
        put(&mut set, "LARP_REFLEX", Some("off".into()));
    }
    put(&mut set, "LARP_DISPLAY_MODE", Some(if cfg.windowed { "windowed" } else { "borderless" }.into()));
    if cfg.mouse > 0.0 && (cfg.mouse - 1.0).abs() > f32::EPSILON {
        put(&mut set, "LARP_MOUSE_SENS", Some(format!("{}", cfg.mouse)));
    }
    if portuguese() {
        put(&mut set, "LARP_LANGUAGE", Some("pt-BR".into()));
    }
    // The performance panel (F9) from the start, at the size picked (larp's names: `mini` for the
    // small one). Off leaves larp's default (hidden until F9).
    if cfg.overlay != "off" {
        put(&mut set, "LARP_PERF_OVERLAY", Some(if cfg.overlay == "small" { "mini".into() } else { cfg.overlay.clone() }));
    }
    // Ray tracing off (our switch in larp-gpu's rt.rs); on is larp's own.
    if cfg.ray_tracing == "off" {
        put(&mut set, "LARP_RT", Some("off".into()));
    }
    // An 8 GB card: one texture level down (larp's texture detail, its F10 option).
    if cfg.small_card {
        put(&mut set, "LARP_TEXTURE_DETAIL", Some("1 level down".into()));
    }
    // Inherited engine variables never reach the engine (`work::engine`),
    // so an engine switch under measurement goes in [`test_env_file`].
    for (key, value) in test_environment() {
        put(&mut set, &key, Some(value));
    }
    set
}
/// The render scale larp's `LARP_UPSCALER_SCALE` takes for one of the launcher's modes: the
/// values of `larp-game`'s "upscaler_mode" choices (quality 2/3, written so it matches that one).
fn upscaler_scale(mode: &str) -> Option<&'static str> {
    match mode {
        "native" => Some("1"),
        "quality" => Some("0.6666666666666666"),
        "balanced" => Some("0.58"),
        "performance" => Some("0.5"),
        "ultraperformance" | "ultra performance" => Some("0.3333333333333333"),
        _ => None,
    }
}

/// `%LOCALAPPDATA%\opti-vicity\test-env.txt`: engine switches being measured,
/// one `LARP_NAME=value` a line (`#` starts a note), put in after the
/// launcher's own. Deleting the file ends the test.
pub fn test_env_file() -> PathBuf {
    local_dir().join("test-env.txt")
}

fn test_environment() -> Vec<(String, String)> {
    read_settings(&std::fs::read_to_string(test_env_file()).unwrap_or_default())
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .collect()
}
/// `NAME=value` lines of engine switches (`LARP_` names only), `#` starting a note. Values may be empty.
fn read_settings(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .filter_map(|(k, v)| {
            let rest = k.strip_prefix("LARP_")?;
            (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
                .then(|| (format!("LARP_{rest}"), v))
        })
        .collect()
}

/// The folders a release or a build keeps beside the launcher: the launcher's
/// own, the engine's and a few above (a build in `target\release`).
fn near() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        dirs.extend(dir.ancestors().take(4).map(Path::to_path_buf));
        dirs.push(dir.join("bin"));
    }
    dirs
}

/// AMD's FidelityFX for PC (MIT): its upscaler (FSR 3.1, and FSR 4 on RX 9000) and frame
/// generation. In `fidelityfx\` (fetched by the launcher's button, `work::get_amd`) or `fsr\`
/// (larp's package layout, `bin\fsr`), beside the launcher or a few folders up.
pub fn fidelityfx_dir() -> Option<PathBuf> {
    near()
        .into_iter()
        .flat_map(|d| [d.join("fidelityfx"), d.join("fsr")])
        .find(|d| d.join("amd_fidelityfx_upscaler_dx12.dll").is_file() && d.join("amd_fidelityfx_loader_dx12.dll").is_file())
}

/// NVIDIA's DLSS model files (`nvngx_dlss.dll`, and `nvngx_dlssg.dll` for its frame
/// generation; NVIDIA's licence, never shipped). larp loads DLSS's core from the driver and
/// only needs this folder (`LARP_DLSS_PATH`): `dlss\`, larp's package layout (`bin\dlss`), where
/// the launcher's button puts NVIDIA's DLSS 310.9.16 (`work::get_nvidia`). (The Streamline SDK
/// folder earlier buttons filled, `nvidia-sdk\`, is no longer read: its DLSS version was not checked.)
pub fn dlss_dir() -> Option<PathBuf> {
    near().into_iter().map(|d| d.join("dlss")).find(|d| d.join("nvngx_dlss.dll").is_file())
}


/// Whether the setting `key` may be set to `value`: AMD FSR (as the upscaler
/// or its frame generation) only once its files are fetched, DLSS likewise.
pub fn can_pick(key: &str, value: &str) -> bool {
    pickable(key, value, fidelityfx_dir().is_some(), dlss_dir().is_some())
}

fn pickable(key: &str, value: &str, fsr: bool, dlss: bool) -> bool {
    match (key, value) {
        ("upscaler", "fsr") | ("framegen", "amd") => fsr,
        ("upscaler", "dlss") => dlss,
        ("framegen", "2" | "3" | "4" | "5" | "6") => dlss,
        _ => true,
    }
}

/// What runs from the launcher's choices, once what is missing is left out:
/// the upscaler ("game", "fsr" or "dlss") and frame generation ("0", "amd", "2".."6").
/// AMD's frame generation is fed by AMD's upscaler; DLSS's goes with DLSS or the game's.
pub fn resolved(cfg: &Config) -> (&'static str, String) {
    let fsr = fidelityfx_dir().is_some();
    let nvidia = dlss_dir().is_some();
    let dlss_fg = matches!(cfg.framegen.as_str(), "2" | "3" | "4" | "5" | "6");
    let mut upscaler = match cfg.upscaler.as_str() {
        "fsr" => "fsr",
        "dlss" => "dlss",
        _ => "game",
    };
    if cfg.framegen == "amd" {
        upscaler = "fsr";
    } else if dlss_fg && upscaler == "fsr" {
        upscaler = "dlss";
    }
    if upscaler == "dlss" && !nvidia {
        upscaler = if fsr { "fsr" } else { "game" };
    }
    if upscaler == "fsr" && !fsr {
        upscaler = "game";
    }
    let framegen = match cfg.framegen.as_str() {
        "amd" if upscaler == "fsr" => "amd".to_owned(),
        x if dlss_fg && nvidia && upscaler != "fsr" => x.to_owned(),
        _ => "0".to_owned(),
    };
    (upscaler, framegen)
}

/// The first hardware graphics adapter, the one the engine runs on: whether
/// it is AMD's, and its own memory in bytes (0 unknown).
fn first_card() -> (bool, u64) {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
    // SAFETY: DXGI's adapter list, read only.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return (false, 0);
        };
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(desc) = adapter.GetDesc1() else { continue };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            return (desc.VendorId == 0x1002, desc.DedicatedVideoMemory as u64);
        }
    }
    (false, 0)
}

#[cfg(test)]
mod tests {
    use super::{pickable, read_settings, upscaler_scale};

    /// larp takes `LARP_UPSCALER_SCALE` as a number from 0.33 to 1 (a name is ignored).
    #[test]
    fn every_upscaler_mode_is_a_number_larp_takes() {
        let want = [("native", 1.0), ("quality", 2.0 / 3.0), ("balanced", 0.58), ("performance", 0.5), ("ultraperformance", 1.0 / 3.0)];
        for (mode, value) in want {
            let v: f64 = upscaler_scale(mode).unwrap().parse().unwrap();
            assert!((0.33..=1.0).contains(&v) && (v - value).abs() < 1e-4, "{mode}: {v}");
        }
        assert_eq!(upscaler_scale("game"), None);
    }

    #[test]
    fn only_what_is_fetched_can_be_picked() {
        // Nothing fetched: the game's upscaler, no frame generation.
        assert!(pickable("upscaler", "game", false, false));
        assert!(!pickable("upscaler", "fsr", false, false));
        assert!(!pickable("upscaler", "dlss", false, false));
        assert!(!pickable("framegen", "amd", false, false));
        assert!(!pickable("framegen", "2", false, false));
        assert!(pickable("framegen", "0", false, false));
        // AMD's only.
        assert!(pickable("upscaler", "fsr", true, false) && pickable("framegen", "amd", true, false));
        assert!(!pickable("upscaler", "dlss", true, false) && !pickable("framegen", "4", true, false));
        // NVIDIA's only.
        assert!(pickable("upscaler", "dlss", false, true));
        assert!(pickable("framegen", "6", false, true));
        assert!(!pickable("upscaler", "fsr", false, true));
        // Other settings are never held back.
        assert!(pickable("render_scale", "performance", false, false));
    }

    #[test]
    fn the_new_options_take_only_their_values() {
        let mut cfg = super::Config::default();
        assert!(cfg.choose("ray_tracing", "Hardware"));
        assert_eq!(cfg.ray_tracing, "hardware");
        assert!(!cfg.choose("ray_tracing", "path"));
        assert_eq!(cfg.ray_tracing, "hardware");
        assert!(!cfg.choose("frame_rate", "45"));
        assert!(cfg.choose("frame_rate", "30"));
        assert_eq!(cfg.frame_rate, "30");
        assert!(!cfg.choose("prompts", "nintendo"));
        assert!(cfg.choose("prompts", "PlayStation"));
        assert_eq!(cfg.prompts, "playstation");
        assert!(cfg.choose("reflex", "0"));
        assert!(!cfg.reflex);
        assert!(!cfg.choose("series_x", "1"));
    }

    #[test]
    fn settings_lines_take_only_engine_switches() {
        let text = "# heap\nLARP_PRELOAD_THREADS = 8\n\nPATH=x\nLARP_=1\nlarp_low=1\nOLD_ENGINE_X=1 # old\nLARP_UPSCALER=\nno equals\n";
        assert_eq!(
            read_settings(text),
            [
                ("LARP_PRELOAD_THREADS".to_owned(), "8".to_owned()),
                ("LARP_UPSCALER".to_owned(), String::new()),
            ]
        );
    }
}
