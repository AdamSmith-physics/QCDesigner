use gpui_kit::{App, AppContext, Entity, SharedString};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};

use super::circuit_document::CircuitDocument;
use super::editor_state::EditorState;
use super::history::History;
use crate::components::LatexLabel;
use super::circuit_document::PlacementError;
use crate::models::{Gate, RenderSettings};
use crate::utils::{Coordinate, GateId, GateType, GatePreset, Rotation, constants::{gate_button, gate_selector}};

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
    history: History,
    /// Gate whose label or angle edit is still open; further label and angle
    /// edits on it join the same undo step until `commit_edit` or another action closes it.
    open_property_edit: Option<GateId>,
}

/// Mutable access to the render settings. Dropping it records one undo step if
/// any setting changed.
pub struct RenderSettingsEdit<'a> {
    circuit: &'a mut Circuit,
    before: Option<CircuitDocument>,
}

impl Deref for RenderSettingsEdit<'_> {
    type Target = RenderSettings;

    fn deref(&self) -> &RenderSettings {
        &self.circuit.document.render_settings
    }
}

impl DerefMut for RenderSettingsEdit<'_> {
    fn deref_mut(&mut self) -> &mut RenderSettings {
        &mut self.circuit.document.render_settings
    }
}

impl Drop for RenderSettingsEdit<'_> {
    fn drop(&mut self) {
        if let Some(before) = self.before.take()
            && before.render_settings != self.circuit.document.render_settings
        {
            self.circuit.record(before);
        }
    }
}

impl Circuit {
    pub fn document(&self) -> &CircuitDocument {
        &self.document
    }

    /// Replace the document (opening a project or starting a new circuit) and
    /// reset history.
    pub fn replace_document(&mut self, document: CircuitDocument, cx: &mut App) {
        self.labels = document
            .gates()
            .map(|gate| (gate.id(), Self::label_entity(gate, cx)))
            .collect();
        self.document = document;
        self.editor.clear();
        self.resize_notice = None;
        self.operand_notice = None;
        self.history.clear();
        self.open_property_edit = None;
    }

    fn record(&mut self, before: CircuitDocument) {
        self.history.record(before);
        self.open_property_edit = None;
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Close the open property edit (label or rotation angle) so the next one
    /// becomes its own undo step.
    pub fn commit_edit(&mut self) {
        self.open_property_edit = None;
    }

    pub fn undo(&mut self, cx: &mut App) -> bool {
        let restored = self.restore(true);
        if restored {
            self.sync_labels(cx);
        }
        restored
    }

    pub fn redo(&mut self, cx: &mut App) -> bool {
        let restored = self.restore(false);
        if restored {
            self.sync_labels(cx);
        }
        restored
    }

    fn restore(&mut self, undo: bool) -> bool {
        let current = self.document.clone();
        let target = if undo { self.history.undo(current) } else { self.history.redo(current) };
        let Some(document) = target else { return false };
        self.document = document;
        self.editor.reconcile(&self.document);
        self.open_property_edit = None;
        self.resize_notice = None;
        self.operand_notice = None;
        true
    }

    /// Bring the label cache in line with the document: keep entities for
    /// gates that remain, refresh their text and create any that are missing.
    fn sync_labels(&mut self, cx: &mut App) {
        let mut labels = std::mem::take(&mut self.labels);
        self.labels = self
            .document
            .gates()
            .map(|gate| {
                let entity = match labels.remove(&gate.id()) {
                    Some(entity) => {
                        let text = SharedString::from(gate.label.clone());
                        entity.update(cx, |label, cx| label.set_latex(text, cx));
                        entity
                    }
                    None => Self::label_entity(gate, cx),
                };
                (gate.id(), entity)
            })
            .collect();
    }

    fn label_entity(gate: &Gate, cx: &mut App) -> Entity<LatexLabel> {
        cx.new(|_| {
            LatexLabel::new(gate.label.clone(), gate_button::LABEL_FONT_SIZE, gate_button::BUTTON_FG)
        })
    }

    pub fn render_settings_mut(&mut self) -> RenderSettingsEdit<'_> {
        let before = Some(self.document.clone());
        RenderSettingsEdit { circuit: self, before }
    }

