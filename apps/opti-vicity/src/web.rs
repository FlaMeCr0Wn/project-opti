//! The launcher's window as a page (`ui/index.html`) in WebView2, the Edge
//! engine Windows 11 has: the same work as the plain window (`ui` in main.rs,
//! still used when WebView2 is missing) with a picture behind it.
//!
//! The page asks with short text messages ("play", "set|key|value", ...);
//! the launcher answers with JSON objects (`{"t":"state",...}`).

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, GetAvailableCoreWebView2BrowserVersionString,
    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW, ICoreWebView2, ICoreWebView2_3, ICoreWebView2Controller,
    ICoreWebView2Environment, ICoreWebView2File,
    ICoreWebView2WebMessageReceivedEventArgs, ICoreWebView2WebMessageReceivedEventArgs2,
};
use webview2_com::{
    CoTaskMemPWSTR, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, WebMessageReceivedEventHandler,
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SYSTEMTIME, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::CreateSolidBrush;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows_sys::Win32::UI::Shell::{
    BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetSystemMetrics, IDC_ARROW, LoadCursorW, LoadIconW, MINMAXINFO,
    MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_MINIMIZE,
    SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SendMessageW, SetForegroundWindow, ShowWindow,
    TranslateMessage, WM_APP, WM_DESTROY, WM_GETMINMAXINFO, WM_SIZE, WNDCLASSEXW,
    WS_OVERLAPPEDWINDOW, IsZoomed, NCCALCSIZE_PARAMS, SM_CXFRAME, SM_CXPADDEDBORDER, SM_CYFRAME,
    SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WM_CLOSE,
    WM_NCCALCSIZE, WM_NCLBUTTONDOWN, HTCAPTION, WS_MAXIMIZEBOX, WS_THICKFRAME,
};

use crate::saves::Saves;
use crate::settings::{self, Config, t};
use crate::update;
use crate::work::{self, Event, Plan};

const PAGE: &str = include_str!("../ui/index.html");
/// The window's style: one fixed size (no resizing frame, no maximize box).
const FIXED: u32 = WS_OVERLAPPEDWINDOW & !(WS_THICKFRAME | WS_MAXIMIZEBOX);
/// The official logo (the brand folder holds the icon too): if the icon cannot be read.
const LOGO: &str = include_str!("../../../docs/brand/opti-vicity-logo.svg");
/// The launcher's icon (the V/ mark, white on clear): the main picture for now.
const ICON: &[u8] = include_bytes!("../assets/icon.ico");

/// The largest PNG image in an `.ico` file (its 256 px one), if it has one.
fn icon_png(ico: &[u8]) -> Option<&[u8]> {
    let word = |at: usize| ico.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let long = |at: usize| ico.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if word(0)? != 0 || word(2)? != 1 {
        return None;
    }
    (0..usize::from(word(4)?))
        .filter_map(|i| {
            let entry = 6 + 16 * i;
            // A width of 0 is 256.
            let width = match *ico.get(entry)? { 0 => 256, w => usize::from(w) };
            let (size, at) = (long(entry + 8)?, long(entry + 12)?);
            let image = ico.get(at..at.checked_add(size)?)?;
            image.starts_with(b"\x89PNG\r\n\x1a\n").then_some((width, image))
        })
        .max_by_key(|&(width, _)| width)
        .map(|(_, image)| image)
}

/// A work event (boxed `Event`).
const WM_EVENT: u32 = WM_APP;
/// The driver's shader cache measured (boxed `Counted`).
const WM_COUNTED: u32 = WM_APP + 1;
/// A message from the page (boxed `String`), handled outside WebView2's callback.
const WM_PAGE: u32 = WM_APP + 2;
/// How an import ended (boxed `Imported`).
const WM_IMPORTED: u32 = WM_APP + 3;

type Imported = Result<Option<PathBuf>, String>;
/// Work done on another thread that ends on the window's thread (boxed `Job`).
const WM_JOB: u32 = WM_APP + 4;

type Job = Box<dyn FnOnce() + Send>;

const WIDTH: i32 = 1100;
const HEIGHT: i32 = 680;
const MIN_W: i32 = 860;
const MIN_H: i32 = 560;

#[derive(Clone, Copy, PartialEq)]
enum Busy {
    Idle,
    Preparing,
    Running,
}

struct State {
    cfg: Config,
    engine: Option<PathBuf>,
    busy: Busy,
    phase: String,
    run_after: bool,
    /// The driver's cache being measured.
    counting: bool,
    /// The NVIDIA driver's shader cache folder, and its size once measured.
    nvidia: bool,
    dxcache: Option<u64>,
    pc: Pc,
    /// A save being imported (Play waits).
    importing: bool,
    /// The cache being deleted (Play waits).
    clearing: bool,
    /// NVIDIA's shader heap for this exe, MiB (512: the driver's own); None without an NVIDIA
    /// driver or before it is read ([`nv_heap_info`]).
    nvheap: Option<u32>,
    /// A change of it waiting on the elevated `nv-profile` ([`set_nv_heap`]).
    nvheap_busy: bool,
    /// A newer launcher on this repository's releases ([`check_update`]).
    update: Option<update::Release>,
}

#[derive(Default, Clone)]
struct Pc {
    gpu: String,
    cpu: String,
    vram: u64,
    ram: u64,
    threads: usize,
}

struct Counted {
    dxcache: Option<u64>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static WINDOW: AtomicUsize = AtomicUsize::new(0);
static DPI: AtomicU32 = AtomicU32::new(96);

thread_local! {
    static VIEW: RefCell<Option<(ICoreWebView2Controller, ICoreWebView2)>> = const { RefCell::new(None) };
}

fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.as_mut().expect("state"))
}

fn window() -> HWND {
    WINDOW.load(Ordering::Relaxed) as HWND
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn s(v: i32) -> i32 {
    v * DPI.load(Ordering::Relaxed) as i32 / 96
}

/// Whether WebView2 is on this PC (Windows 11 has it; Windows 10 mostly).
fn available() -> bool {
    let mut version = PWSTR::null();
    // SAFETY: a plain query; the string is freed by its guard.
    let ok = unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) }.is_ok();
    let version = CoTaskMemPWSTR::from(version);
    ok && !version.to_string().is_empty()
}

/// Runs the page launcher; false when it cannot (no WebView2): the plain
/// window then.
pub fn main() -> bool {
    // SAFETY: COM for this (the window's) thread.
    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as _) };
    if !available() {
        return false;
    }
    // SAFETY: a plain query.
    DPI.store(unsafe { GetDpiForSystem() }.max(96), Ordering::Relaxed);
    let mut cfg = Config::load();
    let mut autoplay = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--play" => autoplay = true,
            "--game" => {
                if let Some(folder) = args.next().and_then(|g| settings::game_folder(Path::new(&g))) {
                    cfg.game = Some(folder);
                }
            }
            _ => {}
        }
    }
    let dxcache = dxcache_dir();
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(State {
        cfg,
        engine: settings::engine(),
        busy: Busy::Idle,
        phase: String::new(),
        run_after: false,
        counting: false,
        nvidia: dxcache.is_some(),
        dxcache: None,
        pc: pc(),
        importing: false,
        clearing: false,
        nvheap: None,
        nvheap_busy: false,
        update: None,
    });

    // SAFETY: plain Win32 set-up and our window procedure.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("OptiVicityPage");
        let icon = LoadIconW(instance, std::ptr::without_provenance(1));
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            // The page's own colour while it loads.
            hbrBackground: CreateSolidBrush(0x2e0b1a) as _,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: icon,
        };
        RegisterClassExW(&wc);
        // No title bar: the page is the whole window (WM_NCCALCSIZE), so the
        // window is the page's size, and it keeps that one size: no
        // resizing edge, no maximize (`FIXED`). (A caption style stays, for
        // Windows' shadow, rounded corners and minimize animation.)
        let (w, h) = (s(WIDTH), s(HEIGHT));
        let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2);
        let title = wide("opti vicity");
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            FIXED,
            x.max(0),
            y.max(0),
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return false;
    }
    WINDOW.store(hwnd as usize, Ordering::Relaxed);
    // SAFETY: our window: its frame measured again (WM_NCCALCSIZE below).
    unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER) };
    // SAFETY: our window; a dark title bar (20) with the page's colour (35).
    unsafe {
        let dark: i32 = 1;
        DwmSetWindowAttribute(hwnd, 20, (&raw const dark).cast(), 4);
        let caption: u32 = 0x2e0b1a;
        DwmSetWindowAttribute(hwnd, 35, (&raw const caption).cast(), 4);
        // Rounded corners (Windows 11, DWMWA_WINDOW_CORNER_PREFERENCE = round):
        // without a title bar Windows no longer rounds the window by itself.
        let round: u32 = 2;
        DwmSetWindowAttribute(hwnd, 33, (&raw const round).cast(), 4);
    }
    if let Err(why) = make_view(hwnd) {
        eprintln!("WebView2: {why:?}");
        // SAFETY: our window; the plain one takes over.
        unsafe { DestroyWindow(hwnd) };
        return false;
    }
    // SAFETY: our window.
    unsafe { ShowWindow(hwnd, SW_SHOW) };
    if autoplay {
        post_page("play".into());
    }
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // SAFETY: the message loop.
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}

