//! Desktop-only file access. Project and export logic produce and consume bytes;
//! this is the one place that touches paths and temporary files.

use std::{io::Write as _, path::Path};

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

#[cfg(test)]
mod tests {
    use super::*;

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
