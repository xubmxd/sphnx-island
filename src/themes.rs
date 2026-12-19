//! Cursor theme installer: fetches a local/remote archive, extracts the theme folder and copies
//! it into `~/.local/share/icons`. Runs off the UI thread and reports back through calloop.

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeType {
    Cursor,
    Icon,
    Gtk,
}

impl ThemeType {
    pub fn label(self) -> &'static str {
        match self {
            ThemeType::Cursor => "cursor",
            ThemeType::Icon => "icon",
            ThemeType::Gtk => "GTK",
        }
    }
}

pub enum ThemeMsg {
    Done {
        ok: bool,
        kind: ThemeType,
        theme: String,
        message: String,
    },
}

fn spawn<F: FnOnce() + Send + 'static>(f: F) {
    let _ = std::thread::Builder::new()
        .name("theme-install".into())
        .spawn(f);
}

fn run(prog: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .output()
        .map_err(|e| format!("{prog}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().last().unwrap_or("failed").trim();
        Err(format!("{prog}: {line}"))
    }
}

pub fn archive_stem(spec: &str) -> String {
    let last = spec.rsplit('/').next().unwrap_or(spec);
    let last = last.split(['?', '#']).next().unwrap_or(last);
    let lower = last.to_lowercase();
    for suffix in [".tar.gz", ".tar.xz", ".tar.bz2", ".tgz", ".zip", ".tar"] {
        if lower.ends_with(suffix) && last.len() > suffix.len() {
            return last[..last.len() - suffix.len()].to_string();
        }
    }
    last.to_string()
}

fn clean_theme_name(name: &str) -> String {
    let name = name.trim();
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') {
            out.push(c);
        } else {
            out.push('-');
        }
    }
    let out = out.trim_matches('.').trim().to_string();
    if out.is_empty() {
        "custom-cursor".to_string()
    } else {
        out
    }
}

fn is_https(spec: &str) -> bool {
    spec.starts_with("http://") || spec.starts_with("https://")
}

fn is_theme_dir(p: &Path) -> bool {
    p.join("cursors").is_dir()
        || p.join("gtk-2.0").is_dir()
        || p.join("gtk-3.0").is_dir()
        || p.join("gtk-4.0").is_dir()
        || p.join("index.theme").is_file()
}

fn detect_kind(root: &Path) -> ThemeType {
    if root.join("cursors").is_dir() {
        ThemeType::Cursor
    } else if root.join("gtk-2.0").is_dir()
        || root.join("gtk-3.0").is_dir()
        || root.join("gtk-4.0").is_dir()
    {
        ThemeType::Gtk
    } else {
        ThemeType::Icon
    }
}

fn find_theme_root(dir: &Path) -> Option<(PathBuf, String)> {
    let mut candidates = Vec::new();
    fn walk(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
        if depth > 5 {
            return;
        }
        if is_theme_dir(dir) {
            out.push(dir.to_path_buf());
            return;
        }
        let Ok(rd) = fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && !e.file_name().to_string_lossy().starts_with('.') {
                walk(&p, depth + 1, out);
            }
        }
    }
    walk(dir, 0, &mut candidates);
    candidates.sort_by_key(|p| {
        (
            p.components().count(),
            p.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
        )
    });
    for p in &candidates {
        if p.join("index.theme").is_file() || p.join("cursors").is_dir() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                return Some((p.clone(), clean_theme_name(name)));
            }
        }
    }
    candidates.into_iter().next().and_then(|p| {
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(clean_theme_name)
            .unwrap_or_else(|| "custom-theme".to_string());
        Some((p, name))
    })
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("create {}: {e}", dst.display()))?;
    let rd = fs::read_dir(src).map_err(|e| format!("read {}: {e}", src.display()))?;
    for e in rd.flatten() {
        let from = e.path();
        let to = dst.join(e.file_name());
        let ft = fs::symlink_metadata(&from).map_err(|e| e.to_string())?;
        if ft.file_type().is_symlink() {
            let target = fs::read_link(&from).map_err(|e| e.to_string())?;
            let _ = symlink(target, &to);
        } else if ft.is_dir() {
            copy_dir_all(&from, &to)?;
        } else {
            fs::copy(&from, &to)
                .map(|_| ())
                .map_err(|e| format!("copy {}: {e}", from.display()))?;
        }
    }
    Ok(())
}

fn extract(archive: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let a = archive.to_string_lossy().to_string();
    let d = dest.to_string_lossy().to_string();
    let lower = archive
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if lower.ends_with(".zip") {
        run("unzip", &["-q", "-o", &a, "-d", &d])
    } else {
        run("tar", &["-xf", &a, "-C", &d])
    }
}

