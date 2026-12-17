use gpui_kit::*;
use gpui_kit::component::Root;

use crate::views::ExportKind;
use crate::views::RootView;

// --- Actions ---

actions!(gpui_menu, [OpenFile, SaveFile, SaveFileAs, Quit, Undo, Redo, DeleteSelectedGate]);
actions!(app, [ExitFullscreen]);
actions!(
    app_menu,
    [
        NewFile,
        ShowAbout,
        OpenHelp,
        // Unbound twin of `DeleteSelectedGate` for the Edit menu: a menu item with a bare
        // Backspace key equivalent could swallow the key before a text field sees it.
        DeleteFromMenu,
        HideApp,
        HideOtherApps,
        ShowAllApps,
        MinimizeWindow,
        ZoomWindow,
        ToggleFullScreen,
        ExportSvg,
        ExportPng,
        ExportJpeg,
        ExportPdf,
        ExportLatex,
        ExportTikz,
        ExportOpenqasm,
    ]
);

/// Each export action next to the format it runs, so a menu entry's label and
/// behaviour cannot drift apart.
macro_rules! export_actions {
    ($($action:ident => $kind:ident),* $(,)?) => {
        fn register_exports(cx: &mut App) {
            $(cx.on_action(|_: &$action, cx| {
                with_root(cx, |view, window, cx| view.export_as(ExportKind::$kind, window, cx))
            });)*
        }

        #[cfg(not(target_family = "wasm"))]
        fn export_menu_items() -> Vec<MenuItem> {
            vec![$(MenuItem::action(ExportKind::$kind.label(), $action)),*]
        }
    };
}

export_actions!(
    ExportSvg => Svg,
    ExportPng => Png,
    ExportJpeg => Jpeg,
    ExportPdf => Pdf,
    ExportLatex => Latex,
    ExportTikz => Tikz,
    ExportOpenqasm => Openqasm,
);

/// Where the Help menu sends the user.
const HELP_URL: &str = "https://github.com/AdamSmith-physics/QCDesigner";

pub fn init(cx: &mut App) {
    // Register action handlers
    cx.on_action(|_: &Quit, cx| with_root(cx, RootView::quit_app));
    cx.on_action(|_: &NewFile, cx| with_root(cx, RootView::new_project));
    cx.on_action(|_: &ShowAbout, cx| with_root(cx, RootView::show_about));
    cx.on_action(|_: &OpenHelp, cx| cx.open_url(HELP_URL));
    cx.on_action(|_: &DeleteFromMenu, cx| with_root(cx, RootView::delete_from_menu));
    cx.on_action(|_: &HideApp, cx| cx.hide());
    cx.on_action(|_: &HideOtherApps, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAllApps, cx| cx.unhide_other_apps());
    cx.on_action(|_: &MinimizeWindow, cx| with_active_window(cx, |window| window.minimize_window()));
    cx.on_action(|_: &ZoomWindow, cx| with_active_window(cx, |window| window.zoom_window()));
    cx.on_action(|_: &ToggleFullScreen, cx| with_active_window(cx, |window| window.toggle_fullscreen()));
    register_exports(cx);
    cx.on_action(|_: &OpenFile, cx| with_root(cx, RootView::open_project));
    cx.on_action(|_: &SaveFile, cx| with_root(cx, RootView::save_project));
    cx.on_action(|_: &SaveFileAs, cx| with_root(cx, RootView::save_project_as));
    // Undo and Redo are handled by the root view while history allows them, so the
    // menu items enable and disable with it.
    cx.on_action(|_: &DeleteSelectedGate, cx| with_root(cx, RootView::delete_selected_gate));
    cx.on_action(exit_fullscreen);

    // Bind keys first: macOS reads each menu item's key equivalent from the keymap
    // when the menu is built.
    bind_keys(cx);

    set_menus(false, false, cx);
}

/// Key context of the editor root; it stays in the stack while focus is anywhere inside.
pub const EDITOR_CONTEXT: &str = "Editor";

/// Whether the focused element is inside a text input.
pub fn text_input_focused(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains("Input"))
}

