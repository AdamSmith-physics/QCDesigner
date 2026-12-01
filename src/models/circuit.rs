use gpui_kit::{App, AppContext, Entity, SharedString};
use std::collections::HashMap;

use super::circuit_document::CircuitDocument;
use super::editor_state::EditorState;
use crate::components::LatexLabel;
use super::circuit_document::PlacementError;
use crate::models::{Gate, RenderSettings};
use crate::utils::{Coordinate, GateId, GateType, constants::{gate_button, gate_selector}};

/// Editor session for one circuit document.
#[derive(Default)]
pub struct Circuit {
    document: CircuitDocument,
    labels: HashMap<GateId, Entity<LatexLabel>>,
    editor: EditorState,
    resize_notice: Option<SharedString>,
    /// Why the last operand change for the selected gate was rejected.
    operand_notice: Option<SharedString>,
    selection_epoch: u64,
}

impl Circuit {
    pub fn document(&self) -> &CircuitDocument {
        &self.document
    }

    pub fn replace_document(&mut self, document: CircuitDocument, cx: &mut App) {
        self.labels = document
            .gates()
            .map(|gate| (gate.id(), Self::label_entity(gate, cx)))
            .collect();
        self.document = document;
        self.editor.clear();
        self.resize_notice = None;
        self.operand_notice = None;
    }

    fn label_entity(gate: &Gate, cx: &mut App) -> Entity<LatexLabel> {
        cx.new(|_| {
            LatexLabel::new(gate.label.clone(), gate_button::LABEL_FONT_SIZE, gate_button::BUTTON_FG)
        })
    }

    pub fn render_settings_mut(&mut self) -> &mut RenderSettings {
        &mut self.document.render_settings
    }

    /// Place `operation` with the preset `label` at the pending cell, select the new gate and clear the
    /// pending cell. Does nothing when there is no pending cell or no legal placement.
    ///
    /// This is the only placement path, so every gate gets a label entity here,
    /// including a CNOT whose label is never shown.
    pub fn place_at_pending(&mut self, operation: GateType, label: &str, cx: &mut App) {
        if let Some(id) = self.editor.place_at_pending(&mut self.document, operation, label) {
            self.selection_epoch += 1;
            self.resize_notice = None;
            self.operand_notice = None;
            let gate = self.document.gate(id).unwrap();
            self.labels.insert(id, Self::label_entity(gate, cx));
        }
    }

    pub fn remove_gate(&mut self, id: GateId) {
        if self.editor.remove(&mut self.document, id).is_some() {
            self.labels.remove(&id);
            self.resize_notice = None;
            self.operand_notice = None;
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
            self.operand_notice = None;
        }
    }

    /// Clear both the gate selection and the pending cell.
    pub fn clear_selection(&mut self) {
        self.editor.clear();
        self.operand_notice = None;
    }

