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

    bind_keys(cx);
}

/// Key context of the editor root; it stays in the stack while focus is anywhere inside.
pub const EDITOR_CONTEXT: &str = "Editor";

/// Whether the focused element is inside a text input.
pub fn text_input_focused(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains("Input"))
}

/// GPUI 0.3 no longer parses the `secondary-` alias in static bindings, so the
/// platform modifier is spelled out (Cmd on macOS, Ctrl elsewhere).
#[cfg(target_os = "macos")]
const UNDO_KEYS: &str = "cmd-z";
#[cfg(not(target_os = "macos"))]
const UNDO_KEYS: &str = "ctrl-z";
#[cfg(target_os = "macos")]
const REDO_KEYS: &str = "cmd-shift-z";
#[cfg(not(target_os = "macos"))]
const REDO_KEYS: &str = "ctrl-shift-z";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("Escape", ExitFullscreen, None),
        KeyBinding::new(UNDO_KEYS, Undo, None),
        KeyBinding::new(REDO_KEYS, Redo, None),
        // A focused text input's own bindings win, but they pass the key on when
        // there is nothing to delete (Backspace at the start), so the handler
        // also checks `text_input_focused`.
        KeyBinding::new("delete", DeleteSelectedGate, Some(EDITOR_CONTEXT)),
        KeyBinding::new("backspace", DeleteSelectedGate, Some(EDITOR_CONTEXT)),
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

#[cfg(test)]
mod tests {
    use super::{DeleteSelectedGate, EDITOR_CONTEXT, bind_keys, text_input_focused};
    use gpui_kit::component::input::{Input, InputState};
    use gpui_kit::{
        AppContext, Context, Entity, FocusHandle, Focusable, Render, TestAppContext, Window, div,
        prelude::*,
    };

    /// Mirrors `RootView`'s focus and key context around a text input.
    struct Editor {
        focus: FocusHandle,
        input: Entity<InputState>,
        deletes: usize,
    }

    impl Render for Editor {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .key_context(EDITOR_CONTEXT)
                .track_focus(&self.focus)
                .on_action(cx.listener(|this, _: &DeleteSelectedGate, window, _| {
                    if !text_input_focused(window) {
                        this.deletes += 1;
                    }
                }))
                .child(Input::new(&self.input))
        }
    }

    #[gpui::test]
    fn delete_keys_remove_gate_only_outside_text_inputs(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(bind_keys);
        let window = cx.add_window(|window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            Editor {
                focus,
                input: cx.new(|cx| InputState::new(window, cx).default_value("ab")),
                deletes: 0,
            }
        });
        let editor = window.root(cx).unwrap();
        let deletes = |cx: &mut TestAppContext| editor.read_with(cx, |editor, _| editor.deletes);

        // Only the editor root is focused, as after clicking a gate.
        cx.simulate_keystrokes(window.into(), "backspace delete");
        assert_eq!(deletes(cx), 2);

        // A focused text input keeps both keys for editing.
        cx.update_window(window.into(), |_, window, cx| {
            let input = editor.read(cx).input.focus_handle(cx);
            window.focus(&input, cx);
        })
        .unwrap();
        // Backspace at the start of the text is passed on by the input.
        cx.simulate_keystrokes(window.into(), "backspace delete");
        assert_eq!(deletes(cx), 2);
        editor.read_with(cx, |editor, cx| assert_eq!(editor.input.read(cx).value(), "b"));
    }
}