/// Spells a binding with the platform modifier: Cmd on macOS, Ctrl elsewhere.
/// GPUI 0.3 no longer parses the `secondary-` alias in static bindings.
macro_rules! platform_keys {
    ($keys:literal) => {
        if cfg!(target_os = "macos") { concat!("cmd-", $keys) } else { concat!("ctrl-", $keys) }
    };
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("Escape", ExitFullscreen, None),
        KeyBinding::new(platform_keys!("z"), Undo, None),
        KeyBinding::new(platform_keys!("shift-z"), Redo, None),
        // A focused text input's own bindings win, but they pass the key on when
        // there is nothing to delete (Backspace at the start), so the handler
        // also checks `text_input_focused`.
        KeyBinding::new("delete", DeleteSelectedGate, Some(EDITOR_CONTEXT)),
        KeyBinding::new("backspace", DeleteSelectedGate, Some(EDITOR_CONTEXT)),
    ]);
    // None of these keys edit text, so they are safe in any focus. The web build has
    // title-bar buttons instead, and the browser owns most of these chords.
    #[cfg(not(target_family = "wasm"))]
    cx.bind_keys([
        KeyBinding::new(platform_keys!("n"), NewFile, None),
        KeyBinding::new(platform_keys!("o"), OpenFile, None),
        KeyBinding::new(platform_keys!("s"), SaveFile, None),
        KeyBinding::new(platform_keys!("shift-s"), SaveFileAs, None),
        // Export is a submenu; its shortcut exports the usual publication format.
        KeyBinding::new(platform_keys!("shift-e"), ExportPdf, None),
        KeyBinding::new(platform_keys!("q"), Quit, None),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-h", HideApp, None),
        KeyBinding::new("cmd-alt-h", HideOtherApps, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
    ]);
}

/// Rebuild the menu bar so Undo and Redo reflect what history can do.
/// Windows and Linux show no native menu bar, and the web has none.
pub fn set_menus(can_undo: bool, can_redo: bool, cx: &mut App) {
    #[cfg(target_family = "wasm")]
    {
        let _ = (can_undo, can_redo, cx);
    }
    #[cfg(not(target_family = "wasm"))]
    cx.set_menus(menu_bar(can_undo, can_redo));
}

#[cfg(not(target_family = "wasm"))]
fn menu_bar(can_undo: bool, can_redo: bool) -> Vec<Menu> {
    use gpui_kit::component::input::{Copy, Cut, Paste, SelectAll};

    let mut app_items = vec![MenuItem::action("About QCDesigner", ShowAbout), MenuItem::separator()];
    #[cfg(target_os = "macos")]
    app_items.extend([
        MenuItem::os_submenu("Services", SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action("Hide QCDesigner", HideApp),
        MenuItem::action("Hide Others", HideOtherApps),
        MenuItem::action("Show All", ShowAllApps),
        MenuItem::separator(),
    ]);
    app_items.push(MenuItem::action("Quit QCDesigner", Quit));

    let export = Menu {
        name: "Export".into(),
        items: export_menu_items(),
        disabled: false,
    };

    // macOS adds Enter Full Screen to a menu named "View" itself, so adding it here
    // would duplicate it. The Ctrl-Cmd-F binding below still reaches the window.
    let view_items = Vec::new();

    vec![
        Menu { name: "QCDesigner".into(), items: app_items, disabled: false },
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("New", NewFile),
                MenuItem::action("Open…", OpenFile),
                MenuItem::separator(),
                MenuItem::action("Save", SaveFile),
                MenuItem::action("Save As…", SaveFileAs),
                MenuItem::separator(),
                MenuItem::submenu(export),
            ],
            disabled: false,
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::action("Undo", Undo).disabled(!can_undo),
                MenuItem::action("Redo", Redo).disabled(!can_redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Delete", DeleteFromMenu),
            ],
            disabled: false,
        },
        Menu { name: "View".into(), items: view_items, disabled: false },
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", MinimizeWindow),
                MenuItem::action("Zoom", ZoomWindow),
            ],
            disabled: false,
        },
        Menu {
            name: "Help".into(),
            items: vec![MenuItem::action("QCDesigner on GitHub", OpenHelp)],
            disabled: false,
        },
    ]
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

