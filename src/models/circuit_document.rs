use std::{collections::HashSet, ops::RangeInclusive};
use serde::{Deserialize, Serialize};

use crate::models::{Gate, RenderSettings};
use crate::utils::{ConnectionStyle, Coordinate, GateId, GateType, ResultStyle, SwapStyle};

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WireLabel {
    pub text: String,
    pub render_latex: bool,
    #[serde(default)]
    pub classical: bool,
}

/// Editable figure data, independent of windows, selection and rendering caches.
#[derive(Clone, Debug, PartialEq)]
pub struct CircuitDocument {
    rows: usize,
    columns: usize,
    gates: Vec<Gate>,
    wire_labels: Vec<WireLabel>,
    pub render_settings: RenderSettings,
    text_font: String,
    math_font: String,
    /// Set only while loading a saved file, whose gates may sit after a
    /// classical-output meter. Skips the classical-wire rule for placement.
    lenient: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlacementError {
    WrongOperandCount,
    MissingCnotRole,
    OutsideGrid,
    RepeatedOperand,
    Occupied,
    UnknownGate,
    /// An operand is on a classical wire, which gates cannot act on.
    ClassicalWire,
    /// A measurement's result destination is not a classical wire.
    NotClassicalWire,
    /// The selected feedback source is not an earlier routed measurement.
    InvalidConditionSource,
    UsedMeasurementResult,
}

impl CircuitDocument {
    pub(crate) const MAX_CELLS: usize = 10_000;
    /// Most rows the editor will resize to, whether by the + button or typed input.
    pub const MAX_ROWS: usize = 10;

    pub fn new(rows: usize, columns: usize) -> Option<Self> {
        if !Self::supports_grid(rows, columns) {
            return None;
        }
        Some(Self {
            rows,
            columns,
            gates: Vec::new(),
            wire_labels: vec![WireLabel::default(); rows],
            render_settings: RenderSettings::default(),
            text_font: crate::utils::defaults::render_settings::TEXT_FONT.to_string(),
            math_font: crate::utils::defaults::render_settings::MATH_FONT.to_string(),
            lenient: false,
        })
    }

    /// Family name of the font used for plain-text labels.
    pub fn text_font(&self) -> &str {
        &self.text_font
    }

    /// Sets the text font family. Returns false and changes nothing when the
    /// trimmed name is empty or already in use.
    pub fn set_text_font(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || name == self.text_font {
            return false;
        }
        self.text_font = name.to_string();
        true
    }

    /// Family name of the bundled math font used for LaTeX labels.
    pub fn math_font(&self) -> &str {
        &self.math_font
    }

    /// Sets the math font family. Returns false and changes nothing when the
    /// trimmed name is empty or already in use.
    pub fn set_math_font(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || name == self.math_font {
            return false;
        }
        self.math_font = name.to_string();
        true
    }

    /// Project loading turns this on while placing saved gates, so older files
    /// with gates after a classical-output meter still open. It must be off
    /// before the document is returned or edited.
    pub(crate) fn set_lenient(&mut self, lenient: bool) {
        self.lenient = lenient;
    }

