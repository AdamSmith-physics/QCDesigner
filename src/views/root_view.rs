use std::path::PathBuf;
#[cfg(not(target_family = "wasm"))]
use std::path::Path;

use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, TitleBar, Theme, WindowExt,
    notification::Notification,
    h_flex, v_flex, 
    button::*, 
    menu::{DropdownMenu as _, PopupMenuItem},
    input::{Escape, Input, InputEvent, InputState},
    tab::*,
    separator::Separator,
    tooltip::Tooltip,
    resizable::{
        h_resizable, resizable_panel, v_resizable
    }
};
use crate::views::{ CircuitSettingsView, GateSelectorView, GateSettingsView, CircuitView };
use crate::utils::{ constants, dimensions };
use crate::models::{ AppSettings, Circuit, CircuitDocument };
use crate::figure_export::{FigureFormat, RasterOptions};
use crate::file_names::{FileKind, default_file_name, name_field_correction};
#[cfg(not(target_family = "wasm"))]
use crate::figure_export::{save_figure, save_text};
use crate::project_file::Project;
use crate::import::Imported;
use anyhow::{Context as _, Result};

// --- end of imports ---

/// An export target; the title bar's Export menu and the menu bar both use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportKind {
    Svg,
    Png,
    Jpeg,
    Pdf,
    Latex,
    Tikz,
    Openqasm,
    Qiskit,
}

impl ExportKind {
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn label(self) -> &'static str {
        EXPORT_FORMATS.iter().find(|(kind, ..)| *kind == self).map_or("", |(_, label, _)| label)
    }
}

/// Export formats offered by the title bar's Export menu.
const EXPORT_FORMATS: &[(ExportKind, &str, fn(&mut RootView, &mut Window, &mut Context<RootView>))] = &[
    (ExportKind::Svg, FigureFormat::Svg.label(), |view, window, cx| view.export_figure(FigureFormat::Svg, window, cx)),
    (ExportKind::Png, FigureFormat::Png.label(), |view, window, cx| view.export_figure(FigureFormat::Png, window, cx)),
    (ExportKind::Jpeg, FigureFormat::Jpeg.label(), |view, window, cx| view.export_figure(FigureFormat::Jpeg, window, cx)),
    (ExportKind::Pdf, FigureFormat::Pdf.label(), |view, window, cx| view.export_figure(FigureFormat::Pdf, window, cx)),
    (ExportKind::Latex, constants::titlebar::EXPORT_LATEX_LABEL, RootView::export_latex),
    (ExportKind::Tikz, constants::titlebar::EXPORT_TIKZ_LABEL, RootView::export_tikz),
    (ExportKind::Openqasm, constants::titlebar::EXPORT_OPENQASM_LABEL, RootView::export_openqasm),
    (ExportKind::Qiskit, constants::titlebar::EXPORT_QISKIT_LABEL, RootView::export_qiskit),
];

/// Top-level view: titlebar, main circuit canvas, gate selector, and settings panels.
pub struct RootView {
    // Views
    circuit_view: Entity<CircuitView>,
    gate_selector_view: Entity<GateSelectorView>,
    circuit_settings_view: Entity<CircuitSettingsView>,
    gate_settings_view: Entity<GateSettingsView>,

    circuit: Entity<Circuit>,
    /// Title-bar editor for the circuit name; the document holds the committed name.
    name_input: Entity<InputState>,
    project_path: Option<PathBuf>,
    saved_project: Project,
    file_action_pending: bool,
    /// Crash-recovery copy of unsaved work (desktop only).
    #[cfg(not(target_family = "wasm"))]
    recovery: Option<crate::recovery::Recovery>,
    /// This session has written a recovery copy that is not yet removed.
    #[cfg(not(target_family = "wasm"))]
    recovery_on_disk: bool,
    /// An autosave timer is running.
    #[cfg(not(target_family = "wasm"))]
    autosave_pending: bool,
    /// The circuit changed since the copy was last captured.
    #[cfg(not(target_family = "wasm"))]
    recovery_stale: bool,
    /// Last-used PNG and JPEG export options, remembered for the session.
    png_options: RasterOptions,
    jpeg_options: RasterOptions,

