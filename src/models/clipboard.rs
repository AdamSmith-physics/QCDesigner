use super::circuit_document::{CircuitDocument, PlacementError};
use super::gate::Gate;
use super::line::{Line, LineKind};
use crate::utils::{Coordinate, GateId, GateType};

/// Copied gates with positions relative to the block's top-left cell, so the
/// block can be pasted anywhere. It holds gate definitions, not live gates:
/// pasting always makes new ones.
#[derive(Clone, Debug, PartialEq)]
pub struct Clipboard {
    /// Sorted by column, so a measurement is placed before the gates that
    /// depend on its result.
    gates: Vec<ClipGate>,
    lines: Vec<ClipLine>,
    /// Wires spanned by gates and partial barriers. Slices and full-height
    /// barriers fit any wires, so they add none.
    rows: usize,
    columns: usize,
    /// Row the block's top edge was on when copied, so cut then paste acts as a move.
    origin_row: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct ClipGate {
    /// Column, operands and result wire are relative to the block; its ID and
    /// condition source are not meaningful.
    gate: Gate,
    /// Index into `Clipboard::gates` of the measurement that feeds this gate.
    condition_source: Option<usize>,
    /// The gate was conditioned on a measurement that was not copied.
    orphaned_condition: bool,
}

/// A copied line, on a boundary relative to the block's left edge.
#[derive(Clone, Debug, PartialEq)]
struct ClipLine {
    boundary: usize,
    /// A barrier's wires are relative to the block's top edge.
    kind: LineKind,
    /// A barrier over every wire, which covers every wire where it is pasted.
    full: bool,
}

/// Why a paste was refused. The document is left unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasteError {
    /// The block is taller than the wires available from the target row.
    DoesNotFit { needed: usize, available: usize },
    /// The grid would exceed its size limit.
    TooLarge,
    /// A gate would overlap one already there.
    Collision,
    /// A barrier or slice would share a boundary with one already there.
    LineClash,
    /// A gate would land on a classical wire.
    ClassicalWire,
    /// A gate would land on a wire that has ended.
    InactiveWire,
    /// The paste would strand later gates on the wrong kind of wire.
    Lifetime(&'static str),
    /// Anything else the document refuses.
    Rejected,
}

impl PasteError {
    pub fn message(&self) -> String {
        match self {
            Self::DoesNotFit { needed, available } => format!(
                "Can't paste here: the copied gates span {needed} wire{} but only {available} {} from this row.",
                if *needed == 1 { "" } else { "s" },
                if *available == 1 { "is available" } else { "are available" },
            ),
            Self::TooLarge => "Can't paste here: the circuit would exceed the maximum grid size.".into(),
            Self::Collision => "Can't paste here: the gates would overlap existing ones. Choose an empty area.".into(),
            Self::LineClash => "Can't paste here: there is already a line on that boundary.".into(),
            Self::ClassicalWire => "Can't paste here: a gate would land on a classical wire.".into(),
            Self::InactiveWire => "Can't paste here: a gate would land on a wire that has ended.".into(),
            Self::Lifetime(reason) => format!("Can't paste here. {reason}"),
            Self::Rejected => "Can't paste the copied gates here.".into(),
        }
    }