fn make_view(hwnd: HWND) -> webview2_com::Result<()> {
    let data = settings::local_dir().join("webview");
    let _ = std::fs::create_dir_all(&data);
    let data = HSTRING::from(data.as_os_str());
    let (tx, rx) = std::sync::mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| {
            // SAFETY: the handler outlives the call; the data folder is ours.
            unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &data, None, &handler) }
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |result, environment| {
            result?;
            let _ = tx.send(environment);
            Ok(())
        }),
    )?;
    let environment: ICoreWebView2Environment = rx
        .recv()
        .ok()
        .flatten()
        .ok_or(webview2_com::Error::WindowsError(windows::core::Error::empty()))?;
    let (tx, rx) = std::sync::mpsc::channel();
    let parent = windows::Win32::Foundation::HWND(hwnd);
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| {
            // SAFETY: our window as the parent; the handler outlives the call.
            unsafe { environment.CreateCoreWebView2Controller(parent, &handler) }
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |result, controller| {
            result?;
            let _ = tx.send(controller);
            Ok(())
        }),
    )?;
    let controller: ICoreWebView2Controller = rx
        .recv()
        .ok()
        .flatten()
        .ok_or(webview2_com::Error::WindowsError(windows::core::Error::empty()))?;
    // SAFETY: the controller and view just made, on their thread.
    unsafe {
        let view = controller.CoreWebView2()?;
        let options = view.Settings()?;
        options.SetAreDefaultContextMenusEnabled(false)?;
        options.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
        options.SetIsStatusBarEnabled(false)?;
        options.SetIsZoomControlEnabled(false)?;
        let mut token = 0i64;
        view.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    let mut text = PWSTR::null();
                    if args.TryGetWebMessageAsString(&mut text).is_ok() {
                        let mut message = CoTaskMemPWSTR::from(text).to_string();
                        // A file dropped on the page comes as an object beside the text.
                        if message == "savedrop" {
                            let Some(path) = dropped_file(&args) else { return Ok(()) };
                            message = format!("savedrop|{path}");
                        }
                        post_page(message);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        // The background video is served from its folder, under a host name of
        // its own (it is too large for the page itself; `background_video`);
        // without one, from where `fetch_video` puts it.
        let dir = background_video().map_or_else(
            || {
                let dir = settings::local_dir();
                let _ = std::fs::create_dir_all(&dir);
                dir
            },
            |(dir, _)| dir,
        );
        if let Ok(view3) = view.cast::<ICoreWebView2_3>() {
            let _ = view3.SetVirtualHostNameToFolderMapping(
                &HSTRING::from(ASSET_HOST),
                &HSTRING::from(dir.as_os_str()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
            );
        }
        controller.SetIsVisible(true)?;
        VIEW.with(|v| *v.borrow_mut() = Some((controller, view.clone())));
        fit();
        // (NavigateToString takes a page of up to 2 MB: with a background video
        // the picture is not put in, and without one it goes in only if it
        // fits beside the title picture.)
        let (title, video) = (title(), video_tag());
        // Until the video is fetched (or if it cannot be) the picture shows.
        let picture = if background_video().is_none() { background() } else { String::new() };
        let picture = if PAGE.len() + title.len() + picture.len() < 950_000 { picture } else { String::new() };
        let page = PAGE.replace("{{BG}}", &picture).replace("{{TITLE}}", &title).replace("{{VIDEO}}", &video);
        view.NavigateToString(&HSTRING::from(page))?;
    }
    Ok(())
}

/// The background video (by chzin the creator) when the person has none of
/// their own: fetched once from the project's Google Drive into
/// %LOCALAPPDATA%\opti-vicity ([`fetch_video`]) and played from there, so it
/// does not ship beside the exe. Until then, or without a connection, the
/// page keeps its plain background.
const VIDEO_URL: &str = "https://drive.usercontent.google.com/download?id=1Vyg1fQgq7Xtfugc55kwbkazRLZQM-DNN&export=download&confirm=t";
const VIDEO_NAME: &str = "background-video.mp4";

/// Fetches the background video into %LOCALAPPDATA%\opti-vicity once, if
/// there is none, and then has the page play it. Once per launcher start;
/// a fetch that fails is tried again at the next start.
fn fetch_video() {
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if background_video().is_some() || ONCE.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let dir = settings::local_dir();
        let part = dir.join("background-video.mp4.part");
        if work::fetch_file(VIDEO_URL, &part).is_err() {
            return;
        }
        // An MP4 ("ftyp" at byte 4) of some size, not a page the host sent instead.
        let mp4 = std::fs::read(&part).ok().is_some_and(|b| b.len() > 1 << 20 && b.get(4..8) == Some(b"ftyp"));
        if !mp4 || std::fs::rename(&part, dir.join(VIDEO_NAME)).is_err() {
            let _ = std::fs::remove_file(&part);
            return;
        }
        post_page("videoready".to_owned());
    });
}

