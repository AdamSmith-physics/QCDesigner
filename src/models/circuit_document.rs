use crate::models::{Gate, RenderSettings};
use crate::utils::{Coordinate, GateId, GateType};

/// Editable figure data, independent of windows, selection and rendering caches.
pub struct CircuitDocument {
    rows: usize,
    columns: usize,
    gates: Vec<Gate>,
    pub render_settings: RenderSettings,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlacementError {
    WrongOperandCount,
    OutsideGrid,
    RepeatedOperand,
    Occupied,
}

impl CircuitDocument {
    pub fn new(rows: usize, columns: usize) -> Option<Self> {
        if rows == 0 || columns == 0 {
            return None;
        }
        Some(Self {
            rows,
            columns,
            gates: Vec::new(),
            render_settings: RenderSettings::default(),
        })
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn set_rows(&mut self, rows: usize) -> bool {
        if rows == 0 || self.gates.iter().any(|gate| *gate.span().end() >= rows) {
            return false;
        }
        self.rows = rows;
        true
    }

    pub fn place(
        &mut self,
        operation: GateType,
        column: usize,
        operands: Vec<usize>,
        label: &str,
    ) -> Result<GateId, PlacementError> {
        if !operation.accepts_operand_count(operands.len()) {
            return Err(PlacementError::WrongOperandCount);
        }
        if column >= self.columns || operands.iter().any(|&row| row >= self.rows) {
            return Err(PlacementError::OutsideGrid);
        }
        if operands
            .iter()
            .enumerate()
            .any(|(i, row)| operands[..i].contains(row))
        {
            return Err(PlacementError::RepeatedOperand);
        }

        // All validation, including occupancy, happens before an ID is allocated
        // so rejected placements do not consume IDs.
        let top = *operands.iter().min().unwrap();
        let bottom = *operands.iter().max().unwrap();
        if self.gates.iter().filter(|other| other.column == column).any(|other| {
            let occupied = other.span();
            occupied.start() <= &bottom && &top <= occupied.end()
        }) {
            return Err(PlacementError::Occupied);
        }

        let gate = Gate {
            id: GateId::next(),
            column,
            operands,
            label: label.into(),
            operation,
            render_latex: false,
        };
        let id = gate.id();
        self.gates.push(gate);
        Ok(id)
    }

    pub fn gate_at(&self, cell: Coordinate) -> Option<&Gate> {
        self.gates
            .iter()
            .find(|gate| gate.column == cell.column && gate.span().contains(&cell.row))
    }

    pub fn gate(&self, id: GateId) -> Option<&Gate> {
        self.gates.iter().find(|gate| gate.id() == id)
    }

    pub(super) fn gate_mut(&mut self, id: GateId) -> Option<&mut Gate> {
        self.gates.iter_mut().find(|gate| gate.id() == id)
    }

    pub fn remove(&mut self, id: GateId) -> Option<Gate> {
        let index = self.gates.iter().position(|gate| gate.id() == id)?;
        Some(self.gates.remove(index))
    }
}

impl Default for CircuitDocument {
    fn default() -> Self {
        Self::new(3, 10).expect("default circuit dimensions are positive")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::{lock_ids, raw};

    #[test]
    fn placement_uses_the_given_label() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let h = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let u = doc.place(GateType::SingleQubit, 0, vec![1], "U").unwrap();
        assert_eq!(doc.gate(h).unwrap().label, "H");
        assert_eq!(doc.gate(u).unwrap().label, "U");
        doc.gate_mut(h).unwrap().label = "X".into();
        assert_eq!(doc.gate(h).unwrap().label, "X");
    }

    #[test]
    fn grid_dimensions_bound_placement() {
        let _guard = lock_ids();
        assert!(CircuitDocument::new(0, 1).is_none());
        assert!(CircuitDocument::new(1, 0).is_none());
        let mut doc = CircuitDocument::new(1, 2).unwrap();
        assert!(doc.place(GateType::SingleQubit, 1, vec![0], "U").is_ok());
        assert_eq!(
            doc.place(GateType::SingleQubit, 2, vec![0], "U"),
            Err(PlacementError::OutsideGrid)
        );
    }

    #[test]
    fn preserves_role_order_identity_and_figure_data() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![2, 0], "U").unwrap();
        let gate = doc.gate_mut(id).unwrap();
        assert_eq!(gate.operation, GateType::CNOT);
        assert_eq!(gate.operands, [2, 0]);
        gate.label = "CX".into();
        gate.render_latex = true;
        for row in 0..3 {
            assert_eq!(doc.gate_at(Coordinate { row, column: 1 }).unwrap().id(), id);
        }
        let removed = doc.remove(id).unwrap();
        assert_eq!(removed.label, "CX");
        assert!(removed.render_latex);
        assert!(doc.gate(id).is_none());
        assert!(doc.remove(id).is_none());
        assert_ne!(doc.place(GateType::CNOT, 1, vec![2, 0], "U").unwrap(), id);
    }

    #[test]
    fn rejects_invalid_placements_and_orphaning_resizes_atomically() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::SingleQubit, 0, vec![1], "U").unwrap();
        for (operation, column, wires, error) in [
            (GateType::CNOT, 0, vec![0, 2], PlacementError::Occupied),
            (GateType::SingleQubit, 0, vec![1], PlacementError::Occupied),
            (
                GateType::CNOT,
                1,
                vec![0, 0],
                PlacementError::RepeatedOperand,
            ),
            (
                GateType::CNOT,
                1,
                vec![0],
                PlacementError::WrongOperandCount,
            ),
            (
                GateType::MultiQubit,
                1,
                vec![],
                PlacementError::WrongOperandCount,
            ),
            (GateType::CNOT, 1, vec![0, 3], PlacementError::OutsideGrid),
            (
                GateType::SingleQubit,
                10,
                vec![0],
                PlacementError::OutsideGrid,
            ),
        ] {
            assert_eq!(doc.place(operation, column, wires, "U"), Err(error));
            assert_eq!(doc.gates.len(), 1);
            assert_eq!(doc.gates[0].id(), id);
        }
        assert!(!doc.set_rows(0));
        assert!(!doc.set_rows(1));
        assert_eq!(doc.rows(), 3);
        assert_eq!(doc.gates.len(), 1);
        assert_eq!(doc.gates[0].id(), id);
        assert!(doc.set_rows(2));
        assert!(doc.place(GateType::SingleQubit, 0, vec![0], "U").is_ok());
    }

    #[test]
    fn gate_at_respects_span_and_empty_columns() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 2, vec![0, 1], "U").unwrap();
        assert_eq!(doc.gate_at(Coordinate { row: 1, column: 2 }).unwrap().id(), id);
        // In the gate's column but outside its span.
        assert!(doc.gate_at(Coordinate { row: 2, column: 2 }).is_none());
        // Empty column.
        assert!(doc.gate_at(Coordinate { row: 0, column: 3 }).is_none());
    }

    #[test]
    fn rejected_placement_does_not_consume_an_id() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let first = doc.place(GateType::SingleQubit, 0, vec![0], "U").unwrap();
        assert_eq!(
            doc.place(GateType::SingleQubit, 0, vec![0], "U"),
            Err(PlacementError::Occupied)
        );
        let second = doc.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert_eq!(raw(second), raw(first) + 1);
    }
}
