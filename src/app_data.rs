//! Where the desktop app keeps its own small files (the recent-files list and the
//! crash-recovery copy). Nothing outside this directory is ever written by them.

use std::{ffi::OsString, path::PathBuf};

const APP_DIR: &str = "QCDesigner";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Os {
    Mac,
    Windows,
    Other,
}

impl Os {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Other
        }
    }
}

/// The per-user data directory of the app, or `None` when the environment gives no home.
pub fn data_dir() -> Option<PathBuf> {
    data_dir_for(Os::current(), |name| std::env::var_os(name))
}

/// `env` looks up an environment variable; empty values count as unset.
pub fn data_dir_for(os: Os, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name: &str| env(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let base = match os {
        Os::Mac => var("HOME")?.join("Library").join("Application Support"),
        Os::Windows => var("APPDATA")?,
        Os::Other => match var("XDG_DATA_HOME").filter(|dir| dir.is_absolute()) {
            Some(dir) => dir,
            None => var("HOME")?.join(".local").join("share"),
        },
    };
    Some(base.join(APP_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| OsString::from(value))
    }

    #[test]
    fn picks_the_platform_directory() {
        assert_eq!(
            data_dir_for(Os::Mac, env(&[("HOME", "/Users/a")])),
            Some(PathBuf::from("/Users/a/Library/Application Support/QCDesigner"))
        );
        assert_eq!(
            data_dir_for(Os::Windows, env(&[("APPDATA", "C:\\Roaming")])),
            Some(PathBuf::from("C:\\Roaming").join("QCDesigner"))
        );
        assert_eq!(
            data_dir_for(Os::Other, env(&[("HOME", "/home/a")])),
            Some(PathBuf::from("/home/a/.local/share/QCDesigner"))
        );
        // An absolute path on every platform ("/data" has no drive letter on Windows).
        let absolute = std::env::temp_dir();
        let absolute_text = absolute.to_str().unwrap();
        assert_eq!(
            data_dir_for(Os::Other, env(&[("HOME", "/home/a"), ("XDG_DATA_HOME", absolute_text)])),
            Some(absolute.join("QCDesigner"))
        );
    }

    #[test]
    fn missing_or_empty_variables_give_no_directory() {
        assert_eq!(data_dir_for(Os::Mac, env(&[])), None);
        assert_eq!(data_dir_for(Os::Mac, env(&[("HOME", "")])), None);
        // A relative XDG_DATA_HOME is ignored, per the XDG specification.
        assert_eq!(
            data_dir_for(Os::Other, env(&[("HOME", "/h"), ("XDG_DATA_HOME", "rel")])),
            Some(PathBuf::from("/h/.local/share/QCDesigner"))
        );
    }
}
