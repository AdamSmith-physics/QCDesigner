use gpui_kit::{App, AppContext, Entity, SharedString};
use std::collections::HashMap;

use super::circuit_document::CircuitDocument;
use super::editor_state::EditorState;
use crate::components::LatexLabel;
use crate::models::{Gate, RenderSettings};
use crate::utils::{Coordinate, GateId, GateType, constants::gate_button};

/// Editor session for one circuit document.
#[derive(Default)]
pub struct Circuit {
    document: CircuitDocument,
    labels: HashMap<GateId, Entity<LatexLabel>>,
    editor: EditorState,
    resize_notice: Option<SharedString>,
    selection_epoch: u64,
}

impl Circuit {
    pub fn document(&self) -> &CircuitDocument {
        &self.document
    }

    pub fn render_settings_mut(&mut self) -> &mut RenderSettings {
        &mut self.document.render_settings
    }

    /// Place `operation` at the pending cell, select the new gate and clear the
    /// pending cell. Does nothing when there is no pending cell.
    pub fn place_at_pending(&mut self, operation: GateType, cx: &mut App) {
        if let Some(id) = self.editor.place_at_pending(&mut self.document, operation) {
            self.selection_epoch += 1;
            self.resize_notice = None;
            let label = self.document.gate(id).unwrap().label.clone();
            let entity = cx.new(|_| {
                LatexLabel::new(label, gate_button::LATEX_FONT_SIZE, gate_button::BUTTON_FG)
            });
            self.labels.insert(id, entity);
        }
    }

    pub fn remove_gate(&mut self, id: GateId) {
        if self.editor.remove(&mut self.document, id).is_some() {
            self.labels.remove(&id);
            self.resize_notice = None;
        }
    }

    pub fn pending_cell(&self) -> Option<Coordinate> {
        self.editor.pending()
    }

    pub fn click_empty_cell(&mut self, cell: Coordinate) {
        self.editor.click_empty_cell(cell);
    }

    pub fn select_gate(&mut self, id: GateId) {
        if self.editor.select(&self.document, id) {
            self.selection_epoch += 1;
        }
    }

    /// Clear both the gate selection and the pending cell.
    pub fn clear_selection(&mut self) {
        self.editor.clear();
    }

    /// Increments each time a gate is selected, even if it was already selected,
    /// so views can react to a selection action rather than to any change.
    pub fn selection_epoch(&self) -> u64 {
        self.selection_epoch
    }

    pub fn is_selected(&self, id: GateId) -> bool {
        self.editor.selected() == Some(id)
    }

    pub fn selected_gate(&self) -> Option<&Gate> {
        self.document.gate(self.editor.selected()?)
    }

    /// Invariant: every gate in the document has an entry in `labels`, created
    /// in `place_at_pending`. Any new placement path must create the label entity too.
    pub fn latex_label(&self, id: GateId) -> &Entity<LatexLabel> {
        &self.labels[&id]
    }

    pub fn set_selected_label(&mut self, text: SharedString, cx: &mut App) {
        if let Some(gate) = self
            .editor
            .selected()
            .and_then(|id| self.document.gate_mut(id))
            .filter(|gate| gate.operation().label_editable())
        {
            gate.label = text.to_string();
            self.labels[&gate.id()].update(cx, |label, cx| label.set_latex(text, cx));
        }
    }

    pub fn set_selected_render_latex(&mut self, enabled: bool) {
        if let Some(gate) = self.editor.selected().and_then(|id| self.document.gate_mut(id)) {
            gate.render_latex = enabled;
        }
    }

    pub fn resize_notice(&self) -> Option<&SharedString> {
        self.resize_notice.as_ref()
    }

    pub fn set_rows(&mut self, rows: i64) {
        let applied = usize::try_from(rows)
            .is_ok_and(|rows| self.editor.set_rows(&mut self.document, rows));
        self.resize_notice = (!applied).then(|| {
            if rows < 1 {
                "A circuit needs at least one qubit.".into()
            } else {
                "Can't remove a qubit that still has a gate. Delete the gate first.".into()
            }
        });
    }

    pub fn increase_rows(&mut self) {
        if self.document.rows() < 10 {
            self.set_rows(self.document.rows() as i64 + 1);
        }
    }

    pub fn decrease_rows(&mut self) {
        self.set_rows(self.document.rows() as i64 - 1);
    }
}