    /// Whether choosing a different column could fix it, so a search for free space should go on.
    fn depends_on_column(&self) -> bool {
        !matches!(self, Self::DoesNotFit { .. } | Self::TooLarge)
    }
}

impl From<PlacementError> for PasteError {
    fn from(error: PlacementError) -> Self {
        match error {
            PlacementError::Occupied => Self::Collision,
            PlacementError::ClassicalWire => Self::ClassicalWire,
            PlacementError::InactiveWire => Self::InactiveWire,
            _ => Self::Rejected,
        }
    }
}

/// A finished paste, to replace the document with.
#[derive(Debug)]
pub struct Pasted {
    pub document: CircuitDocument,
    /// The new gates, which become the selection.
    pub ids: Vec<GateId>,
    /// Result routes and measurement conditions that could not be kept.
    pub dropped_connections: usize,
}

impl Pasted {
    /// A sentence for the notification about what was left behind, if anything.
    pub fn dropped_note(&self) -> Option<String> {
        (self.dropped_connections > 0).then(|| {
            format!(
                "{} measurement connection{} could not be kept and {} removed.",
                self.dropped_connections,
                if self.dropped_connections == 1 { "" } else { "s" },
                if self.dropped_connections == 1 { "was" } else { "were" },
            )
        })
    }
}

impl Clipboard {
    /// Copy the gates and lines `ids` of `document`; `None` when none of them exists.
    pub fn capture(document: &CircuitDocument, ids: &[GateId]) -> Option<Self> {
        let mut chosen: Vec<&Gate> = document.gates().filter(|gate| ids.contains(&gate.id())).collect();
        let lines: Vec<&Line> = document.lines().filter(|line| ids.contains(&line.id())).collect();
        if chosen.is_empty() && lines.is_empty() {
            return None;
        }
        chosen.sort_by_key(|gate| gate.column());
        let full = |line: &Line| line.is_barrier() && line.wires(document.rows()) == (0..=document.rows() - 1);
        // Only these tie the block to particular wires.
        let partial = || lines.iter().filter(|line| line.is_barrier() && !full(line)).map(|line| line.wires(document.rows()));
        let first_row = chosen.iter().map(|gate| *gate.span().start()).chain(partial().map(|wires| *wires.start())).min();
        let end_row = chosen.iter().map(|gate| *gate.span().end() + 1).chain(partial().map(|wires| *wires.end() + 1)).max();
        let (first_row, end_row) = (first_row.unwrap_or(0), end_row.unwrap_or(0));
        let first_column = chosen.iter().map(|gate| gate.column()).chain(lines.iter().map(|line| line.boundary())).min()?;
        let shift = usize::from(chosen.is_empty());
        let end_column = chosen.iter().map(|gate| gate.column() + 1)
            .chain(lines.iter().map(|line| line.boundary() + shift))
            .max()?;
        let lines = lines
            .iter()
            .map(|line| {
                let full = full(line);
                let kind = match line.kind() {
                    LineKind::Barrier { first, last } if !full => LineKind::Barrier { first: first - first_row, last: last - first_row },
                    kind => kind.clone(),
                };
                ClipLine { boundary: line.boundary() - first_column, kind, full }
            })
            .collect();
        let gates = chosen
            .iter()
            .map(|gate| {
                let mut copy = (*gate).clone();
                copy.column -= first_column;
                copy.operands.iter_mut().for_each(|wire| *wire -= first_row);
                copy.result_wire = copy.result_wire.map(|wire| wire - first_row);
                copy.controls.iter_mut().for_each(|wire| *wire -= first_row);
                copy.open_controls.iter_mut().for_each(|wire| *wire -= first_row);
                copy.condition_source = None;
                let condition_source = gate
                    .condition_source()
                    .and_then(|source| chosen.iter().position(|candidate| candidate.id() == source));
                let orphaned_condition = gate.condition_source().is_some() && condition_source.is_none();
                ClipGate { gate: copy, condition_source, orphaned_condition }
            })
            .collect();
        Some(Self { gates, lines, rows: end_row - first_row, columns: end_column - first_column, origin_row: first_row })
    }

    /// Whether only barriers and slices were copied. They go on the boundary
    /// after the column they are pasted in, as a newly added line does.
    pub fn only_lines(&self) -> bool {
        self.gates.is_empty()
    }

    pub fn len(&self) -> usize {
        self.gates.len() + self.lines.len()
    }

    /// Wires the block spans.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Row of the block's top edge where it was copied from.
    pub fn origin_row(&self) -> usize {
        self.origin_row
    }

