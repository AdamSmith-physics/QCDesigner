//! Keeps unsaved work from being lost when the app is closed by a route the File menu
//! does not cover: the window's close button is handled in `RootView`, Dock > Quit and
//! logout on macOS here, and closing or reloading the tab on the web.

use gpui_kit::*;

/// What to do with a request to close the window.
#[derive(Debug, PartialEq, Eq)]
pub enum Close {
    /// Nothing to lose: close.
    Allow,
    /// Unsaved changes: keep the window and ask first.
    Prompt,
}

pub fn close_decision(unsaved: bool) -> Close {
    if unsaved { Close::Prompt } else { Close::Allow }
}

static UNSAVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Kept up to date by `RootView` whenever the circuit or the saved state changes, so the
/// macOS terminate callback can answer synchronously without asking the app.
pub fn set_unsaved(unsaved: bool) {
    UNSAVED.store(unsaved, std::sync::atomic::Ordering::SeqCst);
}

/// What `applicationShouldTerminate:` should do.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Terminate {
    /// Let the app terminate now.
    Now,
    /// Cancel the terminate and ask the user first.
    AskFirst,
}

/// Only unsaved, unapproved work holds a terminate back, so a clean app never blocks
/// logout, restart or shutdown.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn terminate_decision(unsaved: bool, approved: bool) -> Terminate {
    if unsaved && !approved { Terminate::AskFirst } else { Terminate::Now }
}

/// Registers the platform hooks that need the app (not a window) to exist.
pub fn install(cx: &mut App) {
    #[cfg(target_os = "macos")]
    macos::install(cx);
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}

/// Web: the browser's own "Leave site?" prompt, shown only while the circuit has unsaved
/// changes. The handler asks the app at event time, so no state is mirrored.
#[cfg(target_family = "wasm")]
pub fn install_unload_warning(cx: &mut Context<crate::views::RootView>) {
    use std::cell::Cell;
    thread_local!(static INSTALLED: Cell<bool> = const { Cell::new(false) });
    if INSTALLED.with(|installed| installed.replace(true)) {
        return;
    }
    let app = cx.to_async();
    let view = cx.entity().downgrade();
    let ask = Box::new(move || {
        app.update(|cx| view.read_with(cx, |view, cx| view.has_unsaved_changes(cx)).unwrap_or(false))
    });
    unload::set_handler(ask);
}

#[cfg(not(target_family = "wasm"))]
pub fn install_unload_warning(_cx: &mut Context<crate::views::RootView>) {}

#[cfg(target_family = "wasm")]
mod unload {
    use wasm_bindgen::{JsValue, closure::Closure};

    #[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
    export function on_before_unload(callback) {
        window.addEventListener('beforeunload', (event) => {
            if (callback()) {
                event.preventDefault();
                event.returnValue = '';
            }
        });
    }
    "#)]
    extern "C" {
        fn on_before_unload(callback: &JsValue);
    }

    pub fn set_handler(ask: Box<dyn Fn() -> bool>) {
        let callback = Closure::<dyn Fn() -> bool>::new(ask);
        on_before_unload(callback.as_ref());
        callback.forget();
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;

    use gpui_kit::*;
    use objc2::ffi;
    use objc2::runtime::{AnyClass, AnyObject, Sel};
    use objc2::{class, msg_send, sel};

    thread_local!(static APP: RefCell<Option<AsyncApp>> = const { RefCell::new(None) });

    /// `applicationShouldTerminate:`; GPUI's delegate does not implement it, so Dock >
    /// Quit and logout terminate at once. Returns NSTerminateCancel (0) and asks through
    /// the app's own quit flow, which calls `quit_now` (NSTerminateNow, 1) once agreed.
    extern "C" fn should_terminate(_this: *mut AnyObject, _cmd: Sel, _sender: *mut AnyObject) -> usize {
        let unsaved = super::UNSAVED.load(std::sync::atomic::Ordering::SeqCst);
        if super::terminate_decision(unsaved, crate::app::quit_approved()) == super::Terminate::Now {
            return 1;
        }
        let Some(app) = APP.with(|app| app.borrow().clone()) else { return 1 };
        let task_app = app.clone();
        app.foreground_executor()
            .spawn(async move { task_app.update(crate::app::request_quit) })
            .detach();
        0
    }

    pub fn install(cx: &mut App) {
        APP.with(|app| *app.borrow_mut() = Some(cx.to_async()));
        // SAFETY: called on the main thread after GPUI has set the application delegate;
        // the method is added to the delegate's class once, with the signature
        // `NSApplicationTerminateReply applicationShouldTerminate:(NSApplication *)`.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let delegate: *mut AnyObject = msg_send![app, delegate];
            if delegate.is_null() {
                eprintln!("No application delegate; Dock > Quit will not ask about unsaved changes.");
                return;
            }
            let class: &AnyClass = (*delegate).class();
            let added = ffi::class_addMethod(
                class as *const AnyClass as *mut AnyClass,
                sel!(applicationShouldTerminate:),
                std::mem::transmute::<
                    extern "C" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize,
                    objc2::runtime::Imp,
                >(should_terminate),
                c"Q@:@".as_ptr(),
            );
            if !added.as_bool() {
                eprintln!("Could not guard Dock > Quit against unsaved changes.");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Close, Terminate, close_decision, terminate_decision};

    #[test]
    fn only_unsaved_unapproved_work_holds_back_terminate() {
        assert_eq!(terminate_decision(false, false), Terminate::Now);
        assert_eq!(terminate_decision(true, false), Terminate::AskFirst);
        assert_eq!(terminate_decision(true, true), Terminate::Now);
        assert_eq!(terminate_decision(false, true), Terminate::Now);
    }

    #[test]
    fn only_unsaved_work_prompts_before_closing() {
        assert_eq!(close_decision(false), Close::Allow);
        assert_eq!(close_decision(true), Close::Prompt);
    }
}