    pub(super) fn supports_grid(rows: usize, columns: usize) -> bool {
        rows > 0 && columns > 0 && rows.saturating_mul(columns) <= Self::MAX_CELLS
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn wire_labels(&self) -> &[WireLabel] { &self.wire_labels }

    pub fn wire_label(&self, wire: usize) -> Option<&WireLabel> { self.wire_labels.get(wire) }

    /// Whether `wire` is a classical register from its label. False when out of range.
    pub fn is_classical_wire(&self, wire: usize) -> bool {
        self.wire_label(wire).is_some_and(|label| label.classical)
    }

    /// First column from which `wire` is classical: 0 when its label is
    /// classical, otherwise the column after the earliest classical-output
    /// measurement of this wire alone. `None` when it never becomes classical.
    pub fn classical_start(&self, wire: usize) -> Option<usize> {
        self.classical_start_ignoring(wire, None)
    }

    /// As `classical_start`, leaving out the gate `ignore` (the gate being edited).
    fn classical_start_ignoring(&self, wire: usize, ignore: Option<GateId>) -> Option<usize> {
        if self.is_classical_wire(wire) {
            return Some(0);
        }
        self.gates
            .iter()
            .filter(|gate| Some(gate.id()) != ignore)
            .filter(|gate| {
                *gate.operation() == GateType::Measurement
                    && gate.classical_output()
                    && gate.operands() == [wire]
            })
            .map(|gate| gate.column() + 1)
            .min()
    }

    /// Whether `wire` is classical in `column`, from its label or an earlier meter.
    pub fn is_classical_at(&self, wire: usize, column: usize) -> bool {
        self.classical_start(wire).is_some_and(|start| column >= start)
    }

    /// Whether every routed result lands on a wire that is classical in its column.
    fn routes_are_classical(&self) -> bool {
        self.gates.iter().all(|gate| match gate.result_wire() {
            Some(wire) => self.is_classical_at(wire, gate.column()),
            None => true,
        })
    }

    pub(crate) fn set_wire_label(&mut self, wire: usize, label: WireLabel) -> bool {
        let Some(current) = self.wire_labels.get_mut(wire) else { return false };
        *current = label; true
    }

    pub(crate) fn load_wire_labels(&mut self, labels: Vec<WireLabel>) -> bool {
        if labels.len() != self.rows { return false; } self.wire_labels = labels; true
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn set_rows(&mut self, rows: usize) -> bool {
        if rows > Self::MAX_ROWS
            || !Self::supports_grid(rows, self.columns)
            || self.gates.iter().any(|gate| *self.gate_span(gate).end() >= rows)
        {
            return false;
        }
        if rows < self.rows && self.wire_labels[rows..].iter().any(|label| !label.text.is_empty()) { return false; }
        self.wire_labels.resize_with(rows, WireLabel::default);
        self.rows = rows;
        true
    }

    /// Checks that `operation` could occupy `operands` in `column`, ignoring
    /// the gate `ignore` (the gate being edited, if any).
    fn validate(
        &self,
        operation: &GateType,
        column: usize,
        operands: &[usize],
        control_count: usize,
        ignore: Option<GateId>,
        meter_output: bool,
    ) -> Result<(), PlacementError> {
        if *operation == GateType::CNOT {
            if !(1..operands.len()).contains(&control_count) {
                return Err(PlacementError::MissingCnotRole);
            }
        } else if control_count != 0 || !operation.accepts_operand_count(operands.len()) {
            return Err(PlacementError::WrongOperandCount);
        }
        if column >= self.columns || operands.iter().any(|&row| row >= self.rows) {
            return Err(PlacementError::OutsideGrid);
        }
        let mut wires = HashSet::with_capacity(operands.len());
        if operands.iter().any(|&wire| !wires.insert(wire)) {
            return Err(PlacementError::RepeatedOperand);
        }
        if !self.lenient {
            if operands.iter().any(|&wire| {
                self.classical_start_ignoring(wire, ignore).is_some_and(|start| column >= start)
            }) {
                return Err(PlacementError::ClassicalWire);
            }
            // A measurement with classical output makes its wire classical after
            // this column, so no later gate may already sit on that wire.
            if meter_output
                && self.gates.iter().any(|other| {
                    Some(other.id()) != ignore
                        && other.column() > column
                        && other.operands().contains(&operands[0])
                })
            {
                return Err(PlacementError::ClassicalWire);
            }
        }
        let top = *operands.iter().min().unwrap();
        let bottom = *operands.iter().max().unwrap();
        self.check_span(column, top..=bottom, ignore)?;
        Ok(())
    }

    /// The classical control wire for a gate with a measurement condition.
    pub fn condition_wire(&self, gate: &Gate) -> Option<usize> {
        self.gate(gate.condition_source()?)?.result_wire()
    }

    /// All occupied cells, including any classical connector.
    pub fn gate_span(&self, gate: &Gate) -> RangeInclusive<usize> {
        let span = gate.span();
        match self.condition_wire(gate) {
            Some(wire) => (*span.start()).min(wire)..=(*span.end()).max(wire),
            None => span,
        }
    }

    fn check_span(
        &self,
        column: usize,
        span: RangeInclusive<usize>,
        ignore: Option<GateId>,
    ) -> Result<(), PlacementError> {
        let overlaps = self.gates.iter()
            .filter(|gate| gate.column() == column && Some(gate.id()) != ignore)
            .any(|gate| {
                let occupied = self.gate_span(gate);
                occupied.start() <= span.end() && span.start() <= occupied.end()
            });
        if overlaps { Err(PlacementError::Occupied) } else { Ok(()) }
    }

    pub fn place(
        &mut self,
        operation: GateType,
        column: usize,
        operands: Vec<usize>,
        label: &str,
    ) -> Result<GateId, PlacementError> {
        // The default placement path creates an ordinary two-wire CNOT.
        let is_cnot = operation == GateType::CNOT;
        if is_cnot && operands.len() != 2 {
            return Err(PlacementError::WrongOperandCount);
        }
        let control_count = usize::from(is_cnot);
        self.place_gate(operation, column, operands, control_count, label)
    }

    pub(crate) fn place_cnot(
        &mut self,
        column: usize,
        operands: Vec<usize>,
        control_count: usize,
        label: &str,
    ) -> Result<GateId, PlacementError> {
        self.place_gate(GateType::CNOT, column, operands, control_count, label)
    }

    fn place_gate(
        &mut self,
        operation: GateType,
        column: usize,
        operands: Vec<usize>,
        control_count: usize,
        label: &str,
    ) -> Result<GateId, PlacementError> {
        // All validation, including occupancy, happens before an ID is allocated
        // so rejected placements do not consume IDs.
        // A new measurement starts with its classical output on, unless a later
        // gate already sits on its wire: that gate would be stranded, so the
        // meter is placed with its output off instead.
        let classical_output = operation == GateType::Measurement
            && !operands.first().is_some_and(|wire| self.gates.iter().any(|other| other.column() > column && other.operands().contains(wire)));
        self.validate(&operation, column, &operands, control_count, None, classical_output)?;

        let gate = Gate {
            id: GateId::next(),
            column,
            operands,
            control_count,
            label: label.into(),
            operation,
            render_latex: false,
            swap_style: SwapStyle::default(),
            connection_style: ConnectionStyle::default(),
            classical_output,
            result_wire: None,
            result_style: ResultStyle::default(),
            condition_source: None,
            connector_label: String::new(),
        };
        let id = gate.id();
        self.gates.push(gate);
        Ok(id)
    }

    pub(crate) fn set_gate_latex(&mut self, id: GateId, render_latex: bool) {
        if let Some(gate) = self.gate_mut(id) {
            gate.render_latex = render_latex;
        }
    }

    /// Set a SWAP's display style. Ignored for other gates.
    pub(crate) fn set_swap_style(&mut self, id: GateId, style: SwapStyle) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| *gate.operation() == GateType::Swap) {
            gate.swap_style = style;
        }
    }