fn install_inner(spec: &str) -> Result<(ThemeType, String), String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Err("empty path or URL".into());
    }
    let pid = std::process::id();
    let tmp = std::env::temp_dir().join(format!("island-theme-{pid}"));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;

    let result = (|| -> Result<(ThemeType, String), String> {
        let (root, name) = if is_https(spec) {
            let dl = tmp.join("download.archive");
            let dl_s = dl.to_string_lossy().to_string();
            if run(
                "curl",
                &["-L", "--fail", "--max-time", "90", "-sS", "-o", &dl_s, spec],
            )
            .is_err()
                && run("wget", &["-q", "-O", &dl_s, spec]).is_err()
            {
                return Err("download failed (curl / wget)".into());
            }
            let dir = tmp.join("extract");
            extract(&dl, &dir)?;
            let fallback = clean_theme_name(&archive_stem(spec));
            find_theme_root(&dir)
                .ok_or_else(|| "no cursors, gtk-3.0/4.0 or index.theme in archive".to_string())
                .map(|(p, n)| {
                    let n = if n == "extract" { fallback.clone() } else { n };
                    (p, n)
                })?
        } else {
            let path = PathBuf::from(crate::config::expand(spec));
            if !path.exists() {
                return Err(format!("path not found: {}", path.display()));
            }
            if path.is_dir() {
                if path.join("cursors").is_dir() {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(clean_theme_name)
                        .unwrap_or_else(|| "custom-cursor".to_string());
                    (path, name)
                } else {
                    find_theme_root(&path)
                        .ok_or_else(|| "no cursors, gtk-3.0/4.0 or index.theme found".to_string())?
                }
            } else {
                let dir = tmp.join("extract");
                extract(&path, &dir)?;
                let fallback = clean_theme_name(&archive_stem(spec));
                find_theme_root(&dir)
                    .ok_or_else(|| "no cursors, gtk-3.0/4.0 or index.theme in archive".to_string())
                    .map(|(p, n)| {
                        let n = if n == "extract" { fallback.clone() } else { n };
                        (p, n)
                    })?
            }
        };

        let kind = detect_kind(&root);
        let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
        let base = match kind {
            ThemeType::Cursor | ThemeType::Icon => PathBuf::from(home).join(".local/share/icons"),
            ThemeType::Gtk => PathBuf::from(home).join(".local/share/themes"),
        };
        fs::create_dir_all(&base).map_err(|e| e.to_string())?;
        let dest = base.join(&name);
        if dest.exists() {
            fs::remove_dir_all(&dest).map_err(|e| format!("replace {}: {e}", dest.display()))?;
        }
        copy_dir_all(&root, &dest)?;
        Ok((kind, name))
    })();

    let _ = fs::remove_dir_all(&tmp);
    result
}

pub fn install_theme(tx: Sender<ThemeMsg>, spec: String) {
    spawn(move || {
        let msg = match install_inner(&spec) {
            Ok((kind, theme)) => ThemeMsg::Done {
                ok: true,
                kind,
                message: String::new(),
                theme,
            },
            Err(message) => ThemeMsg::Done {
                ok: false,
                kind: ThemeType::Cursor,
                theme: String::new(),
                message,
            },
        };
        let _ = tx.send(msg);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_archive_extensions_and_query_strings() {
        assert_eq!(
            archive_stem("https://example.com/Bibata-Modern-Ice.tar.gz?download=1"),
            "Bibata-Modern-Ice"
        );
        assert_eq!(archive_stem("/tmp/MyTheme.zip"), "MyTheme");
        assert_eq!(archive_stem("cursor-theme"), "cursor-theme");
    }

    #[test]
    fn sanitizes_theme_directory_names() {
        assert_eq!(clean_theme_name("Bibata Modern/ Ice"), "Bibata Modern- Ice");
        assert_eq!(clean_theme_name("  "), "custom-cursor");
    }
    #[test]
    fn detects_cursor_icon_and_gtk_theme_roots() {
        let base = std::env::temp_dir().join(format!("island-theme-detect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let cursor = base.join("Bibata");
        fs::create_dir_all(cursor.join("cursors")).unwrap();
        let icon = base.join("Papirus");
        fs::create_dir_all(icon.join("48x48")).unwrap();
        fs::write(icon.join("index.theme"), "[Icon Theme]\n").unwrap();
        let gtk = base.join("Graphite");
        fs::create_dir_all(gtk.join("gtk-3.0")).unwrap();
        fs::create_dir_all(gtk.join("gtk-4.0")).unwrap();
        assert_eq!(detect_kind(&cursor), ThemeType::Cursor);
        assert_eq!(detect_kind(&icon), ThemeType::Icon);
        assert_eq!(detect_kind(&gtk), ThemeType::Gtk);
        assert!(find_theme_root(&base).is_some());
        let _ = fs::remove_dir_all(&base);
    }

}
