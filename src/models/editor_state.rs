use super::circuit_document::CircuitDocument;
use crate::models::Gate;
use crate::utils::{Coordinate, GateId, GateType};

/// Window-free selection and pending-cell state for one editing session.
///
/// Invariant: at most one of `selected` and `pending` is set, and both refer
/// to something that currently exists in the document.
#[derive(Default)]
pub struct EditorState {
    selected: Option<GateId>,
    pending: Option<Coordinate>,
}

impl EditorState {
    pub fn selected(&self) -> Option<GateId> {
        self.selected
    }

    pub fn pending(&self) -> Option<Coordinate> {
        self.pending
    }

    /// Click on an empty cell: mark it pending, or clear it if it already is.
    pub fn click_empty_cell(&mut self, cell: Coordinate) {
        self.selected = None;
        self.pending = if self.pending == Some(cell) { None } else { Some(cell) };
    }

    /// Select an existing gate and clear the pending cell.
    pub fn select(&mut self, document: &CircuitDocument, id: GateId) -> bool {
        if document.gate(id).is_none() {
            return false;
        }
        self.selected = Some(id);
        self.pending = None;
        true
    }

    /// Click on the background: clear selection and pending cell.
    pub fn clear(&mut self) {
        self.selected = None;
        self.pending = None;
    }

    /// Place `operation` with the preset `label` at the pending cell and select it.
    /// The pending wire is the gate's first operand; a CNOT's target is chosen by
    /// `CircuitDocument::cnot_target`. A rejected placement leaves the state unchanged.
    pub fn place_at_pending(
        &mut self,
        document: &mut CircuitDocument,
        operation: GateType,
        label: &str,
    ) -> Option<GateId> {
        let cell = self.pending?;
        let operands = match &operation {
            GateType::CNOT => vec![cell.row, document.cnot_target(cell)?],
            op if op.is_wire_pair() => vec![cell.row, document.pair_partner(op, cell)?],
            GateType::MultiQubit => vec![cell.row, document.block_partner(cell)?],
            _ => vec![cell.row],
        };
        let id = document.place(operation, cell.column, operands, label).ok()?;
        self.pending = None;
        self.selected = Some(id);
        Some(id)
    }

    pub fn remove(&mut self, document: &mut CircuitDocument, id: GateId) -> Option<Gate> {
        let gate = document.remove(id)?;
        if self.selected == Some(id) {
            self.selected = None;
        }
        Some(gate)
    }

    /// Keep the selection if its gate still exists, otherwise clear it; clear the
    /// pending cell unless it is still a valid empty cell.
    pub fn reconcile(&mut self, document: &CircuitDocument) {
        if self.selected.is_some_and(|id| document.gate(id).is_none()) {
            self.selected = None;
        }
        if self.pending.is_some_and(|cell| {
            cell.row >= document.rows()
                || cell.column >= document.columns()
                || document.gate_at(cell).is_some()
        }) {
            self.pending = None;
        }
    }

    /// Resize the grid; a pending cell that falls outside is cleared.
    pub fn set_rows(&mut self, document: &mut CircuitDocument, rows: usize) -> bool {
        let resized = document.set_rows(rows);
        if resized && self.pending.is_some_and(|cell| cell.row >= document.rows()) {
            self.pending = None;
        }
        resized
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::{lock_ids, raw};

    fn cell(row: usize, column: usize) -> Coordinate {
        Coordinate { row, column }
    }

    #[test]
    fn pending_cell_sets_toggles_and_clears_selection() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let mut state = EditorState::default();
        let id = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        assert!(state.select(&doc, id));
        state.click_empty_cell(cell(1, 1));
        assert_eq!(state.pending(), Some(cell(1, 1)));
        assert_eq!(state.selected(), None);
        state.click_empty_cell(cell(2, 1));
        assert_eq!(state.pending(), Some(cell(2, 1)));
        state.click_empty_cell(cell(2, 1));
        assert_eq!(state.pending(), None);
        state.click_empty_cell(cell(2, 1));
        state.clear();
        assert_eq!(state.pending(), None);
    }