    /// Place `preset` at the pending cell, select the new gate and clear the
    /// pending cell. Does nothing when there is no pending cell or no legal placement.
    ///
    /// This is the only placement path, so every gate gets a label entity here,
    /// including a CNOT whose label is never shown.
    pub fn place_at_pending(&mut self, preset: &GatePreset, cx: &mut App) {
        if let Some(id) = self.place_pending_preset(preset) {
            let gate = self.document.gate(id).unwrap();
            self.labels.insert(id, Self::label_entity(gate, cx));
        }
    }

    fn place_pending_preset(&mut self, preset: &GatePreset) -> Option<GateId> {
        self.place_pending(
            preset.operation.clone(),
            &preset.initial_label(),
            preset.render_latex,
            preset.rotation.map(Rotation::new),
        )
    }

    #[cfg(test)]
    fn place_pending_gate(&mut self, operation: GateType, label: &str) -> Option<GateId> {
        self.place_pending(operation, label, false, None)
    }

    fn place_pending(
        &mut self,
        operation: GateType,
        label: &str,
        render_latex: bool,
        rotation: Option<Rotation>,
    ) -> Option<GateId> {
        let before = self.document.clone();
        let id = self.editor.place_at_pending(&mut self.document, operation, label)?;
        self.document.set_gate_latex(id, render_latex);
        self.document.set_gate_rotation(id, rotation);
        self.record(before);
        self.selection_epoch += 1;
        self.resize_notice = None;
        self.operand_notice = None;
        Some(id)
    }

    pub fn remove_gate(&mut self, id: GateId) {
        let before = self.document.clone();
        if self.editor.remove(&mut self.document, id).is_some() {
            self.record(before);
            self.labels.remove(&id);
            self.resize_notice = None;
            self.operand_notice = None;
        }
    }

    pub fn remove_selected_gate(&mut self) {
        if let Some(id) = self.editor.selected() {
            self.remove_gate(id);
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
            self.open_property_edit = None;
            self.selection_epoch += 1;
            self.operand_notice = None;
        }
    }

    /// Clear both the gate selection and the pending cell.
    pub fn clear_selection(&mut self) {
        self.open_property_edit = None;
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
        let before = self.document.clone();
        let result = self.document.set_operands(id, operands);
        if result.is_ok() && self.document != before {
            self.record(before);
        }
        self.operand_notice = result.err().map(Self::operand_error_text);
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
        if let Some(id) = self.apply_label(&text) {
            self.labels[&id].update(cx, |label, cx| label.set_latex(text, cx));
        }
    }

    /// Set the selected gate's label, returning its ID if the label changed.
    /// Edits to the same gate join one undo step until `commit_edit`.
    fn apply_label(&mut self, text: &str) -> Option<GateId> {
        let id = self.editor.selected()?;
        if self.document.gate(id)?.label == text {
            return None;
        }
        if self.open_property_edit != Some(id) {
            let before = self.document.clone();
            self.record(before);
            self.open_property_edit = Some(id);
        }
        self.document.gate_mut(id)?.label = text.to_string();
        Some(id)
    }

    /// Set the angle of the selected rotation gate. The drawn label follows
    /// while it still equals the label generated from the previous axis and
    /// angle; a hand-edited label is left alone. Empty angles, non-rotation
    /// gates and unchanged angles record nothing. Edits to the same gate join
    /// one undo step until `commit_edit`.
    pub fn set_selected_angle(&mut self, angle: &str, cx: &mut App) {
        if let Some(id) = self.apply_angle(angle) {
            let text = SharedString::from(self.document.gate(id).unwrap().label.clone());
            self.labels[&id].update(cx, |label, cx| label.set_latex(text, cx));
        }
    }

    /// Store the angle of the selected rotation gate, returning its ID if it changed.
    fn apply_angle(&mut self, angle: &str) -> Option<GateId> {
        let id = self.editor.selected()?;
        let angle = angle.trim();
        let gate = self.document.gate(id)?;
        let rotation = gate.rotation()?;
        if angle.is_empty() || rotation.angle == angle {
            return None;
        }
        let follows = gate.label == rotation.label();
        if self.open_property_edit != Some(id) {
            let before = self.document.clone();
            self.record(before);
            self.open_property_edit = Some(id);
        }
        let gate = self.document.gate_mut(id)?;
        let rotation = gate.rotation.as_mut()?;
        rotation.angle = angle.to_string();
        if follows {
            gate.label = rotation.label();
        }
        Some(id)
    }

