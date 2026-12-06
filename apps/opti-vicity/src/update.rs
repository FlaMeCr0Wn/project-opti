//! The launcher's updates, from this repository's GitHub releases: at start it asks GitHub's API
//! for the releases, and the newest one tagged `v<version>` (the old `v1.7.0-<commit>` form too),
//! not a draft nor a pre-release, with an `opti-vicity.exe` newer than this one is offered. Taken,
//! that exe is fetched beside this one, checked by the size and SHA-256 GitHub gives for it, put
//! in this one's place (a running exe can be renamed, not overwritten: this one becomes `.old`)
//! and started with `--updated`, which waits for this one to close; it deletes the `.old`.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::settings::t;
use crate::work::{self, Event};

/// This launcher's version (its own in `apps/opti-vicity/Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/FlaMeCr0Wn/project-opti/releases?per_page=30";
/// Where a release's files are: an exe from anywhere else is not taken.
const DOWNLOADS: &str = "https://github.com/FlaMeCr0Wn/project-opti/releases/download/";
const ASSET: &str = "opti-vicity.exe";
/// The argument the updated launcher is started with.
pub const UPDATED: &str = "--updated";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// `2.0.1`.
    pub version: String,
    url: String,
    size: u64,
    sha256: String,
}

/// The newest release newer than this launcher, if any (Err: GitHub could not be asked).
pub fn check() -> Result<Option<Release>, String> {
    let json = work::quiet(Command::new(work::system_tool("curl.exe")).args([
        "--location",
        "--fail",
        "--silent",
        "--show-error",
        "--max-time",
        "20",
        "--user-agent",
        "opti-vicity",
        "--header",
        "Accept: application/vnd.github+json",
        API,
    ]))?;
    Ok(newest(&json, VERSION))
}

/// Of GitHub's list of releases (`json`), the newest offering an exe newer than `current`.
fn newest(json: &str, current: &str) -> Option<Release> {
    let current = version(current)?;
    let list = Json::parse(json)?;
    list.items()?.iter().filter_map(release).filter(|(v, _)| *v > current).max_by_key(|(v, _)| *v).map(|(_, r)| r)
}

fn release(r: &Json) -> Option<([u32; 3], Release)> {
    if r.get("draft")?.boolean()? || r.get("prerelease")?.boolean()? {
        return None;
    }
    let v = version(r.get("tag_name")?.text()?.strip_prefix('v')?)?;
    let asset = r.get("assets")?.items()?.iter().find(|a| a.get("name").and_then(Json::text) == Some(ASSET))?;
    let url = asset.get("browser_download_url")?.text()?;
    let sha256 = asset.get("digest")?.text()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    if !url.starts_with(DOWNLOADS) || sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let size = asset.get("size")?.number()?;
    (size >= 1.0).then_some(())?;
    Some((v, Release { version: format!("{}.{}.{}", v[0], v[1], v[2]), url: url.to_owned(), size: size as u64, sha256 }))
}

/// `2.0.1`, `2.0.1-abc1234` or `1.1-5122886` as three numbers (a missing one is 0).
fn version(text: &str) -> Option<[u32; 3]> {
    let core = text.split(['-', '+']).next()?;
    let mut v = [0; 3];
    let mut parts = core.split('.');
    for (i, part) in parts.by_ref().take(3).enumerate() {
        v[i] = part.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}

fn exe_paths() -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok((exe.with_extension("exe.part"), exe.with_extension("exe.old"), exe))
}

/// Fetches `release`'s exe and puts it in this one's place; the path to start.
pub fn apply(release: &Release, post: &impl Fn(Event)) -> Result<PathBuf, String> {
    let (part, old, exe) = exe_paths()?;
    post(Event::Phase(format!("{} {}", t("Baixando a versão", "Getting version"), release.version)));
    work::download(&release.url, &part, (0, release.size), post)?;
    let good = std::fs::metadata(&part).is_ok_and(|m| m.len() == release.size)
        && work::sha256(&part).is_ok_and(|h| h == release.sha256);
    if !good {
        let _ = std::fs::remove_file(&part);
        return Err(t("o arquivo baixado não é o esperado", "the file fetched is not the one expected").to_owned());
    }
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(&exe, &old) {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{} ({e})", t("sem permissão para trocar o launcher nesta pasta", "no permission to replace the launcher in this folder")));
    }
    if let Err(e) = std::fs::rename(&part, &exe) {
        let _ = std::fs::rename(&old, &exe);
        let _ = std::fs::remove_file(&part);
        return Err(e.to_string());
    }
    Ok(exe)
}