    #[test]
    fn selection_switches_and_clears_pending() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let mut state = EditorState::default();
        let a = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let b = doc.place(GateType::SingleQubit, 1, vec![1], "U").unwrap();
        state.click_empty_cell(cell(2, 2));
        assert!(state.select(&doc, a));
        assert_eq!((state.selected(), state.pending()), (Some(a), None));
        assert!(state.select(&doc, b));
        assert_eq!(state.selected(), Some(b));
        state.clear();
        assert_eq!(state.selected(), None);
        doc.remove(b);
        assert!(!state.select(&doc, b));
        assert_eq!(state.selected(), None);
    }

    #[test]
    fn placing_from_pending_selects_new_gate() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 10).unwrap();
        let mut state = EditorState::default();
        assert!(state.place_at_pending(&mut doc, GateType::SingleQubit, "H").is_none());
        state.click_empty_cell(cell(1, 3));
        let id = state.place_at_pending(&mut doc, GateType::SingleQubit, "H").unwrap();
        assert_eq!((state.selected(), state.pending()), (Some(id), None));
        assert_eq!(doc.gate_at(cell(1, 3)).unwrap().id(), id);
        assert_eq!(doc.gate(id).unwrap().label, "H");
        state.click_empty_cell(cell(2, 3));
        let u = state.place_at_pending(&mut doc, GateType::SingleQubit, "U").unwrap();
        assert_eq!(doc.gate(u).unwrap().label, "U");
    }

    #[test]
    fn rejected_placement_keeps_pending_and_ids() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let mut state = EditorState::default();
        let first = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        // Force a pending cell on an occupied cell (not reachable from the UI).
        state.pending = Some(cell(0, 0));
        assert!(state.place_at_pending(&mut doc, GateType::SingleQubit, "H").is_none());
        assert_eq!(state.pending(), Some(cell(0, 0)));
        state.click_empty_cell(cell(1, 0));
        let next = state.place_at_pending(&mut doc, GateType::SingleQubit, "H").unwrap();
        assert_eq!(raw(next), raw(first) + 1);
    }

    #[test]
    fn removal_clears_selection_and_frees_cell() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let mut state = EditorState::default();
        let id = doc.place(GateType::SingleQubit, 2, vec![1], "U").unwrap();
        state.select(&doc, id);
        assert!(state.remove(&mut doc, id).is_some());
        assert_eq!(state.selected(), None);
        assert!(doc.gate_at(cell(1, 2)).is_none());
        assert!(state.remove(&mut doc, id).is_none());
        state.click_empty_cell(cell(1, 2));
        assert!(state.place_at_pending(&mut doc, GateType::SingleQubit, "H").is_some());
    }

    #[test]
    fn shrink_clears_out_of_range_pending_only() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let mut state = EditorState::default();
        state.click_empty_cell(cell(2, 0));
        assert!(state.set_rows(&mut doc, 3));
        assert_eq!(state.pending(), Some(cell(2, 0)));
        assert!(state.set_rows(&mut doc, 2));
        assert_eq!(state.pending(), None);
        state.click_empty_cell(cell(1, 0));
        assert!(state.set_rows(&mut doc, 2));
        assert_eq!(state.pending(), Some(cell(1, 0)));
    }

    #[test]
    fn refused_shrink_keeps_state() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let mut state = EditorState::default();
        let id = doc.place(GateType::SingleQubit, 0, vec![2], "H").unwrap();
        state.click_empty_cell(cell(1, 1));
        assert!(!state.set_rows(&mut doc, 2));
        assert_eq!(doc.rows(), 3);
        assert!(doc.gate(id).is_some());
        assert_eq!(state.pending(), Some(cell(1, 1)));
    }

    #[test]
    fn placing_swap_uses_pending_wire_first_and_nearest_free_partner() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let mut state = EditorState::default();
        state.click_empty_cell(cell(2, 1));
        let id = state.place_at_pending(&mut doc, GateType::Swap, "").unwrap();
        assert_eq!((state.selected(), state.pending()), (Some(id), None));
        assert_eq!(doc.gate(id).unwrap().operands(), [2, 1]);
        state.click_empty_cell(cell(0, 1));
        // Blocked: the only neighbour, wire 1, is taken.
        assert!(state.place_at_pending(&mut doc, GateType::Swap, "").is_none());
        assert_eq!(state.pending(), Some(cell(0, 1)));
        state.click_empty_cell(cell(0, 0));
        let below = state.place_at_pending(&mut doc, GateType::Swap, "").unwrap();
        assert_eq!(doc.gate(below).unwrap().operands(), [0, 1]);
    }

    #[test]
    fn placing_cz_and_controlled_phase_uses_pending_wire_first_and_nearest_free_partner() {
        let _guard = lock_ids();
        for operation in [GateType::CZ, GateType::ControlledPhase, GateType::RXX, GateType::RYY, GateType::RZZ] {
            let mut doc = CircuitDocument::default();
            let mut state = EditorState::default();
            state.click_empty_cell(cell(2, 1));
            let id = state.place_at_pending(&mut doc, operation.clone(), "").unwrap();
            assert_eq!((state.selected(), state.pending()), (Some(id), None));
            assert_eq!(doc.gate(id).unwrap().operands(), [2, 1]);
            state.click_empty_cell(cell(0, 1));
            assert!(state.place_at_pending(&mut doc, operation.clone(), "").is_none());
            assert_eq!(state.pending(), Some(cell(0, 1)));
            state.click_empty_cell(cell(0, 0));
            let below = state.place_at_pending(&mut doc, operation.clone(), "").unwrap();
            assert_eq!(doc.gate(below).unwrap().operands(), [0, 1]);
        }
    }

    #[test]
    fn placing_cnot_from_pending_uses_pending_wire_as_control() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let mut state = EditorState::default();
        state.click_empty_cell(cell(2, 1));
        let id = state.place_at_pending(&mut doc, GateType::CNOT, "").unwrap();
        assert_eq!((state.selected(), state.pending()), (Some(id), None));
        assert_eq!(doc.gate(id).unwrap().operands(), [2, 1]);
        // No legal target: the pending cell and IDs are kept.
        let mut single = CircuitDocument::new(1, 2).unwrap();
        state.click_empty_cell(cell(0, 0));
        assert!(state.place_at_pending(&mut single, GateType::CNOT, "").is_none());
        assert_eq!(state.pending(), Some(cell(0, 0)));
        let next = state.place_at_pending(&mut single, GateType::SingleQubit, "H").unwrap();
        assert_eq!(raw(next), raw(id) + 1);
    }

    #[test]
    fn placing_block_at_first_wire_chooses_free_wire_below() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        let mut state = EditorState::default();
        state.click_empty_cell(cell(0, 0));
        let id = state.place_at_pending(&mut doc, GateType::MultiQubit, "U").unwrap();
        assert_eq!(doc.gate(id).unwrap().operands(), [0, 1]);
        assert_eq!(state.selected(), Some(id));
    }
}
