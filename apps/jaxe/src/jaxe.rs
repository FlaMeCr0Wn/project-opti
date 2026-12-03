//! jaxe's D3D12 runtime (the repository's `d3d12/`, built as `jaxe.exe`).
//!
//! Its settings are `JAXE_*`. Scripts written for the jaxe runtime this code grew from (GPL-3.0)
//! name them `JAXE_*`: such a name still works, standing for `JAXE_*` where that
//! is not set itself.

/// The `JAXE_` settings to set for the environment `vars`: one per `JAXE_X` whose `JAXE_X` is not set.
pub fn settings_names<I>(vars: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (String, String)>,
{
    let vars: Vec<(String, String)> = vars.into_iter().collect();
    let set: std::collections::HashSet<&str> = vars.iter().map(|(k, _)| k.as_str()).collect();
    let mut out: Vec<(String, String)> = vars
        .iter()
        .filter_map(|(k, v)| {
            let rest = k.strip_prefix(OLD_PREFIX)?;
            if rest.is_empty() {
                return None;
            }
            let name = format!("JAXE_{rest}");
            (!set.contains(name.as_str())).then(|| (name, v.clone()))
        })
        .collect();
    out.sort();
    out
}

/// The prefix the older scripts use (assembled so the rebrand script does not rewrite it).
const OLD_PREFIX: &str = concat!("VIC", "TORY_");

/// Applies [`settings_names`] to this process, and returns the `JAXE_` names it set. Called first thing in
/// `main`, before any thread starts.
pub fn apply_settings_names() -> Vec<String> {
    let mut set = Vec::new();
    for (k, v) in settings_names(std::env::vars()) {
        // SAFETY: called at the start of `main`, before the runtime starts any thread, so nothing reads the
        // environment concurrently.
        unsafe { std::env::set_var(&k, v) };
        set.push(k);
    }
    set
}

/// The most of a value [`settings_line`] shows.
const SHOWN: usize = 120;

/// The line `run` logs at start: every `JAXE_` setting of `vars`, sorted, as `NAME=value`, so that a run's log
/// says what it ran with. A value with any character other than letters, digits, space and `._,:+=*-` (a folder,
/// which names the user, a file, a command line) shows only its length; one longer than [`SHOWN`] is cut. The
/// names in `renamed` came from an older name ([`apply_settings_names`]) and say so.
pub fn settings_line<I>(vars: I, renamed: &[String]) -> String
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut set: Vec<(String, String)> = vars.into_iter().filter(|(k, _)| k.starts_with("JAXE_")).collect();
    if set.is_empty() {
        return "no JAXE_ settings".to_owned();
    }
    set.sort();
    let shown: Vec<String> = set
        .iter()
        .map(|(k, v)| {
            let n = v.chars().count();
            let plain = v.chars().all(|c| c.is_ascii_alphanumeric() || " ._,:+=*-".contains(c));
            let value = if !plain {
                format!("<hidden, {n} chars>")
            } else if n > SHOWN {
                format!("{}... ({n} chars)", v.chars().take(SHOWN).collect::<String>())
            } else {
                v.clone()
            };
            let from = match k.strip_prefix("JAXE_") {
                Some(rest) if renamed.contains(k) => format!(" (from {OLD_PREFIX}{rest})"),
                _ => String::new(),
            };
            format!("{k}={value}{from}")
        })
        .collect();
    format!("{} JAXE_ settings: {}", set.len(), shown.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn old(rest: &str) -> String {
        format!("{OLD_PREFIX}{rest}")
    }

    #[test]
    fn older_names_stand_for_jaxe_ones() {
        let got = settings_names(vec![(old("RENDER_SCALE"), "0.5".into()), ("PATH".into(), "x".into())]);
        assert_eq!(got, vars(&[("JAXE_RENDER_SCALE", "0.5")]));
    }

    #[test]
    fn jaxe_name_wins() {
        let got = settings_names(vec![(old("RELAY"), "1".into()), ("JAXE_RELAY".into(), "2".into())]);
        assert!(got.is_empty());
    }

    #[test]
    fn bare_prefix_is_ignored() {
        assert!(settings_names(vec![(old(""), "1".into())]).is_empty());
    }

    #[test]
    fn the_settings_line_lists_jaxe_settings_in_order() {
        let line = settings_line(
            vars(&[("PATH", "x"), ("JAXE_RELAY", "2"), ("JAXE_AB", "4,JAXE_X"), ("RUST_LOG", "info")]),
            &[],
        );
        assert_eq!(line, "2 JAXE_ settings: JAXE_AB=4,JAXE_X JAXE_RELAY=2");
        assert_eq!(settings_line(vars(&[("PATH", "x")]), &[]), "no JAXE_ settings");
    }

    #[test]
    fn the_settings_line_hides_folders_and_files() {
        let line = settings_line(
            vars(&[
                ("JAXE_GAME_DIR", r"C:\Users\someone\game"),
                ("JAXE_DLSS_DIR", r"\\server\share\dlss"),
                ("JAXE_CAPTURE", "/home/someone/capture"),
                ("JAXE_KEYS", "5:Enter,10-20:W"),
            ]),
            &[],
        );
        assert_eq!(
            line,
            "4 JAXE_ settings: JAXE_CAPTURE=<hidden, 21 chars> JAXE_DLSS_DIR=<hidden, 19 chars> \
             JAXE_GAME_DIR=<hidden, 21 chars> JAXE_KEYS=5:Enter,10-20:W"
        );
        assert!(!line.contains("someone"));
    }

    #[test]
    fn the_settings_line_cuts_long_values_and_names_older_names() {
        let long = "1,".repeat(100);
        let line = settings_line(
            vec![("JAXE_LONG".to_owned(), long.clone()), ("JAXE_RELAY".to_owned(), "1".to_owned())],
            &["JAXE_RELAY".to_owned()],
        );
        assert_eq!(
            line,
            format!("2 JAXE_ settings: JAXE_LONG={}... (200 chars) JAXE_RELAY=1 (from {})", &long[..120], old("RELAY"))
        );
    }
}
