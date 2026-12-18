//! Desktop-only file access. Project and export logic produce and consume bytes;
//! this is the one place that touches paths and temporary files.

use std::{
    io::Write as _,
    path::{Path, PathBuf},
};

use crate::recovery::Recovery;

use anyhow::{Context as _, Result};

/// Replace `path` with `bytes`. The data is written and synced to a temporary file
/// in the same directory first, so the original is untouched if anything fails.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)
        .with_context(|| format!("Could not replace {}", path.display()))?;
    Ok(())
}

/// What to do with files dropped on the window.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Dropped {
    Open(PathBuf),
    /// Not openable; the message says why, for a notification.
    Reject(String),
}

/// Only a single `.qcd` file opens. Recovery copies are refused so that saving can
/// never write over one.
pub(crate) fn classify_drop(paths: &[PathBuf], recovery: Option<&Recovery>) -> Dropped {
    let reject = |message: &str| Dropped::Reject(message.to_string());
    let [path] = paths else {
        return if paths.is_empty() {
            reject("Nothing to open.")
        } else {
            reject("Drop a single .qcd project file to open it.")
        };
    };
    if path.is_dir() {
        return reject("A folder cannot be opened. Drop a .qcd project file.");
    }
    if recovery.is_some_and(|recovery| recovery.contains(path)) {
        return reject("That is a recovery copy, not a project file.");
    }
    let is_project = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("qcd"));
    if !is_project {
        return reject("Only .qcd project files can be opened.");
    }
    Dropped::Open(path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_qcd_file_is_opened() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("circuit.QCD");
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(classify_drop(&[file.clone()], None), Dropped::Open(file.clone()));

        let rejected = |paths: &[PathBuf]| matches!(classify_drop(paths, None), Dropped::Reject(_));
        assert!(rejected(&[]));
        assert!(rejected(&[file.clone(), file.clone()]));
        assert!(rejected(&[directory.path().to_path_buf()]));
        assert!(rejected(&[directory.path().join("notes.txt")]));
        assert!(rejected(&[directory.path().join("no-extension")]));
    }

    #[test]
    fn a_folder_named_like_a_project_is_still_a_folder() {
        let directory = tempfile::tempdir().unwrap();
        let folder = directory.path().join("looks-like.qcd");
        std::fs::create_dir(&folder).unwrap();
        assert!(matches!(classify_drop(&[folder], None), Dropped::Reject(_)));
    }

    #[test]
    fn recovery_copies_are_refused_even_if_renamed() {
        let directory = tempfile::tempdir().unwrap();
        let recovery = Recovery::new(directory.path().join("recovery"));
        let inside = directory.path().join("recovery").join("renamed.qcd");
        assert!(matches!(classify_drop(&[inside], Some(&recovery)), Dropped::Reject(_)));
    }

    #[test]
    fn writes_and_replaces_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("out.bin");
        write_atomic(&path, b"first").unwrap();
        write_atomic(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn failed_replace_leaves_the_target_untouched_and_no_temp_file() {
        let directory = tempfile::tempdir().unwrap();
        // A non-empty directory cannot be replaced by a file, so persist fails.
        let target = directory.path().join("target");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("child"), b"keep").unwrap();

        let error = write_atomic(&target, b"new").unwrap_err();
        assert!(error.to_string().contains("Could not replace"));
        drop(error);

        assert_eq!(std::fs::read(target.join("child")).unwrap(), b"keep");
        let names: Vec<_> = std::fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1, "temp file left behind: {names:?}");
    }

    #[test]
    fn a_missing_directory_fails_without_creating_anything() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("nope").join("out.bin");
        assert!(write_atomic(&missing, b"new").is_err());
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }
}
