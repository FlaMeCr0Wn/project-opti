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
    /// Who upscales: "game" (the console FSR, 1280x720 in only), "fsr" (AMD FSR 3.1 for PC) or
    /// "dlss" (NVIDIA DLSS, RTX cards, with NVIDIA's files the launcher fetches).
    pub upscaler: String,
    /// The scene's size against the picture's: quality, balanced, performance,
    /// ultraperformance (native stops the title).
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
    /// The game's ray tracing: "off" (rays missing, as jaxe plays), "software" (on the shader
    /// cores) or "hardware" (the card's ray-tracing cores, a trial). Frame generation is left
    /// off with it (the two together do not work yet).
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
            ray_tracing: "off".into(),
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
            "ray_tracing" if matches!(value.as_str(), "off" | "software" | "hardware") => self.ray_tracing = value,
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

/// Translated shaders, the book of pipelines and the pipeline library of
/// jaxe's engine: `cache-jaxe`, beside the previous engine's `cache` (another
/// translator, so nothing of it is reused). Begun with the book of jaxe's own
/// cache where there is one (`%LOCALAPPDATA%\jaxe\cache-nvidia-2`, from playing
/// with its script): only the lists of what the game created and drew, never
/// what was compiled, so the first Prepare already knows every pipeline.
pub fn cache_dir() -> PathBuf {
    let cache = local_dir().join("cache-jaxe");
    if !cache.exists() {
        let _ = std::fs::create_dir_all(cache.join("pipelines"));
        if let Some(jaxe) = std::env::var_os("LOCALAPPDATA")
            .map(|l| PathBuf::from(l).join(r"jaxe\cache-nvidia-2\pipelines"))
            .filter(|d| d.is_dir())
        {
            for name in ["known-pipelines.bin", "known-shaders.bin", "early-pipelines.txt"] {
                let _ = std::fs::copy(jaxe.join(name), cache.join("pipelines").join(name));
            }
        }
    }
    cache
}

