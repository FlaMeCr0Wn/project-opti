//! The launcher's work off the window's thread: the game itself. (The engine makes every
//! pipeline in the game, holding it at its menu and loading screen, so nothing is prepared ahead.)
//! Everything it learns goes to the window as [`Event`]s.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::settings::{self, Config, t};

/// No console window for the engine (its children share the hidden one).
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub enum Event {
    /// The current step, shown above the bar.
    Phase(String),
    /// Progress in the current step; `total` 0 is "no total known".
    Progress {
        done: u64,
        total: u64,
    },
    /// The checks before the game ended (`run` false), or the game is starting.
    Prepared,
    Started,
    /// The game closed (its exit code), and the diagnostic session folder if one was kept.
    Exited(Option<i32>, Option<PathBuf>),
    Failed(String),
    /// Windows refused to load a file the engine makes from the game's exe:
    /// Smart App Control or another application-control policy (the log
    /// says so; shown after `Exited`).
    Blocked,
    /// The game closed with an error: why, as its log tells (shown after `Exited`).
    Crashed(crate::crash::Report),
    /// The NVIDIA files were fetched (or why not).
    NvidiaFetched(Result<(), String>),
    /// AMD's FidelityFX files were fetched (or why not).
    AmdFetched(Result<(), String>),
}

/// What one press of Play asks for.
pub struct Plan {
    pub engine: PathBuf,
    pub game: PathBuf,
    pub cfg: Config,
    pub cache: PathBuf,
    /// Start the game afterwards.
    pub run: bool,
}

/// Runs `plan` on a thread of its own; `post` delivers each event to the window. The engine makes
/// every pipeline in the game (it holds the menu and the loading screen for them), so nothing is
/// prepared ahead: the engine's files are fetched if missing, and the game started.
pub fn start(mut plan: Plan, post: impl Fn(Event) + Send + 'static) {
    STOPPED.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(settings::logs_dir());
        // The driver's cache folders the engine writes in this flow are written
        // down when it ends, for a clean test to delete (`crate::drivercache`).
        let _driver = crate::drivercache::Watch::new();
        // The engine's own files beside the launcher (a release carries only the exe).
        if plan.run
            && let Err(why) = ensure_engine_files(&post)
        {
            post(Event::Failed(why));
            return;
        }
        // On an AMD card the AMD engine, now that it is there.
        if let Some(engine) = settings::engine() {
            plan.engine = engine;
        }
        post(Event::Prepared);
        if plan.run {
            if STOPPED.load(Ordering::Relaxed) {
                post(Event::Failed(STOPPED_TEXT.into()));
                return;
            }
            run(&plan, &post);
        }
    });
}

/// The engine with the game's environment: inherited `LARP_*` variables are dropped, the
/// launcher's set put in (where saves go among them, `saves::data_dir`, which takes a data folder the person set).
fn engine(plan: &Plan) -> Command {
    let mut cmd = Command::new(&plan.engine);
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy();
        if name.starts_with("LARP_") {
            cmd.env_remove(&key);
        }
    }
    cmd.envs(settings::environment(&plan.cfg, &plan.game, &plan.cache));
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Stop was pressed before the game started: it does not start.
static STOPPED: AtomicBool = AtomicBool::new(false);
const STOPPED_TEXT: &str = "stopped";

/// Whether a failure is the person's own Stop.
pub fn is_stop(why: &str) -> bool {
    why == STOPPED_TEXT
}

/// Stop before the game starts (while the engine's files download).
pub fn stop() {
    STOPPED.store(true, Ordering::Relaxed);
}

