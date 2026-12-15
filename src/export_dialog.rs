use std::path::{Path, PathBuf};

use anyhow::Result;
use futures_channel::oneshot;
use gpui_kit::{App, Window};

type SaveSelection = oneshot::Receiver<Result<Option<PathBuf>>>;

pub(crate) fn prompt(window: &Window, cx: &App, directory: &Path, filename: &str) -> SaveSelection {
    #[cfg(target_os = "macos")]
    if let Some(selection) = macos::prompt_sheet(window, directory, filename) {
        return selection;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;

    cx.prompt_for_new_path(directory, Some(filename))
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        cell::Cell,
        os::unix::ffi::OsStrExt as _,
        path::{Path, PathBuf},
    };

    use anyhow::{Context as _, anyhow};
    use block2::RcBlock;
    use futures_channel::oneshot;
    use gpui_kit::Window;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSModalResponse, NSModalResponseCancel, NSModalResponseOK, NSSavePanel, NSView,
    };
    use objc2_foundation::{NSProcessInfo, NSString, NSURL};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::SaveSelection;

    pub(super) fn prompt_sheet(
        window: &Window,
        directory: &Path,
        filename: &str,
    ) -> Option<SaveSelection> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        let (send, receive) = oneshot::channel();
        let Some(marker) = MainThreadMarker::new() else {
            let _ = send.send(Err(anyhow!("The save sheet must open on the main thread.")));
            return Some(receive);
        };
        // SAFETY: An AppKit window handle provides a live NSView for the lifetime
        // of the borrowed GPUI window. This code accesses it on the main thread.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let Some(owner) = view.window() else {
            let _ = send.send(Err(anyhow!("The editor window is unavailable.")));
            return Some(receive);
        };

        let panel = NSSavePanel::savePanel(marker);
        panel.setDirectoryURL(NSURL::from_directory_path(directory).as_deref());
        panel.setNameFieldStringValue(&NSString::from_str(filename));

        let send = Cell::new(Some(send));
        let completion = RcBlock::new({
            let panel = panel.clone();
            move |response: NSModalResponse| {
                let Some(send) = send.take() else { return };
                let selection = match response {
                    response if response == NSModalResponseOK => panel
                        .URL()
                        .filter(|url| url.isFileURL())
                        .and_then(|url| url.to_file_path())
                        .map(normalize_path)
                        .map(Some)
                        .context("The save sheet did not return a file path."),
                    response if response == NSModalResponseCancel => Ok(None),
                    _ => Err(anyhow!("macOS could not open the save sheet.")),
                };
                let _ = send.send(selection);
            }
        });
        panel.beginSheetModalForWindow_completionHandler(&owner, &completion);
        Some(receive)
    }

    // Match GPUI's workaround for macOS adding a partial duplicate extension.
    fn normalize_path(mut path: PathBuf) -> PathBuf {
        if NSProcessInfo::processInfo()
            .operatingSystemVersion()
            .majorVersion
            >= 15
            && let Some(filename) = path.file_name()
            && let [_, extension, duplicate] = filename
                .as_bytes()
                .split(|byte| *byte == b'.')
                .collect::<Vec<_>>()
                .as_slice()
            && extension.starts_with(duplicate)
        {
            path.set_extension("");
        }
        path
    }
}