/// The picture in the middle of the page: the person's own title picture
/// (`title.png`/`.webp`/`.jpg` beside the launcher or in
/// %LOCALAPPDATA%\opti-vicity; no picture ships with opti-vicity), else the
/// launcher's icon (the V/ mark), and the opti vicity logo if it cannot be read.
fn title() -> String {
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    for dir in beside.into_iter().chain([settings::local_dir()]) {
        for (name, mime) in [("title.png", "image/png"), ("title.webp", "image/webp"), ("title.jpg", "image/jpeg")] {
            // (With the background, under NavigateToString's 2 MB.)
            if let Ok(bytes) = std::fs::read(dir.join(name))
                && bytes.len() < 400_000
            {
                return format!(r#"<img class="art" alt="" src="data:{mime};base64,{}">"#, base64(&bytes));
            }
        }
    }
    icon_png(ICON).map_or_else(
        || LOGO.to_owned(),
        |png| format!(r#"<img class="art icon" alt="opti vicity" src="data:image/png;base64,{}">"#, base64(png)),
    )
}

/// The host name the page reaches the background video under.
const ASSET_HOST: &str = "opti.assets";

/// The background video, playing in a loop behind the page:
/// `background-video.mp4` (or `.webm`) beside the launcher or in
/// %LOCALAPPDATA%\opti-vicity (else the CDN's, [`video_tag`]). Its folder and
/// file name.
fn background_video() -> Option<(PathBuf, String)> {
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    beside.into_iter().chain([settings::local_dir()]).find_map(|dir| {
        ["background-video.mp4", "background-video.webm"]
            .into_iter()
            .find(|name| dir.join(name).is_file())
            .map(|name| (dir.clone(), name.to_owned()))
    })
}

/// The video element: the [`background_video`] there is, else none yet
/// ([`fetch_video`] gives it its source when it has fetched one).
fn video_tag() -> String {
    let src = background_video().map_or_else(String::new, |(_, name)| format!(r#" src="https://{ASSET_HOST}/{name}""#));
    format!(r#"<video class="bgv" id="bgv"{src} autoplay muted loop playsinline disablepictureinpicture></video>"#)
}

/// The picture behind the page, as a CSS layer ("url(...) ... ,"), or nothing.
/// The person's own file: no picture ships with opti-vicity.
fn background() -> String {
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let dirs = beside.into_iter().chain([settings::local_dir()]);
    for dir in dirs {
        for (name, mime) in [("background.jpg", "image/jpeg"), ("background.png", "image/png"), ("background.webp", "image/webp")] {
            // (NavigateToString takes up to 2 MB: a picture of about 1.4 MB at most.)
            if let Ok(bytes) = std::fs::read(dir.join(name))
                && bytes.len() < 1_400_000
            {
                return format!("url(data:{mime};base64,{}) center bottom/cover no-repeat,", base64(&bytes));
            }
        }
    }
    String::new()
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The view fills the window.
fn fit() {
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(window(), &mut rect) };
    VIEW.with(|v| {
        if let Some((controller, _)) = v.borrow().as_ref() {
            let bounds = windows::Win32::Foundation::RECT {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            // SAFETY: the live controller, on its thread.
            let _ = unsafe { controller.SetBounds(bounds) };
        }
    });
}

fn post_page(text: String) {
    let boxed = Box::into_raw(Box::new(text));
    // SAFETY: our window; on failure the text is taken back.
    unsafe {
        if PostMessageW(window(), WM_PAGE, 0, boxed as isize) == 0 {
            drop(Box::from_raw(boxed));
        }
    }
}

fn poster() -> impl Fn(Event) + Send + 'static {
    let hwnd = WINDOW.load(Ordering::Relaxed);
    move |event| {
        let boxed = Box::into_raw(Box::new(event));
        // SAFETY: our window; on failure the event is taken back.
        unsafe {
            if PostMessageW(hwnd as HWND, WM_EVENT, 0, boxed as isize) == 0 {
                drop(Box::from_raw(boxed));
            }
        }
    }
}

/// To the page.
fn send(json: &str) {
    VIEW.with(|v| {
        if let Some((_, view)) = v.borrow().as_ref() {
            // SAFETY: the live view, on its thread.
            let _ = unsafe { view.PostWebMessageAsJson(&HSTRING::from(json)) };
        }
    });
}

pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn send_status(text: &str, tone: &str) {
    send(&format!(r#"{{"t":"status","text":{},"tone":"{tone}"}}"#, esc(text)));
}

fn send_alert(title: &str, text: &str) {
    send(&format!(r#"{{"t":"alert","title":{},"text":{}}}"#, esc(title), esc(text)));
}

fn send_state() {
    let json = state(|st| {
        let game = st.cfg.game.as_ref().map(|g| g.display().to_string()).unwrap_or_default();
        let game_ok = st.cfg.game.as_deref().and_then(settings::game_folder).is_some();
        let busy = match st.busy {
            Busy::Idle if st.importing => "importing",
            Busy::Idle if st.clearing => "clearing",
            Busy::Idle => "idle",
            Busy::Preparing => "preparing",
            Busy::Running => "running",
        };
        let c = &st.cfg;
        // What will run: a choice whose files are not there is shown as what runs instead.
        let (upscaler, framegen) = settings::resolved(c);
        format!(
            concat!(
                r#"{{"t":"state","lang":"{}","version":{},"build":{},"update":{},"busy":"{}","runAfter":{},"engine":{},"game":{},"gameOk":{},"#,
                r#""cfg":{{"series_x":{},"overlay":{},"small_card":{},"mouse":{},"diagnostic":{},"upscaler":{},"render_scale":{},"framegen":{},"ray_tracing":{},"reflex":{},"windowed":{},"frame_rate":{},"prompts":{}}},"#,
                r#""dlss":{},"fsr":{},"engineFiles":{},"pipes":{},"counting":{},"nvidia":{},"dxcache":{},"nvheap":{},"nvheapBusy":{},"#,
                r#""pc":{{"gpu":{},"cpu":{},"vram":{},"ram":{},"threads":{}}}}}"#
            ),
            if settings::portuguese() { "pt" } else { "en" },
            esc(update::VERSION),
            esc(option_env!("OPTI_BUILD").unwrap_or("dev")),
            st.update.as_ref().map_or("null".into(), |r| esc(&r.version)),
            busy,
            st.run_after,
            st.engine.is_some(),
            esc(&game),
            game_ok,
            c.series_x,
            esc(&c.overlay),
            c.small_card,
            c.mouse,
            c.diagnostic,
            esc(upscaler),
            esc(&c.render_scale),
            esc(&framegen),
            esc(&c.ray_tracing),
            c.reflex,
            c.windowed,
            esc(&c.frame_rate),
            esc(&c.prompts),
            settings::dlss_dir().is_some(),
            settings::fidelityfx_dir().is_some(),
            work::engine_files_missing().is_empty(),
            pipelines_here(),
            st.counting,
            st.nvidia,
            st.dxcache.map_or("null".into(), |b| b.to_string()),
            st.nvheap.map_or("null".into(), |mb| mb.to_string()),
            st.nvheap_busy,
            esc(&st.pc.gpu),
            esc(&st.pc.cpu),
            st.pc.vram,
            st.pc.ram,
            st.pc.threads,
        )
    });
    send(&json);
}

/// Measures the driver's shader cache off the window's thread, when nothing else runs.
fn count() {
    let job = state(|st| {
        if st.busy != Busy::Idle || st.counting {
            return None;
        }
        st.engine.as_ref()?;
        st.cfg.game.as_deref().and_then(settings::game_folder)?;
        st.counting = true;
        Some(())
    });
    if job.is_none() {
        return;
    }
    send_state();
    let hwnd = WINDOW.load(Ordering::Relaxed);
    std::thread::spawn(move || {
        let dxcache = dxcache_dir().map(|d| folder_size(&d));
        let boxed = Box::into_raw(Box::new(Counted { dxcache }));
        // SAFETY: our window; on failure the result is taken back.
        unsafe {
            if PostMessageW(hwnd as HWND, WM_COUNTED, 0, boxed as isize) == 0 {
                drop(Box::from_raw(boxed));
            }
        }
    });
}

/// RAM in use and what to close, every few seconds (`{"t":"ram",...}`); one
/// watcher for the launcher's life, however often the page reloads.
fn watch_ram() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    let json = crate::ram::sample().json();
    send(&json);
    STARTED.call_once(|| {
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3));
                let json = crate::ram::sample().json();
                on_window(move || send(&json));
            }
        });
    });
}

/// Runs `job` on the window's thread (from any thread).
fn on_window(job: impl FnOnce() + Send + 'static) {
    let boxed: *mut Job = Box::into_raw(Box::new(Box::new(job)));
    let hwnd = WINDOW.load(Ordering::Relaxed);
    // SAFETY: our window; on failure the job is taken back.
    unsafe {
        if PostMessageW(hwnd as HWND, WM_JOB, 0, boxed as isize) == 0 {
            drop(Box::from_raw(boxed));
        }
    }
}

/// How much a clean test deletes (`{"t":"cacheinfo",...}`), measured off the
/// window's thread.
fn cache_info() {
    std::thread::spawn(|| {
        // With the driver's own cache for the engine (`crate::drivercache`).
        let cache = folder_size(&settings::cache_dir()) + crate::drivercache::size();
        let nvidia = dxcache_dir().map(|d| folder_size(&d));
        on_window(move || {
            send(&format!(
                r#"{{"t":"cacheinfo","cache":{cache},"nvidia":{}}}"#,
                nvidia.map_or("null".into(), |b| b.to_string())
            ));
        });
    });
}

/// What earlier builds of the launcher left in its folder that this one never reads: their
/// caches (`cache`, `cache-jaxe`; GBs) and backups (`book-backup-*`). Not the saves
/// (`data`, `save-backups`), the current cache (`cache-larp`) nor the logs.
fn leftovers() -> Vec<PathBuf> {
    let dir = settings::local_dir();
    let mut out = Vec::new();
    for old in ["cache", "cache-jaxe"].map(|n| dir.join(n)) {
        if old.is_dir() && old != settings::cache_dir() {
            out.push(old);
        }
    }
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if entry.path().is_dir() && entry.file_name().to_string_lossy().starts_with("book-backup-") {
            out.push(entry.path());
        }
    }
    out
}

/// This exe's file name, as NVIDIA's driver profiles name programs.
fn own_exe_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "opti-vicity.exe".into())
}

/// Reads NVIDIA's shader heap for this exe (larp's `nv-profile`, through the driver's profiles;
/// no administrator needed) into the state, off the window's thread. The driver's default heap
/// (512 MiB) fills with this title's pipelines and loses the device (`0x887A0005`).
fn nv_heap_info() {
    std::thread::spawn(|| {
        let heap = larp::nvprofile::query_heap_mb(&own_exe_name()).map(|mb| mb.unwrap_or(512));
        on_window(move || {
            state(|st| st.nvheap = heap);
            send_state();
        });
    });
}

/// Sets NVIDIA's shader heap to `mb` (1024 or 2048), or with 0 removes larp's profile (the
/// driver's own again): this exe run again as administrator (`nv-profile --mb` / `--remove`;
/// Windows asks the person), for this exe and larp.exe. Then read again.
fn set_nv_heap(mb: u32) {
    state(|st| st.nvheap_busy = true);
    send_state();
    std::thread::spawn(move || {
        let params = if mb == 0 { "nv-profile --remove".to_owned() } else { format!("nv-profile --mb {mb}") };
        let result = run_elevated(&params);
        on_window(move || {
            state(|st| st.nvheap_busy = false);
            match result {
                Ok(0) | Err(None) => {}
                Ok(code) => send_alert(
                    t("Heap de shaders não alterado", "Shader heap not changed"),
                    &format!("{} {code}.", t("O nv-profile terminou com o código", "nv-profile ended with code")),
                ),
                Err(Some(why)) => send_alert(t("Heap de shaders não alterado", "Shader heap not changed"), &why),
            }
            nv_heap_info();
        });
    });
}