fn with_active_window(cx: &mut App, action: impl FnOnce(&mut Window) + 'static) {
    if let Some(window) = cx.active_window() {
        cx.defer(move |cx| {
            let _ = window.update(cx, |_root: AnyView, window: &mut Window, _cx: &mut App| action(window));
        });
    }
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
    use super::{
        DeleteSelectedGate, EDITOR_CONTEXT, NewFile, Undo, SaveFile, bind_keys, menu_bar, text_input_focused,
    };
    use gpui_kit::component::input::{Input, InputState};
    use crate::utils::constants;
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

    #[test]
    fn menu_bar_has_standard_menus_and_history_state() {
        use gpui_kit::{Menu, MenuItem};
        let menus = menu_bar(true, false);
        let names: Vec<_> = menus.iter().map(|menu| menu.name.to_string()).collect();
        assert_eq!(names, ["QCDesigner", "File", "Edit", "View", "Window", "Help"]);

        fn labels(menu: &Menu) -> Vec<String> {
            menu.items.iter().filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                MenuItem::Submenu(menu) => Some(menu.name.to_string()),
                _ => None,
            }).collect()
        }
        assert!(labels(&menus[0]).contains(&"About QCDesigner".to_string()));
        assert_eq!(labels(&menus[1]), ["New", "Open…", "Save", "Save As…", "Export"]);
        let edit = labels(&menus[2]);
        for item in ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All", "Delete"] {
            assert!(edit.contains(&item.to_string()), "Edit menu lacks {item}");
        }
        let disabled = |name: &str| menus[2].items.iter().any(|item| matches!(
            item, MenuItem::Action { name: n, disabled: true, .. } if n.as_ref() == name));
        let export = menus[1].items.iter().find_map(|item| match item {
            MenuItem::Submenu(menu) => Some(labels(menu)),
            _ => None,
        }).unwrap();
        assert_eq!(
            export,
            ["SVG", "PNG", "JPEG", "PDF", constants::titlebar::EXPORT_LATEX_LABEL,
             constants::titlebar::EXPORT_TIKZ_LABEL, constants::titlebar::EXPORT_OPENQASM_LABEL]
        );
        assert!(!disabled("Undo"));
        assert!(disabled("Redo"));
    }

    /// A handler registered on the root element only while history allows it makes the
    /// action unavailable otherwise, which is what disables the menu item.
    #[gpui::test]
    fn conditional_root_handler_controls_action_availability(cx: &mut TestAppContext) {
        struct Root { focus: FocusHandle, can_undo: bool }
        impl Render for Root {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let undo = cx.listener(|_, _: &Undo, _, _| {});
                div().size_full().track_focus(&self.focus).when(self.can_undo, |d| d.on_action(undo))
            }
        }
        let window = cx.add_window(|window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            Root { focus, can_undo: false }
        });
        let available = |cx: &mut TestAppContext| {
            cx.update_window(window.into(), |_, window, cx| window.is_action_available(&Undo, cx)).unwrap()
        };
        assert!(!available(cx));
        window.update(cx, |root, _, cx| { root.can_undo = true; cx.notify(); }).unwrap();
        assert!(available(cx));
    }

    /// File shortcuts work even while a text field has focus.
    #[gpui::test]
    fn file_shortcuts_fire_from_a_focused_text_input(cx: &mut TestAppContext) {
        use std::{cell::Cell, rc::Rc};
        cx.update(gpui_kit::init);
        cx.update(bind_keys);
        let (new_files, saves) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        cx.update(|cx| {
            let counter = new_files.clone();
            cx.on_action(move |_: &NewFile, _| counter.set(counter.get() + 1));
            let counter = saves.clone();
            cx.on_action(move |_: &SaveFile, _| counter.set(counter.get() + 1));
        });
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
        cx.update_window(window.into(), |_, window, cx| {
            let input = editor.read(cx).input.focus_handle(cx);
            window.focus(&input, cx);
        })
        .unwrap();
        let modifier = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
        cx.simulate_keystrokes(window.into(), &format!("{modifier}-n {modifier}-s"));
        assert_eq!((new_files.get(), saves.get()), (1, 1));
    }
}
