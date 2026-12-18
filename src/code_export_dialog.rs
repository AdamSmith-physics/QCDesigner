//! The preview popup for the code exports (LaTeX, TikZ, OpenQASM, Qiskit): the generated
//! code in a read-only, selectable text box with a copy button, plus Cancel and Save File.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use gpui_kit::component::{
    Icon, IconName, Sizable, WindowExt,
    button::*,
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Editor, EditorState, Enter},
};

/// How long the copy button shows its check mark.
const COPIED_FEEDBACK: Duration = Duration::from_millis(1500);
const DIALOG_WIDTH: f32 = 640.0;
const TEXT_HEIGHT: f32 = 340.0;

/// Called when the user chooses Save File.
pub type Save = Rc<dyn Fn(&mut Window, &mut App)>;

#[cfg(test)]
thread_local! {
    /// The most recently opened dialog content, so tests can reach it.
    static LAST_VIEW: std::cell::RefCell<Option<Entity<CodeExportView>>> = const { std::cell::RefCell::new(None) };
}

pub struct CodeExportView {
    text: SharedString,
    editor: Entity<EditorState>,
    copied: bool,
    /// Resets `copied`; replaced by each copy so a repeat click restarts the timer.
    reset: Option<Task<()>>,
    /// Tracks focus in the text box and copy button, so the button can show on focus.
    focus: FocusHandle,
}

impl CodeExportView {
    fn new(text: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx).soft_wrap(false).line_number(false).default_value(text.clone())
        });
        Self { text: text.into(), editor, copied: false, reset: None, focus: cx.focus_handle() }
    }

    /// Put the whole text on the clipboard and show the check mark for a moment.
    fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.text.to_string()));
        self.copied = true;
        cx.notify();
        self.reset = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(COPIED_FEEDBACK).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        }));
    }
}

impl Render for CodeExportView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let copied = self.copied;
        let focused = self.focus.contains_focused(window, cx);
        // Leave room for the title and footer when the window is short.
        let height = (f32::from(window.viewport_size().height) - 220.0).clamp(160.0, TEXT_HEIGHT);
        let button = Button::new("copy-code")
            .icon(Icon::new(if copied { IconName::Check } else { IconName::Copy }))
            .small()
            .ghost()
            .tooltip(if copied { "Copied" } else { "Copy" })
            .on_click(move |_, window, cx| this.update(cx, |view, cx| view.copy(window, cx)));
        div()
            .id("code-export-box")
            .group("code-export-text")
            .track_focus(&self.focus)
            .relative()
            .w_full()
            .h(px(height))
            // The read-only editor passes Enter on rather than consuming it, so it would
            // reach the dialog's Enter -> Save binding and save the file. Swallow it here.
            .on_action(|_: &Enter, _, _| {})
            .child(Editor::new(&self.editor).readonly(true).h(px(height)))
            .child(
                div()
                    .absolute()
                    .top_1()
                    .right_3()
                    // Faintly visible at rest so touch and web users can find it.
                    .opacity(if copied || focused { 1.0 } else { 0.35 })
                    .group_hover("code-export-text", |style| style.opacity(1.0))
                    .child(tracked("copy", button)),
            )
    }
}

#[cfg(test)]
thread_local! {
    /// Where the footer buttons were laid out, by name. Debug selectors are not
    /// recorded in release test builds, so tests find buttons this way instead.
    static BUTTON_BOUNDS: std::cell::RefCell<std::collections::HashMap<&'static str, Bounds<Pixels>>> =
        std::cell::RefCell::new(Default::default());
}

/// Wrap `child`, recording where it is laid out when testing.
#[cfg_attr(not(test), allow(unused_variables))]
fn tracked(name: &'static str, child: impl IntoElement) -> Div {
    let wrapper = div().relative();
    #[cfg(test)]
    let wrapper = wrapper.child(
        canvas(
            move |bounds, _, _| BUTTON_BOUNDS.with(|map| { map.borrow_mut().insert(name, bounds); }),
            |_, _, _, _| {},
        )
        .absolute()
        .size_full(),
    );
    wrapper.child(child)
}