/// Runs this exe with `params` as administrator (Windows' consent prompt), hidden, and waits:
/// its exit code; `Err(None)` when the person declined the prompt.
fn run_elevated(params: &str) -> Result<u32, Option<String>> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let exe = std::env::current_exe().map_err(|e| Some(e.to_string()))?;
    let (verb, file, params) = (wide("runas"), wide(&exe.display().to_string()), wide(params));
    // SAFETY: a plain struct of pointers and numbers, zero being "none" for each.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.hwnd = window();
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = SW_HIDE;
    // SAFETY: the strings outlive the call; the process handle is ours to wait on and close.
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            let error = GetLastError();
            // ERROR_CANCELLED: the consent prompt was declined.
            return Err((error != 1223).then(|| format!("ShellExecuteExW: {error}")));
        }
        if info.hProcess.is_null() {
            return Ok(0);
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

/// How much [`leftovers`] holds (`{"t":"leftovers","bytes":...}`), measured off the window's
/// thread: the page offers to delete it when it is worth it.
fn leftovers_info() {
    std::thread::spawn(|| {
        let bytes: u64 = leftovers().iter().map(|d| folder_size(d)).sum();
        on_window(move || send(&format!(r#"{{"t":"leftovers","bytes":{bytes}}}"#)));
    });
}

/// Deletes [`leftovers`] (the page's "Clean" on the notice), going on past files in use.
fn clear_leftovers() {
    state(|st| st.clearing = true);
    send_state();
    std::thread::spawn(|| {
        let (mut before, mut left) = (0, 0);
        for dir in leftovers() {
            before += folder_size(&dir);
            if std::fs::remove_dir_all(&dir).is_err() {
                left += remove_contents(&dir);
                let _ = std::fs::remove_dir(&dir);
            }
        }
        let freed = before.saturating_sub(left);
        on_window(move || {
            state(|st| st.clearing = false);
            let mut text = format!(
                "{} {:.1} GB.",
                t("Liberado:", "Freed:"),
                freed as f64 / f64::from(1 << 30)
            );
            text += t(
                "\n\nSeus saves e o cache desta versão continuam como estavam.",
                "\n\nYour saves and this version's cache are as they were.",
            );
            if left > 0 {
                text += &format!(
                    "{} {:.1} GB.",
                    t(
                        "\n\nAlguns arquivos estavam em uso (por outro programa) e ficaram:",
                        "\n\nSome files were in use (by another program) and stayed:",
                    ),
                    left as f64 / f64::from(1 << 30)
                );
            }
            send_alert(t("Arquivos antigos apagados", "Old files deleted"), &text);
            send_state();
            leftovers_info();
        });
    });
}

/// Clearing the shaders: the launcher's cache (the engine's compiled shaders and pipelines; its
/// list of what the game creates is kept, [`KEPT`]) deleted,
/// with the driver's own cache for the engine (`crate::drivercache`), and with
/// `nvidia` what can be deleted of NVIDIA's shared shader cache. The saves are
/// elsewhere and untouched.
fn clear_cache(nvidia: bool) {
    state(|st| st.clearing = true);
    send_state();
    std::thread::spawn(move || {
        let cache = settings::cache_dir();
        let before = folder_size(&cache);
        let left_cache = remove_cache(&cache);
        // Kept, empty: a missing folder would take the old launcher's cache over again.
        let _ = std::fs::create_dir_all(&cache);
        let (driver, left_driver) = match dxcache_dir().filter(|_| nvidia) {
            Some(dir) => {
                let size = folder_size(&dir);
                (size, remove_contents(&dir))
            }
            None => (0, 0),
        };
        // The driver's own cache for the engine (Windows' D3DSCache, every card):
        // only the engine's folders, never another program's.
        let (engine_driver, left_engine_driver) = crate::drivercache::remove();
        let freed = (before + driver + engine_driver).saturating_sub(left_cache + left_driver + left_engine_driver);
        on_window(move || {
            state(|st| {
                st.clearing = false;
                if nvidia {
                    st.dxcache = dxcache_dir().map(|d| folder_size(&d));
                }
            });
            let mut text = format!(
                "{} {:.1} GB.",
                t("Apagado:", "Deleted:"),
                freed as f64 / f64::from(1 << 30)
            );
            text += t(
                "\n\nNa próxima vez que jogar, os shaders são compilados de novo, no menu e na tela de loading (a primeira vez demora).",
                "\n\nThe next time you play, the shaders are compiled again, at the menu and the loading screen (the first time takes a while).",
            );
            if left_cache + left_driver > 0 {
                text += &format!(
                    "{} {:.1} GB.",
                    t(
                        "\n\nAlguns arquivos estavam em uso (por outro programa) e ficaram:",
                        "\n\nSome files were in use (by another program) and stayed:",
                    ),
                    (left_cache + left_driver) as f64 / f64::from(1 << 30)
                );
            }
            send_alert(t("Cache limpo", "Cache cleared"), &text);
            send_state();
            count();
            cache_info();
        });
    });
}

/// Deletes what is inside `dir` (not `dir` itself), going on past files in
/// use; the bytes that stayed.
/// What clearing the shaders keeps: larp's list of every pipeline the title creates
/// (`larp_gpu::pipeline::created`: the creations, their shaders' containers, and the quad mask
/// variants a draw asked for). The next start makes each from it while the menu and the loading
/// screen hold; without it the title's ~23,500 world pipelines would be compiled in the 23 s it
/// gives them, and the rest in play. And the pipelines draws asked for (larp v1.1.11,
/// `drawn-pipelines.txt`), which it keeps resident from the start instead of releasing them.
const KEPT: [&str; 4] = ["created-pipelines.bin", "created-shaders.bin", "quad-pipelines.txt", "drawn-pipelines.txt"];

/// Empties the launcher's cache (clearing the shaders), all but the list of what the title
/// creates ([`KEPT`]). Bytes it could not remove.
fn remove_cache(cache: &Path) -> u64 {
    let pipelines = cache.join("pipelines");
    // (One folder a call: two at once must not move each other's files.)
    static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let keep = std::env::temp_dir().join(format!("opti-book-{}-{call}", std::process::id()));
    let _ = std::fs::create_dir_all(&keep);
    for name in KEPT {
        let _ = std::fs::rename(pipelines.join(name), keep.join(name));
    }
    let left = remove_contents(cache);
    let _ = std::fs::create_dir_all(&pipelines);
    for name in KEPT {
        let (from, to) = (keep.join(name), pipelines.join(name));
        if std::fs::rename(&from, &to).is_err() && from.is_file() {
            // Another drive: copied, then let go.
            if std::fs::copy(&from, &to).is_ok() {
                let _ = std::fs::remove_file(&from);
            }
        }
    }
    let _ = std::fs::remove_dir(&keep);
    left
}

/// Whether the engine's list of the title's pipelines ([`KEPT`]) is in the cache. Without it
/// the first start compiles them all at the menu, and every one not seen before in play: Play
/// offers first to import the list (and the compiled blobs) of another copy of larp's engine
/// (`pipesbrowse`, [`import_pipelines`]).
fn pipelines_here() -> bool {
    has_list(&settings::cache_dir().join("pipelines"))
}

fn has_list(dir: &Path) -> bool {
    std::fs::metadata(dir.join(KEPT[0])).is_ok_and(|m| m.is_file() && m.len() > 8) && dir.join(KEPT[1]).is_file()
}

/// The folder with larp's pipelines list ([`KEPT`]) in or under `root`: the package's folder,
/// its `cache`, that `pipelines` itself, or another opti-vicity's `cache-larp`. The usual
/// places first, then a few levels down (the blobs' folders and a bounded number of folders
/// left out).
fn find_pipelines(root: &Path) -> Option<PathBuf> {
    const USUAL: [&str; 6] =
        ["", "pipelines", r"cache\pipelines", r"cache-larp\pipelines", r"bin\cache\pipelines", r"opti-vicity\cache-larp\pipelines"];
    if let Some(dir) = USUAL.iter().map(|p| root.join(p)).find(|d| has_list(d)) {
        return Some(dir);
    }
    let mut level = vec![root.to_path_buf()];
    let mut seen = 0;
    for _ in 0..4 {
        let mut next = Vec::new();
        for dir in level {
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let is_dir = entry.file_type().is_ok_and(|k| k.is_dir());
                if !is_dir || entry.file_name().to_string_lossy().starts_with("blobs-") {
                    continue;
                }
                let path = entry.path();
                if has_list(&path) {
                    return Some(path);
                }
                seen += 1;
                if seen > 3000 {
                    return None;
                }
                next.push(path);
            }
        }
        level = next;
    }
    None
}

/// Play's offer when there is no pipelines list ([`pipelines_here`]): the person points at a
/// folder of another copy of larp's engine (larp's package, another launcher's cache) and its
/// list, the quad and drawn lists and the compiled blobs (`blobs-*`, used where this PC's driver
/// and translator match) are copied into the cache. Only into a cache without a list: never
/// over the one this PC wrote. The page hears `{"t":"pipes","ok":...}` at the end.
fn import_pipelines() {
    let title = t(
        "Escolha a pasta do larp (ou outra com os pipelines já montados)",
        "Choose larp's folder (or another one with the pipelines already made)",
    );
    let Some(root) = pick_folder(title, None) else {
        // Back to the offer.
        send(r#"{"t":"pipes","ok":false,"cancel":true}"#);
        return;
    };
    let ours = settings::cache_dir().join("pipelines");
    let fail = |text: &str| {
        send_alert(t("Pipelines não importados", "Pipelines not imported"), text);
        send(r#"{"t":"pipes","ok":false}"#);
    };
    let Some(from) = find_pipelines(&root) else {
        return fail(t(
            "Não achei os pipelines nessa pasta. Escolha a pasta do larp (a que tem cache\\pipelines, com created-pipelines.bin dentro).",
            "No pipelines in that folder. Choose larp's folder (the one with cache\\pipelines, created-pipelines.bin inside).",
        ));
    };
    let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y);
    if same(&from, &ours) {
        return fail(t("Essa é a pasta do próprio launcher.", "That is the launcher's own folder."));
    }
    if pipelines_here() {
        return fail(t(
            "Este launcher já tem a lista de pipelines dele; ela não é trocada.",
            "This launcher already has its own pipelines list; it is not replaced.",
        ));
    }
    state(|st| st.busy = Busy::Preparing);
    send_state();
    let phase = t("Importando os pipelines…", "Importing the pipelines…");
    send(&format!(r#"{{"t":"phase","text":{}}}"#, esc(phase)));
    std::thread::spawn(move || {
        let result = copy_pipelines(&from, &ours, phase);
        if result.is_err() {
            // A list cut short is not left behind: the next start writes its own.
            for name in KEPT {
                let _ = std::fs::remove_file(ours.join(name));
            }
        }
        on_window(move || {
            state(|st| st.busy = Busy::Idle);
            send_state();
            match result {
                Ok(()) => send(r#"{"t":"pipes","ok":true}"#),
                Err(e) => {
                    send_alert(
                        t("Pipelines não importados", "Pipelines not imported"),
                        &format!("{}\n\n{e}", t("A cópia parou:", "The copy stopped:")),
                    );
                    send(r#"{"t":"pipes","ok":false}"#);
                }
            }
        });
    });
}

/// Copies [`KEPT`] and the `blobs-*` folders of `from` into `to` (a file already there is kept),
/// saying how far it is in MB.
fn copy_pipelines(from: &Path, to: &Path, phase: &'static str) -> std::io::Result<()> {
    let blobs: Vec<PathBuf> = std::fs::read_dir(from)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|k| k.is_dir()) && e.file_name().to_string_lossy().starts_with("blobs-"))
        .map(|e| e.path())
        .collect();
    let total = KEPT.iter().map(|n| std::fs::metadata(from.join(n)).map_or(0, |m| m.len())).sum::<u64>()
        + blobs.iter().map(|d| folder_size(d)).sum::<u64>();
    let mut done = 0u64;
    let mut said = std::time::Instant::now();
    let mut tell = |done: u64, last: bool| {
        if last || said.elapsed() >= std::time::Duration::from_millis(150) {
            said = std::time::Instant::now();
            let (d, n) = (done >> 20, total.max(1) >> 20);
            on_window(move || send(&format!(r#"{{"t":"progress","done":{d},"total":{n},"phase":{}}}"#, esc(phase))));
        }
    };
    std::fs::create_dir_all(to)?;
    for name in KEPT {
        let file = from.join(name);
        if file.is_file() {
            done += std::fs::copy(&file, to.join(name))?;
            tell(done, false);
        }
    }
    for dir in &blobs {
        let mut stack = vec![(dir.clone(), to.join(dir.file_name().unwrap_or_default()))];
        while let Some((src, dst)) = stack.pop() {
            std::fs::create_dir_all(&dst)?;
            for entry in std::fs::read_dir(&src)?.flatten() {
                let target = dst.join(entry.file_name());
                if entry.file_type()?.is_dir() {
                    stack.push((entry.path(), target));
                } else {
                    let len = entry.metadata().map_or(0, |m| m.len());
                    if !target.exists() {
                        std::fs::copy(entry.path(), &target)?;
                    }
                    done += len;
                    tell(done, false);
                }
            }
        }
    }
    tell(total, true);
    Ok(())
}

fn remove_contents(dir: &Path) -> u64 {
    let mut left = 0;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let gone = if path.is_dir() {
            std::fs::remove_dir_all(&path).is_ok()
        } else {
            std::fs::remove_file(&path).is_ok()
        };
        if !gone {
            left += if path.is_dir() {
                folder_size(&path)
            } else {
                entry.metadata().map_or(0, |m| m.len())
            };
        }
    }
    left
}

fn dxcache_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"NVIDIA\DXCache");
    dir.is_dir().then_some(dir)
}

fn folder_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => stack.push(entry.path()),
                Ok(m) => total += m.len(),
                Err(_) => {}
            }
        }
    }
    total
}

fn pc() -> Pc {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut pc = Pc {
        threads: std::thread::available_parallelism().map_or(0, |n| n.get()),
        ..Pc::default()
    };
    // SAFETY: a filled-in size, then a plain query.
    unsafe {
        let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
        mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut mem) != 0 {
            pc.ram = mem.ullTotalPhys;
        }
    }
    // SAFETY: DXGI's adapter list, read only.
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut i = 0;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(desc) = adapter.GetDesc1() else { continue };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
                pc.gpu = String::from_utf16_lossy(&desc.Description[..len]).trim().to_owned();
                pc.vram = desc.DedicatedVideoMemory as u64;
                break;
            }
        }
    }
    pc.cpu = cpu_name();
    pc
}