    // Private fields
    active_tab_ix: usize,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl RootView {
    
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let circuit = cx.new(|_| Circuit::default());
        
        let circuit_view = cx.new(|cx| {
            CircuitView::new(circuit.clone(), window, cx)
        });
        let gate_selector_view = cx.new(|cx| {
            GateSelectorView::new(circuit.clone(), circuit_view.clone(), window, cx)
        });
        let circuit_settings_view = cx.new(|cx| {
            CircuitSettingsView::new(circuit.clone(), window, cx)
        });
        let gate_settings_view = cx.new(|cx| {
            GateSettingsView::new(circuit.clone(), window, cx)
        });

        let settings_for_wire_edit = circuit_settings_view.clone();
        cx.observe_in(&circuit_view, window, move |this, view, window, cx| {
            let request = view.update(cx, |view, _| view.take_wire_edit_request());
            let Some((side, wire)) = request else { return; };
            this.active_tab_ix = 1;
            settings_for_wire_edit.update(cx, |settings, cx| settings.select_wire_for_edit(side, wire, window, cx));
            settings_for_wire_edit.update(cx, |settings, cx| settings.request_wire_label_focus(cx));
            cx.notify();
        }).detach();

        // Show the Gate settings tab whenever a gate is selected (placement or
        // clicking a gate, including the one already selected).
        let mut last_epoch = circuit.read(cx).selection_epoch();
        cx.observe(&circuit, move |this, circuit, cx| {
            let epoch = circuit.read(cx).selection_epoch();
            if epoch != last_epoch {
                last_epoch = epoch;
                this.active_tab_ix = 0;
                cx.notify();
            }
        }).detach();

        // Mirror the dirty state for the macOS terminate guard (see `quit_guard`).
        cx.observe(&circuit, |this, _, cx| this.refresh_unsaved(cx)).detach();

        // Keep the Edit menu's Undo and Redo in step with history.
        let mut menu_state = (false, false);
        cx.observe(&circuit, move |_, circuit, cx| {
            let circuit = circuit.read(cx);
            let state = (circuit.can_undo(), circuit.can_redo());
            if state != menu_state {
                menu_state = state;
                crate::app::set_menus(state.0, state.1, cx);
            }
        }).detach();

        // Keeps the editor key context active when nothing else has focus.
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let initial_name = circuit.read(cx).document().name().to_string();
        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(constants::titlebar::TITLE_PLACEHOLDER)
                .default_value(initial_name)
        });
        let subscriptions = vec![cx.subscribe_in(&name_input, window, Self::on_name_event)];

        let saved_project = Project::capture(circuit.read(cx).document());
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.allow_window_close(window, cx)).unwrap_or(true)
        });
        crate::quit_guard::install_unload_warning(cx);
        Self {
            focus_handle,
            name_input,
            _subscriptions: subscriptions,
            circuit,
            project_path: None,
            saved_project,
            file_action_pending: false,
            #[cfg(not(target_family = "wasm"))]
            recovery: crate::app::recovery(cx),
            #[cfg(not(target_family = "wasm"))]
            recovery_on_disk: false,
            #[cfg(not(target_family = "wasm"))]
            autosave_pending: false,
            #[cfg(not(target_family = "wasm"))]
            recovery_stale: false,
            png_options: RasterOptions::default(),
            jpeg_options: RasterOptions {
                background: crate::figure_export::RasterBackground::WHITE,
                ..RasterOptions::default()
            },
            circuit_view: circuit_view,
            gate_selector_view: gate_selector_view,
            circuit_settings_view: circuit_settings_view,
            gate_settings_view: gate_settings_view,
            active_tab_ix: 0
        }
    }
    
    pub(crate) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step_history(true, window, cx);
    }

    /// File > Import and the title bar's Import button: the popup, then the same
    /// unsaved-changes prompt as Open.
    pub(crate) fn import_circuit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending || window.has_active_dialog(cx) {
            return;
        }
        self.commit_pending_edits(window, cx);
        let root = cx.entity().downgrade();
        let accept: crate::import_dialog::Accept = std::rc::Rc::new(move |imported, window, cx| {
            let Some(root) = root.upgrade() else { return Ok(()) };
            root.update(cx, |this, cx| this.accept_import(imported, window, cx))
        });
        crate::import_dialog::open(accept, window, cx);
    }

    fn accept_import(&mut self, imported: Imported, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if self.file_action_pending {
            return Err("Finish the current file action, then import again.".into());
        }
        self.file_action_pending = true;
        let root = cx.entity();
        window.spawn(cx, async move |cx| {
            let Some(confirmed_project) = Self::confirm_discard(&root, cx, "importing another").await else { return };
            let _ = cx.update(|window, cx| {
                root.update(cx, |this, cx| {
                    this.file_action_pending = false;
                    let current = Project::capture(this.circuit.read(cx).document());
                    let expected = confirmed_project.as_ref().unwrap_or(&this.saved_project);
                    if &current == expected {
                        this.use_imported(imported, window, cx);
                    } else {
                        Self::show_file_error(
                            "import the circuit",
                            &anyhow::anyhow!("The circuit changed during confirmation. Import it again."),
                            window, cx,
                        );
                    }
                });
            });
        }).detach();
        Ok(())
    }

    /// Opens an imported circuit as unsaved work with no file, so that saving
    /// asks where and never writes over the source.
    fn use_imported(&mut self, imported: Imported, window: &mut Window, cx: &mut Context<Self>) {
        self.use_document(None, imported.document, window, cx);
        // Nothing was saved: compare against a circuit no import can equal.
        let mut unsaved = CircuitDocument::default();
        unsaved.set_name("Never saved");
        self.saved_project = Project::capture(&unsaved);
        self.refresh_unsaved(cx);
        if !imported.notes.is_empty() {
            window.push_notification(
                Notification::new()
                    .title("Imported with remarks")
                    .message(imported.notes.join("\n"))
                    .autohide(false),
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn delete_selected_gate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gate_action(window, cx, |circuit, _| circuit.remove_selected_gate());
    }

    /// Copy, cut, paste, duplicate and select-all for gates. Text fields handle
    /// their own copies and pastes, so nothing happens while one has focus.
    pub(crate) fn copy_gates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gate_action(window, cx, |circuit, _| circuit.copy_selection());
    }

    pub(crate) fn cut_gates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gate_action(window, cx, |circuit, _| circuit.cut_selection());
    }

    pub(crate) fn paste_gates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gate_action(window, cx, |circuit, cx| circuit.paste_clipboard(cx));
    }

    pub(crate) fn duplicate_gates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gate_action(window, cx, |circuit, cx| circuit.duplicate_selection(cx));
    }

    pub(crate) fn select_all_gates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gate_action(window, cx, |circuit, _| {
            circuit.select_all();
            Ok(None)
        });
    }

    /// Run an edit on the selection and tell the user why it was refused, or what
    /// a paste could not keep.
    fn gate_action(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Circuit, &mut App) -> crate::models::ClipboardOutcome,
    ) {
        // Nor while a dialog is open: it must not edit the circuit behind it.
        if crate::app::text_input_focused(window) || window.has_active_dialog(cx) {
            return;
        }
        let outcome = self.circuit.update(cx, |circuit, cx| {
            let outcome = action(circuit, cx);
            cx.notify();
            outcome
        });
        let message = match outcome {
            Ok(note) => note,
            Err(reason) => Some(reason),
        };
        if let Some(message) = message {
            window.push_notification(Notification::new().message(message), cx);
        }
    }

    pub(crate) fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step_history(false, window, cx);
    }

    fn step_history(&mut self, undo: bool, window: &mut Window, cx: &mut Context<Self>) {
        // While the name field has focus, an undo that the field itself did not take would
        // change the circuit and then overwrite the text being typed.
        if self.name_input.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        // A modal dialog (such as the code export popup) owns the keyboard: history
        // shortcuts must not change the circuit behind it.
        if window.has_active_dialog(cx) {
            return;
        }
        let changed = self.circuit.update(cx, |circuit, cx| {
            let changed = if undo { circuit.undo(cx) } else { circuit.redo(cx) };
            if changed {
                cx.notify();
            }
            changed
        });
        if changed {
            self.circuit_settings_view.update(cx, |settings, cx| settings.refresh_values(window, cx));
            self.sync_name_input(window, cx);
            cx.notify();
        }
    }

    /// Commit edits still sitting in a text field, so a save or export sees them.
    fn commit_pending_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.circuit_settings_view.update(cx, |settings, cx| settings.commit_wire_label(window, cx));
        self.commit_name(window, cx);
    }

    /// Enter commits the name and returns focus to the editor; blur commits it too.
    fn on_name_event(&mut self, _: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { .. } => {
                self.commit_name(window, cx);
                window.focus(&self.focus_handle, cx);
            }
            InputEvent::Blur => self.commit_name(window, cx),
            // Re-render so the field resizes with the text.
            InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    /// Write the name field to the document as one undo step, then show the
    /// stored (trimmed, single-line) name. Empty unnames the circuit.
    fn commit_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.name_input.read(cx).value().to_string();
        let changed = self.circuit.update(cx, |circuit, cx| {
            let changed = circuit.set_name(&text);
            if changed {
                cx.notify();
            }
            changed
        });
        self.sync_name_input(window, cx);
        if changed {
            cx.notify();
        }
    }

    /// Show the document's name in the field, unless it already does.
    fn sync_name_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = self.circuit.read(cx).document().name().to_string();
        let shown = self.name_input.read(cx).value().to_string();
        if let Some(name) = name_field_correction(&shown, &stored) {
            let name = name.to_string();
            self.name_input.update(cx, |input, cx| input.set_value(name, window, cx));
        }
    }

    /// Escape abandons the edit: restore the stored name and leave the field.
    fn cancel_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_name_input(window, cx);
        window.focus(&self.focus_handle, cx);
    }

    /// Default file name offered for `kind`: the circuit's name, or `circuit.*`
    /// when it has none. An unnamed project that was opened keeps its file's name.
    fn default_name(&self, kind: FileKind, cx: &App) -> String {
        let name = self.circuit.read(cx).document().name();
        if name.is_empty() && kind == FileKind::Project {
            if let Some(file) = self.project_path.as_deref().and_then(|path| path.file_name()).and_then(|file| file.to_str()) {
                return file.to_string();
            }
        }
        default_file_name(name, kind)
    }

    /// Switch the bottom panel between gate and circuit settings.
    fn set_active_tab(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.active_tab_ix = ix;
        cx.notify();
    }

    pub(crate) fn save_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.write_project(false, window, cx);
    }

    pub(crate) fn save_project_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.write_project(true, window, cx);
    }

    fn write_project(&mut self, choose_destination: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending {
            return;
        }
        self.commit_pending_edits(window, cx);
        self.file_action_pending = true;

        let project = Project::capture(self.circuit.read(cx).document());

        // Browsers cannot write to a path: Save always downloads the file.
        #[cfg(target_family = "wasm")]
        {
            let _ = choose_destination;
            self.file_action_pending = false;
            let name = self.default_name(FileKind::Project, cx);
            match project.to_bytes() {
                Ok(bytes) => {
                    crate::web_files::download(&name, crate::web_files::PROJECT_MIME, &bytes);
                    self.project_path = Some(PathBuf::from(name));
                    self.saved_project = project;
                    self.refresh_unsaved(cx);
                    cx.notify();
                }
                Err(error) => Self::show_file_error("save project", &error, window, cx),
            }
            return;
        }

        #[cfg(not(target_family = "wasm"))]
        {
            let default_name = self.default_name(FileKind::Project, cx);
            self.write_project_to_path(project, choose_destination, default_name, window, cx);
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn write_project_to_path(&mut self, project: Project, choose_destination: bool, default_name: String, window: &mut Window, cx: &mut Context<Self>) {
        let root = cx.entity().downgrade();
        let mut path = self.project_path.clone();
        let picker = (choose_destination || path.is_none()).then(|| {
            let current = path.as_deref();
            let directory = current
                .and_then(Path::parent)
                .filter(|directory| !directory.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
            cx.prompt_for_new_path(&directory, Some(&default_name))
        });
        let executor = cx.background_executor().clone();

        window.spawn(cx, async move |cx| {
            let result: Result<_> = async {
                if let Some(picker) = picker {
                    path = picker.await.context("The save dialog closed unexpectedly")??;
                }
                let Some(path) = path else { return Ok(None) };
                executor.spawn(async move {
                    project.write(&path)?;
                    Ok(Some((path, project)))
                }).await
            }.await;

            let _ = cx.update(|window, cx| {
                if let Some(root) = root.upgrade() {
                    root.update(cx, |this, cx| {
                        this.file_action_pending = false;
                        match result {
                            Ok(Some((path, project))) => {
                                crate::app::record_recent(&path, cx);
                                this.project_path = Some(path);
                                this.saved_project = project;
                                this.refresh_unsaved(cx);
                                cx.notify();
                            }
                            Ok(None) => {}
                            Err(error) => Self::show_file_error("save project", &error, window, cx),
                        }
                    });
                }
            });
        }).detach();
    }

    pub(crate) fn open_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending {
            return;
        }
        self.commit_pending_edits(window, cx);
        self.file_action_pending = true;

        let root = cx.entity().downgrade();
        // The browser's file dialog must start inside this click's call stack.
        #[cfg(target_family = "wasm")]
        let picker = crate::web_files::choose_file(".qcd");
        #[cfg(not(target_family = "wasm"))]
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open circuit project".into()),
        });
        #[cfg(not(target_family = "wasm"))]
        let executor = cx.background_executor().clone();

        window.spawn(cx, async move |cx| {
            #[cfg(target_family = "wasm")]
            let result: Result<Option<(PathBuf, CircuitDocument)>> = async {
                let Some((name, bytes)) = picker.await.context("The open dialog closed unexpectedly")? else {
                    return Ok(None);
                };
                let document = Project::from_bytes(&bytes)?;
                Ok(Some((PathBuf::from(name), document)))
            }.await;
            #[cfg(not(target_family = "wasm"))]
            let result: Result<_> = async {
                let Some(path) = picker.await.context("The open dialog closed unexpectedly")??
                    .and_then(|paths| paths.into_iter().next())
                else {
                    return Ok(None);
                };
                executor.spawn(async move {
                    let document = Project::read(&path)?;
                    Ok(Some((path, document)))
                }).await
            }.await;

            let Some(root) = root.upgrade() else { return };
            let (path, document) = match result {
                Ok(Some(opened)) => opened,
                other => {
                    let _ = cx.update(|window, cx| {
                        root.update(cx, |this, cx| {
                            this.file_action_pending = false;
                            if let Err(error) = other {
                                Self::show_file_error("open project", &error, window, cx);
                            }
                        });
                    });
                    return;
                }
            };
            Self::confirm_and_use(root, path, document, cx).await;
        }).detach();
    }

    /// Opens a project file chosen outside the file dialog (Open Recent, a drop), going
    /// through the same read, validation and unsaved-changes prompt as File > Open.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending {
            return;
        }
        self.commit_pending_edits(window, cx);
        self.file_action_pending = true;
        let root = cx.entity();
        let executor = cx.background_executor().clone();
        window.spawn(cx, async move |cx| {
            let read_path = path.clone();
            let result = executor.spawn(async move { Project::read(&read_path) }).await;
            let document = match result {
                Ok(document) => document,
                Err(error) => {
                    let _ = cx.update(|window, cx| {
                        root.update(cx, |this, cx| {
                            this.file_action_pending = false;
                            // A file that is gone should not stay in Open Recent.
                            if !path.exists() {
                                crate::app::forget_recent(&path, cx);
                            }
                            Self::show_file_error("open project", &error, window, cx);
                        });
                    });
                    return;
                }
            };
            Self::confirm_and_use(root, path, document, cx).await;
        }).detach();
    }

    /// File > Open Recent.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn open_recent(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_path(path, window, cx);
    }

    /// Files dropped on the window: exactly one `.qcd` project is opened, anything else
    /// is explained in a notification.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn drop_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        use crate::file_io::{Dropped, classify_drop};
        if self.file_action_pending {
            window.push_notification(
                Notification::new().message("Finish the current file action before opening another file."),
                cx,
            );
            return;
        }
        match classify_drop(paths, self.recovery.as_ref()) {
            Dropped::Open(path) => self.open_path(path, window, cx),
            Dropped::Reject(message) => {
                window.push_notification(Notification::new().message(message), cx);
            }
        }
    }

    /// The tail shared by every way of opening a file: the unsaved-changes prompt, then
    /// replacing the circuit unless it changed while the prompt was open. The caller has
    /// set `file_action_pending`; this clears it.
    async fn confirm_and_use(
        root: Entity<Self>,
        path: PathBuf,
        document: CircuitDocument,
        cx: &mut AsyncWindowContext,
    ) {
        let Some(confirmed_project) = Self::confirm_discard(&root, cx, "opening another").await else { return };
        let _ = cx.update(|window, cx| {
            root.update(cx, |this, cx| {
                this.file_action_pending = false;
                let current = Project::capture(this.circuit.read(cx).document());
                let expected = confirmed_project.as_ref().unwrap_or(&this.saved_project);
                if &current == expected {
                    this.use_project(path, document, window, cx);
                } else {
                    Self::show_file_error(
                        "open project",
                        &anyhow::anyhow!("The circuit changed during confirmation. Open the project again."),
                        window, cx,
                    );
                }
            });
        });
    }

    /// Ask before unsaved changes are thrown away. `None` means keep editing (the
    /// pending flag is cleared); `Some(None)` means nothing needed discarding and
    /// `Some(Some(project))` is the circuit state the user agreed to discard.
    async fn confirm_discard(
        root: &Entity<Self>,
        cx: &mut AsyncWindowContext,
        before: &str,
    ) -> Option<Option<Project>> {
        let prompt = cx.update(|window, cx| {
            root.update(cx, |this, cx| {
                let current = Project::capture(this.circuit.read(cx).document());
                if current == this.saved_project {
                    return None;
                }
                let answer = window.prompt(
                    PromptLevel::Warning,
                    "Discard unsaved circuit changes?",
                    Some(&format!("Cancel to keep editing or save this circuit before {before}.")),
                    &[PromptButton::cancel("Cancel"), PromptButton::new("Discard Changes")],
                    cx,
                );
                Some((current, answer))
            })
        });
        let Ok(prompt) = prompt else { return None };
        let Some((project, answer)) = prompt else { return Some(None) };
        let choice = answer.await.ok();
        // GPUI's native macOS prompt forwards NSAlert's raw
        // response code (1000 for the first button), while GPUI's
        // custom prompt returns the zero-based button index.
        let discard = choice == Some(1) || (cfg!(target_os = "macos") && choice == Some(1001));
        if !discard {
            let _ = cx.update(|_, cx| {
                root.update(cx, |this, _| this.file_action_pending = false);
            });
            return None;
        }
        Some(Some(project))
    }

    /// File > New: an empty, unnamed circuit with no file and a clean history, after
    /// the same discard confirmation as Open.
    pub(crate) fn new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending {
            return;
        }
        self.commit_pending_edits(window, cx);
        self.file_action_pending = true;
        let root = cx.entity();
        window.spawn(cx, async move |cx| {
            let Some(confirmed_project) = Self::confirm_discard(&root, cx, "starting a new one").await else { return };
            let _ = cx.update(|window, cx| {
                root.update(cx, |this, cx| {
                    this.file_action_pending = false;
                    let current = Project::capture(this.circuit.read(cx).document());
                    let expected = confirmed_project.as_ref().unwrap_or(&this.saved_project);
                    if &current == expected {
                        this.use_document(None, CircuitDocument::default(), window, cx);
                    } else {
                        Self::show_file_error(
                            "start a new circuit",
                            &anyhow::anyhow!("The circuit changed during confirmation. Try again."),
                            window, cx,
                        );
                    }
                });
            });
        }).detach();
    }

    /// Whether the circuit differs from what was last saved or opened.
    pub(crate) fn has_unsaved_changes(&self, cx: &App) -> bool {
        Project::capture(self.circuit.read(cx).document()) != self.saved_project
    }

    /// Publishes the dirty state where the platform's terminate callback can read it.
    fn refresh_unsaved(&mut self, cx: &mut Context<Self>) {
        let dirty = self.has_unsaved_changes(cx);
        crate::quit_guard::set_unsaved(dirty);
        #[cfg(not(target_family = "wasm"))]
        self.sync_recovery(dirty, cx);
    }

    /// Keeps the recovery copy in step with the circuit: written (after a short delay,
    /// off the UI thread) while there are unsaved changes, removed once there are none.
    #[cfg(not(target_family = "wasm"))]
    fn sync_recovery(&mut self, dirty: bool, cx: &mut Context<Self>) {
        use crate::recovery::{self, Step};
        let Some(recovery) = self.recovery.clone() else { return };
        match recovery::step(dirty, self.recovery_on_disk, recovery::offer_pending()) {
            Step::Nothing => {}
            Step::Clear => {
                self.recovery_on_disk = false;
                self.recovery_stale = false;
                if let Err(error) = recovery.clear() {
                    eprintln!("Could not remove the recovery copy: {error}");
                }
            }
            Step::Schedule => {
                self.recovery_stale = true;
                self.schedule_autosave(cx);
            }
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        if self.autosave_pending {
            return;
        }
        self.autosave_pending = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(crate::recovery::AUTOSAVE_DELAY).await;
                let Ok(Some((project, recovery))) = this.update(cx, |this, cx| this.begin_autosave(cx)) else {
                    break;
                };
                let written = cx
                    .background_executor()
                    .spawn(async move { recovery.write(&project) })
                    .await;
                // Edits made during the write need another round.
                if !matches!(this.update(cx, |this, cx| this.finish_autosave(written, cx)), Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Captures what to write, or ends the autosave round when there is nothing to keep.
    #[cfg(not(target_family = "wasm"))]
    fn begin_autosave(&mut self, cx: &mut Context<Self>) -> Option<(Project, crate::recovery::Recovery)> {
        let recovery = self.recovery.clone()?;
        if crate::recovery::offer_pending() || !self.has_unsaved_changes(cx) {
            self.autosave_pending = false;
            let dirty = self.has_unsaved_changes(cx);
            self.sync_recovery(dirty, cx);
            return None;
        }
        self.recovery_stale = false;
        self.recovery_on_disk = true;
        Some((Project::capture(self.circuit.read(cx).document()), recovery))
    }

    /// Returns whether another round is needed.
    #[cfg(not(target_family = "wasm"))]
    fn finish_autosave(&mut self, written: Result<()>, cx: &mut Context<Self>) -> bool {
        if let Err(error) = written {
            eprintln!("Could not write the recovery copy: {error:#}");
        }
        let dirty = self.has_unsaved_changes(cx);
        if !dirty {
            // Saved or discarded while the write was in flight: drop the stale copy.
            self.autosave_pending = false;
            // The write may have recreated a file `Step::Clear` already removed.
            self.recovery_on_disk = true;
            self.sync_recovery(false, cx);
            return false;
        }
        if self.recovery_stale {
            return true;
        }
        self.autosave_pending = false;
        false
    }

    /// Start-up: if an earlier run left a recovery copy, ask whether to restore it.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn offer_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recovery) = self.recovery.clone().filter(|recovery| recovery.exists()) else { return };
        crate::recovery::set_offer_pending(true);
        // Other file actions wait until the question is answered.
        self.file_action_pending = true;
        let root = cx.entity();
        let executor = cx.background_executor().clone();
        window.spawn(cx, async move |cx| {
            let reader = recovery.clone();
            let read = executor.spawn(async move { reader.read() }).await;
            let answered = match read {
                Err(error) => {
                    let _ = recovery.clear();
                    let _ = cx.update(|window, cx| {
                        Self::show_file_error("recover the unsaved circuit (the damaged copy was removed)", &error, window, cx);
                    });
                    Some(None)
                }
                Ok(document) => {
                    let answer = cx.update(|window, cx| {
                        window.prompt(
                            PromptLevel::Info,
                            "Restore your unsaved circuit?",
                            Some("QCDesigner did not close normally last time. A copy of the circuit you were editing was recovered."),
                            &[PromptButton::ok("Restore"), PromptButton::new("Discard")],
                            cx,
                        )
                    });
                    let choice = match answer {
                        Ok(answer) => answer.await.ok().map(crate::recovery::button_index),
                        Err(_) => None,
                    };
                    match choice {
                        Some(0) => Some(Some(document)),
                        Some(_) => {
                            let _ = recovery.clear();
                            Some(None)
                        }
                        // The question went away unanswered: the copy is left untouched
                        // and autosave stays off for this session, so it is never
                        // overwritten.
                        None => None,
                    }
                }
            };
            if answered.is_some() {
                crate::recovery::set_offer_pending(false);
            }
            let _ = cx.update(|window, cx| {
                root.update(cx, |this, cx| {
                    this.file_action_pending = false;
                    if let Some(Some(document)) = answered {
                        this.use_recovered(document, window, cx);
                    }
                });
            });
        }).detach();
    }

    /// Opens a recovered circuit as unsaved work: unnamed file, marked in its title,
    /// and dirty so closing asks first.
    #[cfg(not(target_family = "wasm"))]
    fn use_recovered(&mut self, mut document: CircuitDocument, window: &mut Window, cx: &mut Context<Self>) {
        let name = match document.name() {
            "" => "Recovered circuit".to_string(),
            name => format!("{name} (recovered)"),
        };
        document.set_name(&name);
        self.use_document(None, document, window, cx);
        // Nothing was saved, so the baseline is the empty circuit (the name differs).
        self.saved_project = Project::capture(&CircuitDocument::default());
        // A copy from the previous run may still be on disk; the next clean state removes it.
        self.recovery_on_disk = true;
        self.refresh_unsaved(cx);
        cx.notify();
    }

    /// Window close button: let the window close when nothing is unsaved, otherwise
    /// ask first and quit (closing the only window quits) once the user agrees.
    pub(crate) fn allow_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.commit_pending_edits(window, cx);
        if crate::quit_guard::close_decision(self.has_unsaved_changes(cx)) == crate::quit_guard::Close::Allow {
            return true;
        }
        self.quit_app(window, cx);
        false
    }

    /// Quit after the same discard confirmation as New and Open.
    pub(crate) fn quit_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending {
            return;
        }
        self.commit_pending_edits(window, cx);
        self.file_action_pending = true;
        let root = cx.entity();
        window.spawn(cx, async move |cx| {
            let Some(confirmed_project) = Self::confirm_discard(&root, cx, "quitting").await else { return };
            let _ = cx.update(|_, cx| {
                let quit = root.update(cx, |this, cx| {
                    this.file_action_pending = false;
                    let current = Project::capture(this.circuit.read(cx).document());
                    // Edits made while the prompt was open need a new confirmation.
                    &current == confirmed_project.as_ref().unwrap_or(&this.saved_project)
                });
                if quit {
                    crate::app::quit_now(cx);
                }
            });
        }).detach();
    }

    /// View > Fit to Window.
    pub(crate) fn fit_to_window(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.circuit_view.update(cx, |view, cx| view.fit_to_window(cx));
    }

    /// Edit > Delete: the text selection in a focused field, otherwise the selected gate.
    pub(crate) fn delete_from_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::app::text_input_focused(window) {
            window.dispatch_action(Box::new(gpui_kit::component::input::Backspace), cx);
        } else {
            self.delete_selected_gate(window, cx);
        }
    }

    /// The About dialog: version, description, licence and bundled-asset credits.
    pub(crate) fn show_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        window.open_alert_dialog(cx, |alert, _, _| {
            alert
                .title(format!("QCDesigner {}", env!("CARGO_PKG_VERSION")))
                .description(
                    v_flex()
                        .gap_2()
                        .children(constants::about::LINES.iter().map(|line| div().child(*line))),
                )
                .ok_text("Close")
                .show_cancel(false)
        });
    }

    fn use_project(
        &mut self,
        path: PathBuf,
        document: CircuitDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A recovery copy must never become the save target (clearing it would then
        // delete the user's file): open it as unsaved work instead.
        #[cfg(not(target_family = "wasm"))]
        if self.recovery.as_ref().is_some_and(|recovery| recovery.contains(&path)) {
            self.use_recovered(document, window, cx);
            return;
        }
        // The web has no stable file paths, so only desktop paths are remembered.
        #[cfg(not(target_family = "wasm"))]
        crate::app::record_recent(&path, cx);
        self.use_document(Some(path), document, window, cx);
    }

    fn use_document(
        &mut self,
        path: Option<PathBuf>,
        mut document: CircuitDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Fit the width before capturing, so opening a file is not an unsaved edit.
        document.fit_columns();
        self.saved_project = Project::capture(&document);
        self.project_path = path;
        self.circuit.update(cx, |circuit, cx| {
            circuit.replace_document(document, cx);
            cx.notify();
        });
        self.circuit_settings_view.update(cx, |settings, cx| settings.refresh_values(window, cx));
        self.sync_name_input(window, cx);
        self.refresh_unsaved(cx);
        cx.notify();
    }

    fn show_file_error(action: &str, error: &anyhow::Error, window: &mut Window, cx: &mut App) {
        window.push_notification(
            Notification::new().message(format!("Could not {action}: {error:#}")),
            cx,
        );
    }

     // --- Titlebar ---

    /// Run an export, for the menu bar's Export submenu.
    pub(crate) fn export_as(&mut self, kind: ExportKind, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(&(_, _, export)) = EXPORT_FORMATS.iter().find(|(k, ..)| *k == kind) {
            export(self, window, cx);
        }
    }

    fn export_figure(&mut self, format: FigureFormat, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending || window.has_active_dialog(cx) {
            return;
        }
        self.commit_pending_edits(window, cx);
        let label = format.label();
        let svg = match self.circuit_view.read(cx).export_svg(window, cx) {
            Ok(svg) => svg,
            Err(error) => {
                window.push_notification(
                    Notification::new().message(format!("Could not export {label}: {error:#}")),
                    cx,
                );
                return;
            }
        };
        if matches!(format, FigureFormat::Png | FigureFormat::Jpeg) {
            self.open_export_options(svg, format, window, cx);
        } else {
            self.finish_figure_export(svg, format, RasterOptions::default(), window, cx);
        }
    }

    /// Ask for the raster options of a PNG or JPEG export, then export.
    fn open_export_options(&mut self, svg: String, format: FigureFormat, window: &mut Window, cx: &mut Context<Self>) {
        let size = match crate::figure_export::figure_size(&svg) {
            Ok(size) => size,
            Err(error) => {
                window.push_notification(
                    Notification::new().message(format!("Could not export {}: {error:#}", format.label())),
                    cx,
                );
                return;
            }
        };
        let initial = if matches!(format, FigureFormat::Jpeg) { self.jpeg_options } else { self.png_options };
        let root = cx.entity().downgrade();
        let on_confirm: crate::export_options_dialog::Confirm = std::rc::Rc::new(move |options, window, cx| {
            let Some(root) = root.upgrade() else { return };
            let svg = svg.clone();
            root.update(cx, |this, cx| {
                if matches!(format, FigureFormat::Jpeg) {
                    this.jpeg_options = options;
                } else {
                    this.png_options = options;
                }
                this.finish_figure_export(svg, format, options, window, cx);
            });
        });
        crate::export_options_dialog::open(format, size, initial, on_confirm, window, cx);
    }

    /// Render and save (native) or download (web) the figure with `options`.
    fn finish_figure_export(&mut self, svg: String, format: FigureFormat, options: RasterOptions, window: &mut Window, cx: &mut Context<Self>) {
        let label = format.label();
        #[cfg(target_family = "wasm")]
        {
            match crate::figure_export::render_figure(&svg, format, &options) {
                Ok(bytes) => crate::web_files::download(&self.default_name(format.into(), cx), format.mime(), &bytes),
                Err(error) => window.push_notification(
                    Notification::new().message(format!("Could not save {label}: {error:#}")),
                    cx,
                ),
            }
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let default_name = self.default_name(format.into(), cx);
            self.save_figure_to_path(svg, format, options, label, default_name, window, cx);
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn save_figure_to_path(&mut self, svg: String, format: FigureFormat, options: RasterOptions, label: &'static str, default_name: String, window: &mut Window, cx: &mut Context<Self>) {
        let directory = std::env::current_dir().unwrap_or_default();
        self.file_action_pending = true;
        let root = cx.entity().downgrade();
        let selection = crate::export_dialog::prompt(window, cx, &directory, &default_name);
        let executor = cx.background_executor().clone();
        window.spawn(cx, async move |cx| {
            let error = match selection.await {
                Ok(Ok(Some(path))) => executor.spawn(async move { save_figure(&path, &svg, format, &options) })
                    .await.err().map(|error| format!("{error:#}")),
                Ok(Ok(None)) => None,
                Ok(Err(error)) => Some(error.to_string()),
                Err(_) => Some("The save dialog closed unexpectedly.".into()),
            };
            let _ = cx.update(|window, cx| {
                if let Some(root) = root.upgrade() {
                    root.update(cx, |this, _| this.file_action_pending = false);
                }
                if let Some(error) = error {
                    window.push_notification(
                        Notification::new().message(format!("Could not save {label}: {error}")),
                        cx,
                    );
                }
            });
        }).detach();
    }

    fn export_latex(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending || window.has_active_dialog(cx) {
            return;
        }
        self.commit_pending_edits(window, cx);
        let source = match crate::quantikz_export::export_quantikz(self.circuit.read(cx).document()) {
            Ok(source) => source,
            Err(error) => {
                window.push_notification(
                    Notification::new().message(format!("Could not export LaTeX: {error}")),
                    cx,
                );
                return;
            }
        };
        self.show_code_export(source, FileKind::Latex, "LaTeX", constants::titlebar::EXPORT_LATEX_LABEL, window, cx);
    }

    fn export_tikz(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending || window.has_active_dialog(cx) {
            return;
        }
        self.commit_pending_edits(window, cx);
        let source = match self.circuit_view.read(cx).export_tikz(window, cx) {
            Ok(source) => source,
            Err(error) => {
                window.push_notification(
                    Notification::new().message(format!("Could not export TikZ: {error:#}")),
                    cx,
                );
                return;
            }
        };
        self.show_code_export(source, FileKind::Tikz, "TikZ", constants::titlebar::EXPORT_TIKZ_LABEL, window, cx);
    }

    fn export_openqasm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending || window.has_active_dialog(cx) {
            return;
        }
        self.commit_pending_edits(window, cx);
        let source = match crate::qasm_export::export_openqasm(self.circuit.read(cx).document()) {
            Ok(source) => source,
            Err(error) => {
                window.push_notification(
                    Notification::new().message(format!("Could not export OpenQASM 3: {error}")),
                    cx,
                );
                return;
            }
        };
        self.show_code_export(source, FileKind::OpenQasm, "OpenQASM 3", constants::titlebar::EXPORT_OPENQASM_LABEL, window, cx);
    }

    fn export_qiskit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_action_pending || window.has_active_dialog(cx) {
            return;
        }
        self.commit_pending_edits(window, cx);
        let source = match crate::qiskit_export::export_qiskit(self.circuit.read(cx).document()) {
            Ok(source) => source,
            Err(error) => {
                window.push_notification(
                    Notification::new().message(format!("Could not export Qiskit: {error}")),
                    cx,
                );
                return;
            }
        };
        self.show_code_export(source, FileKind::Python, "Qiskit", constants::titlebar::EXPORT_QISKIT_LABEL, window, cx);
    }

    /// Show the generated code in a popup with Copy, Cancel and Save File.
    fn show_code_export(&mut self, source: String, kind: FileKind, label: &'static str, menu_label: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let title = format!("Export {menu_label}");
        let root = cx.entity().downgrade();
        let shown = source.clone();
        let on_save: crate::code_export_dialog::Save = std::rc::Rc::new(move |window, cx| {
            let Some(root) = root.upgrade() else { return };
            let source = source.clone();
            root.update(cx, |this, cx| this.save_source(source, kind, label, window, cx));
        });
        crate::code_export_dialog::open(title, shown, on_save, window, cx);
    }

    /// Ask where to save exported text and write it there, reporting failures.
    fn save_source(&mut self, source: String, kind: FileKind, label: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let default_name = self.default_name(kind, cx);
        #[cfg(target_family = "wasm")]
        {
            let _ = (label, window);
            crate::web_files::download(&default_name, crate::web_files::TEXT_MIME, source.as_bytes());
            cx.notify();
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        self.save_source_to_path(source, &default_name, label, window, cx);
    }

    #[cfg(not(target_family = "wasm"))]
    fn save_source_to_path(&mut self, source: String, default_name: &str, label: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let directory = std::env::current_dir().unwrap_or_default();
        self.file_action_pending = true;
        let root = cx.entity().downgrade();
        let selection = crate::export_dialog::prompt(window, cx, &directory, default_name);
        let executor = cx.background_executor().clone();
        window.spawn(cx, async move |cx| {
            let error = match selection.await {
                Ok(Ok(Some(path))) => executor.spawn(async move { save_text(&path, &source) })
                    .await.err().map(|error| format!("{error:#}")),
                Ok(Ok(None)) => None,
                Ok(Err(error)) => Some(error.to_string()),
                Err(_) => Some("The save dialog closed unexpectedly.".into()),
            };
            let _ = cx.update(|window, cx| {
                if let Some(root) = root.upgrade() {
                    root.update(cx, |this, _| this.file_action_pending = false);
                }
                if let Some(error) = error {
                    window.push_notification(
                        Notification::new().message(format!("Could not save {label}: {error}")),
                        cx,
                    );
                }
            });
        }).detach();
    }

    /// The circuit name as an input that reads like a label until hovered or
    /// focused. It is the one part of the title bar that does not drag the window.
    fn render_name_field(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.name_input.read(cx).focus_handle(cx).is_focused(window);
        let text = self.name_input.read(cx).value().to_string();
        let measured = if text.is_empty() { constants::titlebar::TITLE_PLACEHOLDER.to_string() } else { text };
        let style = window.text_style();
        let font_size = rems(dimensions::TITLE_NAME_FONT_REMS).to_pixels(window.rem_size());
        let text_width = window
            .text_system()
            .shape_line(measured.clone().into(), font_size, &[style.to_run(measured.len())], None)
            .width;
        div()
            .id("circuit-name")
            .w(dimensions::title_name_width(f32::from(text_width)))
            .flex_shrink_0()
            .rounded(px(4.0))
            .border_1()
            .border_color(if focused { cx.theme().ring } else { gpui::transparent_black() })
            .hover(|style| style.bg(cx.theme().muted.opacity(0.5)))
            // Keep a click or double-click in the field from reaching the title bar's
            // own handling (maximise on double-click).
            .on_click(|_, _, cx| cx.stop_propagation())
            // Escape reaches the field as the input's own action, ahead of any key-down handler.
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.cancel_name_edit(window, cx)))
            .child(Input::new(&self.name_input).appearance(false).bordered(false).small())
    }

    fn render_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Browsers have no file system paths: show only the file's name there.
        let project_path = self.project_path.as_ref().and_then(|path| {
            let shown = if cfg!(target_family = "wasm") { path.file_name()?.to_string_lossy() } else { path.to_string_lossy() };
            Some(SharedString::from(shown.into_owned()))
        });
        let title = h_flex()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .px(dimensions::PADDING)
            .gap_2()
            .child(self.render_name_field(window, cx))
            .when_some(project_path, |title, path| {
                title.child(
                    // Stretch the text to the path column's resolved width.
                    // A row gives it an intrinsic width and clips the tail.
                    v_flex()
                        .id("active-project-path")
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis_start()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground.opacity(0.85))
                        .child(path.clone())
                        .tooltip(move |window, cx| Tooltip::new(path.clone()).build(window, cx)),
                )
            });

        let (theme_icon, theme_action) = if cx.theme().is_dark() {
            ("icons/sun.svg", "Switch to light mode")
        } else {
            ("icons/moon.svg", "Switch to dark mode")
        };

        TitleBar::new()
            .w_full()
            .min_w(px(0.0))
            // On macOS the OS draws the window controls. A single bounded
            // track also lets GPUI's content row shrink with the window.
            .when(cfg!(target_os = "macos"), |bar| bar.grid().grid_cols(1).grid_rows(1))
            .child(title)
            .child(
                h_flex()
                    .id("titlebar-actions")
                    .px(dimensions::PADDING)
                    .h_full()
                    .flex_shrink_0()
                    .when(cfg!(target_family = "wasm"), |actions| {
                        // The web build has no native menu bar, so file actions live here.
                        let open = cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_project(window, cx);
                        });
                        actions
                            .child(
                                Button::new("open project")
                                    .small()
                                    .label("Open")
                                    .tooltip("Open a .qcd project from your computer")
                                    .with_variant(ButtonVariant::Ghost)
                                    .on_click(open),
                            )
                    })
                    // Beside Open. Not every platform has a menu bar.
                    .child(
                        Button::new("import circuit")
                            .small()
                            .label("Import")
                            .tooltip("Import OpenQASM, Qiskit or Quantikz code")
                            .with_variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.import_circuit(window, cx);
                            })),
                    )
                    .when(cfg!(target_family = "wasm"), |actions| {
                        let save = cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.save_project(window, cx);
                        });
                        actions
                            .child(
                                Button::new("save project")
                                    .small()
                                    .label("Save")
                                    .tooltip("Download this circuit as a .qcd project")
                                    .with_variant(ButtonVariant::Ghost)
                                    .on_click(save),
                            )
                    })
                    .child(
                        Button::new("theme toggle")
                            .small()
                            .icon(Icon::default().path(theme_icon))
                            .accessibility_label(theme_action)
                            .tooltip(theme_action)
                            .with_variant(ButtonVariant::Ghost)
                            .on_click(|_, _, cx| {
                                  // Prevent titlebar double-click maximization behind button
                                 cx.stop_propagation();
                                 let app_settings = cx.global_mut::<AppSettings>();
                                app_settings.toggle_theme();
                                Theme::change(app_settings.theme, None, cx);
                            })
                    )
                    // macOS shows About in the app menu; elsewhere there is no native menu bar.
                    .when(!cfg!(target_os = "macos"), |actions| {
                        actions.child(
                            Button::new("about")
                                .small()
                                .icon(Icon::default().path("icons/info.svg"))
                                .accessibility_label("About QCDesigner")
                                .tooltip("About QCDesigner")
                                .with_variant(ButtonVariant::Ghost)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.show_about(window, cx);
                                })),
                        )
                    })
                    .child({
                        let root = cx.entity().downgrade();
                        Button::new("export")
                            .small()
                            .icon(Icon::default().path("assets/share.svg"))
                            .label(constants::titlebar::EXPORT_LABEL)
                            .with_variant(ButtonVariant::Ghost)
                            .dropdown_menu(move |menu, _, _| {
                                EXPORT_FORMATS.iter().fold(menu, |menu, &(_, label, export)| {
                                    let root = root.clone();
                                    menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                                        // Let the popover dismiss and restore focus before opening the save sheet.
                                        let root = root.clone();
                                        window.defer(cx, move |window, cx| {
                                            let _ = root.update(cx, |this, cx| export(this, window, cx));
                                        });
                                    }))
                                })
                            })
                    })
              )
     }

     // --- Render ---
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on_key_down = cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if this.circuit_view.update(cx, |view, cx| view.handle_key_down(event, window, cx)) {
                cx.stop_propagation();
            }
        });
        let on_key_up = cx.listener(|this, event: &KeyUpEvent, _, cx| {
            this.circuit_view.update(cx, |view, cx| view.handle_key_up(event, cx));
        });
        // Escape leaves full screen; otherwise it passes on, to a text field, dialog or menu.
        let exit_fullscreen = cx.listener(|_, _: &crate::app::ExitFullscreen, window, cx| {
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            } else {
                cx.propagate();
            }
        });
        // Gate clipboard actions, from the Edit menu and the Editor-context key bindings.
        // A focused text input handles its own and never lets these through.
        let copy_gates = cx.listener(|this, _: &gpui_kit::component::input::Copy, window, cx| this.copy_gates(window, cx));
        let cut_gates = cx.listener(|this, _: &gpui_kit::component::input::Cut, window, cx| this.cut_gates(window, cx));
        let paste_gates = cx.listener(|this, _: &gpui_kit::component::input::Paste, window, cx| this.paste_gates(window, cx));
        let select_all_gates = cx.listener(|this, _: &gpui_kit::component::input::SelectAll, window, cx| this.select_all_gates(window, cx));
        let duplicate_gates = cx.listener(|this, _: &crate::app::DuplicateSelection, window, cx| this.duplicate_gates(window, cx));
        // The browser never exposes dropped files as paths, so this fires on desktop only.
        let on_drop = cx.listener(|this, paths: &ExternalPaths, window, cx| {
            #[cfg(not(target_family = "wasm"))]
            this.drop_paths(paths.paths(), window, cx);
            #[cfg(target_family = "wasm")]
            let _ = (this, paths, window, cx);
        });
        let titlebar = self.render_titlebar(window, cx);

        let circuit_view = self.circuit_view.clone();
        let gate_selector_view = self.gate_selector_view.clone();
        let circuit_settings_view = self.circuit_settings_view.clone();
        let gate_settings_view = self.gate_settings_view.clone();

        let right_panel = match self.active_tab_ix {
            0 => div()
                .id("gate-settings-scroll")
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(gate_settings_view)
                .into_any_element(),
            // Like the gate settings tab, the wrapper scrolls; flex_1/min_h_0 bound its
            // height so it does not grow to its content and get clipped by the window.
            _ => div()
                .id("circuit-settings-scroll")
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(circuit_settings_view)
                .into_any_element(),
        };

        div()
            .size_full()
            .key_context(crate::app::EDITOR_CONTEXT)
            .track_focus(&self.focus_handle)
            // Zoom shortcuts and Space-to-pan live with the canvas.
            .on_key_down(on_key_down)
            .on_key_up(on_key_up)
            .on_action(exit_fullscreen)
            .on_action(copy_gates)
            .on_action(cut_gates)
            .on_action(paste_gates)
            .on_action(select_all_gates)
            .on_action(duplicate_gates)
            .when(cfg!(not(target_family = "wasm")), |this| this.on_drop(on_drop))
            .child(
                v_flex()
                    .size_full()
                    .child(titlebar)
                    .child(Separator::horizontal())
                    .child(div().w_full().flex_1().min_h_0().child(
                        h_resizable("main")
                            .child(resizable_panel().child(
                                v_resizable("vertical resize")
                                    .child(resizable_panel()
                                        .child(circuit_view)
                                    )
                                    .child(resizable_panel()
                                        .size(dimensions::root_view::RIGHT_PANEL_SIZE)
                                        .size_range(dimensions::root_view::RIGHT_PANEL_MIN..dimensions::root_view::RIGHT_PANEL_MAX)
                                        .child(gate_selector_view)
                                    )
                            ))
                            .child(resizable_panel()
                                .size(dimensions::root_view::BOTTOM_PANEL_SIZE)
                                .size_range(dimensions::root_view::BOTTOM_PANEL_MIN..dimensions::root_view::BOTTOM_PANEL_MAX)
                                .child(
                                    v_flex()
                                        .size_full()
                                        .items_center()
                                        .child(
                                            TabBar::new("settings selector")
                                                .w_full()
                                                .menu(false)
                                                .selected_index(self.active_tab_ix)
                                                .on_click(cx.listener(|this, ix: &usize, window, cx| {
                                                    this.set_active_tab(*ix, window, cx);
                                                }))
                                                .child(constants::root_view::GATE_SETTINGS)
                                                .child(constants::root_view::CIRCUIT_SETTINGS)
                                        )
                                        .child(right_panel)
                                    )
                            )
                    ))
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[::gpui::test]
    fn undo_and_redo_shortcuts_do_nothing_while_the_code_popup_is_open(cx: &mut ::gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_reduce_motion(true);
            crate::app::init(cx);
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| RootView::new(window, cx));
            gpui_kit::component::Root::new(view, window, cx)
        });
        let view = cx.update(|_, cx| root.read(cx).view().clone().downcast::<RootView>().unwrap());
        cx.simulate_resize(size(px(1400.0), px(900.0)));
        // The app's global handlers act on the active window.
        cx.update(|window, _| window.activate_window());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let circuit = cx.update(|_, cx| view.read(cx).circuit.clone());
        circuit.update(cx, |circuit, _| {
            circuit.set_wire_classical(0, true);
            circuit.commit_edit();
        });
        let state = |cx: &mut ::gpui::VisualTestContext| {
            cx.update(|_, cx| {
                let circuit = circuit.read(cx);
                (circuit.can_undo(), circuit.can_redo(), crate::qiskit_export::export_qiskit(circuit.document()).unwrap())
            })
        };
        let before = state(cx);
        assert!(before.0 && !before.1);

        cx.update(|window, cx| view.update(cx, |view, cx| view.export_qiskit(window, cx)));
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(cx.update(|window, cx| window.has_active_dialog(cx)));

        cx.simulate_keystrokes("secondary-z");
        cx.run_until_parked();
        assert_eq!(state(cx), before);
        cx.simulate_keystrokes("secondary-shift-z");
        cx.run_until_parked();
        assert_eq!(state(cx), before);

        // With the popup closed, undo works again.
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_keystrokes("secondary-z");
        cx.run_until_parked();
        assert_ne!(state(cx), before);
    }
}

