//! Liked / favorite tracks, persisted at `~/.config/island-shell/favorites.json`.
//! MPRIS has no standard like/favorite API, so this is the shell's own list keyed by the
//! cleaned `mpris:title` + `xesam:artist` (case/whitespace insensitive), shared by every player
//! (music and video alike).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LikedTrack {
    pub title: String,
    #[serde(default)]
    pub artist: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    tracks: Vec<LikedTrack>,
}

pub struct Favorites {
    path: PathBuf,
    tracks: Vec<LikedTrack>,
}

fn default_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(format!("{home}/.config/island-shell/favorites.json"))
}

/// Comparison key: trimmed, collapsed whitespace, lower-cased (works for any script).
fn key(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn same(a: &LikedTrack, title: &str, artist: &str) -> bool {
    key(&a.title) == key(title) && key(&a.artist) == key(artist)
}

impl Favorites {
    pub fn load() -> Self {
        Self::load_from(default_path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let mut fav = Favorites {
            path,
            tracks: Vec::new(),
        };
        if let Ok(raw) = std::fs::read_to_string(&fav.path) {
            if let Ok(file) = serde_json::from_str::<File>(&raw) {
                fav.tracks = file.tracks;
            }
        }
        fav
    }

    pub fn is_liked(&self, title: &str, artist: &str) -> bool {
        self.tracks.iter().any(|t| same(t, title, artist))
    }

    /// Toggle the favorite state of `(title, artist)` and save. Returns the new state.
    /// Empty titles are ignored (nothing playing / blank metadata).
    pub fn toggle(&mut self, title: &str, artist: &str) -> bool {
        if title.trim().is_empty() {
            return false;
        }
        if let Some(i) = self.tracks.iter().position(|t| same(t, title, artist)) {
            self.tracks.remove(i);
            self.save();
            false
        } else {
            self.tracks.push(LikedTrack {
                title: title.trim().to_string(),
                artist: artist.trim().to_string(),
            });
            self.save();
            true
        }
    }

    fn save(&self) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let file = File {
            tracks: self.tracks.clone(),
        };
        if let Ok(mut s) = serde_json::to_string_pretty(&file) {
            s.push('\n');
            let tmp = self.path.with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn exists(path: &Path) -> bool {
        path.exists()
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "island-favorites-{}-{}-{name}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn toggle_adds_removes_and_persists() {
        let path = temp_path("roundtrip");
        let mut f = Favorites::load_from(path.clone());
        assert!(!f.is_liked("Song", "Band"));
        assert!(f.toggle("Song", "Band"));
        assert!(f.is_liked("Song", "Band"));
        assert!(exists(&path));

        let reloaded = Favorites::load_from(path.clone());
        assert!(reloaded.is_liked("Song", "Band"));

        let mut again = reloaded;
        assert!(!again.toggle("Song", "Band"));
        assert!(!Favorites::load_from(path.clone()).is_liked("Song", "Band"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn matching_ignores_case_and_extra_whitespace() {
        let path = temp_path("normalize");
        let mut f = Favorites::load_from(path.clone());
        assert!(f.toggle("  Midnight   City ", "M83"));
        assert!(f.is_liked("midnight city", " m83 "));
        assert!(!f.is_liked("midnight city", "other"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn blank_titles_are_not_saved() {
        let path = temp_path("blank");
        let mut f = Favorites::load_from(path.clone());
        assert!(!f.toggle("   ", "Artist"));
        assert!(!f.is_liked("   ", "Artist"));
        assert!(!exists(&path));
    }

    #[test]
    fn bad_files_fall_back_to_empty() {
        let path = temp_path("bad");
        std::fs::write(&path, "not json").unwrap();
        assert!(!Favorites::load_from(path.clone()).is_liked("Song", "Band"));
        let _ = std::fs::remove_file(path);
    }
}
