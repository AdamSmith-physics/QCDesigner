use crate::utils::{GateId, GateType};
use std::ops::RangeInclusive;

#[derive(Clone, Debug, PartialEq)]
/// Operand order follows the operation (for CNOT, control then target).
pub struct Gate {
    pub(super) id: GateId,
    pub(super) operation: GateType,
    pub(super) column: usize,
    pub(super) operands: Vec<usize>,
    pub label: String,
    pub render_latex: bool,
}

impl Gate {
    pub fn id(&self) -> GateId {
        self.id
    }

    pub fn operation(&self) -> &GateType {
        &self.operation
    }

    // Used by the layout module, which only tests exercise for now.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn column(&self) -> usize {
        self.column
    }

    /// Ordered operands; for CNOT `[control, target]`.
    pub fn operands(&self) -> &[usize] {
        &self.operands
    }

    /// Operands after moving operand `index` to `wire`. Choosing a wire held by
    /// another operand swaps the two, so the picker can never repeat a wire.
    pub fn operands_with(&self, index: usize, wire: usize) -> Vec<usize> {
        let mut operands = self.operands.clone();
        if let Some(other) = operands.iter().position(|&w| w == wire) {
            operands.swap(index, other);
        } else {
            operands[index] = wire;
        }
        operands
    }

    pub fn span(&self) -> RangeInclusive<usize> {
        // CircuitDocument accepts only gates with at least one operand.
        let top = *self.operands.iter().min().unwrap();
        let bottom = *self.operands.iter().max().unwrap();
        top..=bottom
    }
}