fn run(plan: &Plan, post: &impl Fn(Event)) {
    // The saves of the shared data folder come here the first time.
    if let Err(why) = crate::saves::Saves::for_game(&plan.game).adopt() {
        post(Event::Failed(format!("{} {why}", settings::t("Não consegui copiar os saves:", "Could not copy the saves:"))));
        return;
    }
    // Diagnostic mode: everything of this session in a folder of its own.
    let session = if plan.cfg.diagnostic {
        match crate::diag::new_session() {
            Ok(dir) => {
                crate::diag::write_settings(
                    &dir,
                    &settings::environment(&plan.cfg, &plan.game, &plan.cache),
                );
                Some(dir)
            }
            Err(e) => {
                post(Event::Failed(format!("diag: {e}")));
                return;
            }
        }
    } else {
        None
    };
    let log_path = session.as_ref().map_or_else(
        || settings::logs_dir().join("game.log"),
        |d| d.join("game.log"),
    );
    let mut cmd = engine(plan);
    cmd.arg("run")
        .arg(plan.game.join(settings::TITLE_EXE))
        .arg("--execute");
    cmd.args([
        "--console",
        if plan.cfg.series_x {
            "series-x"
        } else {
            "series-s"
        },
    ]);
    match std::fs::File::create(&log_path) {
        Ok(log) => {
            cmd.stdout(log.try_clone().map(Stdio::from).unwrap_or(Stdio::null()));
            cmd.stderr(Stdio::from(log));
        }
        Err(_) => {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            post(Event::Failed(format!("{}: {e}", plan.engine.display())));
            return;
        }
    };
    post(Event::Started);
    let sampler = session.clone().map(|dir| {
        let pid = child.id();
        std::thread::spawn(move || crate::diag::sample(&dir, pid))
    });
    let code = child.wait().ok().and_then(|s| s.code());
    if let (Some(dir), Some(sampler)) = (&session, sampler)
        && let Ok(seen) = sampler.join()
    {
        crate::diag::summarize(dir, &seen);
    }
    post(Event::Exited(code, session));
    if code != Some(0) && code != Some(82) {
        let log = log_tail(&log_path);
        if blocked_by_app_control(&log) {
            post(Event::Blocked);
        } else {
            // NVIDIA's shader heap for the engine's exe (512 MiB when no profile sets it).
            let heap_mb = plan
                .engine
                .file_name()
                .and_then(|n| larp::nvprofile::query_heap_mb(&n.to_string_lossy()))
                .map(|mb| mb.unwrap_or(512));
            let report = crate::crash::explain_with_heap(&log, code, settings::portuguese(), heap_mb);
            post(Event::Crashed(report));
        }
    }
}

/// The last MiB of the game log (the error is near the run's end; the
/// memory warnings may be earlier).
fn log_tail(path: &std::path::Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return String::new();
    };
    let len = file.metadata().map_or(0, |m| m.len());
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(1024 * 1024)));
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Whether the log says Windows' application control refused a file:
/// ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION (4551), or one of Smart App
/// Control's reputation refusals (4556 to 4559). The loader turns the game's
/// exe into an unsigned DLL in the cache and loads it; with Smart App
/// Control on, Windows refuses it ("os error 4551").
fn blocked_by_app_control(log: &str) -> bool {
    [4551, 4556, 4557, 4558, 4559]
        .iter()
        .any(|code| log.contains(&format!("(os error {code})")))
}

/// Where a game log is, for the window's Logs button.
pub fn logs_folder() -> PathBuf {
    settings::logs_dir()
}

#[cfg(test)]
mod tests {
    #[test]
    fn application_control_refusals_are_seen() {
        let line = "Error: LoadLibraryExW(C:\\x\\larp-image-b99f876b74d4a77f.dll) failed: Uma política de \
                    Controle de Aplicativo bloqueou este arquivo. (os error 4551)";
        assert!(super::blocked_by_app_control(line));
        assert!(super::blocked_by_app_control("... (os error 4558)\n"));
        assert!(!super::blocked_by_app_control(
            "failed: Access is denied. (os error 5)"
        ));
        assert!(!super::blocked_by_app_control("(os error 45510)"));
    }

}

/// NVIDIA's DLSS SDK release whose files are fetched: the version larp's package carries in
/// `bin\dlss` (310.9.16), from NVIDIA's own GitHub (NVIDIA/DLSS).
const DLSS_TAG: &str = "v310.9.16";
/// What larp loads from `dlss\` (`LARP_DLSS_PATH`; DLSS's core comes from the driver): DLSS and
/// its frame generation model, each with its size and SHA-256 in that release (the same bytes as
/// larp's package's). Its `nvngx_dlssd.dll` (ray reconstruction) is not used by larp.
const NVIDIA_DLLS: [(&str, u64, &str); 2] = [
    ("nvngx_dlss.dll", 58_956_912, "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e"),
    ("nvngx_dlssg.dll", 7_506_544, "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7"),
];

