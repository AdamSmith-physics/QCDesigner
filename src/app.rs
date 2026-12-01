use gpui_kit::*;
use gpui_kit::component::Root;

use crate::views::RootView;

// --- Actions ---

actions!(gpui_menu, [OpenFile, SaveFile, SaveFileAs, Quit, Undo, Redo, DeleteSelectedGate]);
actions!(app, [ExitFullscreen]);

pub fn init(cx: &mut App) {
    // Register action handlers
    cx.on_action(quit);
    cx.on_action(|_: &OpenFile, cx| with_root(cx, RootView::open_project));
    cx.on_action(|_: &SaveFile, cx| with_root(cx, RootView::save_project));
    cx.on_action(|_: &SaveFileAs, cx| with_root(cx, RootView::save_project_as));
    cx.on_action(|_: &Undo, cx| with_root(cx, RootView::undo));
    cx.on_action(|_: &Redo, cx| with_root(cx, RootView::redo));
    cx.on_action(|_: &DeleteSelectedGate, cx| with_root(cx, RootView::delete_selected_gate));
    cx.on_action(exit_fullscreen);

    set_menus(false, false, cx);

     // Key bindings
    cx.bind_keys([
        KeyBinding::new("Escape", ExitFullscreen, None),
        KeyBinding::new("secondary-z", Undo, None),
        KeyBinding::new("secondary-shift-z", Redo, None),
        // A focused text input has deeper "Input" bindings for these keys, which take
        // precedence, so editing text never deletes a gate.
        KeyBinding::new("delete", DeleteSelectedGate, None),
        KeyBinding::new("backspace", DeleteSelectedGate, None),
    ]);
}

/// Rebuild the menu bar so Undo and Redo reflect what history can do.
pub fn set_menus(can_undo: bool, can_redo: bool, cx: &mut App) {
    cx.set_menus(vec![
        Menu {
            name: "gpui-menu".into(),
            items: vec![
                MenuItem::action("Quit", Quit),
            ],
            disabled: false,
        },
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("Open…", OpenFile),
                MenuItem::action("Save", SaveFile),
                MenuItem::action("Save As…", SaveFileAs),
            ],
            disabled: false,
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::action("Undo", Undo).disabled(!can_undo),
                MenuItem::action("Redo", Redo).disabled(!can_redo),
            ],
            disabled: false,
        },
    ]);
}

// --- Handlers ---

fn with_root(
    cx: &mut App,
    action: impl FnOnce(&mut RootView, &mut Window, &mut Context<RootView>) + 'static,
) {
    if let Some(window) = cx.active_window().and_then(|window| window.downcast::<Root>()) {
        cx.defer(move |cx| {
            let _ = window.update(cx, |root, window, cx| {
                if let Ok(view) = root.view().clone().downcast::<RootView>() {
                    view.update(cx, |view, cx| action(view, window, cx));
                }
            });
        });
    }
}

fn quit(_: &Quit, cx: &mut App) {
    cx.quit();
}

fn exit_fullscreen(_: &ExitFullscreen, cx: &mut App) {
    if let Some(window) = cx.active_window() {
        cx.defer(move |cx| {
            let result = window.update(cx, |_root: AnyView, window: &mut Window, _cx: &mut App| {
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            });

            if let Err(e) = result {
                eprintln!("Failed to update window: {:?}", e);
            }
        });
    }
}
