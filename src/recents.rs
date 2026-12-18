//! The "Open Recent" list: a short, de-duplicated, most-recent-first list of project
//! files, persisted as a small versioned JSON file. Pure data; the app wires it to
//! the menu bar.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

pub const MAX_RECENTS: usize = 10;
const VERSION: u32 = 1;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecentFiles {
    paths: Vec<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    files: Vec<String>,
}

impl RecentFiles {
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Moves `path` to the front, dropping any earlier entry for it and the oldest
    /// entries beyond [`MAX_RECENTS`].
    pub fn push(&mut self, path: PathBuf) {
        // Stored as JSON strings, so a path that is not valid UTF-8 could not be kept.
        if path.to_str().is_none() {
            return;
        }
        self.paths.retain(|existing| existing != &path);
        self.paths.insert(0, path);
        self.paths.truncate(MAX_RECENTS);
    }

    /// Returns whether the path was listed.
    pub fn remove(&mut self, path: &Path) -> bool {
        let before = self.paths.len();
        self.paths.retain(|existing| existing != path);
        self.paths.len() != before
    }

    /// Drops entries for which `excluded` holds (such as recovery copies).
    pub fn exclude(&mut self, excluded: impl Fn(&Path) -> bool) {
        self.paths.retain(|path| !excluded(path));
    }

    pub fn clear(&mut self) {
        self.paths.clear();
    }

    pub fn to_json(&self) -> String {
        let stored = Stored {
            version: VERSION,
            files: self.paths.iter().filter_map(|path| path.to_str().map(str::to_owned)).collect(),
        };
        serde_json::to_string_pretty(&stored).expect("a list of strings serializes") + "\n"
    }

    /// Unknown versions and malformed files are errors; callers fall back to an empty list.
    pub fn from_json(text: &str) -> Result<Self> {
        let stored: Stored = serde_json::from_str(text).context("Invalid recent files list")?;
        anyhow::ensure!(stored.version == VERSION, "Unsupported recent files version {}", stored.version);
        let mut list = Self::default();
        // Stored most recent first; pushing in reverse rebuilds it with de-duplication.
        for file in stored.files.into_iter().rev() {
            list.push(PathBuf::from(file));
        }
        Ok(list)
    }

    /// Reads the list; a missing or unreadable file is an empty list.
    pub fn load(file: &Path) -> Self {
        match std::fs::read_to_string(file) {
            Ok(text) => Self::from_json(&text).unwrap_or_else(|error| {
                eprintln!("Ignoring {}: {error:#}", file.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, file: &Path) -> Result<()> {
        if let Some(directory) = file.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(directory)
                .with_context(|| format!("Could not create {}", directory.display()))?;
        }
        crate::file_io::write_atomic(file, self.to_json().as_bytes())
    }
}

/// The form in which a path is stored, so one file is never listed twice under
/// different spellings. Falls back to the path as given when it cannot be resolved.
pub fn normalize(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Menu labels for the paths: the file name, with its folder added when two entries
/// share a file name.
pub fn menu_labels(paths: &[PathBuf]) -> Vec<String> {
    let name = |path: &Path| path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    paths
        .iter()
        .map(|path| {
            let own = name(path);
            if paths.iter().filter(|other| name(other) == own).count() > 1 {
                match path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
                    Some(parent) => format!("{own} \u{2014} {}", parent.display()),
                    None => own,
                }
            } else {
                own
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> PathBuf {
        PathBuf::from(name)
    }

    #[test]
    fn newest_first_and_deduplicated() {
        let mut list = RecentFiles::default();
        list.push(p("/a.qcd"));
        list.push(p("/b.qcd"));
        list.push(p("/a.qcd"));
        assert_eq!(list.paths(), [p("/a.qcd"), p("/b.qcd")]);
    }

    #[test]
    fn keeps_at_most_ten() {
        let mut list = RecentFiles::default();
        for i in 0..15 {
            list.push(p(&format!("/{i}.qcd")));
        }
        assert_eq!(list.paths().len(), MAX_RECENTS);
        assert_eq!(list.paths()[0], p("/14.qcd"));
        assert_eq!(list.paths()[9], p("/5.qcd"));
    }

    #[test]
    fn excluded_and_non_utf8_paths_are_not_listed() {
        let mut list = RecentFiles::default();
        list.push(p("/a.qcd"));
        list.push(p("/recovery/x.qcd"));
        list.exclude(|path| path.starts_with("/recovery"));
        assert_eq!(list.paths(), [p("/a.qcd")]);
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            list.push(PathBuf::from(std::ffi::OsStr::from_bytes(b"/bad\xff.qcd")));
            assert_eq!(list.paths(), [p("/a.qcd")]);
        }
    }

    #[test]
    fn remove_and_clear() {
        let mut list = RecentFiles::default();
        list.push(p("/a.qcd"));
        list.push(p("/b.qcd"));
        assert!(list.remove(&p("/a.qcd")));
        assert!(!list.remove(&p("/a.qcd")));
        assert_eq!(list.paths(), [p("/b.qcd")]);
        list.clear();
        assert!(list.is_empty());
    }

    #[test]
    fn survives_a_round_trip_through_disk() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("config").join("recent.json");
        let mut list = RecentFiles::default();
        list.push(p("/a.qcd"));
        list.push(p("/b.qcd"));
        list.save(&file).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().contains("\"version\": 1"));
        assert_eq!(RecentFiles::load(&file), list);
    }

    #[test]
    fn missing_corrupt_or_future_files_load_empty() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("recent.json");
        assert!(RecentFiles::load(&file).is_empty());
        std::fs::write(&file, "not json").unwrap();
        assert!(RecentFiles::load(&file).is_empty());
        std::fs::write(&file, r#"{"version": 99, "files": ["/a.qcd"]}"#).unwrap();
        assert!(RecentFiles::load(&file).is_empty());
    }

    #[test]
    fn a_hand_edited_file_with_repeats_is_cleaned_on_load() {
        let list = RecentFiles::from_json(r#"{"version":1,"files":["/a","/b","/a"]}"#).unwrap();
        assert_eq!(list.paths(), [p("/a"), p("/b")]);
    }

    #[test]
    fn normalize_resolves_existing_paths_and_keeps_missing_ones() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("a.qcd");
        std::fs::write(&file, "x").unwrap();
        let dotted = directory.path().join(".").join("a.qcd");
        assert_eq!(normalize(&dotted), normalize(&file));
        assert_eq!(normalize(&p("/no/such/file.qcd")), p("/no/such/file.qcd"));
    }

    #[test]
    fn labels_add_the_folder_only_for_clashing_names() {
        let labels = menu_labels(&[p("/x/a.qcd"), p("/y/a.qcd"), p("/x/b.qcd")]);
        assert_eq!(labels, ["a.qcd \u{2014} /x", "a.qcd \u{2014} /y", "b.qcd"]);
    }
}