    /// Columns the block spans.
    pub fn columns(&self) -> usize {
        self.columns
    }

    /// Paste with the block's top-left cell at `origin`, into a copy of `document`.
    ///
    /// Refuses when the block does not fit the wires or the grid limit, overlaps
    /// an occupied cell, lands on a classical or ended wire, or would strand a
    /// later gate. Result routes and conditions whose wires or measurements do not
    /// carry over are dropped and counted; the gates themselves still paste.
    pub fn paste(&self, document: &CircuitDocument, origin: Coordinate) -> Result<Pasted, PasteError> {
        let available = document.rows().saturating_sub(origin.row);
        if self.rows > available {
            return Err(PasteError::DoesNotFit { needed: self.rows, available });
        }
        let mut edited = document.clone();
        if !edited.grow_columns(origin.column + self.columns) {
            return Err(PasteError::TooLarge);
        }

        let mut ids: Vec<GateId> = Vec::with_capacity(self.gates.len());
        let mut dropped = 0;
        for clip in &self.gates {
            let source = &clip.gate;
            let operands: Vec<usize> = source.operands.iter().map(|wire| wire + origin.row).collect();
            let id = edited.place_gate(
                source.operation.clone(),
                source.column + origin.column,
                operands,
                source.control_count,
                &source.label,
            )?;
            edited.set_gate_latex(id, source.render_latex);
            edited.set_swap_style(id, source.swap_style);
            edited.set_controls(id, source.controls.iter().map(|wire| wire + origin.row).collect())?;
            for &wire in &source.open_controls {
                edited.set_control_open(id, wire + origin.row, true);
            }
            edited.set_connection_style(id, source.connection_style);
            if source.operation == GateType::Measurement {
                edited.set_meter_output(id, source.meter_output);
                edited.set_result_style(id, source.result_style);
                if let Some(wire) = source.result_wire {
                    match edited.set_result_wire(id, Some(wire + origin.row)) {
                        Ok(()) => edited.set_connector_label(id, &source.connector_label),
                        Err(PlacementError::Occupied) => return Err(PasteError::Collision),
                        Err(_) => dropped += 1,
                    }
                }
            }
            ids.push(id);
        }
        // Conditions need their source placed and routed, so they come last.
        for (clip, &id) in self.gates.iter().zip(&ids) {
            let Some(source) = clip.condition_source else {
                // A condition on a measurement that was not copied is simply not carried over.
                if clip.orphaned_condition {
                    dropped += 1;
                }
                continue;
            };
            match edited.set_condition_source(id, Some(ids[source])) {
                Ok(()) => {
                    edited.set_connector_label(id, &clip.gate.connector_label);
                    edited.set_condition_open(id, clip.gate.condition_open);
                }
                Err(PlacementError::Occupied) => return Err(PasteError::Collision),
                Err(_) => dropped += 1,
            }
        }
        let shift = usize::from(self.only_lines());
        for line in &self.lines {
            let kind = match &line.kind {
                LineKind::Barrier { .. } if line.full => LineKind::Barrier { first: 0, last: edited.rows() - 1 },
                &LineKind::Barrier { first, last } => LineKind::Barrier { first: first + origin.row, last: last + origin.row },
                slice => slice.clone(),
            };
            let id = edited.add_line(origin.column + line.boundary + shift, kind).map_err(|_| PasteError::LineClash)?;
            ids.push(id);
        }
        if let Some(reason) = document.lifetime_blocker(&edited) {
            return Err(PasteError::Lifetime(reason));
        }
        Ok(Pasted { document: edited, ids, dropped_connections: dropped })
    }

