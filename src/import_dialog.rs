//! The Import popup: an editable box for source code, a format selector, Choose
//! File, Cancel and Import. A source that cannot be imported keeps the popup
//! open with the reason and the typed text.

use std::rc::Rc;

use gpui_kit::*;
use gpui_kit::component::{
    ActiveTheme, Selectable as _, Sizable, WindowExt,
    button::*,
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Editor, EditorState, Enter},
};

use crate::import::{self, Format, ImportError, Imported};

const DIALOG_WIDTH: f32 = 640.0;
const TEXT_HEIGHT: f32 = 300.0;
/// Extensions offered by the file dialog.
#[cfg(target_family = "wasm")]
const ACCEPT: &str = ".qasm,.py,.tex,.txt";

/// Takes a successful import, or says why it cannot be taken now.
pub type Accept = Rc<dyn Fn(Imported, &mut Window, &mut App) -> Result<(), String>>;

#[cfg(test)]
thread_local! {
    /// The most recently opened dialog content, so tests can reach it.
    pub(crate) static LAST_VIEW: std::cell::RefCell<Option<Entity<ImportView>>> = const { std::cell::RefCell::new(None) };
    /// Where the buttons were laid out, by name.
    pub(crate) static BUTTON_BOUNDS: std::cell::RefCell<std::collections::HashMap<&'static str, Bounds<Pixels>>> =
        std::cell::RefCell::new(Default::default());
}

pub struct ImportView {
    pub(crate) editor: Entity<EditorState>,
    pub(crate) format: Format,
    pub(crate) error: Option<SharedString>,
    /// The chosen file's extension and the text it gave, so that the extension
    /// stops counting once the text is edited.
    file: Option<(String, SharedString)>,
    reading: Option<Task<()>>,
}

impl ImportView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .soft_wrap(false)
                .line_number(true)
                .placeholder("Paste OpenQASM, Qiskit or Quantikz code here, or choose a file.")
        });
        Self { editor, format: Format::Auto, error: None, file: None, reading: None }
    }

    /// Parse the box's text. `None` leaves the reason on show.
    fn import(&mut self, cx: &mut Context<Self>) -> Option<Imported> {
        let text = self.editor.read(cx).value();
        let extension = self.file.as_ref().filter(|(_, given)| *given == text).map(|(extension, _)| extension.as_str());
        match import::import(&text, self.format, extension) {
            Ok(imported) => {
                self.error = None;
                Some(imported)
            }
            Err(error) => {
                self.show_error(error.to_string(), cx);
                None
            }
        }
    }

    fn show_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error.into());
        cx.notify();
    }

    /// Put a chosen file's text in the box.
    pub(crate) fn use_file(
        &mut self,
        name: &str,
        read: Result<String, ImportError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match read {
            Ok(text) => {
                self.editor.update(cx, |editor, cx| editor.set_value(text, window, cx));
                let extension = std::path::Path::new(name).extension().and_then(|extension| extension.to_str());
                self.file = extension.map(|extension| (extension.to_string(), self.editor.read(cx).value()));
                self.error = None;
                cx.notify();
            }
            Err(error) => self.show_error(error.to_string(), cx),
        }
    }

    /// Call directly from the click: a browser opens its file dialog only inside one.
    #[cfg(target_family = "wasm")]
    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = crate::web_files::choose_file_limited(ACCEPT, import::MAX_SOURCE_BYTES + 1);
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Some((name, bytes))) = picker.await else { return };
            let _ = this.update_in(cx, |this, window, cx| this.use_file(&name, import::decode(bytes), window, cx));
        }));
    }

    #[cfg(not(target_family = "wasm"))]
    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a .qasm, .py, .tex or .txt file".into()),
        });
        let executor = cx.background_executor().clone();
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let path = match picker.await {
                Ok(Ok(paths)) => paths.and_then(|paths| paths.into_iter().next()),
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| this.show_error(format!("Could not choose a file: {error}"), cx));
                    None
                }
                Err(_) => None,
            };
            let Some(path) = path else { return };
            let name = path.to_string_lossy().into_owned();
            let read = executor.spawn(async move { read_source(&path) }).await;
            let _ = this.update_in(cx, |this, window, cx| this.use_file(&name, read, window, cx));
        }));
    }
}

/// Read a source file, never taking in more than the size limit.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn read_source(path: &std::path::Path) -> Result<String, ImportError> {
    use std::io::Read as _;
    let failed = |error: std::io::Error| ImportError::general(format!("Could not read the file: {error}"));
    if !std::fs::metadata(path).map_err(failed)?.is_file() {
        return Err(ImportError::general("That is not a file."));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(failed)?
        .take(import::MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    import::decode(bytes)
}

impl Render for ImportView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Leave room for the title, selector and footer when the window is short.
        let height = (f32::from(window.viewport_size().height) - 300.0).clamp(120.0, TEXT_HEIGHT);
        let formats = Format::ALL.into_iter().map(|format| {
            let this = cx.entity();
            tracked(
                format.label(),
                Button::new(format.label())
                    .small()
                    .ghost()
                    .label(format.label())
                    .selected(self.format == format)
                    .on_click(move |_, _, cx| {
                        this.update(cx, |view, cx| {
                            view.format = format;
                            cx.notify();
                        })
                    }),
            )
        });
        let formats: Vec<_> = formats.collect();
        div()
            .id("import-box")
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            // Enter must add a line, never reach the dialog's Enter -> Import.
            .on_action(|_: &Enter, _, _| {})
            .child(div().flex().flex_row().flex_wrap().gap_1().children(formats))
            .child(div().h(px(height)).w_full().child(Editor::new(&self.editor).h(px(height))))
            .children(self.error.clone().map(|error| div().text_sm().text_color(cx.theme().danger).child(error)))
    }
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

/// Open the popup. `accept` receives a successful import; Cancel and Escape close
/// the popup without it.
pub fn open(accept: Accept, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let view = cx.new(|cx| ImportView::new(window, cx));
    #[cfg(test)]
    LAST_VIEW.with(|last| *last.borrow_mut() = Some(view.clone()));
    // Focus the box once so typing and pasting go there.
    let first_focus = std::cell::Cell::new(true);
    let editor = view.read(cx).editor.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        if first_focus.replace(false) {
            use gpui_kit::Focusable as _;
            editor.focus_handle(cx).focus(window, cx);
        }
        let accept = accept.clone();
        let chooser = view.clone();
        let importer = view.clone();
        dialog
            .title("Import Circuit")
            .w(px(DIALOG_WIDTH))
            // A stray click outside must not throw away pasted code.
            .overlay_closable(false)
            .child(view.clone())
            .footer(
                DialogFooter::new()
                    .child(tracked(
                        "choose",
                        Button::new("choose-source-file")
                            .label("Choose File…")
                            .on_click(move |_, window, cx| chooser.update(cx, |view, cx| view.choose_file(window, cx))),
                    ))
                    .child(tracked("cancel", DialogClose::new().trigger(|button| button.label("Cancel"))))
                    .child(tracked(
                        "import",
                        DialogAction::new().child(Button::new("import-source").primary().label("Import")),
                    )),
            )
            .on_ok(move |_, window, cx| {
                let Some(imported) = importer.update(cx, |view, cx| view.import(cx)) else { return false };
                match accept(imported, window, cx) {
                    Ok(()) => true,
                    Err(error) => {
                        importer.update(cx, |view, cx| view.show_error(error, cx));
                        false
                    }
                }
            })
    });
}