    pub fn set_selected_render_latex(&mut self, enabled: bool) {
        let Some(id) = self.editor.selected() else { return };
        if self.document.gate(id).is_some_and(|gate| gate.render_latex != enabled) {
            let before = self.document.clone();
            self.record(before);
            self.document.gate_mut(id).unwrap().render_latex = enabled;
        }
    }

    pub fn resize_notice(&self) -> Option<&SharedString> {
        self.resize_notice.as_ref()
    }

    pub fn set_rows(&mut self, rows: i64) {
        let before = self.document.clone();
        let applied = usize::try_from(rows)
            .is_ok_and(|rows| self.editor.set_rows(&mut self.document, rows));
        if applied && self.document != before {
            self.record(before);
        }
        self.resize_notice = (!applied).then(|| {
            if rows < 1 {
                "A circuit needs at least one qubit.".into()
            } else if rows > CircuitDocument::MAX_ROWS as i64 {
                format!("A circuit can have at most {} qubits.", CircuitDocument::MAX_ROWS).into()
            } else if !CircuitDocument::supports_grid(rows as usize, self.document.columns()) {
                "That would exceed the maximum grid size.".into()
            } else {
                "Can't remove a qubit that still has a gate. Delete the gate first.".into()
            }
        });
    }

    pub fn increase_rows(&mut self) {
        self.set_rows(self.document.rows() as i64 + 1);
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

    fn placed(circuit: &mut Circuit, row: usize, column: usize, label: &str) -> GateId {
        circuit.click_empty_cell(Coordinate { row, column });
        circuit.place_pending_gate(GateType::SingleQubit, label).unwrap()
    }

    /// Undo then redo `edit`, checking each restores the exact document.
    fn assert_round_trip(circuit: &mut Circuit, edit: impl FnOnce(&mut Circuit)) {
        let before = circuit.document.clone();
        edit(circuit);
        let after = circuit.document.clone();
        assert_ne!(before, after);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document, before);
        assert!(circuit.restore(false));
        assert_eq!(circuit.document, after);
        assert!(circuit.restore(true));
    }