    /// Why a CNOT can't be placed at the pending cell, or `None` when it can
    /// (or when there is no pending cell).
    pub fn cnot_unavailable_reason(&self) -> Option<&'static str> {
        let cell = self.editor.pending()?;
        self.document
            .cnot_target(cell)
            .is_none()
            .then_some(gate_selector::CNOT_UNAVAILABLE)
    }

    pub fn operand_notice(&self) -> Option<&SharedString> {
        self.operand_notice.as_ref()
    }

    /// Reassign the selected gate's ordered operands. A rejected change keeps
    /// the gate unchanged and records an explanation in `operand_notice`.
    pub fn set_selected_operands(&mut self, operands: Vec<usize>) {
        let Some(id) = self.editor.selected() else { return };
        self.operand_notice = self.document.set_operands(id, operands).err().map(Self::operand_error_text);
    }

    fn operand_error_text(error: PlacementError) -> SharedString {
        match error {
            PlacementError::RepeatedOperand => "Control and target must be on different wires.".into(),
            PlacementError::OutsideGrid => "That wire is outside the circuit.".into(),
            PlacementError::Occupied => {
                "That would cross another gate in this column. Move or delete it first.".into()
            }
            PlacementError::WrongOperandCount | PlacementError::UnknownGate => {
                "This gate can't use those wires.".into()
            }
        }
    }

    /// Whether operand `index` of the selected gate can move to `wire` (swapping
    /// with another operand already there), or why not.
    pub fn operand_choice(&self, index: usize, wire: usize) -> Result<(), SharedString> {
        let gate = self.selected_gate().ok_or_else(|| SharedString::from("No gate is selected."))?;
        self.document
            .check_operands(gate.id(), &gate.operands_with(index, wire))
            .map_err(Self::operand_error_text)
    }

    /// Move operand `index` of the selected gate to `wire`; choosing another
    /// operand's wire swaps the two.
    pub fn choose_selected_operand(&mut self, index: usize, wire: usize) {
        if let Some(operands) = self.selected_gate().map(|gate| gate.operands_with(index, wire)) {
            self.set_selected_operands(operands);
        }
    }

    /// Swap a two-operand gate's operands (for CNOT, control and target).
    /// Always legal, because the span is unchanged.
    pub fn swap_selected_operands(&mut self) {
        if let Some(operands) = self.selected_gate().map(|gate| gate.operands().to_vec()) {
            self.set_selected_operands(operands.into_iter().rev().collect());
        }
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
    /// when placing a gate or replacing the document.
    pub fn latex_label(&self, id: GateId) -> &Entity<LatexLabel> {
        &self.labels[&id]
    }

    pub fn set_selected_label(&mut self, text: SharedString, cx: &mut App) {
        if let Some(gate) = self
            .editor
            .selected()
            .and_then(|id| self.document.gate_mut(id))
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
            } else if !CircuitDocument::supports_grid(rows as usize, self.document.columns()) {
                "That would exceed the maximum grid size.".into()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::lock_ids;

    #[test]
    fn operand_choices_swap_disable_and_explain() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = circuit.document.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        circuit.document.place(GateType::SingleQubit, 1, vec![2], "U").unwrap();
        circuit.select_gate(id);
        let operands = |circuit: &Circuit| circuit.selected_gate().unwrap().operands().to_vec();

        circuit.swap_selected_operands();
        assert_eq!(operands(&circuit), [1, 0]);
        circuit.swap_selected_operands();
        assert_eq!(operands(&circuit), [0, 1]);

        // Every wire but the blocked one is a legal choice; picking the
        // control's wire for the target swaps them.
        assert!(circuit.operand_choice(1, 0).is_ok());
        assert!(circuit.operand_choice(0, 1).is_ok());
        assert!(circuit.operand_choice(1, 2).is_err());
        assert!(circuit.operand_choice(0, 2).is_err());
        circuit.choose_selected_operand(1, 0);
        assert_eq!(operands(&circuit), [1, 0]);
        assert!(circuit.operand_notice().is_none());

        // A rejected change explains itself and keeps the gate.
        circuit.choose_selected_operand(0, 2);
        assert!(circuit.operand_notice().is_some());
        assert_eq!(operands(&circuit), [1, 0]);
        assert_eq!(circuit.selected_gate().unwrap().id(), id);

        // Freeing wire 2 allows a CNOT across the empty wire 1.
        let blocker = circuit.document.gate_at(Coordinate { row: 2, column: 1 }).unwrap().id();
        circuit.document.remove(blocker);
        circuit.choose_selected_operand(1, 2);
        assert_eq!(operands(&circuit), [1, 2]);
        circuit.choose_selected_operand(0, 0);
        assert_eq!(operands(&circuit), [0, 2]);
        assert!(circuit.operand_notice().is_none());
    }

    #[test]
    fn cnot_palette_reason_follows_the_pending_cell() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        assert_eq!(circuit.cnot_unavailable_reason(), None);
        circuit.click_empty_cell(Coordinate { row: 1, column: 0 });
        assert_eq!(circuit.cnot_unavailable_reason(), None);
        circuit.document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        circuit.document.place(GateType::SingleQubit, 0, vec![2], "H").unwrap();
        assert_eq!(circuit.cnot_unavailable_reason(), Some(gate_selector::CNOT_UNAVAILABLE));
    }
}
