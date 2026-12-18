//! Crash recovery: while the circuit has unsaved changes a copy is kept in the app's
//! own data directory, so a crash or kill leaves the work recoverable. The copy is
//! never the user's file and is removed whenever the circuit is saved or discarded.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use anyhow::{Context as _, Result};

use crate::models::CircuitDocument;
use crate::project_file::Project;

/// How long after the first unsaved edit the copy is written. This throttles rather
/// than debounces: continuous editing still writes once per period, and writes never
/// happen more often than that.
pub const AUTOSAVE_DELAY: Duration = Duration::from_secs(5);

/// The extension is not `.qcd`, so the copy cannot be opened or dropped by accident.
const FILE_NAME: &str = "autosave.qcdrecovery";

#[derive(Debug, Clone)]
pub struct Recovery {
    directory: PathBuf,
}

/// What to do about the recovery copy after the circuit's state changed.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Write the current circuit soon.
    Schedule,
    /// The circuit is clean again: remove the copy.
    Clear,
}

/// `file_may_exist`: this session has written a copy that has not been removed.
/// `offer_pending`: a copy from a previous run is waiting for the user's answer, and
/// must not be touched until then.
pub fn step(dirty: bool, file_may_exist: bool, offer_pending: bool) -> Step {
    if offer_pending {
        Step::Nothing
    } else if dirty {
        Step::Schedule
    } else if file_may_exist {
        Step::Clear
    } else {
        Step::Nothing
    }
}

/// Set while the start-up Restore/Discard question is open.
static OFFER_PENDING: AtomicBool = AtomicBool::new(false);

pub fn set_offer_pending(pending: bool) {
    OFFER_PENDING.store(pending, Ordering::SeqCst);
}

/// Quitting removes the copy unless it is still waiting for the user's answer.
pub fn offer_pending() -> bool {
    OFFER_PENDING.load(Ordering::SeqCst)
}

/// Index of the pressed prompt button. GPUI's native macOS prompt reports NSAlert's raw
/// response code (1000 for the first button) while its own prompt reports the index.
pub fn button_index(choice: usize) -> usize {
    if choice >= 1000 { choice - 1000 } else { choice }
}

impl Recovery {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    pub fn default_location() -> Option<Self> {
        crate::app_data::data_dir().map(|dir| Self::new(dir.join("recovery")))
    }

    pub fn file(&self) -> PathBuf {
        self.directory.join(FILE_NAME)
    }

    pub fn exists(&self) -> bool {
        self.file().is_file()
    }

    /// Whether `path` lies inside the recovery directory.
    pub fn contains(&self, path: &Path) -> bool {
        let inside = |dir: &Path, path: &Path| path.starts_with(dir);
        inside(&self.directory, path)
            || match (std::fs::canonicalize(&self.directory), std::fs::canonicalize(path)) {
                (Ok(dir), Ok(path)) => inside(&dir, &path),
                _ => false,
            }
    }

    pub fn write(&self, project: &Project) -> Result<()> {
        std::fs::create_dir_all(&self.directory)
            .with_context(|| format!("Could not create {}", self.directory.display()))?;
        project.write(&self.file())
    }

    pub fn read(&self) -> Result<CircuitDocument> {
        Project::read(&self.file())
    }

    /// Removes the copy; there being none is fine.
    pub fn clear(&self) -> std::io::Result<()> {
        match std::fs::remove_file(self.file()) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CircuitDocument, test_support::lock_ids};

    fn project() -> Project {
        let mut document = CircuitDocument::new(2, 3).unwrap();
        document.set_name("Bell");
        Project::capture(&document)
    }

    #[test]
    fn prompt_answers_are_normalised() {
        assert_eq!((button_index(0), button_index(1)), (0, 1));
        assert_eq!((button_index(1000), button_index(1001)), (0, 1));
    }

    #[test]
    fn dirty_schedules_and_clean_clears_only_what_exists() {
        assert_eq!(step(true, false, false), Step::Schedule);
        assert_eq!(step(true, true, false), Step::Schedule);
        assert_eq!(step(false, true, false), Step::Clear);
        assert_eq!(step(false, false, false), Step::Nothing);
    }

    #[test]
    fn a_waiting_offer_is_never_touched() {
        assert_eq!(step(true, true, true), Step::Nothing);
        assert_eq!(step(false, true, true), Step::Nothing);
    }

    #[test]
    fn writes_reads_and_clears_a_copy() {
        let _ids = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let recovery = Recovery::new(directory.path().join("nested").join("recovery"));
        assert!(!recovery.exists());
        recovery.write(&project()).unwrap();
        assert!(recovery.exists());
        assert_eq!(recovery.read().unwrap().name(), "Bell");
        // A second write replaces the first.
        recovery.write(&project()).unwrap();
        recovery.clear().unwrap();
        assert!(!recovery.exists());
        // Clearing nothing is not an error.
        recovery.clear().unwrap();
    }

    #[test]
    fn a_corrupt_copy_is_an_error_and_can_be_cleared() {
        let directory = tempfile::tempdir().unwrap();
        let recovery = Recovery::new(directory.path().to_path_buf());
        std::fs::write(recovery.file(), "{ truncated").unwrap();
        assert!(recovery.exists());
        assert!(recovery.read().is_err());
        recovery.clear().unwrap();
        assert!(!recovery.exists());
    }

    #[test]
    fn the_copy_is_not_a_project_file_and_lives_in_its_own_directory() {
        let directory = tempfile::tempdir().unwrap();
        let recovery = Recovery::new(directory.path().join("recovery"));
        let file = recovery.file();
        assert_ne!(file.extension().and_then(|e| e.to_str()), Some("qcd"));
        assert!(recovery.contains(&file));
        assert!(!recovery.contains(&directory.path().join("mine.qcd")));
    }

    #[test]
    fn contains_sees_through_dot_segments() {
        let directory = tempfile::tempdir().unwrap();
        let recovery = Recovery::new(directory.path().join("recovery"));
        recovery.write(&{
            let _ids = lock_ids();
            project()
        })
        .unwrap();
        let sneaky = directory.path().join("recovery").join("..").join("recovery").join(FILE_NAME);
        assert!(recovery.contains(&sneaky));
    }

    #[test]
    fn writing_never_touches_other_files() {
        let _ids = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let user_file = directory.path().join("mine.qcd");
        std::fs::write(&user_file, "keep").unwrap();
        let recovery = Recovery::new(directory.path().join("recovery"));
        recovery.write(&project()).unwrap();
        recovery.clear().unwrap();
        assert_eq!(std::fs::read(&user_file).unwrap(), b"keep");
    }
}