/// The engine: this exe itself (it runs the engine when given an engine
/// command; `main::engine_command`). `JAXE_ENGINE` names another (a
/// `jaxe.exe` under test).
pub fn engine() -> Option<PathBuf> {
    if let Some(other) = std::env::var_os("JAXE_ENGINE").map(PathBuf::from)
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

/// Where the F1 menu saves what is changed in it (`JAXE_MENU_FILE`): applied
/// over the launcher's settings at each start (an empty value unsets one).
pub fn menu_file() -> PathBuf {
    local_dir().join("jaxe-settings.txt")
}

/// The pairs of programs jaxe's play script names in `JAXE_PAIRED_FOR`.
const PAIRED_FOR: &[&str] = &[
    "ae0deeafe219c15c", "407eca669212d400", "18d957e62926ed3e", "5e3dd99e0f067aee", "57f1b81de55c2842",
    "02384a60fda6f2d0", "339d476c267c03c7", "39998898c90889b2", "c042a10ed3428758", "c85cb6bc1cd8e2ad",
    "c80d02ddc38ef279", "be6ce5d849d51127", "922e1d0ee1e19a85", "1f1fbd86759b3da2", "0ffd3b911e35e7d0",
    "71883e40620a567a", "3c9d23fa83d63d43", "4031c6c05fa7ec48", "bc76c37f9fa3672b", "0a5ecfee6b79e13b",
    "d3e5b737ea7cc150", "55d2bce91ec9abcc", "f8f712930c606707", "40bc5fd052acfdf4", "294e7cdd91ebd1f1",
    "b7953a05b189dfc1", "a53a7977fe762268", "be14e72d86362031", "0a5d4f9047b3dce4", "8dd8d739047fe557",
    "12b0005a30bc18a9", "2620618869072a85", "eb9a057a81d18c42", "89ed0b981f99573c", "b2711644ca5566cc",
    "0903802745985664", "ce2378e5e8711aad", "136986812880cead", "3c196d81eca7ff15", "acf14a70f37fb012",
    "f79824724d8e2daf", "f0aa2b1e79275592", "c4183d3cbee28e8e", "2e92491c2ae5472b",
];

/// The settings jaxe's `scripts\play-nvidia.ps1` starts the game with (its
/// `-DryRun` of 2026-12-02, Series S, no DLSS, ray tracing off; the shader wait
/// and the game's rate from its launcher of 2026-12-03), as they are:
/// that speed is the base each port of ours is measured against. Why each one
/// is set is told in that script.
const PLAY: &[(&str, &str)] = &[
    ("JAXE_ACTIVATE_RAYS", "1"),
    ("JAXE_AHEAD_SPLIT", "1"),
    ("JAXE_ALIAS_DIRECT", "1"),
    ("JAXE_AMBIENT", "0.8"),
    ("JAXE_AMBIENT_AIR", "1.5"),
    ("JAXE_AMBIENT_ALPHA", "4"),
    ("JAXE_AMBIENT_MOST", "2"),
    ("JAXE_AMBIENT_NEAR", "1"),
    ("JAXE_BVH_MISS", "1"),
    ("JAXE_CARD_AWAKE", "0"),
    ("JAXE_CARD_BUFFERS_MB", "1536"),
    ("JAXE_CARD_BUFFERS_MIN_KB", "64"),
    ("JAXE_CARD_BUFFERS_MIN_MB", "1"),
    ("JAXE_CARD_REHASH_RUNS", "1"),
    ("JAXE_CARD_STEPS", "2"),
    ("JAXE_COPY_SCOPED", "1"),
    ("JAXE_D3D12_DRED", "faults"),
    ("JAXE_DEFAULT_WATCH", "0"),
    ("JAXE_DYNAMIC_SLOTS", "524288"),
    ("JAXE_DYNAMIC_WAIT", "0"),
    ("JAXE_EARLY_DEPTH", "1"),
    ("JAXE_FETCH_CHECK", "1"),
    ("JAXE_FILL_TITLE", "1"),
    ("JAXE_FULLSCREEN", "1"),
    ("JAXE_INDEX_HEAP_SPANS", "1"),
    ("JAXE_INDIRECT_BATCH", "4"),
    ("JAXE_INDIRECT_WINDOW", "1"),
    ("JAXE_JOIN_COPIES", "1"),
    ("JAXE_JOIN_PARTS", "8"),
    ("JAXE_MAP_THREADS", "1"),
    ("JAXE_MEMORY_MAP", "0"),
    ("JAXE_MENU", "0"),
    ("JAXE_NAN_SCRUB", "1"),
    ("JAXE_PIPELINE_BOOK", "1"),
    // jaxe's release of 2026-12-03: 1000 (was 10000). Some compute pipelines take 8-13 s to compile
    // on NVIDIA, and the world froze that long; at 1 s the freeze is about a second and the draw
    // shows once its shader is done.
    ("JAXE_PIPELINE_WAIT_MS", "1000"),
    ("JAXE_PLACED_TITLE", "1"),
    ("JAXE_PORT_DESCRIPTORS", "1"),
    ("JAXE_PORT_GUARD", "1"),
    ("JAXE_PORT_JOURNAL", "1"),
    ("JAXE_PROMPTS", "xbox"),
    ("JAXE_QUICK_FIND_WINDOWS", "1"),
    ("JAXE_REFLECT_MOST", "0.5"),
    ("JAXE_RELAY", "2"),
    ("JAXE_RELAY_COPY", "1"),
    ("JAXE_RT_RESOLVE", "1"),
    ("JAXE_SECTION_MB", "16"),
    ("JAXE_SHOW_AFTER", "1"),
    // The title's motion blur (its first pass): below the console's 30 fps its smears grow.
    ("JAXE_SKIP_PIPELINES", "51e19585b4753814,aaabcd7a8ec90db8,9f3ecb8d133084bf,2a00e6082220d9a5"),
    ("JAXE_STATIC_SAMPLERS_LINEAR", "PS_Composite"),
    ("JAXE_STORE_BESIDE", "1"),
    ("JAXE_SUBMIT_SENDER", "1"),
    ("JAXE_TEXTURE_HASH_BACKOFF", "1"),
    ("JAXE_TEXTURE_NO_WAIT", "0"),
    ("JAXE_THIN", "1"),
    ("JAXE_THIN_THREADS", "6"),
    ("JAXE_TITLE_PRIORITIES", "0"),
    ("JAXE_UPLOAD_AHEAD", "1"),
    ("JAXE_VIPATCH_NO_60", "1"),
    // The game at its own 30 frames a second, as it was made for the consoles (VIPATCH_NO_60 above, no
    // JAXE_TITLE_FPS), and the frame cap at 30 (the F1 menu changes the cap; its saved value goes over this one).
    ("JAXE_FPS_CAP", "30"),
    ("JAXE_WC_NO_BACK", "1"),
    ("JAXE_WIDE_BACK", "1"),
];

/// The environment the engine runs with: jaxe's play set ([`PLAY`]), what
/// its script works out for this PC, the launcher's choices, the F1 menu's
/// saved ones over them, and a test's (`test-env.txt`) last.
pub fn environment(cfg: &Config, game: &Path, cache: &Path) -> Vec<(String, String)> {
    let mut set: Vec<(String, String)> = vec![
        ("JAXE_GAME_DIR".into(), game.display().to_string()),
        ("JAXE_CACHE_DIR".into(), cache.display().to_string()),
        // The launcher's own data folder: the saves it always played with.
        ("JAXE_DATA_DIR".into(), crate::saves::data_dir().display().to_string()),
    ];
    set.extend(PLAY.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())));
    set.push(("JAXE_PAIRED_FOR".into(), PAIRED_FOR.join(",")));
    let put = |set: &mut Vec<(String, String)>, key: &str, value: Option<String>| {
        set.retain(|(k, _)| k != key);
        if let Some(value) = value {
            set.push((key.to_owned(), value));
        }
    };
    let (amd, vram) = first_card();
    // Under 6 GB of video memory the engine sizes the buffer copies to its budget and puts no
    // title memory windows on the card (the script's rule, GTX 1050 Ti, 2026-11-28).
    let small = vram > 0 && vram < 6 << 30;
    if small {
        put(&mut set, "JAXE_CARD_BUFFERS_MB", None);
    } else if crate::ram::sample().total < 48 << 30 {
        put(&mut set, "JAXE_WINDOWS_BAR_MB", Some("3072".into()));
    }
    // AMD cards: the screen probes' ray activation left out (three testers on Radeon RX
    // 9060/9070 had the ground pitch black in shadow with it, 2026-12-01).
    if amd {
        put(&mut set, "JAXE_ACTIVATE_RAYS", Some("0".into()));
    }
    // The picture: Series S through DLSS where it was picked and can run (a build with it,
    // [`DLSS_BUILT`], and NVIDIA's `nvngx_dlss.dll` fetched), else stretched to the window;
    // Series X through the title's own upscaler (DLSS there leaves the world unlit, jaxe's
    // script says). Series S takes no other render scale (all but 2/3, 0.7 and 1 crash on
    // loading): DLSS quality is the title's own 720p. Series X does take one.
    let dlss = !cfg.series_x && resolved(cfg).0 == "dlss";
    if dlss {
        put(&mut set, "JAXE_UPSCALE", Some("dlss".into()));
        put(&mut set, "JAXE_DLSS_DIR", streamline_dir().map(|d| d.display().to_string()));
    }
    // The Series S picture (jaxe's launcher of 2026-12-03): the game's 720p, 756p, or the
    // whole 1080p (DLAA with DLSS, its quality 5).
    if !cfg.series_x {
        match cfg.picture.as_str() {
            "0.7" => put(&mut set, "JAXE_RENDER_SCALE", Some("0.7".into())),
            "native" => {
                put(&mut set, "JAXE_RENDER_SCALE", Some("1".into()));
                if dlss {
                    put(&mut set, "JAXE_DLSS_QUALITY", Some("5".into()));
                }
            }
            _ => {}
        }
    }
    if cfg.series_x {
        let scale = match cfg.render_scale.as_str() {
            "balanced" => Some("0.6"),
            "performance" => Some("0.5"),
            "ultraperformance" => Some("0.3333"),
            _ => None,
        };
        if let Some(scale) = scale {
            put(&mut set, "JAXE_RENDER_SCALE", Some(scale.into()));
            put(&mut set, "JAXE_OWN_UPSCALER", Some("1".into()));
        }
    } else if !dlss {
        put(&mut set, "JAXE_UPSCALE", Some("stretch".into()));
    }
    set.extend(frame_generation(cfg));
    // jaxe's launcher of 2026-12-03, as its play script applies them.
    let lod = match cfg.world_detail.as_str() {
        "high" => "1.0",
        "balanced" => "0.75",
        _ => "0.5",
    };
    put(&mut set, "JAXE_LOD_SCALE", Some(lod.into()));
    match cfg.ray_tracing.as_str() {
        // The title's structures as DXR ones and its traversal loops as ray queries (a trial):
        // its rays light the picture, no stand-in beside them.
        "hardware" => {
            put(&mut set, "JAXE_HW_RT", Some("1".into()));
            put(&mut set, "JAXE_RT_RESOLVE", Some("1".into()));
            put(&mut set, "JAXE_ACTIVATE_RAYS", Some("1".into()));
        }
        // The title's own rays on the shader cores.
        "software" => {
            put(&mut set, "JAXE_BVH_BUILDER", Some("1".into()));
            put(&mut set, "JAXE_RT_RESOLVE", None);
            put(&mut set, "JAXE_ACTIVATE_RAYS", None);
        }
        _ => {}
    }
    if cfg.ray_tracing != "off" {
        put(&mut set, "JAXE_BVH_MISS", None);
        put(&mut set, "JAXE_AMBIENT", Some("0".into()));
        put(&mut set, "JAXE_AMBIENT_MOST", None);
        // DLSS's and AMD's frame generation do not work with real ray tracing yet (0.1 fps).
        for key in ["JAXE_FRAME_GEN", "JAXE_FSR_FRAMEGEN", "JAXE_FG_LIMIT_FPS"] {
            put(&mut set, key, None);
        }
    }
    if cfg.motion_blur {
        // (The play set skips only the motion blur's first pass.)
        put(&mut set, "JAXE_SKIP_PIPELINES", None);
    }
    if !cfg.reflex {
        put(&mut set, "JAXE_FG_REFLEX", Some("0".into()));
    }
    if cfg.windowed {
        put(&mut set, "JAXE_FULLSCREEN", None);
    }
    // Our overlay (F10) in the engine, in place of jaxe's panel.
    if !cfg.overlay {
        put(&mut set, "JAXE_OVERLAY", Some("0".into()));
    }
    if cfg.overlay_style != "panel" {
        put(&mut set, "JAXE_OVERLAY_STYLE", Some(cfg.overlay_style.clone()));
    }
    if cfg.mouse <= 0.0 {
        put(&mut set, "JAXE_MOUSE_LOOK", Some("0".into()));
    } else if (cfg.mouse - 1.0).abs() > f32::EPSILON {
        put(&mut set, "JAXE_MOUSE_SENSITIVITY", Some(format!("{}", cfg.mouse)));
    }
    if cfg.diagnostic {
        put(&mut set, "JAXE_LOG", Some("info".into()));
        put(&mut set, "JAXE_MEMORY_MAP", Some("1".into()));
    }
    // The F1 menu: where it saves, what it shows as the console and Smooth Motion (not
    // set by the launcher), and "save and restart" ends the game with code 82 for the
    // launcher to start it again.
    put(&mut set, "JAXE_MENU_FILE", Some(menu_file().display().to_string()));
    put(&mut set, "JAXE_MENU_RESTART", Some("1".into()));
    put(&mut set, "JAXE_MENU_CONSOLE", Some(if cfg.series_x { "series-x" } else { "series-s" }.into()));
    put(&mut set, "JAXE_MENU_SMOOTH_MOTION", Some("0".into()));
    for (key, value) in read_settings(&std::fs::read_to_string(menu_file()).unwrap_or_default()) {
        put(&mut set, &key, (!value.is_empty()).then_some(value));
    }
    // Inherited JAXE_* (and VICTORY_*) variables never reach the engine (`work::engine`),
    // so an engine switch under measurement goes in [`test_env_file`].
    for (key, value) in test_environment() {
        put(&mut set, &key, Some(value));
    }
    set
}

