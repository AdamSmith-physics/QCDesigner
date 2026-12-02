use crate::utils::{GateId, GateType};
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CnotRole {
    Unused,
    Control,
    Target,
}

#[derive(Clone, Debug, PartialEq)]
/// Gate operands stay in operation order. CNOT stores controls before targets.
pub struct Gate {
    pub(super) id: GateId,
    pub(super) operation: GateType,
    pub(super) column: usize,
    pub(super) operands: Vec<usize>,
    pub(super) control_count: usize,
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

    pub fn operands(&self) -> &[usize] {
        &self.operands
    }

    pub fn cnot_wires(&self) -> (&[usize], &[usize]) {
        debug_assert_eq!(self.operation, GateType::CNOT);
        self.operands.split_at(self.control_count)
    }

    pub fn cnot_role(&self, wire: usize) -> CnotRole {
        let (controls, targets) = self.cnot_wires();
        if controls.contains(&wire) {
            CnotRole::Control
        } else if targets.contains(&wire) {
            CnotRole::Target
        } else {
            CnotRole::Unused
        }
    }

    pub(super) fn cnot_wires_with_role(&self, wire: usize, role: CnotRole) -> (Vec<usize>, usize) {
        if self.cnot_role(wire) == role {
            return (self.operands.clone(), self.control_count);
        }
        let (controls, targets) = self.cnot_wires();
        let mut operands: Vec<_> = controls.iter().copied().filter(|&w| w != wire).collect();
        if role == CnotRole::Control {
            operands.push(wire);
        }
        let control_count = operands.len();
        operands.extend(targets.iter().copied().filter(|&w| w != wire));
        if role == CnotRole::Target {
            operands.push(wire);
        }
        (operands, control_count)
    }

    pub fn span(&self) -> RangeInclusive<usize> {
        // CircuitDocument accepts only gates with at least one operand.
        let top = *self.operands.iter().min().unwrap();
        let bottom = *self.operands.iter().max().unwrap();
        top..=bottom
    }
}