    #[test]
    fn every_edit_kind_undoes_and_redoes_exactly() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        assert_round_trip(&mut circuit, |c| {
            placed(c, 0, 0, "H");
        });
        circuit.restore(false);
        let id = circuit.document.gates().next().unwrap().id();
        assert_round_trip(&mut circuit, |c| {
            c.click_empty_cell(Coordinate { row: 1, column: 1 });
            c.place_pending_gate(GateType::CNOT, "").unwrap();
        });
        circuit.select_gate(id);
        assert_round_trip(&mut circuit, |c| c.set_selected_render_latex(true));
        assert_round_trip(&mut circuit, |c| {
            c.apply_label("X");
        });
        assert_round_trip(&mut circuit, |c| c.remove_gate(id));
        assert_round_trip(&mut circuit, |c| c.set_rows(5));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_gate_size(50.0));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_line_thickness(3.0));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_corner_radius(7.0));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_row_gap(12.0));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_column_gap(15.0));

        circuit.click_empty_cell(Coordinate { row: 1, column: 1 });
        let cnot = circuit.place_pending_gate(GateType::CNOT, "").unwrap();
        assert_round_trip(&mut circuit, |c| c.swap_selected_operands());
    }

    #[test]
    fn new_edit_discards_redo_and_rejected_edits_record_nothing() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let a = placed(&mut circuit, 0, 0, "A");
        placed(&mut circuit, 1, 0, "B");
        assert!(circuit.restore(true));
        assert!(circuit.can_redo());
        placed(&mut circuit, 2, 0, "C");
        assert!(!circuit.can_redo());

        let steps = circuit.history.undo_len();
        circuit.select_gate(a);
        circuit.set_selected_operands(vec![1]);
        let moved = circuit.history.undo_len();
        circuit.set_selected_operands(vec![2]); // occupied by "C"
        assert!(circuit.operand_notice().is_some());
        circuit.set_selected_operands(vec![2, 2]);
        circuit.set_rows(0);
        circuit.set_rows(2); // would orphan the gate on row 2
        circuit.remove_gate(GateId::next());
        circuit.set_selected_render_latex(false);
        circuit.apply_label("A");
        circuit.render_settings_mut().set_gate_size(-1.0);
        assert_eq!(moved, steps + 1);
        assert_eq!(circuit.history.undo_len(), moved);
    }

    #[test]
    fn row_limit_is_shared_by_typed_and_stepped_input() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let max = CircuitDocument::MAX_ROWS;
        circuit.set_rows(max as i64);
        assert_eq!(circuit.document.rows(), max);
        let steps = circuit.history.undo_len();
        circuit.set_rows(max as i64 + 1);
        assert_eq!(circuit.document.rows(), max);
        assert!(circuit.resize_notice().is_some());
        circuit.increase_rows();
        assert_eq!(circuit.document.rows(), max);
        circuit.set_rows(i64::MAX);
        assert_eq!(circuit.document.rows(), max);
        assert_eq!(circuit.history.undo_len(), steps);
    }

    #[test]
    fn label_edits_coalesce_until_committed() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = placed(&mut circuit, 0, 0, "");
        let steps = circuit.history.undo_len();
        for text in ["H", "H_", "H_1"] {
            circuit.apply_label(text);
        }
        assert_eq!(circuit.history.undo_len(), steps + 1);
        circuit.commit_edit();
        circuit.apply_label("Z");
        assert_eq!(circuit.history.undo_len(), steps + 2);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.gate(id).unwrap().label, "H_1");
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.gate(id).unwrap().label, "");
    }

    #[test]
    fn restore_keeps_valid_selection_and_clears_the_rest() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let a = placed(&mut circuit, 0, 0, "A");
        let b = placed(&mut circuit, 1, 0, "B");
        circuit.select_gate(a);
        circuit.set_rows(4);
        circuit.click_empty_cell(Coordinate { row: 3, column: 2 });
        // Undoing the resize invalidates the pending cell but keeps the selected gate.
        assert!(circuit.restore(true));
        assert_eq!(circuit.pending_cell(), None);
        assert!(circuit.is_selected(a) || circuit.selected_gate().is_none());
        circuit.select_gate(b);
        // Undoing B's placement clears the selection that pointed at it.
        assert!(circuit.restore(true));
        assert!(circuit.selected_gate().is_none());
        circuit.select_gate(a);
        // Redo restores B with its original ID and keeps A selected.
        assert!(circuit.restore(false));
        assert!(circuit.document.gate(b).is_some());
        assert!(circuit.is_selected(a));
    }

    #[test]
    fn clearing_history_empties_both_stacks() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        placed(&mut circuit, 0, 0, "A");
        placed(&mut circuit, 1, 0, "B");
        circuit.restore(true);
        assert!(circuit.can_undo() && circuit.can_redo());
        circuit.history.clear();
        assert!(!circuit.can_undo() && !circuit.can_redo());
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

    fn place_preset(circuit: &mut Circuit, row: usize, column: usize, preset: &GatePreset) -> GateId {
        circuit.click_empty_cell(Coordinate { row, column });
        circuit.place_pending_preset(preset).unwrap()
    }

    #[test]
    fn every_preset_places_a_selected_single_qubit_gate() {
        use crate::utils::gate_preset::{FIXED_PRESETS, ROTATION_PRESETS};
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        for (index, preset) in FIXED_PRESETS.iter().chain(&ROTATION_PRESETS).enumerate() {
            let id = place_preset(&mut circuit, index / 10, index % 10, preset);
            assert!(circuit.is_selected(id));
            let gate = circuit.document.gate(id).unwrap();
            assert_eq!(gate.operation(), &GateType::SingleQubit);
            assert_eq!(gate.render_latex, preset.rotation.is_some());
            match preset.rotation {
                Some(axis) => {
                    let rotation = gate.rotation().unwrap();
                    assert_eq!(rotation.axis, axis);
                    assert_eq!(rotation.angle, "θ");
                    assert_eq!(gate.label, format!("R_{}(θ)", axis.letter()));
                }
                None => {
                    assert!(gate.rotation().is_none());
                    assert_eq!(gate.label, preset.label);
                }
            }
        }
        let labels: Vec<_> = circuit.document.gates().take(9).map(|g| g.label.as_str()).collect();
        assert_eq!(labels, ["I", "X", "Y", "Z", "H", "S", "S†", "T", "T†"]);
    }

    #[test]
    fn fixed_label_edit_keeps_gate_type() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = place_preset(&mut circuit, 0, 0, &crate::utils::gate_preset::FIXED_PRESETS[1]);
        circuit.apply_label("custom");
        let gate = circuit.document.gate(id).unwrap();
        assert_eq!(gate.label, "custom");
        assert_eq!(gate.operation(), &GateType::SingleQubit);
    }

    #[test]
    fn angle_edit_regenerates_label_until_label_is_edited_by_hand() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = place_preset(&mut circuit, 0, 0, &crate::utils::gate_preset::ROTATION_PRESETS[0]);
        let gate = |c: &Circuit| c.document.gate(id).unwrap().clone();

        assert_eq!(circuit.apply_angle("π/2"), Some(id));
        assert_eq!(gate(&circuit).rotation().unwrap().angle, "π/2");
        assert_eq!(gate(&circuit).label, "R_x(π/2)");
        circuit.commit_edit();
        assert_eq!(circuit.apply_angle(r"\pi/4"), Some(id));
        assert_eq!(gate(&circuit).label, r"R_x(\pi/4)");
        circuit.commit_edit();

        circuit.apply_label("my rotation");
        circuit.commit_edit();
        assert_eq!(circuit.apply_angle("θ"), Some(id));
        assert_eq!(gate(&circuit).rotation().unwrap().angle, "θ");
        assert_eq!(gate(&circuit).label, "my rotation");
    }

    #[test]
    fn rejected_angle_edits_record_nothing() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let fixed = place_preset(&mut circuit, 0, 0, &crate::utils::gate_preset::FIXED_PRESETS[0]);
        let steps = circuit.history.undo_len();
        assert_eq!(circuit.apply_angle("π"), None);
        assert_eq!(circuit.document.gate(fixed).unwrap().label, "I");

        place_preset(&mut circuit, 1, 0, &crate::utils::gate_preset::ROTATION_PRESETS[1]);
        let steps_after = circuit.history.undo_len();
        assert_eq!(steps_after, steps + 1);
        assert_eq!(circuit.apply_angle("  "), None);
        assert_eq!(circuit.apply_angle("θ"), None);
        assert_eq!(circuit.history.undo_len(), steps_after);
        circuit.clear_selection();
        assert_eq!(circuit.apply_angle("π"), None);
    }

    #[test]
    fn angle_edit_undoes_and_redoes_in_one_step() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = place_preset(&mut circuit, 0, 0, &crate::utils::gate_preset::ROTATION_PRESETS[2]);
        assert_round_trip(&mut circuit, |c| {
            c.apply_angle("π");
            c.apply_angle("π/");
            c.apply_angle("π/3");
        });
        circuit.restore(false);
        let gate = circuit.document.gate(id).unwrap();
        assert_eq!(gate.rotation().unwrap().angle, "π/3");
        assert_eq!(gate.label, "R_z(π/3)");
        assert!(circuit.is_selected(id));
        circuit.restore(true);
        assert_eq!(circuit.document.gate(id).unwrap().rotation().unwrap().angle, "θ");
        // Undoing the angle edit leaves the placement; one more removes the gate.
        assert!(circuit.restore(true));
        assert!(circuit.document.gate(id).is_none());
    }

    #[test]
    fn uncommitted_label_edit_and_angle_edit_share_one_undo_step() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = place_preset(&mut circuit, 0, 0, &crate::utils::gate_preset::ROTATION_PRESETS[0]);
        let steps = circuit.history.undo_len();
        circuit.apply_label("mine");
        // No commit_edit in between: the angle edit joins the label's step.
        circuit.apply_angle("π");
        assert_eq!(circuit.history.undo_len(), steps + 1);
        let gate = circuit.document.gate(id).unwrap();
        assert_eq!((gate.label.as_str(), gate.rotation().unwrap().angle.as_str()), ("mine", "π"));
        assert!(circuit.restore(true));
        let gate = circuit.document.gate(id).unwrap();
        assert_eq!((gate.label.as_str(), gate.rotation().unwrap().angle.as_str()), ("R_x(θ)", "θ"));
    }
}