/// `%LOCALAPPDATA%\opti-vicity\test-env.txt`: engine switches being measured,
/// one `JAXE_NAME=value` a line (`#` starts a note), put in after the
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
/// `NAME=value` lines of engine switches (`JAXE_` names only: the previous engine's
/// `VICTORY_` tests in an old `test-env.txt` are not this engine's, even where a name
/// is the same), `#` starting a note. Values may be empty.
/// name), `#` starting a note. Values may be empty.
fn read_settings(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .filter_map(|(k, v)| {
            let rest = k.strip_prefix("JAXE_")?;
            (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
                .then(|| (format!("JAXE_{rest}"), v))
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

/// AMD's FidelityFX for PC (MIT, in `fidelityfx\`, fetched by the launcher's
/// button, `work::get_amd`): its upscaler (FSR 3.1, and FSR 4 on RX 9000) and frame generation.
pub fn fidelityfx_dir() -> Option<PathBuf> {
    near()
        .into_iter()
        .map(|d| d.join("fidelityfx"))
        .find(|d| d.join("amd_fidelityfx_upscaler_dx12.dll").is_file() && d.join("amd_fidelityfx_loader_dx12.dll").is_file())
}

/// NVIDIA's Streamline with DLSS (`nvidia-sdk\Streamline\bin\x64`, fetched by
/// the launcher's button, `work::get_nvidia`: NVIDIA's licence, never shipped).
pub fn streamline_dir() -> Option<PathBuf> {
    near()
        .into_iter()
        .map(|d| d.join(r"nvidia-sdk\Streamline\bin\x64"))
        .find(|d| d.join("sl.interposer.dll").is_file() && d.join("nvngx_dlss.dll").is_file())
}

/// Whether this exe was built with DLSS upscaling (the `dlss` feature: NVIDIA's loader
/// library linked in; NVIDIA's DLLs are fetched by the launcher's button, never shipped).
pub const DLSS_BUILT: bool = cfg!(feature = "dlss");

/// Whether the setting `key` may be set to `value`: AMD FSR (as the upscaler
/// or its frame generation) only once its files are fetched, DLSS likewise.
pub fn can_pick(key: &str, value: &str) -> bool {
    pickable(key, value, fidelityfx_dir().is_some(), streamline_dir().is_some())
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
    let nvidia = streamline_dir().is_some();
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

/// The frame generation switches: AMD's FSR 3 (2x) with the FidelityFX files,
/// or DLSS's (2x to 6x, RTX 40 and later) with the Streamline files.
fn frame_generation(cfg: &Config) -> Vec<(String, String)> {
    let (_, framegen) = resolved(cfg);
    let mut set: Vec<(String, String)> = Vec::new();
    let mut put = |k: &str, v: String| set.push((k.to_owned(), v));
    match framegen.as_str() {
        "amd" => {
            if let Some(dir) = fidelityfx_dir()
                && dir.join("amd_fidelityfx_framegeneration_dx12.dll").is_file()
            {
                put("JAXE_FSR_FRAMEGEN", "1".into());
                put("JAXE_FIDELITYFX_DIR", dir.display().to_string());
                // Its own buffers take 1.5 to 2 GB of the card: textures are left a fifth less.
                put("JAXE_TEXTURE_ROOM_PERCENT", "80".into());
            }
        }
        "0" => {}
        x => {
            if let Some(dir) = streamline_dir() {
                put("JAXE_FRAME_GEN", x.to_owned());
                put("JAXE_STREAMLINE_DIR", dir.display().to_string());
                // No limit on the frames shown (the script's choice of 2026-12-02).
                put("JAXE_FG_LIMIT_FPS", "0".into());
            }
        }
    }
    set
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
    use super::{pickable, read_settings};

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
        let text = "# ReBAR\nJAXE_WC_BAR = 1\n\nPATH=x\nJAXE_=1\njaxe_low=1\nVICTORY_SEND_BAR=0 # off\nJAXE_UPSCALE=\nno equals\n";
        assert_eq!(
            read_settings(text),
            [
                ("JAXE_WC_BAR".to_owned(), "1".to_owned()),
                ("JAXE_UPSCALE".to_owned(), String::new()),
            ]
        );
    }
}
