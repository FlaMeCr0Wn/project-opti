//! What the launcher remembers, where things are, and the settings the game
//! runs with (jaxe's `scripts/play-nvidia.ps1` set since 2026-12-02: the engine
//! is jaxe's, and our changes go in one by one, measured).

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

/// The launcher's settings, kept in `%LOCALAPPDATA%\opti-vicity\launcher.ini`.
#[derive(Clone, Debug)]
pub struct Config {
    pub game: Option<PathBuf>,
    pub series_x: bool,
    pub overlay: bool,
    /// The overlay's look: "panel" (the box at the top-left), "bar" (one line
    /// across the top) or "detailed" (the box with what the frame costs): the
    /// previous engine's overlay, ported into jaxe's in place of its F3 panel
    /// (`JAXE_OVERLAY`, `JAXE_OVERLAY_STYLE`).
    pub overlay_style: String,
    /// An 8 GB card: the top texture level was dropped (the previous engine;
    /// jaxe has no such switch yet, it sizes by the card it finds).
    pub small_card: bool,
    /// Mouse look speed (`JAXE_MOUSE_SENSITIVITY`; 0 = mouse look off).
    pub mouse: f32,
    /// Diagnostic mode: the detailed log, every long frame, and a sample a
    /// second of memory and disk, with F8 marking the hitches felt
    /// (`logs\diag\<date_time>\`).
    pub diagnostic: bool,
    /// Who upscales: "game" (automatic: larp's default, DLSS on a card that has it, else FSR,
    /// where their files are, its F10 menu free), "fsr" (AMD FSR 3.1 for PC) or "dlss" (NVIDIA
    /// DLSS, RTX cards, with NVIDIA's files), fixed for the run.
    pub upscaler: String,
    /// The upscaler's mode with "fsr" or "dlss" (`LARP_UPSCALER_SCALE`): native, quality,
    /// balanced, performance, ultraperformance.
    pub render_scale: String,
    /// Frame generation: "0" (off), "amd" (AMD FSR 3, 2x) or "2" to "6" (DLSS, RTX 40 and later).
    pub framegen: String,
    /// (No switch on screen; on by default since the WIP after d793db2, where it
    /// took most of the hitches away) The title's GPU view kept unmapped until
    /// touched (the previous engine; not in jaxe's yet, PENDENTES 0.4).
    pub lazy_gpu_view: bool,
    /// Play without preparing the pipelines first (the ~83k the game was seen
    /// creating, and the black-screen first load): each is compiled in play
    /// the first time it is drawn with. The shaders are still translated.
    pub skip_prepare: bool,
    /// How far away the world keeps full detail (`JAXE_LOD_SCALE`): "performance" (0.5,
    /// jaxe's recommended), "balanced" (0.75) or "high" (1, the console's).
    pub world_detail: String,
    /// The picture on Series S: "720" (the game's own 720p, 2/3), "0.7" (756p) or "native"
    /// (1080p; with DLSS, DLAA). No other scale: the Series S profile crashes on loading.
    pub picture: String,
    /// The game's ray tracing with larp's engine: "hardware" (on, the card's ray-tracing cores,
    /// as larp plays; the default) or "off" (`LARP_RT=off`, our switch: the rays' part of the
    /// picture goes, for frames). "software" (jaxe's) is taken as on.
    pub ray_tracing: String,
    /// NVIDIA Reflex with DLSS frame generation (`JAXE_FG_REFLEX=0` when off).
    pub reflex: bool,
    /// The game's own motion blur (off: its first pass is skipped, as jaxe plays).
    pub motion_blur: bool,
    /// A window with a border instead of borderless over the whole screen (Alt+Enter switches).
    pub windowed: bool,
    /// How much of the CPU compiling everything takes (the Play dialog's second page): "low",
    /// "medium" (the default) or "high" (`work::prepare_jobs`).
    pub prepare_cpu: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            game: None,
            series_x: false,
            overlay: true,
            overlay_style: "panel".into(),
            small_card: false,
            mouse: 1.0,
            diagnostic: false,
            upscaler: "game".into(),
            render_scale: "quality".into(),
            framegen: "0".into(),
            lazy_gpu_view: true,
            skip_prepare: false,
            world_detail: "performance".into(),
            picture: "720".into(),
            ray_tracing: "hardware".into(),
            reflex: true,
            motion_blur: false,
            windowed: false,
            prepare_cpu: "medium".into(),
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
                "overlay" => cfg.overlay = on,
                "overlay_style" if !value.is_empty() => cfg.overlay_style = value.to_ascii_lowercase(),
                "small_card" => cfg.small_card = on,
                "mouse" => cfg.mouse = value.parse().unwrap_or(1.0),
                "diagnostic" => cfg.diagnostic = on,
                "upscaler" if !value.is_empty() => cfg.upscaler = value.to_ascii_lowercase(),
                "render_scale" if !value.is_empty() => cfg.render_scale = value.to_ascii_lowercase(),
                "framegen" if !value.is_empty() => cfg.framegen = value.to_ascii_lowercase(),
                "lazy_gpu_view" => cfg.lazy_gpu_view = on,
                "skip_prepare" => cfg.skip_prepare = on,
                "world_detail" | "picture" | "ray_tracing" | "reflex" | "motion_blur" | "windowed" | "prepare_cpu" => {
                    cfg.choose(key, value);
                }
                _ => {}
            }
        }
        cfg.take_menu_choices();
        cfg
    }

    /// The F1 menu saves into [`menu_file`]; what of it the launcher has a
    /// setting for (the console, the overlay, frame generation) becomes the
    /// launcher's setting and leaves the file, so the two never disagree.
    fn take_menu_choices(&mut self) {
        let path = menu_file();
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        let mut taken = false;
        let mut kept = String::new();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) else {
                kept.push_str(line);
                kept.push_str("\r\n");
                continue;
            };
            match key {
                "JAXE_MENU_CONSOLE" if !value.is_empty() => self.series_x = value == "series-x",
                "JAXE_OVERLAY" => self.overlay = value != "0",
                "JAXE_OVERLAY_STYLE" => self.overlay_style = if value.is_empty() { "panel".into() } else { value.to_ascii_lowercase() },
                // jaxe's own panel, which our overlay replaced: a line saved before goes.
                "JAXE_PANEL" => {}
                "JAXE_FRAME_GEN" if matches!(value, "2" | "3" | "4" | "5" | "6") => self.framegen = value.into(),
                "JAXE_FRAME_GEN" if self.framegen != "amd" => self.framegen = "0".into(),
                "JAXE_FSR_FRAMEGEN" if value == "1" => self.framegen = "amd".into(),
                "JAXE_FSR_FRAMEGEN" if self.framegen == "amd" => self.framegen = "0".into(),
                "JAXE_MENU_CONSOLE" | "JAXE_FRAME_GEN" | "JAXE_FSR_FRAMEGEN" => {}
                _ => {
                    kept.push_str(line);
                    kept.push_str("\r\n");
                    continue;
                }
            }
            taken = true;
        }
        if taken {
            self.save();
            let _ = std::fs::write(&path, kept);
        }
    }

    /// Sets one of the options from jaxe's launcher of 2026-12-03 (the settings card, the
    /// file); a value it does not know leaves the option as it is. Whether it was one.
    pub fn choose(&mut self, key: &str, value: &str) -> bool {
        let value = value.trim().to_ascii_lowercase();
        let on = value == "1";
        match key {
            "world_detail" if matches!(value.as_str(), "performance" | "balanced" | "high") => self.world_detail = value,
            "picture" if matches!(value.as_str(), "720" | "0.7" | "native") => self.picture = value,
            // larp has hardware ray tracing only: jaxe's "software" is on.
            "ray_tracing" if matches!(value.as_str(), "off" | "hardware") => self.ray_tracing = value,
            "ray_tracing" if value == "software" => self.ray_tracing = "hardware".into(),
            "reflex" => self.reflex = on,
            "motion_blur" => self.motion_blur = on,
            "windowed" => self.windowed = on,
            "prepare_cpu" if matches!(value.as_str(), "low" | "medium" | "high") => self.prepare_cpu = value,
            _ => return false,
        }
        true
    }

    pub fn save(&self) {
        let game = self
            .game
            .as_ref()
            .map(|g| g.display().to_string())
            .unwrap_or_default();
        let text = format!(
            "game={game}\nseries_x={}\noverlay={}\noverlay_style={}\nsmall_card={}\nmouse={}\ndiagnostic={}\nupscaler={}\nrender_scale={}\nframegen={}\nlazy_gpu_view={}\nskip_prepare={}\n",
            u8::from(self.series_x),
            u8::from(self.overlay),
            self.overlay_style,
            u8::from(self.small_card),
            self.mouse,
            u8::from(self.diagnostic),
            self.upscaler,
            self.render_scale,
            self.framegen,
            u8::from(self.lazy_gpu_view),
            u8::from(self.skip_prepare)
        ) + &format!(
            "world_detail={}\npicture={}\nray_tracing={}\nreflex={}\nmotion_blur={}\nwindowed={}\nprepare_cpu={}\n",
            self.world_detail,
            self.picture,
            self.ray_tracing,
            u8::from(self.reflex),
            u8::from(self.motion_blur),
            u8::from(self.windowed),
            self.prepare_cpu
        );
        let _ = std::fs::create_dir_all(local_dir());
        let _ = std::fs::write(config_file(), text);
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
/// blobs, of larp's engine: `cache-larp`, beside jaxe's `cache-jaxe` and the
/// previous engine's `cache` (other translators, so nothing of them is reused).
pub fn cache_dir() -> PathBuf {
    let cache = local_dir().join("cache-larp");
    let _ = std::fs::create_dir_all(&cache);
    cache
}

/// larp's replacement shaders (`shaders/replace`, compiled by the build into
/// `target\shader-replace`; a package keeps them in `shader-replace` beside the exe).
pub fn shader_replace_dir() -> Option<PathBuf> {
    near()
        .into_iter()
        .map(|d| d.join("shader-replace"))
        .find(|d| std::fs::read_dir(d).into_iter().flatten().flatten().any(|e| e.path().extension().is_some_and(|x| x == "dxil")))
}

/// The engine: this exe itself (it runs the engine when given an engine
/// command; `main::engine_command`). `LARP_ENGINE` names another (a
/// `larp.exe` under test).
pub fn engine() -> Option<PathBuf> {
    if let Some(other) = std::env::var_os("LARP_ENGINE").map(PathBuf::from)
        && other.is_file()
    {
        return Some(other);
    }
    std::env::current_exe().ok()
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

/// What the cache says about this engine build: shaders and pipelines made
/// ahead for it, marked by the engine file's size and date. (jaxe's `warm`
/// keeps what it made by the translation's fingerprint, `warm-done.txt`, so a
/// new build that translates the same makes nothing again: the Prepare it
/// brings is quick.)
pub fn engine_stamp(engine: &Path) -> String {
    let meta = std::fs::metadata(engine).ok();
    let len = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("{len}:{modified}:{PREPARED_FOR}")
}

/// Settings that change the translations (and so the pipelines): a new value
/// here has the next Play prepare again, as a new engine does.
const PREPARED_FOR: &str = "j1";

pub fn stamp_file(cache: &Path) -> PathBuf {
    cache.join("opti-prepared.txt")
}

/// The programs a driver ended the game making (one 16-digit hash a line).
/// (jaxe's engine has no switch to leave programs out yet: kept for when
/// that is ported.) Deleting the file forgets them.
pub fn left_out_file(cache: &Path) -> PathBuf {
    cache.join("leave-out.txt")
}

fn left_out(cache: &Path) -> Vec<String> {
    std::fs::read_to_string(left_out_file(cache))
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_ascii_lowercase())
        .filter(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect()
}

/// Adds `hashes` to [`left_out_file`]; the ones that were not there yet.
pub fn remember_left_out(cache: &Path, hashes: &[String]) -> Vec<String> {
    let mut all = left_out(cache);
    let new: Vec<String> = hashes.iter().filter(|h| !all.contains(h)).cloned().collect();
    if !new.is_empty() {
        all.extend(new.iter().cloned());
        let _ = std::fs::create_dir_all(cache);
        let _ = std::fs::write(left_out_file(cache), all.join("\n") + "\n");
    }
    new
}

/// What a Prepare was made for: the engine ([`engine_stamp`]) and the ray tracing picked,
/// whose shaders translate otherwise (a new choice has the next Play prepare again).
pub fn prepared_stamp(engine: &Path, cfg: &Config) -> String {
    match cfg.ray_tracing.as_str() {
        "off" => engine_stamp(engine),
        rt => format!("{}:rt-{rt}", engine_stamp(engine)),
    }
}

pub fn prepared(engine: &Path, cache: &Path, cfg: &Config) -> bool {
    std::fs::read_to_string(stamp_file(cache)).is_ok_and(|s| s.trim() == prepared_stamp(engine, cfg))
}

/// Where jaxe's F1 menu saved what was changed in it. larp's menu (F10) keeps its choices in
/// `settings.ini` beside the saves; this file is only read for the launcher's own choices
/// it took over from jaxe's (`Config::take_menu_choices`).
pub fn menu_file() -> PathBuf {
    local_dir().join("jaxe-settings.txt")
}

/// The settings larp's `bin\launch.ps1` starts the game with (the same in v1.1.2 and v1.1.8): its
/// frame rate from `options.ini` (60), DualSense triggers, the prompts picked by what is
/// plugged in, and the trainer page for mods. The rest is larp's own default, or its F10
/// menu's choice (kept in `settings.ini` beside the saves).
const PLAY: &[(&str, &str)] = &[
    ("LARP_FRAME_RATE", "60"),
    ("LARP_DS_TRIGGERS", "1"),
    ("LARP_PROMPTS", "auto"),
    ("LARP_TRAINER", "1"),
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
    // The launcher's overlay switch: larp's performance panel (F9) shown from the start.
    // Off leaves larp's default (hidden until F9).
    if cfg.overlay {
        put(&mut set, "LARP_PERF_OVERLAY", Some("1".into()));
    }
    // Ray tracing off (our switch in larp-gpu's rt.rs); on is larp's own.
    if cfg.ray_tracing == "off" {
        put(&mut set, "LARP_RT", Some("off".into()));
    }
    // An 8 GB card: one texture level down (larp's texture detail, its F10 option).
    if cfg.small_card {
        put(&mut set, "LARP_TEXTURE_DETAIL", Some("1 level down".into()));
    }
    // Inherited LARP_* (and JAXE_*, VICTORY_*) variables never reach the engine (`work::engine`),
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
/// `NAME=value` lines of engine switches (`LARP_` names only: the earlier engines'
/// `JAXE_` and `VICTORY_` tests in an old `test-env.txt` are not this engine's, even where
/// a name is the same), `#` starting a note. Values may be empty.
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

/// Whether this exe can upscale with DLSS: always with larp's engine, which loads DLSS's
/// core from NVIDIA's driver at run time (NVIDIA's model files are fetched by the launcher's
/// button, never shipped).
pub const DLSS_BUILT: bool = true;

/// Whether the setting `key` may be set to `value`: AMD FSR (as the upscaler
/// or its frame generation) only once its files are fetched, DLSS likewise.
pub fn can_pick(key: &str, value: &str) -> bool {
    pickable(key, value, fidelityfx_dir().is_some(), dlss_dir().is_some())
}

fn pickable(key: &str, value: &str, fsr: bool, dlss: bool) -> bool {
    match (key, value) {
        ("upscaler", "fsr") | ("framegen", "amd") => fsr,
        ("upscaler", "dlss") => dlss && DLSS_BUILT,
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
    if upscaler == "dlss" && !(nvidia && DLSS_BUILT) {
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
/// it is AMD's, and its own memory in bytes (0 unknown). (jaxe's play set used it;
/// kept for larp's per-card choices to come.)
#[allow(dead_code)]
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
        assert_eq!(pickable("upscaler", "dlss", false, true), super::DLSS_BUILT);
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
        assert!(!cfg.choose("picture", "0.6"));
        assert!(cfg.choose("picture", "0.7"));
        assert!(cfg.choose("reflex", "0"));
        assert!(!cfg.reflex);
        assert!(!cfg.choose("series_x", "1"));
    }

    #[test]
    fn settings_lines_take_only_engine_switches() {
        let text = "# heap\nLARP_PRELOAD_THREADS = 8\n\nPATH=x\nLARP_=1\nlarp_low=1\nJAXE_WC_BAR=1 # jaxe\nLARP_UPSCALER=\nno equals\n";
        assert_eq!(
            read_settings(text),
            [
                ("LARP_PRELOAD_THREADS".to_owned(), "8".to_owned()),
                ("LARP_UPSCALER".to_owned(), String::new()),
            ]
        );
    }
}
