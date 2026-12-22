use crate::utils::{ConnectionStyle, GateId, GateType, MeterOutput, ResultStyle, SwapStyle};
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CnotRole {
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
    /// Display style; only meaningful for a SWAP.
    pub(super) swap_style: SwapStyle,
    pub(super) connection_style: ConnectionStyle,
    /// What a measurement does to its wire afterwards. Only meaningful for a Measurement.
    pub(super) meter_output: MeterOutput,
    /// Destination wire for a measurement's result. Only meaningful for a
    /// Measurement; it must differ from the measured wire.
    pub(super) result_wire: Option<usize>,
    /// How a routed measurement's connector ends on its destination wire.
    /// Only meaningful for a Measurement with a result wire.
    pub(super) result_style: ResultStyle,
    /// Plain-text annotation next to the result endpoint or condition dot.
    pub(super) connector_label: String,
    /// Measurement whose routed classical result controls this gate.
    pub(super) condition_source: Option<GateId>,
    /// Controls added to a gate that has its own shape (see
    /// [`GateType::can_take_controls`]), sorted. Never one of `operands`.
    pub(super) controls: Vec<usize>,
    /// Wires whose control is open (acts on 0), sorted. Always a subset of
    /// [`Gate::control_wires`].
    pub(super) open_controls: Vec<usize>,
    /// Whether the classical condition is open: the gate acts when the bit is 0.
    /// False whenever there is no condition source.
    pub(super) condition_open: bool,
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

    pub fn swap_style(&self) -> SwapStyle {
        self.swap_style
    }

    pub fn connection_style(&self) -> ConnectionStyle {
        self.connection_style
    }

    pub fn meter_output(&self) -> MeterOutput { self.meter_output }

    /// Whether this is a measurement that turns its wire classical.
    pub fn classical_output(&self) -> bool { self.meter_output == MeterOutput::Classical }

    /// Destination wire for the measurement result, or `None` when the result
    /// is not routed to another wire.
    pub fn result_wire(&self) -> Option<usize> { self.result_wire }

    /// How the routed result connector ends on its destination wire.
    pub fn result_style(&self) -> ResultStyle { self.result_style }

    pub fn condition_source(&self) -> Option<GateId> { self.condition_source }

    pub fn condition_open(&self) -> bool { self.condition_open }

    /// Controls added to the gate, apart from those that are part of it.
    pub fn added_controls(&self) -> &[usize] { &self.controls }

    /// The operands and then the added controls: every wire the gate acts on.
    pub fn wires(&self) -> impl Iterator<Item = usize> + '_ {
        self.operands.iter().chain(&self.controls).copied()
    }

    /// The wires drawn as control dots: those that are part of the gate, in
    /// operand order (both ends of a CZ count), then the added ones.
    pub fn control_wires(&self) -> Vec<usize> {
        self.own_controls().iter().chain(&self.controls).copied().collect()
    }

    /// The controls that are operands.
    fn own_controls(&self) -> &[usize] {
        let count = match self.operation {
            GateType::CNOT => self.control_count,
            GateType::ControlledPhase => 1,
            GateType::CZ | GateType::Toffoli => 2,
            _ => 0,
        };
        &self.operands[..count]
    }

    /// Wires whose control is open, sorted.
    pub fn open_controls(&self) -> &[usize] { &self.open_controls }

    pub fn is_open(&self, wire: usize) -> bool { self.open_controls.contains(&wire) }

    /// The open controls after the operands change to `operands`. A two-wire
    /// gate's state follows the end; a CNOT's stays with its wire, and follows
    /// a control that moves to another wire.
    pub(super) fn open_controls_after(&self, operands: &[usize], control_count: usize) -> Vec<usize> {
        let old = self.own_controls();
        let mut open: Vec<usize> = if self.operation == GateType::CNOT {
            let new = &operands[..control_count.min(operands.len())];
            let added: Vec<usize> = new.iter().copied().filter(|wire| !old.contains(wire)).collect();
            let removed: Vec<usize> = old.iter().copied().filter(|wire| !new.contains(wire)).collect();
            let moved = match (removed.as_slice(), added.as_slice()) {
                (&[from], &[to]) => Some((from, to)),
                _ => None,
            };
            self.open_controls
                .iter()
                .filter_map(|&wire| match moved {
                    Some((from, to)) if wire == from => Some(to),
                    _ => new.contains(&wire).then_some(wire),
                })
                .collect()
        } else {
            old.iter()
                .zip(operands)
                .filter(|(wire, _)| self.is_open(**wire))
                .map(|(_, &wire)| wire)
                .chain(self.controls.iter().copied().filter(|&wire| self.is_open(wire)))
                .collect()
        };
        open.sort_unstable();
        open
    }

    pub fn has_connector(&self) -> bool {
        self.result_wire.is_some() || self.condition_source.is_some()
    }

    pub fn connector_label(&self) -> &str { &self.connector_label }

    pub fn operands(&self) -> &[usize] {
        &self.operands
    }

    pub fn cnot_wires(&self) -> (&[usize], &[usize]) {
        debug_assert_eq!(self.operation, GateType::CNOT);
        self.operands.split_at(self.control_count)
    }

    /// The two wires of a SWAP, CZ, controlled phase or interaction rotation, in storage order. Order
    /// carries no meaning for SWAP and CZ; for a controlled phase it is
    /// `[control, target]`.
    pub fn pair_wires(&self) -> [usize; 2] {
        debug_assert!(self.operation.is_wire_pair());
        [self.operands[0], self.operands[1]]
    }

    /// The two wires of a SWAP, in storage order. Order carries no meaning.
    pub fn swap_wires(&self) -> [usize; 2] {
        debug_assert_eq!(self.operation, GateType::Swap);
        self.pair_wires()
    }

    /// Operands after choosing `wire` for end `end` (0 or 1) of a two-wire
    /// gate. Choosing the other end's wire exchanges the two.
    pub(super) fn pair_wires_after_pick(&self, end: usize, wire: usize) -> Vec<usize> {
        let mut wires = self.pair_wires();
        if wires[1 - end] == wire {
            wires.swap(0, 1);
        } else {
            wires[end] = wire;
        }
        wires.to_vec()
    }

    pub(super) fn cnot_wires_after_pick(
        &self,
        wire: usize,
        role: CnotRole,
        multiple: bool,
    ) -> Option<(Vec<usize>, usize)> {
        let (controls, targets) = self.cnot_wires();
        let (mut controls, mut targets) = (controls.to_vec(), targets.to_vec());
        let (picked, other) = match role {
            CnotRole::Control => (&mut controls, &mut targets),
            CnotRole::Target => (&mut targets, &mut controls),
        };
        if multiple {
            if let Some(position) = picked.iter().position(|&qubit| qubit == wire) {
                picked.remove(position);
            } else {
                // A wire held by the other role converts to this one.
                other.retain(|&qubit| qubit != wire);
                picked.push(wire);
            }
        } else if picked.len() != 1 {
            return None;
        } else if other.as_slice() == [wire] {
            std::mem::swap(&mut picked[0], &mut other[0]);
        } else {
            picked[0] = wire;
        }

        let control_count = controls.len();
        controls.extend(targets);
        Some((controls, control_count))
    }

    /// Every wire the gate reaches: [`Gate::body_span`] and its added controls.
    pub fn span(&self) -> RangeInclusive<usize> {
        let body = self.body_span();
        match (self.controls.first(), self.controls.last()) {
            (Some(&first), Some(&last)) => (*body.start()).min(first)..=(*body.end()).max(last),
            _ => body,
        }
    }

    /// The wires of the gate's own shape, without any added controls.
    pub fn body_span(&self) -> RangeInclusive<usize> {
        // CircuitDocument accepts only gates with at least one operand.
        let mut top = *self.operands.iter().min().unwrap();
        let mut bottom = *self.operands.iter().max().unwrap();
        // A routed measurement also occupies the wires between the measured
        // wire and its result wire.
        if let Some(wire) = self.result_wire {
            top = top.min(wire);
            bottom = bottom.max(wire);
        }
        top..=bottom
    }
}