/// Fetches NVIDIA's DLSS files from NVIDIA's own GitHub with Windows' `curl.exe`, checks each
/// one's size and SHA-256, and keeps them in `dlss\` beside the launcher (larp's layout, where
/// `settings::dlss_dir` looks), with NVIDIA's licence. They are NVIDIA's, under NVIDIA's
/// licence, so opti-vicity does not ship them. (Done here rather than by a script: a download
/// script in the package made Defender's machine-learning model call the zip a trojan.)
pub fn get_nvidia(post: impl Fn(Event) + Send + 'static) {
    std::thread::spawn(move || post(Event::NvidiaFetched(fetch_nvidia(&post))));
}

pub(crate) fn system_tool(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    root.join("System32").join(name)
}

pub(crate) fn quiet(cmd: &mut Command) -> Result<String, String> {
    let out = cmd
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// Fetches `url` into `part` with Windows' `curl.exe`, the bar showing
/// `before` plus what has come of `total` bytes (`(before, total)`, in MB on the bar).
pub(crate) fn download(url: &str, part: &Path, (before, total): (u64, u64), post: &impl Fn(Event)) -> Result<(), String> {
    let mut child = Command::new(system_tool("curl.exe"))
        .args(["--location", "--fail", "--silent", "--show-error", "--output"])
        .arg(part)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl.exe: {e}"))?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        let done = before + std::fs::metadata(part).map_or(0, |m| m.len());
        post(Event::Progress { done: done >> 20, total: total >> 20 });
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    if !status.success() {
        let mut why = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut e, &mut why);
        }
        let _ = std::fs::remove_file(part);
        return Err(format!("download: {}", why.trim()));
    }
    Ok(())
}

/// Fetches `url` into `part` with Windows' `curl.exe`, quietly (no bar).
pub fn fetch_file(url: &str, part: &Path) -> Result<(), String> {
    download(url, part, (0, 0), &|_| {})
}

/// AMD's FidelityFX SDK release whose signed DLLs are fetched: the ones
/// opti-vicity is tested with. Its upscaler holds FSR 3.1 and FSR 4 (FSR 4
/// only on Radeon RX 9000 cards; the others get FSR 3.1).
const FIDELITYFX_TAG: &str = "v2.4.0";
/// What the engine loads from `fidelityfx\`, with each file's size and SHA-256 in that release.
const AMD_DLLS: [(&str, u64, &str); 3] = [
    ("amd_fidelityfx_loader_dx12.dll", 39_184, "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb"),
    ("amd_fidelityfx_upscaler_dx12.dll", 57_664_272, "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace"),
    ("amd_fidelityfx_framegeneration_dx12.dll", 29_679_376, "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6"),
];

/// Fetches AMD's FidelityFX DLLs (its upscaler and frame generation, MIT) from
/// AMD's own GitHub, as [`get_nvidia`] does NVIDIA's: they no longer ship with
/// opti-vicity (about 87 MB). Kept in `fidelityfx\` beside the launcher, where
/// `settings::fidelityfx_dir` looks, with AMD's licence.
pub fn get_amd(post: impl Fn(Event) + Send + 'static) {
    std::thread::spawn(move || post(Event::AmdFetched(fetch_amd(&post))));
}

/// The SHA-256 of `path` as lowercase hex, by Windows' `certutil.exe`.
pub(crate) fn sha256(path: &Path) -> Result<String, String> {
    let out = quiet(Command::new(system_tool("certutil.exe")).arg("-hashfile").arg(path).arg("SHA256"))?;
    sha256_of_certutil(&out).ok_or_else(|| format!("certutil: {}", out.trim()))
}

