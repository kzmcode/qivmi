//! Small helpers shared by CLI subcommands (terminal styling, prompts, path cleanup).
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::Command;

pub fn bold(s: &str) -> String {
    format!("\x1b[1m{s}\x1b[0m")
}

pub fn warn_style(s: &str) -> String {
    format!("\x1b[1;33m{s}\x1b[0m")
}

pub fn ok_style(s: &str) -> String {
    format!("\x1b[32m{s}\x1b[0m")
}

pub fn err_style(s: &str) -> String {
    format!("\x1b[31m{s}\x1b[0m")
}

/// Print a prominent banner (bold yellow).
pub fn banner(lines: &[&str]) {
    let bar = "=".repeat(60);
    println!("{}", warn_style(&bar));
    for l in lines {
        println!("{}", warn_style(l));
    }
    println!("{}", warn_style(&bar));
}

/// Read one line from stdin (without newline). `None` on EOF.
pub fn read_line() -> Option<String> {
    let mut s = String::new();
    match io::stdin().lock().read_line(&mut s) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(s.trim_end_matches(['\n', '\r']).to_string()),
    }
}

pub fn prompt(msg: &str) -> Option<String> {
    print!("{msg}");
    let _ = io::stdout().flush();
    read_line()
}

pub fn wait_enter(msg: &str) {
    let _ = prompt(msg);
}

/// y/N confirmation (default No).
pub fn confirm(msg: &str) -> bool {
    match prompt(&format!("{msg} [y/N]: ")) {
        Some(s) => matches!(s.trim().to_lowercase().as_str(), "y" | "yes"),
        None => false,
    }
}

/// Open a URL or path with macOS `open`.
pub fn open_url(url: &str) {
    let _ = Command::new("open").arg(url).status();
}

/// Normalize a drag-and-dropped path: trim, strip surrounding quotes, unescape `\ ` etc.
pub fn clean_path(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2 {
        let b = s.as_bytes();
        if (b[0] == b'\'' && b[b.len() - 1] == b'\'') || (b[0] == b'"' && b[b.len() - 1] == b'"') {
            s = &s[1..s.len() - 1];
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some(n) => out.push(n),
                None => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    let out = out.trim().to_string();
    if let Some(rest) = out.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest).to_string_lossy().into_owned();
        }
    }
    out
}

/// Mask a client id: first 6 and last 8 chars kept when long enough.
pub fn mask_client_id(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    if chars.len() <= 14 {
        return "*".repeat(chars.len());
    }
    let head: String = chars[..6].iter().collect();
    let tail: String = chars[chars.len() - 8..].iter().collect();
    format!("{head}...{tail}")
}

/// `qivmi-` + 6 random lowercase alphanumerics.
pub fn random_project_id() -> String {
    use rand::Rng;
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::thread_rng();
    let suffix: String = (0..6).map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char).collect();
    format!("qivmi-{suffix}")
}

/// Locate an executable in PATH or the given extra directories.
pub fn find_executable(name: &str, extra_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend(extra_dirs.iter().cloned());
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

pub fn find_gcloud() -> Option<PathBuf> {
    let mut extra = vec![PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")];
    if let Some(h) = dirs::home_dir() {
        extra.push(h.join("google-cloud-sdk/bin"));
    }
    find_executable("gcloud", &extra)
}

pub fn user_apps_bundle() -> PathBuf {
    dirs::home_dir().expect("no home dir").join("Applications/Qivmi.app")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_path_variants() {
        assert_eq!(clean_path("  /a/b.json \n"), "/a/b.json");
        assert_eq!(clean_path("'/a/my file.json'"), "/a/my file.json");
        assert_eq!(clean_path("\"/a/my file.json\""), "/a/my file.json");
        assert_eq!(clean_path("/Users/me/Downloads/client\\ secret\\ 1.json "), "/Users/me/Downloads/client secret 1.json");
    }

    #[test]
    fn mask() {
        assert_eq!(mask_client_id("123456789012-abcdefghijklmnop.apps.googleusercontent.com"), "123456...tent.com");
        assert_eq!(mask_client_id("short"), "*****");
    }

    #[test]
    fn project_id_shape() {
        let id = random_project_id();
        assert!(id.starts_with("qivmi-") && id.len() == 12);
        assert!(id[6..].chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
    }
}