    /// Paste at the first column from `start_column` on where the block fits with
    /// its top row on `row`, searching up to just past the right edge of the existing
    /// gates. Reports the refusal for the last position tried when none fits.
    pub fn paste_in_free_space(
        &self,
        document: &CircuitDocument,
        row: usize,
        start_column: usize,
    ) -> Result<Pasted, PasteError> {
        // A block that starts with a line needs one more column when the circuit ends with one.
        let last_column = document.used_columns().max(start_column) + usize::from(!self.lines.is_empty());
        let mut failure = None;
        // Occupancy is checked against the original first, so only a column that can
        // work costs a document copy.
        let cells = document.cell_map();
        for column in start_column..=last_column {
            let blocked = self.gates.iter().any(|clip| {
                clip.gate.span().any(|rel| cells.contains_key(&(rel + row, clip.gate.column + column)))
            });
            if blocked && self.rows <= document.rows().saturating_sub(row) {
                failure = Some(PasteError::Collision);
                continue;
            }
            match self.paste(document, Coordinate { row, column }) {
                Ok(pasted) => return Ok(pasted),
                Err(error) if error.depends_on_column() => failure = Some(error),
                Err(error) => return Err(error),
            }
        }
        Err(failure.unwrap_or(PasteError::Rejected))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::lock_ids;
    use crate::utils::MeterOutput;

    fn at(row: usize, column: usize) -> Coordinate {
        Coordinate { row, column }
    }

    fn ids(document: &CircuitDocument) -> Vec<GateId> {
        document.gates().map(|gate| gate.id()).collect()
    }

    #[test]
    fn capture_records_relative_positions_and_block_size() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(5, 8).unwrap();
        doc.place(GateType::SingleQubit, 2, vec![1], "H").unwrap();
        doc.place(GateType::CNOT, 4, vec![2, 3], "").unwrap();
        let clipboard = Clipboard::capture(&doc, &ids(&doc)).unwrap();
        assert_eq!((clipboard.rows(), clipboard.columns(), clipboard.len()), (3, 3, 2));
        assert!(Clipboard::capture(&doc, &[]).is_none());
        let pasted = clipboard.paste(&doc, at(0, 5)).unwrap();
        let gates: Vec<_> = pasted.ids.iter().map(|&id| {
            let gate = pasted.document.gate(id).unwrap();
            (gate.column(), gate.operands().to_vec())
        }).collect();
        assert_eq!(gates, [(5, vec![0]), (7, vec![1, 2])]);
    }