/// The processor's name, as Windows keeps it.
fn cpu_name() -> String {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key = wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let value = wide("ProcessorNameString");
    let mut buf = [0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: a plain read into our buffer, its size in bytes.
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    } == 0;
    if !ok {
        return String::new();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().to_owned()
}

/// What the page asked.
fn on_page(text: &str) {
    let mut parts = text.split('|');
    let cmd = parts.next().unwrap_or_default();
    let idle = state(|st| st.busy == Busy::Idle && !st.importing && !st.clearing);
    match cmd {
        "ready" => {
            send_state();
            count();
            watch_ram();
            fetch_video();
            leftovers_info();
            nv_heap_info();
            check_update();
        }
        // The licence travels inside the exe (no LICENSE file ships beside it).
        "license" => send(&format!(r#"{{"t":"license","text":{}}}"#, esc(include_str!("../../../LICENSE")))),
        "videoready" => send(&format!(r#"{{"t":"video","src":"https://{ASSET_HOST}/{VIDEO_NAME}"}}"#)),
        // The engine makes its pipelines in the game: every Play is the same start (the old
        // dialog's commands too).
        "play" | "playnow" | "prepplay" | "playmin" if idle => go(true),
        "prepare" if idle => go(false),
        "update" if idle => take_update(),
        "stop" => {
            if state(|st| st.busy == Busy::Preparing) {
                send_status(t("Parando…", "Stopping…"), "muted");
                std::thread::spawn(work::stop);
            }
        }
        "browse" if idle => browse(),
        "pipesbrowse" if idle => import_pipelines(),
        "showgame" => show_game(),
        "saves" => send_saves(),
        "saveopen" => open_saves(idle),
        "savebackups" => {
            let dir = backups_dir();
            let _ = std::fs::create_dir_all(&dir);
            open("explorer.exe", &format!("\"{}\"", dir.display()));
        }
        "saveimport" if idle => import_save(),
        "cacheinfo" => cache_info(),
        "cacheclear" if idle => clear_cache(parts.next() == Some("1")),
        "leftoversclear" if idle => clear_leftovers(),
        "savefresh" if idle => fresh_save(),
        "nvheap" => match parts.next().and_then(|v| v.parse::<u32>().ok()) {
            Some(mb @ (0 | 1024 | 2048)) if !state(|st| st.nvheap_busy) => set_nv_heap(mb),
            _ => {}
        },
        "savedrop" => match parts.next() {
            Some(path) if idle => import_archive(PathBuf::from(path)),
            Some(_) => send_alert(
                t("Agora não", "Not now"),
                t(
                    "O save só pode ser trocado com o jogo fechado e o launcher parado.",
                    "The save can only be replaced while the game is closed and the launcher idle.",
                ),
            ),
            None => {}
        },
        // The window's buttons are on the page (it has no title bar), and the
        // page moves it: a press on its empty parts. (One fixed size.)
        "win" => {
            let hwnd = window();
            // SAFETY: our window, on its thread.
            unsafe {
                match parts.next().unwrap_or_default() {
                    "min" => {
                        ShowWindow(hwnd, SW_MINIMIZE);
                    }
                    "close" => {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    "drag" => {
                        ReleaseCapture();
                        SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
                    }
                    _ => {}
                }
            }
        }
        "logs" => {
            let logs = work::logs_folder();
            let _ = std::fs::create_dir_all(&logs);
            open("explorer.exe", &format!("\"{}\"", logs.display()));
        }
        "nvidia" if idle => {
            state(|st| st.busy = Busy::Preparing);
            send_state();
            work::get_nvidia(poster());
        }
        "amd" if idle => {
            state(|st| st.busy = Busy::Preparing);
            send_state();
            work::get_amd(poster());
        }
        "set" if idle => {
            let (Some(key), Some(value)) = (parts.next(), parts.next()) else { return };
            // Nothing that needs files not fetched yet (their buttons are off too).
            if !settings::can_pick(key, value) {
                send_state();
                return;
            }
            let on = value == "1";
            state(|st| {
                let c = &mut st.cfg;
                match key {
                    "series_x" => c.series_x = on,
                    "small_card" => c.small_card = on,
                    "diagnostic" => c.diagnostic = on,
                    "mouse" => c.mouse = value.parse().unwrap_or(1.0),
                    "upscaler" => c.upscaler = value.to_owned(),
                    "render_scale" => c.render_scale = value.to_owned(),
                    "framegen" => c.framegen = value.to_owned(),
                    key if c.choose(key, value) => {}
                    _ => return,
                }
                c.save();
            });
            send_state();
        }
        _ => {}
    }
}

/// Asks this repository's releases for a newer launcher, once a run, off the window's thread
/// (without the internet, nothing is shown).
fn check_update() {
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        if let Ok(Some(release)) = update::check() {
            on_window(move || {
                state(|st| st.update = Some(release));
                send_state();
            });
        }
    });
}

/// Fetches the newer launcher, puts it in this one's place and starts it; this one closes.
fn take_update() {
    let Some(release) = state(|st| {
        let r = st.update.clone()?;
        st.busy = Busy::Preparing;
        st.run_after = false;
        st.phase.clear();
        Some(r)
    }) else {
        return;
    };
    send_state();
    send_status("", "muted");
    let post = poster();
    std::thread::spawn(move || {
        let result = update::apply(&release, &post).and_then(|exe| update::restart(&exe));
        on_window(move || match result {
            Ok(()) => {
                send_status(t("Atualizado. Abrindo a nova versão…", "Updated. Opening the new version…"), "ok");
                // SAFETY: our window; the new launcher waits for this one to close.
                unsafe { PostMessageW(window(), WM_CLOSE, 0, 0) };
            }
            Err(why) => {
                state(|st| {
                    st.busy = Busy::Idle;
                    st.phase.clear();
                });
                send_state();
                send_status(&format!("{}: {why}", t("Não consegui atualizar", "Could not update")), "err");
            }
        });
    });
}

/// Play (`run`), or only the checks before it.
fn go(run: bool) {
    let plan = state(|st| {
        let engine = st.engine.clone()?;
        let game = st.cfg.game.as_deref().and_then(settings::game_folder)?;
        st.busy = Busy::Preparing;
        st.phase.clear();
        st.run_after = run;
        let cfg = st.cfg.clone();
        Some(Plan { engine, game, cfg, cache: settings::cache_dir(), run })
    });
    let Some(plan) = plan else { return };
    send_state();
    send_status("", "muted");
    send(&format!(r#"{{"t":"phase","text":{}}}"#, esc(t("Verificando…", "Checking…"))));
    work::start(plan, poster());
}

fn on_event(event: Event) {
    match event {
        Event::Phase(phase) => {
            state(|st| st.phase = phase.clone());
            send(&format!(r#"{{"t":"phase","text":{}}}"#, esc(&phase)));
        }
        Event::Progress { done, total } => {
            let phase = state(|st| st.phase.clone());
            send(&format!(r#"{{"t":"progress","done":{done},"total":{total},"phase":{}}}"#, esc(&phase)));
        }
        Event::Prepared => {
            let run_after = state(|st| {
                st.phase.clear();
                if !st.run_after {
                    st.busy = Busy::Idle;
                }
                st.run_after
            });
            send_state();
            if run_after {
                send_status(t("Iniciando o jogo…", "Starting the game…"), "muted");
            } else {
                send_status(t("Pronto", "Ready"), "ok");
                count();
            }
        }
        Event::Started => {
            state(|st| st.busy = Busy::Running);
            send_state();
            send_status(t("Jogo aberto", "Game running"), "ok");
            // SAFETY: our window.
            unsafe { ShowWindow(window(), SW_MINIMIZE) };
        }
        Event::Exited(Some(82), _) => {
            // "Save and restart" in the F1 menu.
            state(|st| {
                st.busy = Busy::Idle;
                let game = st.cfg.game.clone();
                st.cfg = Config::load();
                if st.cfg.game.is_none() {
                    st.cfg.game = game;
                }
            });
            send_status(t("Reiniciando com as novas opções…", "Restarting with the new options…"), "muted");
            go(true);
        }
        Event::Exited(code, session) => {
            state(|st| st.busy = Busy::Idle);
            send_state();
            if let Some(dir) = &session {
                open("explorer.exe", &format!("/select,\"{}\"", dir.join("summary.txt").display()));
            }
            match code {
                Some(0) if session.is_some() => send_status(
                    t("O jogo fechou. Diagnóstico salvo (pasta aberta no Explorer).", "The game closed. Diagnostic saved (folder opened in Explorer)."),
                    "ok",
                ),
                Some(0) => send_status(t("O jogo fechou", "The game closed"), "muted"),
                other => send_status(
                    &format!(
                        "{} ({}). {}",
                        t("O jogo fechou com erro", "The game closed with an error"),
                        other.map_or("?".into(), |c| c.to_string()),
                        t("Veja em Logs: game.log", "See Logs: game.log")
                    ),
                    "err",
                ),
            }
            // SAFETY: our window.
            unsafe {
                ShowWindow(window(), SW_RESTORE);
                SetForegroundWindow(window());
            }
            count();
        }
        Event::Failed(why) => {
            state(|st| st.busy = Busy::Idle);
            send_state();
            if work::is_stop(&why) {
                send_status(
                    t("Parado. Da próxima vez continua de onde parou.", "Stopped. Next time it goes on where it stopped."),
                    "muted",
                );
            } else {
                send_status(&format!("{}: {why}", t("Falhou", "Failed")), "err");
            }
            count();
        }
        Event::AmdFetched(result) => {
            state(|st| {
                st.busy = Busy::Idle;
                st.phase.clear();
            });
            send_state();
            match result {
                Ok(()) => send_status(t("AMD FSR instalado. Escolha FSR no Upscaler.", "AMD FSR installed. Pick FSR as the upscaler."), "ok"),
                Err(why) => send_status(&format!("{}: {why}", t("Não consegui baixar o AMD FSR", "Could not get AMD FSR")), "err"),
            }
        }
        Event::NvidiaFetched(result) => {
            state(|st| {
                st.busy = Busy::Idle;
                st.phase.clear();
            });
            send_state();
            match result {
                Ok(()) => send_status(t("Arquivos do DLSS instalados. Escolha DLSS no Upscaler.", "DLSS files installed. Pick DLSS as the upscaler."), "ok"),
                Err(why) => send_status(&format!("{}: {why}", t("Não consegui baixar o DLSS", "Could not get DLSS")), "err"),
            }
        }
        Event::Crashed(report) => {
            send_status(&format!("{}: {}", t("O jogo fechou com erro", "The game closed with an error"), report.short), "err");
            send_alert(t("O jogo fechou com erro", "The game closed with an error"), &report.detail);
        }
        Event::Blocked => {
            send_status(t("O Windows bloqueou o jogo (Controle de Aplicativo Inteligente).", "Windows blocked the game (Smart App Control)."), "err");
            send_alert(
                t("Jogo bloqueado pelo Windows", "Game blocked by Windows"),
                t(
                    "O Windows bloqueou um arquivo que o jogo precisa carregar (erro 4551).\n\n\
                     O opti-vicity converte o executável do jogo numa DLL feita no seu PC, sem assinatura digital, \
                     e o Controle de Aplicativo Inteligente do Windows 11 bloqueia arquivos assim.\n\n\
                     Para jogar, desative-o em: Segurança do Windows > Controle de aplicativos e navegador > \
                     Configurações do Controle de Aplicativo Inteligente > Desativado.\n\n\
                     Atenção: em várias versões do Windows 11, depois de desativado ele só volta reinstalando ou restaurando o Windows.\n\n\
                     Se ele já estiver desativado, o bloqueio vem de uma política da empresa ou da escola (ou do modo S).",
                    "Windows blocked a file the game needs to load (error 4551).\n\n\
                     opti-vicity turns the game's executable into a DLL made on your PC, without a digital signature, \
                     and Windows 11's Smart App Control blocks files like that.\n\n\
                     To play, turn it off in: Windows Security > App & browser control > Smart App Control settings > Off.\n\n\
                     Note: on several Windows 11 versions, once off it only comes back by reinstalling or resetting Windows.\n\n\
                     If it is already off, the block comes from a work or school policy (or S mode).",
                ),
            );
        }
    }
}

fn browse() {
    let start = state(|st| st.cfg.game.clone());
    let title = t(
        "Escolha a pasta do jogo (a que tem game_scarlett_master.exe)",
        "Choose the game folder (the one with game_scarlett_master.exe)",
    );
    let Some(path) = pick_folder(title, start.as_deref()) else { return };
    state(|st| match settings::game_folder(&path) {
        Some(folder) => {
            st.cfg.game = Some(folder);
            st.cfg.save();
        }
        // Kept on screen so the person sees what was wrong.
        None => st.cfg.game = Some(path),
    });
    send_state();
    count();
}

/// The choose-a-folder dialog, opened at `start`.
fn pick_folder(title: &str, start: Option<&Path>) -> Option<PathBuf> {
    const BIF_RETURNONLYFSDIRS: u32 = 0x1;
    const BIF_NEWDIALOGSTYLE: u32 = 0x40;
    const BIF_NONEWFOLDERBUTTON: u32 = 0x200;
    let start = start.map(|g| wide(&g.display().to_string()));
    let title = wide(title);
    let mut name = [0u16; 260];
    // SAFETY: a filled-in description; the returned list is freed below.
    unsafe {
        let mut info: BROWSEINFOW = std::mem::zeroed();
        info.hwndOwner = window();
        info.pszDisplayName = name.as_mut_ptr();
        info.lpszTitle = title.as_ptr();
        info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON;
        info.lpfn = Some(browse_start);
        info.lParam = start.as_ref().map_or(0, |s| s.as_ptr() as isize);
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let got = SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
        CoTaskMemFree(list as *const c_void);
        if !got {
            return None;
        }
        let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        Some(PathBuf::from(String::from_utf16_lossy(&path[..len])))
    }
}

unsafe extern "system" fn browse_start(hwnd: HWND, message: u32, _: LPARAM, data: LPARAM) -> i32 {
    const BFFM_INITIALIZED: u32 = 1;
    const BFFM_SETSELECTIONW: u32 = 0x467;
    if message == BFFM_INITIALIZED && data != 0 {
        // SAFETY: the dialog is up; `data` is our terminated path.
        unsafe { SendMessageW(hwnd, BFFM_SETSELECTIONW, 1, data) };
    }
    0
}

fn open(file: &str, params: &str) {
    let (op, file, params) = (wide("open"), wide(file), wide(params));
    // SAFETY: terminated strings.
    unsafe { ShellExecuteW(window(), op.as_ptr(), file.as_ptr(), params.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
}

fn backups_dir() -> PathBuf {
    settings::local_dir().join("save-backups")
}

/// `C:\Users\x\AppData\Local\...` as `%LOCALAPPDATA%\...`, to fit the page.
fn short(path: &Path) -> String {
    let text = path.display().to_string();
    match std::env::var("LOCALAPPDATA") {
        Ok(local) if !local.is_empty() && text.to_lowercase().starts_with(&local.to_lowercase()) => {
            format!("%LOCALAPPDATA%{}", &text[local.len()..])
        }
        _ => text,
    }
}

fn game() -> Option<PathBuf> {
    state(|st| st.cfg.game.as_deref().and_then(settings::game_folder))
}

/// What the save window shows (`{"t":"saves",...}`).
fn send_saves() {
    let importing = state(|st| st.importing);
    let Some(game) = game() else {
        send(r#"{"t":"saves","ok":false}"#);
        return;
    };
    let info = Saves::for_game(&game).info();
    send(&format!(
        r#"{{"t":"saves","ok":true,"folder":{},"last":{},"waiting":{},"backups":{},"importing":{}}}"#,
        esc(&short(&info.folder)),
        info.last,
        info.waiting,
        esc(&short(&backups_dir())),
        importing
    ));
}

/// Opens the save folder (bringing the shared saves over first, while
/// nothing runs).
fn open_saves(idle: bool) {
    let Some(game) = game() else { return };
    let saves = Saves::for_game(&game);
    if idle && let Err(why) = saves.adopt() {
        send_alert(t("Não consegui copiar os saves", "Could not copy the saves"), &why);
        return;
    }
    let folder = saves.folder();
    let _ = std::fs::create_dir_all(&folder);
    open("explorer.exe", &format!("\"{}\"", folder.display()));
    send_saves();
}

/// Asks for an archive, then puts the save in it in place (off the
/// window's thread; `WM_IMPORTED` tells how it went).
fn import_save() {
    if game().is_none() {
        return;
    }
    if let Some(archive) = pick_archive() {
        import_archive(archive);
    }
}

/// `save-backups\<local date and time>`, for what a change moves away.
fn new_backup_dir() -> PathBuf {
    // SAFETY: plain data, filled in by the call.
    let now = unsafe {
        let mut now: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut now);
        now
    };
    backups_dir().join(format!(
        "{:04}-{:02}-{:02} {:02}h{:02}m{:02}s",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    ))
}

/// A new game: the progress goes to a backup, the game's options stay.
fn fresh_save() {
    let Some(game) = game() else { return };
    let backup = new_backup_dir();
    match Saves::for_game(&game).fresh(&backup) {
        Ok(Some(kept)) => send_alert(
            t("Pronto para um jogo novo", "Ready for a new game"),
            &format!(
                "{}{}",
                t(
                    "Na próxima vez que jogar, o jogo começa do início. As opções do jogo foram mantidas.\n\nO save anterior foi guardado em:\n",
                    "The next time you play, the game starts from the beginning. The game's options were kept.\n\nThe previous save was kept in:\n",
                ),
                short(&kept)
            ),
        ),
        Ok(None) => send_alert(
            t("Nenhum save para mover", "No save to move"),
            t("Não há progresso salvo: o jogo já vai começar do início.", "There is no saved progress: the game already starts from the beginning."),
        ),
        Err(why) => send_alert(t("Não foi possível começar um novo jogo", "Could not start a new game"), &why),
    }
    send_saves();
}

/// Puts the save in `archive` in place (picked, or dropped on the page).
fn import_archive(archive: PathBuf) {
    let Some(game) = game() else { return };
    let backup = new_backup_dir();
    state(|st| st.importing = true);
    send_state();
    send_saves();
    let hwnd = WINDOW.load(Ordering::Relaxed);
    std::thread::spawn(move || {
        let scratch = settings::local_dir().join("save-import");
        let result: Imported = Saves::for_game(&game).import(&archive, &scratch, &backup);
        let boxed = Box::into_raw(Box::new(result));
        // SAFETY: our window; on failure the result is taken back.
        unsafe {
            if PostMessageW(hwnd as HWND, WM_IMPORTED, 0, boxed as isize) == 0 {
                drop(Box::from_raw(boxed));
            }
        }
    });
}

fn imported(result: Imported) {
    state(|st| st.importing = false);
    match result {
        Ok(kept) => {
            let mut text = t(
                "Pronto: o jogo vai abrir com este save.",
                "Done: the game will open with this save.",
            )
            .to_owned();
            if let Some(kept) = kept {
                text += t("\n\nO save que estava aqui foi guardado em:\n", "\n\nThe save that was here was kept in:\n");
                text += &short(&kept);
            }
            send_alert(t("Save importado", "Save imported"), &text);
        }
        Err(why) => send_alert(t("Não foi possível importar", "Could not import"), &why),
    }
    send_state();
    send_saves();
}

/// The path of the first file the page sent with its message
/// (`postMessageWithAdditionalObjects`, from a drop).
fn dropped_file(args: &ICoreWebView2WebMessageReceivedEventArgs) -> Option<String> {
    let args: ICoreWebView2WebMessageReceivedEventArgs2 = args.cast().ok()?;
    // SAFETY: live COM objects from WebView2's callback; the path string is
    // freed by `CoTaskMemPWSTR`.
    unsafe {
        let objects = args.AdditionalObjects().ok()?;
        let mut count = 0;
        objects.Count(&mut count).ok()?;
        if count == 0 {
            return None;
        }
        let file: ICoreWebView2File = objects.GetValueAtIndex(0).ok()?.cast().ok()?;
        let mut path = PWSTR::null();
        file.Path(&mut path).ok()?;
        Some(CoTaskMemPWSTR::from(path).to_string())
    }
}

/// The open-file dialog for a packed save.
fn pick_archive() -> Option<PathBuf> {
    let filter: Vec<u16> = format!(
        "{}\0*.zip;*.rar;*.7z\0{}\0*.*\0\0",
        t("Save compactado (zip, rar, 7z)", "Packed save (zip, rar, 7z)"),
        t("Todos os arquivos", "All files")
    )
    .encode_utf16()
    .collect();
    let title = wide(t("Escolha o save para importar", "Choose the save to import"));
    let mut file = [0u16; 1024];
    // SAFETY: a zeroed description filled in below; the buffers outlive the call.
    unsafe {
        let mut info: OPENFILENAMEW = std::mem::zeroed();
        info.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        info.hwndOwner = window();
        info.lpstrFilter = filter.as_ptr();
        info.nFilterIndex = 1;
        info.lpstrFile = file.as_mut_ptr();
        info.nMaxFile = file.len() as u32;
        info.lpstrTitle = title.as_ptr();
        info.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut info) == 0 {
            return None;
        }
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(PathBuf::from(String::from_utf16_lossy(&file[..len])))
}

fn show_game() {
    let Some(game) = state(|st| st.cfg.game.clone()) else { return };
    let exe = game.join(settings::TITLE_EXE);
    if exe.is_file() {
        open("explorer.exe", &format!("/select,\"{}\"", exe.display()));
    } else {
        open("explorer.exe", &format!("\"{}\"", game.display()));
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        // The page is the whole window: no title bar, no frame. Maximized,
        // Windows puts the frame past the screen's edge; it is taken back so
        // the page fits the screen.
        WM_NCCALCSIZE if wparam != 0 => {
            // SAFETY: our window; the structure Windows hands us for this message.
            unsafe {
                if IsZoomed(hwnd) != 0 {
                    let params = &mut *(lparam as *mut NCCALCSIZE_PARAMS);
                    let pad = GetSystemMetrics(SM_CXPADDEDBORDER);
                    let (fx, fy) = (GetSystemMetrics(SM_CXFRAME) + pad, GetSystemMetrics(SM_CYFRAME) + pad);
                    let r = &mut params.rgrc[0];
                    r.left += fx;
                    r.right -= fx;
                    r.top += fy;
                    r.bottom -= fy;
                }
            }
            0
        }
        WM_SIZE => {
            fit();
            0
        }
        WM_GETMINMAXINFO => {
            // SAFETY: the structure Windows hands us for this message.
            let info = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            info.ptMinTrackSize.x = s(MIN_W);
            info.ptMinTrackSize.y = s(MIN_H);
            0
        }
        WM_EVENT => {
            // SAFETY: boxed by `poster` for this message.
            let event = unsafe { Box::from_raw(lparam as *mut Event) };
            on_event(*event);
            0
        }
        WM_COUNTED => {
            // SAFETY: boxed by `count` for this message.
            let counted = unsafe { Box::from_raw(lparam as *mut Counted) };
            state(|st| {
                st.counting = false;
                if counted.dxcache.is_some() {
                    st.dxcache = counted.dxcache;
                }
            });
            send_state();
            0
        }
        WM_JOB => {
            // SAFETY: boxed by `on_window` for this message.
            let job = unsafe { Box::from_raw(lparam as *mut Job) };
            job();
            0
        }
        WM_IMPORTED => {
            // SAFETY: boxed by `import_save` for this message.
            let result = unsafe { Box::from_raw(lparam as *mut Imported) };
            imported(*result);
            0
        }
        WM_PAGE => {
            // SAFETY: boxed by `post_page` for this message.
            let text = unsafe { Box::from_raw(lparam as *mut String) };
            on_page(&text);
            0
        }
        WM_DESTROY => {
            VIEW.with(|v| {
                if let Some((controller, _)) = v.borrow_mut().take() {
                    // SAFETY: the live controller, closed once.
                    let _ = unsafe { controller.Close() };
                }
            });
            // SAFETY: ends the message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: everything else as Windows does it.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_larp_package_s_pipelines_are_found_and_copied() {
        let root = std::env::temp_dir().join(format!("opti-pipes-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let larp = root.join(r"larp-v1.2.3\cache\pipelines");
        std::fs::create_dir_all(larp.join(r"blobs-windows-v1-abc\sub")).unwrap();
        std::fs::write(larp.join("created-pipelines.bin"), b"VICPSOS1-records").unwrap();
        std::fs::write(larp.join("created-shaders.bin"), b"VICPSHD1").unwrap();
        std::fs::write(larp.join("drawn-pipelines.txt"), b"k1\n").unwrap();
        std::fs::write(larp.join(r"blobs-windows-v1-abc\sub\one.bin"), b"blob").unwrap();
        // The package's folder, its cache and the pipelines folder itself all lead to it.
        for pick in [root.join("larp-v1.2.3"), root.join(r"larp-v1.2.3\cache"), larp.clone(), root.clone()] {
            assert_eq!(find_pipelines(&pick).as_deref(), Some(larp.as_path()), "from {}", pick.display());
        }
        assert_eq!(find_pipelines(&root.join("nowhere")), None);
        let ours = root.join(r"ours\pipelines");
        copy_pipelines(&larp, &ours, "test").unwrap();
        assert!(has_list(&ours));
        assert_eq!(std::fs::read(ours.join("drawn-pipelines.txt")).unwrap(), b"k1\n");
        assert_eq!(std::fs::read(ours.join(r"blobs-windows-v1-abc\sub\one.bin")).unwrap(), b"blob");
        assert!(!ours.join("quad-pipelines.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_icon_gives_its_256_px_png() {
        let png = icon_png(ICON).expect("a PNG in the icon");
        assert!(png.starts_with(b"\x89PNG"));
        // The PNG header's width: 256.
        assert_eq!(u32::from_be_bytes([png[16], png[17], png[18], png[19]]), 256);
        assert_eq!(icon_png(b"not an icon"), None);
    }

    #[test]
    fn a_clean_test_empties_the_folder_and_keeps_it() {
        let dir = std::env::temp_dir().join(format!("opti-clean-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(r"pipelines\deep")).unwrap();
        std::fs::write(dir.join(r"pipelines\deep\a.bin"), b"abc").unwrap();
        std::fs::write(dir.join("stamp.txt"), b"x").unwrap();
        assert_eq!(remove_contents(&dir), 0);
        assert!(dir.is_dir());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clearing_the_shaders_keeps_the_list_of_what_the_game_creates() {
        let dir = std::env::temp_dir().join(format!("opti-clean-book-{}", std::process::id()));
        let pipelines = dir.join("pipelines");
        std::fs::create_dir_all(dir.join("shaders")).unwrap();
        std::fs::create_dir_all(pipelines.join("blobs")).unwrap();
        for name in KEPT {
            std::fs::write(pipelines.join(name), name.as_bytes()).unwrap();
        }
        std::fs::write(pipelines.join(r"blobs\x.bin"), b"x").unwrap();
        std::fs::write(dir.join(r"shaders\x.dxil"), b"x").unwrap();
        assert_eq!(remove_cache(&dir), 0);
        let mut left: Vec<String> = std::fs::read_dir(&pipelines)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["created-pipelines.bin", "created-shaders.bin", "drawn-pipelines.txt", "quad-pipelines.txt"]);
        assert_eq!(std::fs::read(pipelines.join("created-shaders.bin")).unwrap(), b"created-shaders.bin");
        assert!(!dir.join("shaders").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(esc(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(esc("x\ny"), r#""x\ny""#);
    }
}