    pub(crate) fn set_connection_style(&mut self, id: GateId, style: ConnectionStyle) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| gate.operation().has_connection_style()) {
            gate.connection_style = style;
        }
    }

    /// Set a measurement's result connector style. Ignored for other gates.
    pub(crate) fn set_result_style(&mut self, id: GateId, style: ResultStyle) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| *gate.operation() == GateType::Measurement) {
            gate.result_style = style;
        }
    }

    pub(crate) fn set_connector_label(&mut self, id: GateId, label: &str) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| gate.has_connector()) {
            gate.connector_label = label.replace(['\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}'], " ").trim().to_string();
        }
    }

    /// Unchecked: the loader uses it. Editing goes through `classical_output_blocker` first.
    pub(crate) fn set_classical_output(&mut self, id: GateId, enabled: bool) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| *gate.operation() == GateType::Measurement) { gate.classical_output = enabled; }
    }

    /// Why measurement `id` cannot switch its classical output to `enabled`, if it cannot.
    pub(crate) fn classical_output_blocker(&self, id: GateId, enabled: bool) -> Option<&'static str> {
        let gate = self.gate(id).filter(|gate| *gate.operation() == GateType::Measurement)?;
        let (wire, column) = (gate.operands()[0], gate.column());
        if enabled {
            let later_gate = self
                .gates
                .iter()
                .any(|other| other.column() > column && other.operands().contains(&wire));
            return later_gate.then_some("Remove the gates after this meter on its wire first.");
        }
        // Switching off must leave every routed result on a classical destination.
        let mut without = self.clone();
        without.set_classical_output(id, false);
        let stranded = self.gates.iter().any(|other| {
            other.result_wire() == Some(wire) && !without.is_classical_at(wire, other.column())
        });
        stranded.then_some("A later measurement sends its result to this wire.")
    }

    /// Why removing gate `id` would leave a routed result on a non-classical
    /// wire, if it would.
    pub(crate) fn removal_blocker(&self, id: GateId) -> Option<&'static str> {
        if self.has_condition_dependents(id) {
            return Some("Clear the dependent gate's measurement condition first.");
        }
        let gate = self.gate(id)?;
        if *gate.operation() != GateType::Measurement || !gate.classical_output() {
            return None;
        }
        let wire = gate.operands()[0];
        self.gates.iter().any(|other| {
            other.id() != id && other.result_wire() == Some(wire)
                && !self.classical_start_ignoring(wire, Some(id))
                    .is_some_and(|start| start <= other.column())
        }).then_some("A later measurement sends its result to this wire.")
    }

    pub(crate) fn set_wire_classical(&mut self, wire: usize, classical: bool) -> bool {
        let Some(label) = self.wire_labels.get_mut(wire) else { return false };
        label.classical = classical; true
    }

    /// Why `wire` cannot be switched to `enabled` (classical or not), if it cannot.
    pub(crate) fn wire_classical_blocker(&self, wire: usize, enabled: bool) -> Option<&'static str> {
        if enabled && self.gates.iter().any(|gate| gate.operands().contains(&wire)) {
            return Some("Remove the gates on this wire first.");
        }
        // Only a routed result that loses its classical state counts; a meter's
        // classical output on this wire keeps it classical regardless of the label.
        let mut without_label = self.clone();
        without_label.set_wire_classical(wire, false);
        if !enabled && self.gates.iter().any(|gate| {
            gate.result_wire() == Some(wire) && !without_label.is_classical_at(wire, gate.column())
        }) {
            return Some("A measurement sends its result to this wire.");
        }
        None
    }

    /// Validate routing a measurement's result to `wire` without changing it.
    pub(crate) fn check_result_wire(&self, id: GateId, wire: Option<usize>) -> Result<(), PlacementError> {
        let gate = self.gate(id).ok_or(PlacementError::UnknownGate)?;
        if *gate.operation() != GateType::Measurement {
            return Err(PlacementError::WrongOperandCount);
        }
        if gate.result_wire() != wire && self.has_condition_dependents(id) {
            return Err(PlacementError::UsedMeasurementResult);
        }
        let Some(wire) = wire else { return Ok(()) };
        if wire >= self.rows {
            return Err(PlacementError::OutsideGrid);
        }
        if gate.operands.contains(&wire) {
            return Err(PlacementError::RepeatedOperand);
        }
        if !self.is_classical_at(wire, gate.column()) {
            return Err(PlacementError::NotClassicalWire);
        }
        let top = (*gate.operands.iter().min().unwrap()).min(wire);
        let bottom = (*gate.operands.iter().max().unwrap()).max(wire);
        self.check_span(gate.column(), top..=bottom, Some(id))
    }

    /// Route a measurement's result to `wire`, or clear the routing with
    /// `None`. The destination must be inside the grid, differ from the
    /// measured wire, and leave room for the new span. A rejected change
    /// leaves the gate unchanged. Clearing also resets the connector style to
    /// the default and removes the connector label.
    pub(crate) fn set_result_wire(&mut self, id: GateId, wire: Option<usize>) -> Result<(), PlacementError> {
        self.check_result_wire(id, wire)?;
        let gate = self.gate_mut(id).unwrap();
        gate.result_wire = wire;
        if wire.is_none() {
            gate.result_style = ResultStyle::default();
            gate.connector_label.clear();
        }
        Ok(())
    }

    /// Eligible sources as `(source, result_wire, measured_wire, column)`.
    pub fn condition_source_candidates(&self, target: GateId) -> Vec<(GateId, usize, usize, usize)> {
        let Some(target) = self.gate(target) else { return Vec::new() };
        let mut candidates: Vec<_> = self.gates.iter()
            .filter(|source| source.result_wire().is_some() && self.check_condition_source(source, target).is_ok())
            .map(|source| (source.id(), source.result_wire().unwrap(), source.operands()[0], source.column()))
            .collect();
        candidates.sort_by_key(|&(_, _, wire, column)| (column, wire));
        candidates
    }

    fn has_condition_dependents(&self, id: GateId) -> bool {
        self.gates.iter().any(|gate| gate.condition_source() == Some(id))
    }

    fn check_condition_source(&self, source: &Gate, target: &Gate) -> Result<(), PlacementError> {
        if *target.operation() != GateType::SingleQubit
            || *source.operation() != GateType::Measurement
            || source.column() >= target.column()
        {
            return Err(PlacementError::InvalidConditionSource);
        }
        let wire = source.result_wire().ok_or(PlacementError::InvalidConditionSource)?;
        let operand = target.operands()[0];
        if self.is_classical_at(operand, target.column()) {
            return Err(PlacementError::ClassicalWire);
        }
        self.check_span(target.column(), wire.min(operand)..=wire.max(operand), Some(target.id()))
    }

    pub fn set_condition_source(&mut self, target: GateId, source: Option<GateId>) -> Result<(), PlacementError> {
        if let Some(source) = source {
            let source_gate = self.gate(source).ok_or(PlacementError::InvalidConditionSource)?;
            let target_gate = self.gate(target).ok_or(PlacementError::UnknownGate)?;
            self.check_condition_source(source_gate, target_gate)?;
        }
        let target = self.gate_mut(target).ok_or(PlacementError::UnknownGate)?;
        target.condition_source = source;
        if source.is_none() && *target.operation() == GateType::SingleQubit {
            target.connector_label.clear();
        }
        Ok(())
    }

    /// Replace a gate's ordered operands in place, keeping its ID, column and
    /// operation. The new span may overlap only the gate itself. A rejected
    /// change leaves the gate unchanged.
    pub fn set_operands(
        &mut self,
        id: GateId,
        operands: Vec<usize>,
        control_count: usize,
    ) -> Result<(), PlacementError> {
        self.check_operands(id, &operands, control_count)?;
        let gate = self.gate_mut(id).unwrap();
        gate.operands = operands;
        gate.control_count = control_count;
        Ok(())
    }

    /// Validate an operand change without modifying the gate.
    pub fn check_operands(
        &self,
        id: GateId,
        operands: &[usize],
        control_count: usize,
    ) -> Result<(), PlacementError> {
        let gate = self.gate(id).ok_or(PlacementError::UnknownGate)?;
        let meter_output = *gate.operation() == GateType::Measurement && gate.classical_output();
        self.validate(gate.operation(), gate.column, operands, control_count, Some(id), meter_output)?;
        // Moving a measured wire may take away the classical state a routed result relies on.
        // That applies to a meter that makes its wire classical, and to one that is routed.
        if *gate.operation() == GateType::Measurement && (gate.classical_output() || gate.result_wire().is_some()) {
            let mut moved = self.clone();
            moved.gate_mut(id).unwrap().operands = operands.to_vec();
            if !moved.routes_are_classical() {
                return Err(PlacementError::NotClassicalWire);
            }
        }
        if let Some(wire) = gate.result_wire().or_else(|| self.condition_wire(gate)) {
            let top = operands.iter().copied().min().unwrap().min(wire);
            let bottom = operands.iter().copied().max().unwrap().max(wire);
            if operands.contains(&wire) {
                return Err(PlacementError::Occupied);
            }
            self.check_span(gate.column(), top..=bottom, Some(id))?;
        }
        Ok(())
    }

    /// Target wire for a CNOT whose control is `cell`: the wire directly below
    /// if it exists and is free, otherwise the wire directly above if it exists
    /// and is free. A span must contain no other gate, so these are the only
    /// candidates. `None` also when the control cell itself is occupied.
    pub fn cnot_target(&self, cell: Coordinate) -> Option<usize> {
        self.adjacent_partner(&GateType::CNOT, cell, 1)
    }

    /// Second wire for a two-wire gate (SWAP, CZ, controlled phase) whose
    /// marked wire is `cell`: the nearest legal wire, preferring the one below.
    pub fn pair_partner(&self, operation: &GateType, cell: Coordinate) -> Option<usize> {
        debug_assert!(operation.is_wire_pair());
        self.adjacent_partner(operation, cell, 0)
    }

    pub fn block_partner(&self, cell: Coordinate) -> Option<usize> {
        self.adjacent_partner(&GateType::MultiQubit, cell, 0)
    }

    fn adjacent_partner(&self, operation: &GateType, cell: Coordinate, control_count: usize) -> Option<usize> {
        let below = cell.row.checked_add(1);
        let above = cell.row.checked_sub(1);
        [below, above].into_iter().flatten().find(|&partner| {
            self.validate(operation, cell.column, &[cell.row, partner], control_count, None, false)
                .is_ok()
        })
    }

    pub fn gate_at(&self, cell: Coordinate) -> Option<&Gate> {
        self.gates
            .iter()
            .find(|gate| gate.column == cell.column && self.gate_span(gate).contains(&cell.row))
    }

    pub fn gates(&self) -> impl Iterator<Item = &Gate> {
        self.gates.iter()
    }

    pub fn gate(&self, id: GateId) -> Option<&Gate> {
        self.gates.iter().find(|gate| gate.id() == id)
    }

    pub(super) fn gate_mut(&mut self, id: GateId) -> Option<&mut Gate> {
        self.gates.iter_mut().find(|gate| gate.id() == id)
    }

    pub fn remove(&mut self, id: GateId) -> Option<Gate> {
        if self.removal_blocker(id).is_some() { return None; }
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
    fn feedback_reserves_the_span_and_protects_the_live_result() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(7, 6).unwrap();
        doc.set_wire_classical(0, true);
        doc.set_wire_classical(6, true);
        let older = doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        doc.set_classical_output(older, false);
        let source = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        let another = doc.place(GateType::Measurement, 2, vec![4], "").unwrap();
        doc.set_classical_output(another, false);
        let target = doc.place(GateType::SingleQubit, 3, vec![3], "X").unwrap();
        let neighbor = doc.place(GateType::SingleQubit, 3, vec![5], "H").unwrap();
        let after = doc.place(GateType::Measurement, 4, vec![3], "").unwrap();
        doc.set_result_wire(older, Some(0)).unwrap();
        doc.set_result_wire(source, Some(0)).unwrap();
        doc.set_result_wire(after, Some(0)).unwrap();
        assert_eq!(doc.condition_source_candidates(target), [(older, 0, 2, 0), (source, 0, 1, 1)]);
        for invalid in [target, neighbor, after] {
            assert_eq!(doc.set_condition_source(target, Some(invalid)), Err(PlacementError::InvalidConditionSource));
        }

        doc.set_condition_source(target, Some(older)).unwrap();
        assert_eq!(doc.gate(target).unwrap().condition_source(), Some(older));
        doc.set_condition_source(target, Some(source)).unwrap();
        assert_eq!(doc.gate_span(doc.gate(target).unwrap()), 0..=3);
        assert_eq!(doc.gate_at(Coordinate { row: 2, column: 3 }).unwrap().id(), target);
        assert_eq!(doc.place(GateType::SingleQubit, 3, vec![2], "H"), Err(PlacementError::Occupied));
        assert_eq!(doc.set_operands(neighbor, vec![2], 0), Err(PlacementError::Occupied));
        assert_eq!(doc.set_operands(target, vec![3, 4], 0), Err(PlacementError::WrongOperandCount));
        assert_eq!(doc.set_result_wire(source, None), Err(PlacementError::UsedMeasurementResult));
        assert_eq!(doc.set_result_wire(source, Some(6)), Err(PlacementError::UsedMeasurementResult));
        assert!(doc.check_result_wire(another, Some(0)).is_ok());
        doc.set_result_wire(another, Some(0)).unwrap();
        assert_eq!(doc.gate(target).unwrap().condition_source(), Some(source));
        let later_target = doc.place(GateType::SingleQubit, 5, vec![4], "Z").unwrap();
        doc.set_condition_source(later_target, Some(older)).unwrap();
        assert_eq!(doc.condition_wire(doc.gate(later_target).unwrap()), Some(0));
        let before = doc.clone();
        assert!(doc.removal_blocker(source).unwrap().contains("condition"));
        assert!(doc.remove(source).is_none());
        assert_eq!(doc, before);

        doc.set_operands(target, vec![4], 0).unwrap();
        doc.set_operands(neighbor, vec![5], 0).unwrap();
        doc.set_condition_source(target, None).unwrap();
        doc.set_result_wire(source, Some(6)).unwrap();
        doc.remove(source).unwrap();
        doc.place(GateType::SingleQubit, 3, vec![2], "H").unwrap();
    }

    #[test]
    fn feedback_and_operand_changes_cannot_extend_through_another_gate() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(6, 3).unwrap();
        doc.set_wire_classical(0, true);
        let source = doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        doc.set_result_wire(source, Some(0)).unwrap();
        let target = doc.place(GateType::SingleQubit, 2, vec![4], "X").unwrap();
        let blocker = doc.place(GateType::SingleQubit, 2, vec![3], "H").unwrap();
        assert!(doc.condition_source_candidates(target).is_empty());
        assert_eq!(doc.set_condition_source(target, Some(source)), Err(PlacementError::Occupied));
        doc.set_operands(target, vec![2], 0).unwrap();
        doc.set_condition_source(target, Some(source)).unwrap();
        let before = doc.clone();
        assert_eq!(doc.set_operands(target, vec![4], 0), Err(PlacementError::Occupied));
        assert_eq!(doc, before);
        doc.remove(blocker).unwrap();
        doc.set_operands(target, vec![4], 0).unwrap();
        assert_eq!(doc.gate_span(doc.gate(target).unwrap()), 0..=4);
    }

    #[test]
    fn text_font_defaults_to_the_bundled_serif_and_trims_changes() {
        let mut doc = CircuitDocument::new(2, 2).unwrap();
        assert_eq!(doc.text_font(), crate::fonts::DEFAULT_FAMILY);
        let before = doc.clone();
        assert!(!doc.set_text_font("   "));
        assert!(!doc.set_text_font(""));
        assert!(!doc.set_text_font(&format!("  {}  ", crate::fonts::DEFAULT_FAMILY)));
        assert_eq!(doc, before);
        assert!(doc.set_text_font("  Arial  "));
        assert_eq!(doc.text_font(), "Arial");
    }

    #[test]
    fn math_font_defaults_to_new_computer_modern_math_and_trims_changes() {
        let mut doc = CircuitDocument::new(2, 2).unwrap();
        assert_eq!(doc.math_font(), crate::fonts::DEFAULT_MATH_FAMILY);
        let before = doc.clone();
        assert!(!doc.set_math_font("   "));
        assert!(!doc.set_math_font(""));
        assert!(!doc.set_math_font(&format!("  {}  ", crate::fonts::DEFAULT_MATH_FAMILY)));
        assert_eq!(doc, before);
        assert!(doc.set_math_font("  STIX Two Math  "));
        assert_eq!(doc.math_font(), "STIX Two Math");
        assert_eq!(doc.text_font(), crate::fonts::DEFAULT_FAMILY, "the text font is independent");
    }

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

    fn cell(row: usize, column: usize) -> Coordinate {
        Coordinate { row, column }
    }

    #[test]
    fn cnot_target_prefers_below_then_above() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        assert_eq!(doc.cnot_target(cell(0, 1)), Some(1));
        assert_eq!(doc.cnot_target(cell(1, 1)), Some(2));
        // Bottom wire: only the wire above exists.
        assert_eq!(doc.cnot_target(cell(2, 1)), Some(1));
        // Wire below occupied: fall back to the wire above.
        doc.place(GateType::SingleQubit, 1, vec![2], "U").unwrap();
        assert_eq!(doc.cnot_target(cell(1, 1)), Some(0));
        // Both neighbours occupied.
        doc.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert_eq!(doc.cnot_target(cell(1, 1)), None);
        // Other columns are unaffected.
        assert_eq!(doc.cnot_target(cell(1, 2)), Some(2));
        // Occupied control cell.
        assert_eq!(doc.cnot_target(cell(0, 1)), None);
    }

    #[test]
    fn cnot_target_needs_a_second_wire() {
        let _guard = lock_ids();
        let doc = CircuitDocument::new(1, 3).unwrap();
        assert_eq!(doc.cnot_target(cell(0, 0)), None);
    }

    #[test]
    fn swap_partner_prefers_below_then_above_and_needs_a_free_wire() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(0, 1)), Some(1));
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(1, 1)), Some(2));
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(2, 1)), Some(1));
        doc.place(GateType::SingleQubit, 1, vec![2], "H").unwrap();
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(1, 1)), Some(0));
        doc.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(1, 1)), None);
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(0, 1)), None);
        let single = CircuitDocument::new(1, 1).unwrap();
        assert_eq!(single.pair_partner(&GateType::Swap, cell(0, 0)), None);
    }

    #[test]
    fn block_uses_nearest_free_adjacent_wire_and_reserves_skipped_span_rows() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(5, 2).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
        assert_eq!(doc.block_partner(cell(0, 0)), None);
        let id = doc.place(GateType::MultiQubit, 1, vec![0, 2, 4], "U").unwrap();
        assert_eq!(doc.gate_at(cell(1, 1)).unwrap().id(), id);
        assert_eq!(doc.gate_at(cell(3, 1)).unwrap().id(), id);
        assert_eq!(doc.place(GateType::SingleQubit, 1, vec![3], "X"), Err(PlacementError::Occupied));
        assert_eq!(doc.set_operands(id, vec![0], 0), Err(PlacementError::WrongOperandCount));
        assert_eq!(doc.set_operands(id, vec![0, 3, 4], 0), Ok(()));
    }

    #[test]
    fn swap_takes_two_distinct_wires_and_reserves_its_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        for operands in [vec![0], vec![0, 1, 2]] {
            assert_eq!(doc.place(GateType::Swap, 0, operands, ""), Err(PlacementError::WrongOperandCount));
        }
        assert_eq!(doc.place(GateType::Swap, 0, vec![1, 1], ""), Err(PlacementError::RepeatedOperand));
        assert_eq!(doc.place(GateType::Swap, 0, vec![1, 4], ""), Err(PlacementError::OutsideGrid));
        let id = doc.place(GateType::Swap, 0, vec![2, 0], "").unwrap();
        assert_eq!(doc.gate(id).unwrap().swap_wires(), [2, 0]);
        for row in 0..=2 {
            assert_eq!(doc.gate_at(cell(row, 0)).unwrap().id(), id);
        }
        assert_eq!(doc.place(GateType::SingleQubit, 0, vec![1], "U"), Err(PlacementError::Occupied));
        assert_eq!(doc.set_operands(id, vec![2, 0, 1], 0), Err(PlacementError::WrongOperandCount));
        assert_eq!(doc.set_operands(id, vec![2, 0], 1), Err(PlacementError::WrongOperandCount));
        assert!(doc.set_operands(id, vec![3, 0], 0).is_ok());
        assert!(!doc.set_rows(3));
    }

    #[test]
    fn cnot_reserves_its_whole_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 3).unwrap();
        let id = doc.place(GateType::CNOT, 1, vec![0, 2], "").unwrap();
        for row in 0..=2 {
            assert_eq!(doc.gate_at(cell(row, 1)).unwrap().id(), id);
            assert_eq!(
                doc.place(GateType::SingleQubit, 1, vec![row], "U"),
                Err(PlacementError::Occupied)
            );
        }
        assert!(doc.gate_at(cell(3, 1)).is_none());
        assert_eq!(doc.cnot_target(cell(3, 1)), None);
        assert!(!doc.set_rows(2));
        assert!(doc.set_rows(3));
        assert!(!doc.set_rows(2));
        // Deleting frees the whole span.
        doc.remove(id).unwrap();
        for row in 0..=2 {
            assert!(doc.gate_at(cell(row, 1)).is_none());
        }
    }

    #[test]
    fn set_operands_swaps_and_moves_keeping_the_id() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        assert_eq!(doc.set_operands(id, vec![1, 0], 1), Ok(()));
        assert_eq!(doc.gate(id).unwrap().operands(), [1, 0]);
        assert_eq!(doc.set_operands(id, vec![0, 1], 1), Ok(()));
        assert_eq!(doc.gate(id).unwrap().operands(), [0, 1]);
        // Legal move across an empty wire.
        assert_eq!(doc.set_operands(id, vec![0, 2], 1), Ok(()));
        let gate = doc.gate(id).unwrap();
        assert_eq!((gate.id(), gate.column(), gate.operands()), (id, 1, &[0, 2][..]));
        assert_eq!(gate.span(), 0..=2);
        assert_eq!(doc.gates.len(), 1);
    }

    #[test]
    fn set_operands_rejects_invalid_changes_atomically() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        doc.place(GateType::SingleQubit, 1, vec![2], "U").unwrap();
        for (operands, error) in [
            (vec![0, 0], PlacementError::RepeatedOperand),
            (vec![0, 3], PlacementError::OutsideGrid),
            (vec![0, 2], PlacementError::Occupied),
            (vec![2, 0], PlacementError::Occupied),
            (vec![0], PlacementError::MissingCnotRole),
        ] {
            assert_eq!(doc.set_operands(id, operands, 1), Err(error));
            let gate = doc.gate(id).unwrap();
            assert_eq!((gate.id(), gate.column(), gate.operands()), (id, 1, &[0, 1][..]));
        }
        assert_eq!(doc.gates.len(), 2);
        doc.remove(id);
        assert_eq!(doc.set_operands(id, vec![0, 1], 1), Err(PlacementError::UnknownGate));
    }

    #[test]
    fn result_wire_extends_the_span_and_blocks_the_column() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert_eq!(doc.gate(id).unwrap().result_wire(), None);
        assert!(doc.set_wire_classical(2, true));
        assert!(doc.set_result_wire(id, Some(2)).is_ok());
        let gate = doc.gate(id).unwrap();
        assert_eq!(gate.result_wire(), Some(2));
        // operands() stays the measured wire only; the span covers the routing.
        assert_eq!(gate.operands(), [0]);
        assert_eq!(gate.span(), 0..=2);
        for row in 0..=2 {
            assert_eq!(doc.gate_at(cell(row, 0)).unwrap().id(), id);
        }
        assert!(doc.gate_at(cell(3, 0)).is_none());
        // The extended span blocks placement in that column.
        assert_eq!(doc.place(GateType::SingleQubit, 0, vec![1], "U"), Err(PlacementError::Occupied));
        // Other columns are unaffected.
        assert!(doc.place(GateType::SingleQubit, 1, vec![1], "U").is_ok());
        // Deleting the measurement clears the routing.
        let removed = doc.remove(id).unwrap();
        assert_eq!(removed.result_wire(), Some(2));
        let replacement = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert_eq!(doc.gate(replacement).unwrap().result_wire(), None);
    }

    #[test]
    fn set_result_wire_rejects_invalid_destinations_atomically() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        let measured = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_classical_output(measured, false);
        // A gate on wire 2 sits inside the span to wire 3.
        doc.place(GateType::SingleQubit, 0, vec![2], "U").unwrap();
        doc.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert!(doc.set_wire_classical(3, true));
        for (wire, error) in [
            (Some(4), PlacementError::OutsideGrid),
            (Some(0), PlacementError::RepeatedOperand),
            (Some(1), PlacementError::NotClassicalWire),
            (Some(3), PlacementError::Occupied),
        ] {
            assert_eq!(doc.set_result_wire(measured, wire), Err(error));
            // A rejected change leaves the gate unchanged.
            assert_eq!(doc.gate(measured).unwrap().result_wire(), None);
            assert!(doc.gate_at(cell(3, 0)).is_none());
        }
        assert!(doc.set_wire_classical(1, true));
        // Routing applies to measurements only.
        let other = doc
            .gates()
            .find(|gate| *gate.operation() == GateType::SingleQubit)
            .unwrap()
            .id();
        assert_eq!(doc.set_result_wire(other, Some(1)), Err(PlacementError::WrongOperandCount));
        assert_eq!(doc.set_result_wire(GateId::next(), Some(1)), Err(PlacementError::UnknownGate));
        assert!(doc.set_result_wire(measured, Some(1)).is_ok());
        assert_eq!(doc.gate(measured).unwrap().result_wire(), Some(1));
        // Clearing the routing again is allowed.
        assert!(doc.set_result_wire(measured, None).is_ok());
        assert_eq!(doc.gate(measured).unwrap().result_wire(), None);
    }

    #[test]
    fn resize_refuses_to_hide_a_result_wire() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert!(doc.set_wire_classical(3, true));
        doc.set_result_wire(id, Some(3)).unwrap();
        for rows in 0..=3 {
            assert!(!doc.set_rows(rows));
        }
        assert_eq!(doc.rows(), 4);
        // Deleting the measurement frees the wires again.
        doc.remove(id).unwrap();
        assert!(doc.set_rows(3));
    }

    #[test]
    fn validates_generalized_cnot_roles_and_entire_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(6, 2).unwrap();
        let id = doc.place_cnot(0, vec![4, 1, 3, 2], 2, "").unwrap();
        let gate = doc.gate(id).unwrap();
        assert_eq!(gate.cnot_wires(), (&[4, 1][..], &[3, 2][..]));
        assert_eq!(gate.span(), 1..=4);

        doc.place(GateType::SingleQubit, 0, vec![0], "U").unwrap();
        assert_eq!(doc.set_operands(id, vec![4, 3, 5], 0), Err(PlacementError::MissingCnotRole));
        assert_eq!(doc.set_operands(id, vec![4, 3, 5], 3), Err(PlacementError::MissingCnotRole));
        assert_eq!(doc.set_operands(id, vec![4, 0, 3], 2), Err(PlacementError::Occupied));
        assert_eq!(doc.gate(id).unwrap().cnot_wires(), (&[4, 1][..], &[3, 2][..]));
    }

    #[test]
    fn gates_cannot_use_classical_wires_and_rejections_consume_no_id() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        assert!(doc.set_wire_classical(1, true));
        assert!(doc.is_classical_wire(1));
        assert!(!doc.is_classical_wire(9));
        let first = doc.place(GateType::SingleQubit, 0, vec![0], "U").unwrap();
        assert_eq!(doc.place(GateType::SingleQubit, 0, vec![1], "U"), Err(PlacementError::ClassicalWire));
        let second = doc.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert_eq!(raw(second), raw(first) + 1);
        assert_eq!(doc.gates.len(), 2);
    }

    #[test]
    fn cnot_target_on_a_classical_wire_is_rejected() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        assert!(doc.set_wire_classical(2, true));
        assert_eq!(doc.place(GateType::CNOT, 0, vec![0, 2], ""), Err(PlacementError::ClassicalWire));
        assert_eq!(doc.cnot_target(cell(0, 0)), Some(1));
        assert_eq!(doc.cnot_target(cell(1, 0)), Some(0));
        assert!(doc.gates.is_empty());
    }

    #[test]
    fn set_operands_onto_a_classical_wire_is_rejected_atomically() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        assert!(doc.set_wire_classical(2, true));
        assert_eq!(doc.set_operands(id, vec![0, 2], 1), Err(PlacementError::ClassicalWire));
        let gate = doc.gate(id).unwrap();
        assert_eq!((gate.column(), gate.operands()), (1, &[0, 1][..]));
    }

    #[test]
    fn result_style_defaults_to_arrow_and_ignores_other_gates() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        let measured = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let single = doc.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
        assert_eq!(doc.gate(measured).unwrap().result_style(), ResultStyle::Arrow);

        doc.set_result_style(measured, ResultStyle::Join);
        assert_eq!(doc.gate(measured).unwrap().result_style(), ResultStyle::Join);
        doc.set_result_style(single, ResultStyle::Join);
        assert_eq!(doc.gate(single).unwrap().result_style(), ResultStyle::Arrow);
    }

    #[test]
    fn result_wire_must_be_classical() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert_eq!(doc.check_result_wire(id, Some(1)), Err(PlacementError::NotClassicalWire));
        assert_eq!(doc.set_result_wire(id, Some(1)), Err(PlacementError::NotClassicalWire));
        assert_eq!(doc.gate(id).unwrap().result_wire(), None);
        assert!(doc.set_wire_classical(1, true));
        assert_eq!(doc.check_result_wire(id, Some(1)), Ok(()));
        assert!(doc.set_result_wire(id, Some(1)).is_ok());
        // Clearing the routing needs no classical destination.
        assert!(doc.set_result_wire(id, None).is_ok());
    }

    #[test]
    fn set_operands_on_a_routed_measurement_respects_its_result_wire() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        assert!(doc.set_wire_classical(1, true));
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_result_wire(id, Some(1)).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![2], "U").unwrap();
        // Moving the measured wire to 3 would span 1..=3 across the gate on wire 2.
        assert_eq!(doc.check_operands(id, &[3], 0), Err(PlacementError::Occupied));
        assert_eq!(doc.gate(id).unwrap().operands(), [0]);
    }

    #[test]
    fn wire_classical_blocker_guards_both_directions() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![1], "U").unwrap();
        assert_eq!(doc.wire_classical_blocker(1, true), Some("Remove the gates on this wire first."));
        assert_eq!(doc.wire_classical_blocker(1, false), None);
        assert_eq!(doc.wire_classical_blocker(0, true), None);

        let m = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(doc.set_wire_classical(2, true));
        assert!(doc.set_result_wire(m, Some(2)).is_ok());
        assert_eq!(doc.wire_classical_blocker(2, false), Some("A measurement sends its result to this wire."));
        assert_eq!(doc.wire_classical_blocker(2, true), None);
    }

    #[test]
    fn gates_after_a_classical_output_meter_are_rejected_until_it_is_switched_off() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(2, 4).unwrap();
        let meter = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
        // Same column on another wire and earlier columns are fine.
        assert!(doc.place(GateType::SingleQubit, 1, vec![1], "H").is_ok());
        assert!(doc.place(GateType::SingleQubit, 0, vec![0], "H").is_ok());
        assert_eq!(doc.classical_start(0), Some(2));
        assert!(!doc.is_classical_at(0, 1));
        assert!(doc.is_classical_at(0, 2));
        // The label stays the only switch the wire-level UI reads.
        assert!(!doc.is_classical_wire(0));
        assert_eq!(doc.place(GateType::CNOT, 2, vec![1, 0], ""), Err(PlacementError::ClassicalWire));
        assert_eq!(doc.place(GateType::SingleQubit, 3, vec![0], "U"), Err(PlacementError::ClassicalWire));
        assert_eq!(doc.cnot_target(cell(1, 2)), None);
        doc.set_classical_output(meter, false);
        assert_eq!(doc.classical_start(0), None);
        assert!(doc.place(GateType::CNOT, 2, vec![1, 0], "").is_ok());
    }

    #[test]
    fn a_meter_placed_before_a_later_gate_starts_with_its_output_off() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(2, 3).unwrap();
        let later = doc.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        // Output on would strand the later gate, so the meter is placed with output off.
        let early = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(!doc.gate(early).unwrap().classical_output());
        assert!(!doc.is_classical_wire(0) && doc.classical_start(0).is_none());
        // Without a later gate the default stays on.
        let plain = doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        assert!(doc.gate(plain).unwrap().classical_output());
        assert_eq!(doc.gate(later).unwrap().column(), 2);
        // An existing meter may be moved onto a wire with a later gate only once its output is off.
        assert_eq!(doc.check_operands(plain, &[0], 0), Err(PlacementError::ClassicalWire));
        assert_eq!(doc.gate(plain).unwrap().operands(), [1]);
        doc.set_classical_output(plain, false);
        assert_eq!(doc.check_operands(plain, &[0], 0), Ok(()));
    }

    #[test]
    fn moving_an_unrouted_classical_meter_may_not_strand_a_result_that_depends_on_it() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        let source = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let routed = doc.place(GateType::Measurement, 1, vec![2], "").unwrap();
        doc.set_result_wire(routed, Some(0)).unwrap();
        // Wire 0 is classical from column 1 only because of the source meter.
        assert_eq!(doc.check_operands(source, &[1], 0), Err(PlacementError::NotClassicalWire));
        assert_eq!(doc.gate(source).unwrap().operands(), [0]);
    }

    #[test]
    fn clearing_a_route_resets_the_connector_style_so_rerouting_gives_arrow() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert!(doc.set_wire_classical(2, true));
        doc.set_result_wire(id, Some(2)).unwrap();
        doc.set_result_style(id, ResultStyle::Join);
        doc.set_result_wire(id, None).unwrap();
        assert_eq!(doc.gate(id).unwrap().result_style(), ResultStyle::Arrow);
        doc.set_result_wire(id, Some(2)).unwrap();
        assert_eq!(doc.gate(id).unwrap().result_style(), ResultStyle::Arrow);
    }

    #[test]
    fn a_result_may_be_routed_to_a_wire_an_earlier_meter_made_classical() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        // Wire 1 becomes classical from column 1, wire 2 from column 1 too.
        doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        let early = doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        doc.set_classical_output(early, false);
        // Column 0 is before wire 1 becomes classical, so routing there is refused.
        assert_eq!(doc.set_result_wire(early, Some(1)), Err(PlacementError::NotClassicalWire));
        let late = doc.place(GateType::Measurement, 1, vec![2], "").unwrap();
        assert_eq!(doc.check_result_wire(late, Some(1)), Ok(()));
        assert!(doc.set_result_wire(late, Some(1)).is_ok());
        assert_eq!(doc.gate(late).unwrap().result_wire(), Some(1));
    }

    #[test]
    fn classical_output_blocker_guards_both_directions() {
        let _guard = lock_ids();
        // Enabling: a later gate on the wire blocks it.
        let mut doc = CircuitDocument::new(2, 3).unwrap();
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_classical_output(meter, false);
        doc.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        assert_eq!(
            doc.classical_output_blocker(meter, true),
            Some("Remove the gates after this meter on its wire first.")
        );
        assert_eq!(doc.classical_output_blocker(meter, false), None);

        // Disabling: a later routed result that depends on this meter blocks it.
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        let source = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let routed = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        doc.set_result_wire(routed, Some(0)).unwrap();
        assert_eq!(
            doc.classical_output_blocker(source, false),
            Some("A later measurement sends its result to this wire.")
        );
        assert_eq!(doc.classical_output_blocker(source, true), None);
        // The routing itself is not a later gate on wire 0, so the meter may still go.
        assert!(doc.removal_blocker(source).is_some());
        assert!(doc.removal_blocker(routed).is_none());
        // A label-classical destination stays classical, so the meter may go.
        assert!(doc.set_wire_classical(0, true));
        assert_eq!(doc.classical_output_blocker(source, false), None);
    }

    #[test]
    fn switching_off_a_meter_keeps_a_result_destination_classical_when_another_meter_covers_it() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        let source = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_classical_output(source, false);
        // Wire 2 is only made classical by this meter at column 0.
        let feeder = doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        let routed = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        doc.set_result_wire(routed, Some(2)).unwrap();
        assert_eq!(
            doc.classical_output_blocker(feeder, false),
            Some("A later measurement sends its result to this wire.")
        );
        assert!(doc.set_result_wire(routed, None).is_ok());
        assert_eq!(doc.classical_output_blocker(feeder, false), None);
    }
}