    #[test]
    fn paste_makes_new_gates_with_the_same_properties_and_grows_the_grid() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 4).unwrap();
        let swap = doc.place(GateType::Swap, 0, vec![0, 1], "").unwrap();
        doc.set_swap_style(swap, crate::utils::SwapStyle::Crossing);
        let boxed = doc.place(GateType::SingleQubit, 1, vec![2], "U_1").unwrap();
        doc.set_gate_latex(boxed, true);
        let clipboard = Clipboard::capture(&doc, &[swap, boxed]).unwrap();
        let pasted = clipboard.paste(&doc, at(0, 6)).unwrap();
        assert_eq!(pasted.document.columns(), 6 + 2);
        assert_eq!(pasted.document.gates().count(), 4);
        assert!(pasted.ids.iter().all(|id| *id != swap && *id != boxed));
        let new_swap = pasted.document.gate(pasted.ids[0]).unwrap();
        assert_eq!(new_swap.swap_style(), crate::utils::SwapStyle::Crossing);
        let new_box = pasted.document.gate(pasted.ids[1]).unwrap();
        assert_eq!((new_box.label.as_str(), new_box.render_latex, new_box.column()), ("U_1", true, 7));
        // The original document is untouched.
        assert_eq!(doc.gates().count(), 2);
        assert_eq!(doc.columns(), 4);
    }

    #[test]
    fn paste_refuses_a_block_taller_than_the_wires_left() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 6).unwrap();
        let cnot = doc.place(GateType::CNOT, 0, vec![0, 1], "").unwrap();
        let clipboard = Clipboard::capture(&doc, &[cnot]).unwrap();
        let before = doc.clone();
        let error = clipboard.paste(&doc, at(2, 3)).unwrap_err();
        assert_eq!(error, PasteError::DoesNotFit { needed: 2, available: 1 });
        assert!(error.message().contains("2 wires"));
        assert_eq!(doc, before);
        assert!(clipboard.paste(&doc, at(1, 3)).is_ok());
    }

    #[test]
    fn paste_refuses_collisions_including_a_crossing_connector() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 6).unwrap();
        let h = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let clipboard = Clipboard::capture(&doc, &[h]).unwrap();
        assert_eq!(clipboard.paste(&doc, at(0, 0)).unwrap_err(), PasteError::Collision);
        // A CNOT from row 0 to row 2 also occupies the cell of row 1 in its column.
        doc.place(GateType::CNOT, 3, vec![0, 2], "").unwrap();
        let before = doc.clone();
        assert_eq!(clipboard.paste(&doc, at(1, 3)).unwrap_err(), PasteError::Collision);
        assert_eq!(doc, before);
        assert!(clipboard.paste(&doc, at(1, 4)).is_ok());
        // A two-wire block collides if either of its cells is taken.
        let pair = doc.place(GateType::CNOT, 5, vec![1, 2], "").unwrap();
        let block = Clipboard::capture(&doc, &[pair]).unwrap();
        assert_eq!(block.paste(&doc, at(0, 0)).unwrap_err(), PasteError::Collision);
        assert!(block.paste(&doc, at(1, 1)).is_ok());
    }

    #[test]
    fn paste_refuses_when_the_grid_limit_would_be_exceeded() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(100, 3).unwrap();
        let h = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let clipboard = Clipboard::capture(&doc, &[h]).unwrap();
        let limit = CircuitDocument::MAX_CELLS / 100;
        assert_eq!(clipboard.paste(&doc, at(0, limit)).unwrap_err(), PasteError::TooLarge);
        assert!(clipboard.paste(&doc, at(0, limit - 1)).is_ok());
    }

    #[test]
    fn paste_refuses_gates_on_classical_or_ended_wires() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 6).unwrap();
        doc.set_wire_classical(2, true);
        let h = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let clipboard = Clipboard::capture(&doc, &[h]).unwrap();
        let error = clipboard.paste(&doc, at(2, 3)).unwrap_err();
        assert_eq!(error, PasteError::ClassicalWire);
        assert!(error.message().contains("classical"));
        // A measurement that ends wire 1 at column 1 makes the later cell unavailable.
        let meter = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        doc.set_meter_output(meter, MeterOutput::End);
        assert_eq!(clipboard.paste(&doc, at(1, 4)).unwrap_err(), PasteError::InactiveWire);
        assert!(clipboard.paste(&doc, at(1, 0)).is_ok());
    }

    #[test]
    fn a_pasted_measurement_may_not_strand_a_later_gate() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 6).unwrap();
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_meter_output(meter, MeterOutput::Classical);
        let clipboard = Clipboard::capture(&doc, &[meter]).unwrap();
        // Pasting a classical-output meter on wire 1 before an existing gate there.
        doc.set_meter_output(meter, MeterOutput::Quantum);
        let later = doc.place(GateType::SingleQubit, 3, vec![1], "H").unwrap();
        let before = doc.clone();
        let error = clipboard.paste(&doc, at(1, 1)).unwrap_err();
        assert!(matches!(error, PasteError::Lifetime(_)), "{error:?}");
        assert_eq!(doc, before);
        assert!(doc.gate(later).is_some());
        assert!(clipboard.paste(&doc, at(2, 1)).is_ok());
    }

    #[test]
    fn routed_measurement_and_its_condition_are_copied_together() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(5, 6).unwrap();
        doc.set_wire_classical(1, true);
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_meter_output(meter, MeterOutput::Quantum);
        doc.set_result_wire(meter, Some(1)).unwrap();
        doc.set_connector_label(meter, "m");
        let target = doc.place(GateType::SingleQubit, 2, vec![0], "X").unwrap();
        doc.set_condition_source(target, Some(meter)).unwrap();
        doc.set_connector_label(target, "if m");
        let clipboard = Clipboard::capture(&doc, &[meter, target]).unwrap();
        assert_eq!(clipboard.rows(), 2);
        // Wire 4 is not classical, so the route cannot be kept and nor can the condition on it.
        let degraded = clipboard.paste(&doc, at(3, 0)).unwrap();
        assert_eq!(degraded.dropped_connections, 2);
        doc.set_wire_classical(4, true);
        let pasted = clipboard.paste(&doc, at(3, 3)).unwrap();
        assert_eq!(pasted.dropped_connections, 0);
        let new_meter = pasted.document.gate(pasted.ids[0]).unwrap();
        let new_target = pasted.document.gate(pasted.ids[1]).unwrap();
        assert_eq!(new_meter.result_wire(), Some(4));
        assert_eq!(new_meter.connector_label(), "m");
        assert_eq!(new_target.condition_source(), Some(new_meter.id()));
        assert_eq!(new_target.connector_label(), "if m");
        assert!(pasted.dropped_note().is_none());
    }

    #[test]
    fn unkeepable_connections_are_dropped_and_reported() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(5, 6).unwrap();
        doc.set_wire_classical(1, true);
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_meter_output(meter, MeterOutput::Quantum);
        doc.set_result_wire(meter, Some(1)).unwrap();
        let target = doc.place(GateType::SingleQubit, 2, vec![0], "X").unwrap();
        doc.set_condition_source(target, Some(meter)).unwrap();
        // Copying only the routed meter: the destination wire (4) is quantum, so it is unrouted.
        let meter_only = Clipboard::capture(&doc, &[meter]).unwrap();
        let pasted = meter_only.paste(&doc, at(3, 3)).unwrap();
        assert_eq!(pasted.dropped_connections, 1);
        assert_eq!(pasted.document.gate(pasted.ids[0]).unwrap().result_wire(), None);
        assert!(pasted.dropped_note().unwrap().contains("1 measurement connection"));
        // Copying only the conditioned gate: its source was not copied, so the condition goes.
        let target_only = Clipboard::capture(&doc, &[target]).unwrap();
        let pasted = target_only.paste(&doc, at(3, 4)).unwrap();
        assert_eq!(pasted.dropped_connections, 1);
        assert_eq!(pasted.document.gate(pasted.ids[0]).unwrap().condition_source(), None);
        // A routed meter keeps its route when the destination wire is classical there.
        doc.set_wire_classical(3, true);
        let routed = meter_only.paste(&doc, at(2, 3)).unwrap();
        assert_eq!(routed.dropped_connections, 0);
        assert_eq!(routed.document.gate(routed.ids[0]).unwrap().result_wire(), Some(3));
    }

    #[test]
    fn free_space_search_skips_occupied_columns() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 8).unwrap();
        let a = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        doc.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        doc.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        let clipboard = Clipboard::capture(&doc, &[a]).unwrap();
        let pasted = clipboard.paste_in_free_space(&doc, 0, 1).unwrap();
        assert_eq!(pasted.document.gate(pasted.ids[0]).unwrap().column(), 3);
        // A block too tall for the circuit is refused outright, not searched for.
        let mut tall = CircuitDocument::new(1, 4).unwrap();
        let single = tall.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let mut big = CircuitDocument::new(3, 4).unwrap();
        let cnot = big.place(GateType::CNOT, 0, vec![0, 1], "").unwrap();
        let block = Clipboard::capture(&big, &[cnot]).unwrap();
        assert!(matches!(block.paste_in_free_space(&tall, 0, 0), Err(PasteError::DoesNotFit { .. })));
        let _ = single;
    }
}