/// The hash in `certutil -hashfile` output: its second line (older Windows put spaces in it).
fn sha256_of_certutil(out: &str) -> Option<String> {
    let hex: String = out.lines().nth(1)?.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

fn fetch_amd(post: &impl Fn(Event)) -> Result<(), String> {
    post(Event::Phase(t("Baixando o AMD FSR do GitHub da AMD", "Getting AMD FSR from AMD's GitHub").to_owned()));
    let raw = |file: &str| format!("https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/{FIDELITYFX_TAG}/{file}");
    fetch_checked(
        "fidelityfx",
        &AMD_DLLS,
        |name| raw(&format!("Kits/FidelityFX/signedbin/{name}")),
        ("license.md", raw("Kits/FidelityFX/docs/license.md")),
        post,
    )
}

fn fetch_nvidia(post: &impl Fn(Event)) -> Result<(), String> {
    post(Event::Phase(t("Baixando os arquivos do DLSS do GitHub da NVIDIA", "Getting the DLSS files from NVIDIA's GitHub").to_owned()));
    let raw = |file: &str| format!("https://raw.githubusercontent.com/NVIDIA/DLSS/{DLSS_TAG}/{file}");
    fetch_checked(
        "dlss",
        &NVIDIA_DLLS,
        |name| raw(&format!("lib/Windows_x86_64/rel/{name}")),
        ("LICENSE.txt", raw("LICENSE.txt")),
        post,
    )
}

/// Microsoft's Direct3D 12 runtime the engine asks Windows for (the Agility SDK, exported as
/// `D3D12SDKVersion` 620 and `D3D12SDKPath` `.\D3D12\`): `D3D12Core.dll` of Microsoft's NuGet
/// package, its size and SHA-256 (the copy tested, signed by Microsoft).
const D3D12_VERSION: &str = "1.620.2";
const D3D12_CORE: (u64, &str) = (4_874_024, "70a6d47d335b4a15180544c01a35b84474522a369dc582d85fe057313a3aeaa0");

/// The engine's files on a release of this repository, made by `scripts\build-launcher.ps1
/// -Package`, which writes each one's release tag, size and SHA-256 here:
/// - `engine-nvidia.zip`: the compiled replacement shaders of this exe's engine (NVIDIA and the
///   other cards that are not AMD), into `shader-replace\` beside the launcher;
/// - `engine-amd.zip`: larp's engine for AMD cards (its AMD branch, built as `opti-vicity-amd.exe`)
///   with its own shaders, into `amd\`.
const ENGINE_NVIDIA: &str = include_str!("../engine-nvidia.txt");
const ENGINE_AMD: &str = include_str!("../engine-amd.txt");
const RELEASES: &str = "https://github.com/FlaMeCr0Wn/project-opti/releases/download";
/// In a fetched folder, the release tag it came from: a launcher naming another one fetches it again.
const STAMP: &str = ".release";

fn stamped(dir: &Path, tag: &str) -> bool {
    std::fs::read_to_string(dir.join(STAMP)).is_ok_and(|s| s.trim() == tag)
}

/// The AMD engine's release, on an AMD card (none named: this exe's engine runs there too).
fn amd_release() -> Option<(&'static str, u64, &'static str)> {
    release_entry(ENGINE_AMD).filter(|_| settings::amd_card())
}

/// This exe's shaders: beside it, from the release it names; a build without them beside it
/// takes its own (`target\shader-replace`, a few folders up).
fn shaders_ready() -> bool {
    let Ok(base) = launcher_dir() else { return false };
    let beside = base.join("shader-replace");
    if settings::has_shaders(&beside) {
        return release_entry(ENGINE_NVIDIA).is_none_or(|(tag, _, _)| stamped(&beside, tag));
    }
    settings::shader_replace_dir().is_some()
}

/// What the engine needs beside the launcher and is not there yet.
pub fn engine_files_missing() -> Vec<&'static str> {
    let mut missing = Vec::new();
    if !settings::d3d12_ready() {
        missing.push("D3D12");
    }
    if let Some((tag, _, _)) = amd_release() {
        if !(settings::amd_dir().is_some_and(|d| stamped(&d, tag)) && settings::amd_engine().is_some()) {
            missing.push("engine-amd");
        }
    } else if !shaders_ready() {
        missing.push("shader-replace");
    }
    missing
}

/// Fetches what [`engine_files_missing`] names: Direct3D 12 from Microsoft's NuGet, then the
/// engine's files from this repository's release (each checked by size and SHA-256).
fn ensure_engine_files(post: &impl Fn(Event)) -> Result<(), String> {
    let missing = engine_files_missing();
    if missing.contains(&"D3D12") {
        fetch_d3d12(post)?;
    }
    if missing.contains(&"engine-amd") {
        fetch_engine_amd(post)?;
    }
    if missing.contains(&"shader-replace") {
        fetch_shader_replace(post)?;
    }
    Ok(())
}

fn launcher_dir() -> Result<PathBuf, String> {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
        .ok_or_else(|| "no launcher folder".to_owned())
}