/// Starts the updated launcher (it waits for this one to close).
pub fn restart(exe: &Path) -> Result<(), String> {
    Command::new(exe).arg(UPDATED).spawn().map(drop).map_err(|e| e.to_string())
}

/// Deletes what an update left: the old exe (once its process has ended) and a fetch cut short.
pub fn tidy() {
    let Ok((part, old, _)) = exe_paths() else { return };
    let _ = std::fs::remove_file(&part);
    if !old.exists() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..40 {
            if std::fs::remove_file(&old).is_ok() || !old.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
}

/// Just enough JSON for GitHub's answer.
#[derive(Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn parse(text: &str) -> Option<Json> {
        let mut p = Parser { s: text.as_bytes(), i: 0 };
        let v = p.value()?;
        p.space();
        (p.i == p.s.len()).then_some(v)
    }
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn items(&self) -> Option<&[Json]> {
        if let Json::Arr(a) = self { Some(a) } else { None }
    }
    fn text(&self) -> Option<&str> {
        if let Json::Str(s) = self { Some(s) } else { None }
    }
    fn boolean(&self) -> Option<bool> {
        if let Json::Bool(b) = self { Some(*b) } else { None }
    }
    fn number(&self) -> Option<f64> {
        if let Json::Num(n) = self { Some(*n) } else { None }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }
    fn eat(&mut self, word: &str) -> bool {
        let ok = self.s[self.i..].starts_with(word.as_bytes());
        if ok {
            self.i += word.len();
        }
        ok
    }
    fn value(&mut self) -> Option<Json> {
        self.space();
        match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut fields = Vec::new();
                self.space();
                if self.eat("}") {
                    return Some(Json::Obj(fields));
                }
                loop {
                    self.space();
                    let key = self.string()?;
                    self.space();
                    self.eat(":").then_some(())?;
                    fields.push((key, self.value()?));
                    self.space();
                    if self.eat("}") {
                        return Some(Json::Obj(fields));
                    }
                    self.eat(",").then_some(())?;
                }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.space();
                if self.eat("]") {
                    return Some(Json::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    self.space();
                    if self.eat("]") {
                        return Some(Json::Arr(items));
                    }
                    self.eat(",").then_some(())?;
                }
            }
            b'"' => self.string().map(Json::Str),
            b't' => self.eat("true").then_some(Json::Bool(true)),
            b'f' => self.eat("false").then_some(Json::Bool(false)),
            b'n' => self.eat("null").then_some(Json::Null),
            _ => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c)) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok().map(Json::Num)
            }
        }
    }
    fn string(&mut self) -> Option<String> {
        self.eat("\"").then_some(())?;
        let mut out = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let hex = |p: &mut Self| {
                                let h = std::str::from_utf8(p.s.get(p.i..p.i + 4)?).ok()?;
                                p.i += 4;
                                u32::from_str_radix(h, 16).ok()
                            };
                            let mut code = hex(self)?;
                            if (0xd800..0xdc00).contains(&code) && self.eat("\\u") {
                                let low = hex(self)?;
                                code = 0x10000 + ((code - 0xd800) << 10) + (low.wrapping_sub(0xdc00) & 0x3ff);
                            }
                            char::from_u32(code).unwrap_or('\u{fffd}')
                        }
                        other => other as char,
                    };
                    let mut buf = [0; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "f47adcb6aab139d160cecb59342ce77f1840cbc9f5229b53d7cac8e6b81707e4";

    fn rel(tag: &str, pre: bool, asset: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","draft":false,"prerelease":{pre},"body":"a \"quoted\" note\né","assets":[{asset}]}}"#
        )
    }
    fn exe(tag: &str) -> String {
        format!(
            r#"{{"name":"opti-vicity.exe","size":31457280,"digest":"sha256:{HASH}","browser_download_url":"{DOWNLOADS}{tag}/opti-vicity.exe"}}"#
        )
    }

    #[test]
    fn versions_are_read_from_tags() {
        assert_eq!(version("2.0.1"), Some([2, 0, 1]));
        assert_eq!(version("1.7.0-ec39d90"), Some([1, 7, 0]));
        assert_eq!(version("1.1-5122886"), Some([1, 1, 0]));
        assert_eq!(version("1.3.1-wip-155f9b0"), Some([1, 3, 1]));
        assert_eq!(version("arte"), None);
        assert_eq!(version(""), None);
        assert_eq!(version("1.2.3.4"), None);
        assert!(version(VERSION).is_some());
    }

    #[test]
    fn the_newest_release_with_an_exe_is_offered() {
        let list = format!(
            "[{},{},{},{},{}]",
            rel("v2.1.0-aaaaaaa", true, &exe("v2.1.0-aaaaaaa")),
            rel("shaders-2026-12-06", false, r#"{"name":"shader-replace.zip","size":5,"digest":null,"browser_download_url":"x"}"#),
            rel("v2.0.2-bbbbbbb", false, &exe("v2.0.2-bbbbbbb")),
            rel("v2.0.9-ccccccc", false, ""),
            rel("v1.7.0-ec39d90", false, &exe("v1.7.0-ec39d90")),
        );
        let r = newest(&list, "2.0.0").expect("an update");
        assert_eq!(r.version, "2.0.2");
        assert_eq!(r.size, 31_457_280);
        assert_eq!(r.sha256, HASH);
        assert!(r.url.ends_with("/v2.0.2-bbbbbbb/opti-vicity.exe"));
        assert_eq!(newest(&list, "2.0.2"), None);
        assert_eq!(newest(&list, "3.0.0"), None);
    }

    #[test]
    fn an_exe_from_elsewhere_or_without_a_digest_is_not_taken() {
        let elsewhere = exe("v9.0.0").replace(DOWNLOADS, "https://example.com/");
        assert_eq!(newest(&format!("[{}]", rel("v9.0.0", false, &elsewhere)), "2.0.0"), None);
        let no_digest = exe("v9.0.0").replace(&format!("\"sha256:{HASH}\""), "null");
        assert_eq!(newest(&format!("[{}]", rel("v9.0.0", false, &no_digest)), "2.0.0"), None);
        assert_eq!(newest("not json", "2.0.0"), None);
        assert_eq!(newest(r#"{"message":"API rate limit exceeded"}"#, "2.0.0"), None);
    }

    #[test]
    fn json_strings_and_numbers_are_read() {
        let v = Json::parse(r#" {"a":"x\"y\\zé😀","b":[1,-2.5e1,true,null],"c":{}} "#).unwrap();
        assert_eq!(v.get("a").and_then(Json::text), Some("x\"y\\zé😀"));
        let b = v.get("b").and_then(Json::items).unwrap();
        assert_eq!(b[1].number(), Some(-25.0));
        assert_eq!(b[2].boolean(), Some(true));
        assert_eq!(b[3], Json::Null);
        assert_eq!(Json::parse("[1,]"), None);
    }
}

#[cfg(test)]
mod real_answer {
    /// GitHub's real list, saved to a file: `OPTI_RELEASES_JSON=<file> cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn githubs_own_answer_is_read() {
        let json = std::fs::read_to_string(std::env::var("OPTI_RELEASES_JSON").unwrap()).unwrap();
        let r = super::newest(&json, "1.6.0").expect("v1.7.0 offered over 1.6.0");
        eprintln!("{r:?}");
        assert_eq!(r.version, "1.7.0");
        assert_eq!(super::newest(&json, "2.0.0"), None);
    }
}