/// Open the preview for `text` under `title`. `on_save` runs when the user chooses Save File;
/// Cancel and Escape close the popup without it.
pub fn open(title: String, text: String, on_save: Save, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let view = cx.new(|cx| CodeExportView::new(text, window, cx));
    #[cfg(test)]
    LAST_VIEW.with(|last| *last.borrow_mut() = Some(view.clone()));
    // Focus the text once so Escape and Cmd/Ctrl-C reach it and the dialog.
    let first_focus = std::cell::Cell::new(true);
    let editor = view.read(cx).editor.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        if first_focus.replace(false) {
            use gpui_kit::Focusable as _;
            editor.focus_handle(cx).focus(window, cx);
        }
        let on_save = on_save.clone();
        dialog
            .title(title.clone())
            .w(px(DIALOG_WIDTH))
            .child(view.clone())
            .footer(
                DialogFooter::new()
                    .child(tracked("cancel", DialogClose::new().trigger(|button| button.label("Cancel"))))
                    .child(tracked(
                        "save",
                        DialogAction::new().child(Button::new("save-file").primary().label("Save File")),
                    )),
            )
            .on_ok(move |_, window, cx| {
                on_save(window, cx);
                true
            })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` also exports a `test` attribute macro; use the standard one.
    use core::prelude::v1::test;

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    const CODE: &str = "qc = QuantumCircuit(2)\nqc.h(0)\nqc.cx(0, 1)\n";

    /// Open the popup as the app is set up (its global action handlers included, since
    /// one bound to Escape everywhere could swallow the key). Returns how many times
    /// Save File ran.
    fn open_in_test(cx: &mut ::gpui::TestAppContext) -> (&mut ::gpui::VisualTestContext, Rc<std::cell::Cell<usize>>) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_reduce_motion(true);
            crate::app::init(cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let host = cx.new(|_| Host);
            gpui_kit::component::Root::new(host, window, cx)
        });
        cx.simulate_resize(size(px(1000.0), px(800.0)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let saved = Rc::new(std::cell::Cell::new(0));
        let counter = saved.clone();
        cx.update(|window, cx| {
            let on_save: Save = Rc::new(move |_, _| counter.set(counter.get() + 1));
            open("Export Qiskit (Python)".into(), CODE.into(), on_save, window, cx);
        });
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        (cx, saved)
    }

    fn is_open(cx: &mut ::gpui::VisualTestContext) -> bool {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| window.has_active_dialog(cx))
    }

    #[::gpui::test]
    fn opens_with_the_code_and_blocks_a_second_dialog(cx: &mut ::gpui::TestAppContext) {
        let (cx, saved) = open_in_test(cx);
        assert!(is_open(cx));
        let view = LAST_VIEW.with(|view| view.borrow().clone()).expect("dialog view");
        let shown = cx.update(|_, cx| view.read(cx).editor.read(cx).value().to_string());
        assert_eq!(shown, CODE);
        // A second popup does not stack on the first.
        cx.update(|window, cx| {
            let on_save: Save = Rc::new(|_, _| {});
            open("Other".into(), "other".into(), on_save, window, cx);
        });
        let still_first = LAST_VIEW.with(|view| view.borrow().clone()).unwrap();
        assert_eq!(still_first.entity_id(), view.entity_id());
        assert_eq!(saved.get(), 0);
    }

    #[::gpui::test]
    fn copy_puts_the_whole_text_on_the_clipboard_then_resets_the_feedback(cx: &mut ::gpui::TestAppContext) {
        let (cx, _) = open_in_test(cx);
        let view = LAST_VIEW.with(|view| view.borrow().clone()).unwrap();
        cx.update(|window, cx| view.update(cx, |view, cx| view.copy(window, cx)));
        let clipboard = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(clipboard.as_deref(), Some(CODE));
        assert!(cx.update(|_, cx| view.read(cx).copied));
        cx.executor().advance_clock(COPIED_FEEDBACK + Duration::from_millis(100));
        cx.run_until_parked();
        assert!(!cx.update(|_, cx| view.read(cx).copied));
    }

    #[::gpui::test]
    fn escape_closes_without_saving_even_with_the_text_focused(cx: &mut ::gpui::TestAppContext) {
        let (cx, saved) = open_in_test(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!is_open(cx));
        assert_eq!(saved.get(), 0);
    }

    #[::gpui::test]
    fn enter_in_the_text_does_not_save_or_change_the_text(cx: &mut ::gpui::TestAppContext) {
        let (cx, saved) = open_in_test(cx);
        cx.simulate_keystrokes("enter");
        cx.simulate_input("x");
        cx.run_until_parked();
        assert_eq!(saved.get(), 0);
        assert!(is_open(cx));
        let view = LAST_VIEW.with(|view| view.borrow().clone()).unwrap();
        assert_eq!(cx.update(|_, cx| view.read(cx).editor.read(cx).value().to_string()), CODE);
    }

    fn click(cx: &mut ::gpui::VisualTestContext, name: &'static str) {
        let bounds = BUTTON_BOUNDS.with(|map| map.borrow().get(name).copied()).expect("button laid out");
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    }

    #[::gpui::test]
    fn save_file_runs_the_callback_once_and_closes(cx: &mut ::gpui::TestAppContext) {
        let (cx, saved) = open_in_test(cx);
        click(cx, "save");
        assert_eq!(saved.get(), 1);
        assert!(!is_open(cx));
    }

    #[::gpui::test]
    fn cancel_button_closes_without_saving(cx: &mut ::gpui::TestAppContext) {
        let (cx, saved) = open_in_test(cx);
        click(cx, "cancel");
        assert_eq!(saved.get(), 0);
        assert!(!is_open(cx));
    }

    #[::gpui::test]
    fn copy_button_click_copies_the_text(cx: &mut ::gpui::TestAppContext) {
        let (cx, saved) = open_in_test(cx);
        click(cx, "copy");
        let clipboard = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(clipboard.as_deref(), Some(CODE));
        assert_eq!(saved.get(), 0);
        assert!(is_open(cx));
    }

    #[::gpui::test]
    fn select_all_and_copy_from_the_text_works(cx: &mut ::gpui::TestAppContext) {
        let (cx, _) = open_in_test(cx);
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("old".into())));
        cx.simulate_keystrokes("secondary-a secondary-c");
        cx.run_until_parked();
        let clipboard = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(clipboard.as_deref(), Some(CODE));
    }

    #[::gpui::test]
    fn repeated_copy_clicks_keep_the_check_mark_for_the_full_time_after_the_last(cx: &mut ::gpui::TestAppContext) {
        let (cx, _) = open_in_test(cx);
        click(cx, "copy");
        cx.executor().advance_clock(Duration::from_millis(1000));
        cx.run_until_parked();
        click(cx, "copy");
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        let view = LAST_VIEW.with(|view| view.borrow().clone()).unwrap();
        assert!(cx.update(|_, cx| view.read(cx).copied), "first timer must not end the second feedback");
        cx.executor().advance_clock(Duration::from_millis(1000));
        cx.run_until_parked();
        assert!(!cx.update(|_, cx| view.read(cx).copied));
    }
}