fn fetch_d3d12(post: &impl Fn(Event)) -> Result<(), String> {
    post(Event::Phase(t("Baixando o Direct3D 12 da Microsoft", "Getting Direct3D 12 from Microsoft").to_owned()));
    post(Event::Progress { done: 0, total: 0 });
    let into = launcher_dir()?.join("D3D12");
    std::fs::create_dir_all(&into).map_err(|e| e.to_string())?;
    let url = format!(
        "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/{D3D12_VERSION}/microsoft.direct3d.d3d12.{D3D12_VERSION}.nupkg"
    );
    let package = into.join("package.part");
    let unpacked = into.join("unpacked");
    let result = (|| {
        download(&url, &package, (0, 0), post)?;
        let _ = std::fs::remove_dir_all(&unpacked);
        std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
        // A NuGet package is a zip: Windows' tar.exe reads it.
        quiet(
            Command::new(system_tool("tar.exe"))
                .arg("-xf")
                .arg(&package)
                .arg("-C")
                .arg(&unpacked)
                .args(["build/native/bin/x64/D3D12Core.dll", "LICENSE.txt"]),
        )
        .map_err(|e| format!("tar.exe: {e}"))?;
        let dll = unpacked.join(r"build\native\bin\x64\D3D12Core.dll");
        let (size, hash) = D3D12_CORE;
        if !(std::fs::metadata(&dll).is_ok_and(|m| m.len() == size) && sha256(&dll).is_ok_and(|h| h == hash)) {
            return Err(format!("D3D12Core.dll: {}", t("o arquivo baixado não é o esperado", "the file fetched is not the one expected")));
        }
        std::fs::rename(&dll, into.join("D3D12Core.dll")).map_err(|e| e.to_string())?;
        let _ = std::fs::rename(unpacked.join("LICENSE.txt"), into.join("microsoft-d3d12-license.txt"));
        Ok(())
    })();
    let _ = std::fs::remove_file(&package);
    let _ = std::fs::remove_dir_all(&unpacked);
    result
}

/// The `tag=`, `size=` and `sha256=` lines of `ENGINE_NVIDIA` or `ENGINE_AMD`.
fn release_entry(text: &str) -> Option<(&str, u64, &str)> {
    let field = |key: &str| text.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=').map(str::trim));
    let tag = field("tag").filter(|t| !t.is_empty())?;
    let size = field("size")?.parse().ok()?;
    let hash = field("sha256").filter(|h| h.len() == 64)?;
    Some((tag, size, hash))
}

fn fetch_shader_replace(post: &impl Fn(Event)) -> Result<(), String> {
    let text = t("Baixando os shaders do motor", "Getting the engine's shaders");
    fetch_zip(ENGINE_NVIDIA, "engine-nvidia.zip", "shader-replace", text, post, |_| Ok(()))
}

/// larp's engine for AMD cards, into `amd\`: its exe and shaders from the release, and
/// Direct3D 12 beside its exe too (the engine asks Windows for the `D3D12\` beside itself).
fn fetch_engine_amd(post: &impl Fn(Event)) -> Result<(), String> {
    let text = t("Baixando o motor para placas AMD", "Getting the engine for AMD cards");
    fetch_zip(ENGINE_AMD, "engine-amd.zip", "amd", text, post, |dir| {
        if !(dir.join(settings::AMD_ENGINE_EXE).is_file() && settings::has_shaders(&dir.join("shader-replace"))) {
            return Err(format!("engine-amd.zip: {}", t("faltam arquivos no pacote", "files missing in the package")));
        }
        let ours = launcher_dir()?.join("D3D12");
        let theirs = dir.join("D3D12");
        std::fs::create_dir_all(&theirs).map_err(|e| e.to_string())?;
        std::fs::copy(ours.join("D3D12Core.dll"), theirs.join("D3D12Core.dll")).map_err(|e| format!("D3D12Core.dll: {e}"))?;
        let _ = std::fs::copy(ours.join("microsoft-d3d12-license.txt"), theirs.join("microsoft-d3d12-license.txt"));
        Ok(())
    })
}