#[cfg(test)]
mod import_tests {
    use super::*;
    use crate::import_dialog::{BUTTON_BOUNDS, ImportView, LAST_VIEW};
    use core::prelude::v1::test;

    const BELL: &str = "OPENQASM 3.0;\nqubit[2] q;\nh q[0];\ncx q[0], q[1];\n";

    type Setup<'a> = (Entity<RootView>, &'a mut ::gpui::VisualTestContext);

    /// The editor as the app sets it up, so real key bindings and handlers apply.
    fn open_root(cx: &mut ::gpui::TestAppContext) -> Setup<'_> {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_reduce_motion(true);
            crate::app::init(cx);
        });
        let (root, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| RootView::new(window, cx));
            gpui_kit::component::Root::new(view, window, cx)
        });
        let view = cx.update(|_, cx| root.read(cx).view().clone().downcast::<RootView>().unwrap());
        cx.simulate_resize(size(px(1400.0), px(900.0)));
        cx.update(|window, _| window.activate_window());
        draw(cx);
        (view, cx)
    }

    fn draw(cx: &mut ::gpui::VisualTestContext) {
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    /// Give the circuit one unsaved, undoable edit.
    fn edit(view: &Entity<RootView>, cx: &mut ::gpui::VisualTestContext) {
        cx.update(|_, cx| {
            view.read(cx).circuit.clone().update(cx, |circuit, cx| {
                circuit.set_wire_classical(2, true);
                circuit.commit_edit();
                cx.notify();
            })
        });
        draw(cx);
    }

    fn open_dialog(view: &Entity<RootView>, cx: &mut ::gpui::VisualTestContext) -> Entity<ImportView> {
        cx.update(|window, cx| view.update(cx, |view, cx| view.import_circuit(window, cx)));
        draw(cx);
        assert!(cx.update(|window, cx| window.has_active_dialog(cx)));
        LAST_VIEW.with(|view| view.borrow().clone()).expect("dialog view")
    }

    fn is_open(cx: &mut ::gpui::VisualTestContext) -> bool {
        draw(cx);
        cx.update(|window, cx| window.has_active_dialog(cx))
    }

    fn click(cx: &mut ::gpui::VisualTestContext, name: &'static str) {
        let bounds = BUTTON_BOUNDS.with(|map| map.borrow().get(name).copied()).expect("button laid out");
        cx.simulate_click(bounds.center(), Default::default());
        draw(cx);
    }

    fn set_text(dialog: &Entity<ImportView>, text: &str, cx: &mut ::gpui::VisualTestContext) {
        let text = text.to_string();
        cx.update(|window, cx| {
            let editor = dialog.read(cx).editor.clone();
            editor.update(cx, |editor, cx| editor.set_value(text, window, cx));
        });
        draw(cx);
    }

    fn text(dialog: &Entity<ImportView>, cx: &mut ::gpui::VisualTestContext) -> String {
        cx.update(|_, cx| dialog.read(cx).editor.read(cx).value().to_string())
    }

    /// Gates, whether the edit made by `edit` is there, path and whether there are unsaved changes.
    fn state(view: &Entity<RootView>, cx: &mut ::gpui::VisualTestContext) -> (usize, bool, Option<PathBuf>, bool) {
        cx.update(|_, cx| {
            let view = view.read(cx);
            let document = view.circuit.read(cx).document();
            assert_eq!(document.name(), "");
            (document.gates().count(), document.is_classical_wire(2), view.project_path.clone(), view.has_unsaved_changes(cx))
        })
    }

    #[::gpui::test]
    fn an_import_is_unsaved_work_with_no_path(cx: &mut ::gpui::TestAppContext) {
        let (view, cx) = open_root(cx);
        cx.update(|_, cx| view.update(cx, |view, _| view.project_path = Some(PathBuf::from("/nowhere/bell.qasm"))));
        let dialog = open_dialog(&view, cx);
        set_text(&dialog, BELL, cx);
        click(cx, "import");
        assert!(!is_open(cx));
        // Nothing was unsaved, so there is no prompt.
        assert!(!cx.has_pending_prompt());
        assert_eq!(state(&view, cx), (2, false, None, true));
        cx.update(|_, cx| {
            let view = view.read(cx);
            assert!(!view.file_action_pending);
            assert!(!view.circuit.read(cx).can_undo());
        });
        // Save must ask where, not reuse any path.
        cx.update(|window, cx| view.update(cx, |view, cx| view.save_project(window, cx)));
        draw(cx);
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        draw(cx);
        assert_eq!(state(&view, cx), (2, false, None, true));
        // Closing asks first.
        assert!(!cx.update(|window, cx| view.update(cx, |view, cx| view.allow_window_close(window, cx))));
        draw(cx);
        assert!(cx.has_pending_prompt());
    }

    #[::gpui::test]
    fn unsaved_changes_are_asked_about_and_cancel_keeps_them(cx: &mut ::gpui::TestAppContext) {
        let (view, cx) = open_root(cx);
        edit(&view, cx);
        let dialog = open_dialog(&view, cx);
        set_text(&dialog, BELL, cx);
        click(cx, "import");
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        draw(cx);
        assert_eq!(state(&view, cx), (0, true, None, true));
        cx.update(|_, cx| assert!(!view.read(cx).file_action_pending));

        let dialog = open_dialog(&view, cx);
        set_text(&dialog, BELL, cx);
        click(cx, "import");
        cx.simulate_prompt_answer("Discard Changes");
        draw(cx);
        assert_eq!(state(&view, cx), (2, false, None, true));
    }

    #[::gpui::test]
    fn an_error_keeps_the_text_and_the_circuit(cx: &mut ::gpui::TestAppContext) {
        let (view, cx) = open_root(cx);
        edit(&view, cx);
        let dialog = open_dialog(&view, cx);
        let bad = "OPENQASM 3.0;\nqubit q;\nfor x {}\n";
        set_text(&dialog, bad, cx);
        click(cx, "import");
        assert!(is_open(cx));
        assert!(!cx.has_pending_prompt());
        assert_eq!(text(&dialog, cx), bad);
        let error = cx.update(|_, cx| dialog.read(cx).error.clone()).unwrap();
        assert!(error.starts_with("Line 3:"), "{error}");
        assert!(state(&view, cx).1);
        // Choosing the wrong format is an error too.
        set_text(&dialog, BELL, cx);
        click(cx, "Quantikz");
        click(cx, "import");
        assert!(is_open(cx));
        click(cx, "OpenQASM");
        click(cx, "import");
        assert!(!is_open(cx));
    }

    #[::gpui::test]
    fn typing_keys_edit_the_box_and_never_the_circuit(cx: &mut ::gpui::TestAppContext) {
        let (view, cx) = open_root(cx);
        cx.update(|_, cx| {
            view.read(cx).circuit.clone().update(cx, |circuit, cx| {
                circuit.click_empty_cell(crate::utils::Coordinate { row: 0, column: 0 });
                circuit.place_at_pending(&crate::utils::gate_preset::FIXED_PRESETS[1], cx);
                circuit.select_all();
                cx.notify();
            })
        });
        draw(cx);
        let before = cx.update(|_, cx| view.read(cx).circuit.read(cx).document().clone());
        let dialog = open_dialog(&view, cx);
        cx.simulate_input("ab");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("cd");
        cx.simulate_keystrokes("backspace left delete");
        draw(cx);
        assert_eq!(text(&dialog, cx), "ab\n");
        cx.simulate_keystrokes("secondary-z secondary-a secondary-c secondary-x secondary-v");
        draw(cx);
        assert!(is_open(cx), "Enter must not import or close");
        assert_eq!(cx.update(|_, cx| view.read(cx).circuit.read(cx).document().clone()), before);
        // The menu's Delete, with focus on a button rather than the box.
        click(cx, "Qiskit");
        cx.update(|window, cx| view.update(cx, |view, cx| view.delete_selected_gate(window, cx)));
        cx.simulate_keystrokes("backspace delete secondary-z");
        draw(cx);
        assert_eq!(cx.update(|_, cx| view.read(cx).circuit.read(cx).document().clone()), before);
    }

    #[::gpui::test]
    fn escape_and_cancel_close_without_importing(cx: &mut ::gpui::TestAppContext) {
        let (view, cx) = open_root(cx);
        let dialog = open_dialog(&view, cx);
        cx.simulate_input(BELL);
        cx.simulate_keystrokes("escape");
        assert!(!is_open(cx));
        assert!(text(&dialog, cx).contains("qubit"));
        open_dialog(&view, cx);
        click(cx, "cancel");
        assert!(!is_open(cx));
        assert_eq!(state(&view, cx), (0, false, None, false));
    }

    #[::gpui::test]
    fn a_chosen_file_fills_the_box_and_its_extension_helps(cx: &mut ::gpui::TestAppContext) {
        let (view, cx) = open_root(cx);
        let dialog = open_dialog(&view, cx);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("circuit.py");
        // Without the constructor, only the extension says this is Python.
        std::fs::write(&path, "\u{feff}qc.h(0)\n").unwrap();
        let read = crate::import_dialog::read_source(&path);
        cx.update(|window, cx| dialog.update(cx, |dialog, cx| dialog.use_file("circuit.py", read, window, cx)));
        draw(cx);
        assert_eq!(text(&dialog, cx), "qc.h(0)\n");
        click(cx, "import");
        let error = cx.update(|_, cx| dialog.read(cx).error.clone()).unwrap();
        assert!(error.contains("QuantumCircuit"), "{error}");

        for (bytes, about) in [
            (vec![b' '; crate::import::MAX_SOURCE_BYTES + 100], "larger than"),
            (vec![0xff, 0xfe, 0x00], "UTF-8"),
        ] {
            std::fs::write(&path, bytes).unwrap();
            let error = crate::import_dialog::read_source(&path).unwrap_err();
            assert!(error.message.contains(about), "{error}");
        }
        assert!(crate::import_dialog::read_source(directory.path()).is_err());
    }
}
