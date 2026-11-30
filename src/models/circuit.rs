use gpui_kit::{App, AppContext, Entity, SharedString};
use std::collections::HashMap;

use super::circuit_document::CircuitDocument;
use crate::components::LatexLabel;
use crate::models::{Gate, RenderSettings};
use crate::utils::{Coordinate, GateId, GateType, constants::gate_button};

/// Editor session for one circuit document.
#[derive(Default)]
pub struct Circuit {
    document: CircuitDocument,
    labels: HashMap<GateId, Entity<LatexLabel>>,
    selected: Option<GateId>,
    pub last_clicked: Option<Coordinate>,
}

impl Circuit {
    pub fn document(&self) -> &CircuitDocument {
        &self.document
    }

    pub fn render_settings_mut(&mut self) -> &mut RenderSettings {
        &mut self.document.render_settings
    }

    pub fn add_gate(&mut self, coordinate: Coordinate, cx: &mut App) {
        if let Ok(id) = self.document.place(
            GateType::SingleQubit,
            coordinate.column,
            vec![coordinate.row],
        ) {
            let label = self.document.gate(id).unwrap().label.clone();
            let entity = cx.new(|_| {
                LatexLabel::new(label, gate_button::LATEX_FONT_SIZE, gate_button::BUTTON_FG)
            });
            self.labels.insert(id, entity);
            self.last_clicked = Some(coordinate);
        }
    }

    // Will be wired up by the gate-deletion task (roadmap task 3).
    #[allow(dead_code)]
    pub fn remove_gate(&mut self, id: GateId) {
        if let Some(gate) = self.document.remove(id) {
            self.labels.remove(&id);
            if self.selected == Some(id) {
                self.deselect_gate();
            }
            if self
                .last_clicked
                .is_some_and(|cell| cell.column == gate.column && gate.span().contains(&cell.row))
            {
                self.last_clicked = None;
            }
        }
    }

    pub fn select_gate(&mut self, id: GateId) {
        if self.document.gate(id).is_some() {
            self.selected = Some(id);
        }
    }

    pub fn deselect_gate(&mut self) {
        self.selected = None;
    }

    pub fn is_selected(&self, id: GateId) -> bool {
        self.selected == Some(id)
    }

    pub fn selected_gate(&self) -> Option<&Gate> {
        self.document.gate(self.selected?)
    }

    /// Invariant: every gate in the document has an entry in `labels`, created
    /// in `add_gate`. Any new placement path must create the label entity too.
    pub fn latex_label(&self, id: GateId) -> &Entity<LatexLabel> {
        &self.labels[&id]
    }

    pub fn set_selected_label(&mut self, text: SharedString, cx: &mut App) {
        if let Some(gate) = self.selected.and_then(|id| self.document.gate_mut(id)) {
            gate.label = text.to_string();
            self.labels[&gate.id()].update(cx, |label, cx| label.set_latex(text, cx));
        }
    }

    pub fn set_selected_render_latex(&mut self, enabled: bool) {
        if let Some(gate) = self.selected.and_then(|id| self.document.gate_mut(id)) {
            gate.render_latex = enabled;
        }
    }

    pub fn set_rows(&mut self, rows: i64) {
        if let Ok(rows) = usize::try_from(rows) {
            self.document.set_rows(rows);
        }
    }

    pub fn increase_rows(&mut self) {
        if self.document.rows() < 10 {
            self.document.set_rows(self.document.rows() + 1);
        }
    }

    pub fn decrease_rows(&mut self) {
        self.document.set_rows(self.document.rows() - 1);
    }
}