/// Fetches `asset` of the release `text` names (`tag=`, `size=`, `sha256=`), checks it, unpacks
/// it, lets `finish` complete the folder, stamps it with the tag and puts it in `folder` beside
/// the launcher (in place of an older one).
fn fetch_zip(
    text: &str,
    asset: &str,
    folder: &str,
    phase: &str,
    post: &impl Fn(Event),
    finish: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let (tag, size, hash) = release_entry(text).ok_or_else(|| {
        t("os arquivos do motor não estão publicados para esta versão", "the engine's files are not published for this version").to_owned()
    })?;
    post(Event::Phase(phase.to_owned()));
    let base = launcher_dir()?;
    let zip = base.join(format!("{asset}.part"));
    let unpacked = base.join(format!("{folder}.part"));
    let result = (|| {
        download(&format!("{RELEASES}/{tag}/{asset}"), &zip, (0, size), post)?;
        if !(std::fs::metadata(&zip).is_ok_and(|m| m.len() == size) && sha256(&zip).is_ok_and(|h| h == hash)) {
            return Err(format!("{asset}: {}", t("o arquivo baixado não é o esperado", "the file fetched is not the one expected")));
        }
        let _ = std::fs::remove_dir_all(&unpacked);
        std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
        quiet(Command::new(system_tool("tar.exe")).arg("-xf").arg(&zip).arg("-C").arg(&unpacked))
            .map_err(|e| format!("tar.exe: {e}"))?;
        finish(&unpacked)?;
        std::fs::write(unpacked.join(STAMP), tag).map_err(|e| e.to_string())?;
        let into = base.join(folder);
        let _ = std::fs::remove_dir_all(&into);
        std::fs::rename(&unpacked, &into).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_file(&zip);
    let _ = std::fs::remove_dir_all(&unpacked);
    result
}

/// Fetches `files` (name, size, SHA-256) into `folder` beside the launcher, each from
/// `url_of(name)`, keeping the ones already there with the right bytes; a file whose size or hash
/// is not the one expected is refused. Then the vendor's licence (`licence`: its name and URL),
/// if it is not there yet (the files are kept even if that fails).
fn fetch_checked(
    folder: &str,
    files: &[(&str, u64, &str)],
    url_of: impl Fn(&str) -> String,
    licence: (&str, String),
    post: &impl Fn(Event),
) -> Result<(), String> {
    let base = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
        .ok_or("no launcher folder")?;
    let into = base.join(folder);
    std::fs::create_dir_all(&into).map_err(|e| e.to_string())?;
    post(Event::Progress { done: 0, total: 0 });
    let total: u64 = files.iter().map(|&(_, size, _)| size).sum();
    let mut before = 0;
    for &(name, size, hash) in files {
        let file = into.join(name);
        let good = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.len() == size) && sha256(p).is_ok_and(|h| h == hash);
        if !good(&file) {
            let part = into.join(format!("{name}.part"));
            download(&url_of(name), &part, (before, total), post)?;
            if !good(&part) {
                let _ = std::fs::remove_file(&part);
                return Err(format!("{name}: {}", t("o arquivo baixado não é o esperado", "the file fetched is not the one expected")));
            }
            std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
        }
        before += size;
    }
    let (name, url) = licence;
    let licence = into.join(name);
    if !licence.is_file() {
        let _ = download(&url, &licence, (total, total), post);
    }
    Ok(())
}

#[cfg(test)]
mod nvidia_tests {
    use super::*;

    #[test]
    fn certutil_hash_is_read_with_or_without_spaces() {
        let hash = "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace";
        let new = format!("SHA256 hash of x.dll:
{hash}
CertUtil: -hashfile command completed successfully.
");
        assert_eq!(sha256_of_certutil(&new).as_deref(), Some(hash));
        let spaced: String = hash.as_bytes().chunks(2).map(|p| std::str::from_utf8(p).unwrap().to_ascii_uppercase()).collect::<Vec<_>>().join(" ");
        assert_eq!(sha256_of_certutil(&format!("SHA256 hash of file x.dll:
{spaced}
CertUtil: ok
")).as_deref(), Some(hash));
        assert_eq!(sha256_of_certutil("CertUtil: -hashfile command FAILED: 0x80070002
"), None);
    }

    #[test]
    fn the_shader_release_is_read_only_when_complete() {
        let hash = "70a6d47d335b4a15180544c01a35b84474522a369dc582d85fe057313a3aeaa0";
        let text = format!("# note\ntag=shaders-1\nsize=123\nsha256={hash}\n");
        assert_eq!(release_entry(&text), Some(("shaders-1", 123, hash)));
        assert_eq!(release_entry("tag=\nsize=\nsha256=\n"), None);
    }

    #[test]
    fn the_files_this_exe_names_are_empty_or_complete() {
        // A tag written but not read (a line out of place) would leave the launcher without its files.
        for text in [ENGINE_NVIDIA, ENGINE_AMD] {
            let tag = text.lines().find_map(|l| l.trim().strip_prefix("tag="));
            assert_eq!(tag.is_some_and(|t| !t.trim().is_empty()), release_entry(text).is_some(), "{text}");
            assert!(tag.is_some(), "{text}");
        }
    }
}
