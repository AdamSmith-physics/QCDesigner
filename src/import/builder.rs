//! Turn parsed operations into a [`CircuitDocument`].
//!
//! OpenQASM and Qiskit give a [`Program`] in execution order, which [`schedule`]
//! lays out in columns. Quantikz gives a [`Layout`] with its own columns. Both
//! end in [`build`], which places every gate through the document's validated
//! placement API.

use super::{ImportError, MAX_GATES};
use crate::{
    models::{CircuitDocument, LineKind, PlacementError, SpanLabel, WireLabel},
    utils::{GateId, GateType, MeterOutput, ResultStyle},
};

/// One gate. `wires` are qubit numbers in a [`Program`] and grid rows in a
/// [`Layout`]; a CNOT lists its controls first.
#[derive(Clone, Debug)]
pub(super) struct GateOp {
    pub operation: GateType,
    pub wires: Vec<usize>,
    pub control_count: usize,
    /// Wires of controls added to a gate that has its own shape.
    pub controls: Vec<usize>,
    /// Wires among `wires` and `controls` controlled on 0 (open controls).
    pub open_controls: Vec<usize>,
    pub label: String,
    pub latex: bool,
}

impl GateOp {
    pub fn new(operation: GateType, wires: Vec<usize>, label: impl Into<String>) -> Self {
        Self { operation, wires, control_count: 0, controls: Vec::new(), open_controls: Vec::new(), label: label.into(), latex: false }
    }

    /// Every wire the gate acts on.
    pub fn all_wires(&self) -> impl Iterator<Item = usize> + '_ {
        self.wires.iter().chain(&self.controls).copied()
    }
}

/// Run a gate only when the classical bit holds `value`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Condition {
    pub bit: usize,
    pub value: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Op {
    pub line: usize,
    pub gate: GateOp,
    /// The classical bit a measurement writes.
    pub bit: Option<usize>,
    pub condition: Option<Condition>,
}

/// A `barrier` statement, before the operation `at` of [`Program::ops`].
#[derive(Clone, Debug)]
pub(super) struct Barrier {
    pub line: usize,
    pub at: usize,
    pub qubits: Vec<usize>,
}

pub(super) struct Program {
    pub qubits: usize,
    pub bits: usize,
    pub ops: Vec<Op>,
    pub barriers: Vec<Barrier>,
}

/// Add a barrier, within the same limit as gates.
pub(super) fn push_barrier(barriers: &mut Vec<Barrier>, barrier: Barrier) -> Result<(), ImportError> {
    if barriers.len() >= MAX_GATES {
        return Err(too_many_gates(barrier.line));
    }
    barriers.push(barrier);
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum PlacedLineKind {
    /// Over these rows, or every row of the finished circuit.
    Barrier(Option<(usize, usize)>),
    Slice { title: String, latex: bool },
}

#[derive(Clone, Debug)]
pub(super) struct PlacedLine {
    pub line: usize,
    pub boundary: usize,
    pub kind: PlacedLineKind,
}

/// Where a gate's classical condition comes from.
#[derive(Clone, Debug)]
pub(super) struct Source {
    /// Index in [`Layout::gates`] of the measurement, which is in an earlier column.
    pub measurement: usize,
    pub value: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Route {
    pub row: usize,
    pub style: ResultStyle,
}

#[derive(Clone, Debug)]
pub(super) struct Placed {
    pub line: usize,
    pub column: usize,
    pub gate: GateOp,
    pub meter: MeterOutput,
    pub route: Option<Route>,
    pub condition: Option<Source>,
    pub connector_label: String,
}

pub(super) struct Layout {
    pub wires: Vec<WireLabel>,
    /// Right-hand labels and braces.
    pub spans: Vec<SpanLabel>,
    pub gates: Vec<Placed>,
    pub lines: Vec<PlacedLine>,
}

fn too_large(line: usize) -> ImportError {
    ImportError::at(
        line,
        format!("The circuit is too large: more than {} grid cells.", CircuitDocument::MAX_CELLS),
    )
}

pub(super) fn too_many_gates(line: usize) -> ImportError {
    ImportError::at(line, format!("The circuit is too large: more than {MAX_GATES} gates."))
}

pub(super) fn too_many_wires(line: usize) -> ImportError {
    ImportError::at(
        line,
        format!("The circuit is too large: more than {} wires.", CircuitDocument::MAX_ROWS),
    )
}

/// Lay operations out in columns. A gate takes the earliest column where its
/// whole span is free and it stays after every earlier operation on the same
/// qubit or bit. A bit that a condition reads gets a classical wire below the
/// qubits, and measurements into it are routed there.
pub(super) fn schedule(program: Program) -> Result<Layout, ImportError> {
    let Program { qubits, bits, ops, barriers } = program;
    let first_line = ops.first().map_or(1, |op| op.line);
    if qubits > CircuitDocument::MAX_ROWS {
        return Err(too_many_wires(first_line));
    }
    let mut read = vec![false; bits];
    for op in &ops {
        if let Some(condition) = op.condition {
            if let Some(read) = read.get_mut(condition.bit) {
                *read = true;
            }
        }
    }
    let mut rows = qubits;
    let bit_rows: Vec<Option<usize>> = read
        .iter()
        .map(|&read| {
            read.then(|| {
                rows += 1;
                rows - 1
            })
        })
        .collect();
    if rows > CircuitDocument::MAX_ROWS {
        return Err(too_many_wires(first_line));
    }
    if rows == 0 {
        return Err(ImportError::general("No qubits were found, so there is no circuit to import."));
    }
    if ops.len() > MAX_GATES {
        return Err(too_many_gates(first_line));
    }

    // A meter turns its wire classical only when nothing uses the qubit again.
    let mut used = vec![false; qubits];
    let mut meters = vec![MeterOutput::Quantum; ops.len()];
    for (index, op) in ops.iter().enumerate().rev() {
        if op.gate.operation == GateType::Measurement && !op.gate.all_wires().any(|q| used[q]) {
            meters[index] = MeterOutput::Classical;
        }
        for qubit in op.gate.all_wires() {
            used[qubit] = true;
        }
    }

    // The first column each wire or bit is free from.
    let mut after_qubit = vec![0usize; qubits];
    let mut after_write = vec![0usize; bits];
    let mut after_read = vec![0usize; bits];
    let mut writers: Vec<Option<usize>> = vec![None; bits];
    let max_columns = CircuitDocument::MAX_CELLS / rows;
    let mut occupied: Vec<u128> = Vec::new();
    let mut gates = Vec::with_capacity(ops.len());
    let mut lines = Vec::new();
    // Boundaries holding a barrier. Each statement gets its own, so that code
    // export, which joins the barriers of one boundary, keeps them apart.
    let mut fenced = std::collections::BTreeSet::new();
    let mut barriers = barriers.into_iter().peekable();
    let mut fence = |barrier: Barrier, after_qubit: &mut [usize]| {
        let Barrier { line, qubits: mut wires, .. } = barrier;
        wires.sort_unstable();
        wires.dedup();
        let mut boundary = wires.iter().map(|&q| after_qubit[q]).max().unwrap_or(0);
        while fenced.contains(&boundary) {
            boundary += 1;
        }
        if boundary >= max_columns {
            return Err(too_large(line));
        }
        if !wires.is_empty() {
            fenced.insert(boundary);
        }
        for &qubit in &wires {
            after_qubit[qubit] = boundary;
        }
        // One line for each run of consecutive wires.
        for run in wires.chunk_by(|a, b| a + 1 == *b) {
            if lines.len() >= MAX_GATES {
                return Err(too_many_gates(line));
            }
            lines.push(PlacedLine { line, boundary, kind: PlacedLineKind::Barrier(Some((run[0], run[run.len() - 1]))) });
        }
        Ok(())
    };
    for (index, (op, meter)) in ops.into_iter().zip(meters).enumerate() {
        while let Some(barrier) = barriers.next_if(|barrier| barrier.at <= index) {
            fence(barrier, &mut after_qubit)?;
        }
        let Op { line, gate, bit, condition } = op;
        let mut column = gate.all_wires().map(|q| after_qubit[q]).max().unwrap_or(0);
        let mut top = gate.all_wires().min().unwrap_or(0);
        let mut bottom = gate.all_wires().max().unwrap_or(0);
        let mut route = None;
        if let Some(bit) = bit {
            column = column.max(after_write[bit]).max(after_read[bit]);
            if let Some(row) = bit_rows[bit] {
                route = Some(Route { row, style: ResultStyle::Arrow });
                top = top.min(row);
                bottom = bottom.max(row);
            }
        }
        let mut source = None;
        if let Some(Condition { bit, value }) = condition {
            if !gate.operation.can_be_conditioned() {
                return Err(ImportError::at(line, "A measurement or Reset cannot depend on a measurement result."));
            }
            let (Some(measurement), Some(row)) = (writers[bit], bit_rows[bit]) else {
                return Err(ImportError::at(line, "This condition reads a bit that no measurement has written yet."));
            };
            column = column.max(after_write[bit]);
            top = top.min(row);
            bottom = bottom.max(row);
            source = Some(Source { measurement, value });
        }
        // Rows are at most 100, so one bit per row fits.
        let mask = (top..=bottom).fold(0u128, |mask, row| mask | (1 << row));
        while occupied.get(column).is_some_and(|&taken| taken & mask != 0) {
            column += 1;
        }
        if column >= max_columns {
            return Err(too_large(line));
        }
        if column >= occupied.len() {
            occupied.resize(column + 1, 0);
        }
        occupied[column] |= mask;
        for qubit in gate.all_wires() {
            after_qubit[qubit] = column + 1;
        }
        if let Some(bit) = bit {
            after_write[bit] = column + 1;
            writers[bit] = Some(index);
        }
        if let Some(condition) = condition {
            after_read[condition.bit] = after_read[condition.bit].max(column + 1);
        }
        gates.push(Placed {
            line,
            column,
            gate,
            meter,
            route,
            condition: source,
            connector_label: String::new(),
        });
    }
    for barrier in barriers {
        fence(barrier, &mut after_qubit)?;
    }
    Ok(Layout { wires: (0..rows).map(|row| WireLabel { classical: row >= qubits, ..Default::default() }).collect(), spans: Vec::new(), gates, lines })
}

/// Create the document, refusing what the editor cannot draw.
pub(super) fn build(layout: Layout) -> Result<CircuitDocument, ImportError> {
    let Layout { wires, spans, gates, lines } = layout;
    let first_line = gates.first().map_or(1, |gate| gate.line);
    let rows = wires.len();
    if rows > CircuitDocument::MAX_ROWS {
        return Err(too_many_wires(first_line));
    }
    if rows == 0 {
        return Err(ImportError::general("No wires were found, so there is no circuit to import."));
    }
    if gates.len() > MAX_GATES {
        return Err(too_many_gates(first_line));
    }
    let used = gates.iter().map(|gate| gate.column.saturating_add(1)).chain(lines.iter().map(|line| line.boundary)).max().unwrap_or(0);
    let columns = used.saturating_add(CircuitDocument::MIN_FREE_COLUMNS).max(CircuitDocument::DEFAULT_COLUMNS);
    let columns = columns.min(CircuitDocument::MAX_CELLS / rows);
    let mut document = (used <= columns)
        .then(|| CircuitDocument::new(rows, columns))
        .flatten()
        .ok_or_else(|| too_large(first_line))?;
    for (row, label) in wires.into_iter().enumerate() {
        document.set_wire_label(row, label);
    }
    for label in spans {
        document.set_end_label(label.side, label.first, label.last, &label.text, label.render_latex, None)
            .map_err(ImportError::general)?;
    }
    // Columns order every meter before what depends on it.
    let mut order: Vec<usize> = (0..gates.len()).collect();
    order.sort_by_key(|&index| gates[index].column);
    let mut ids: Vec<Option<GateId>> = vec![None; gates.len()];
    // The callers keep wires legal; checking that on every placement would make
    // large imports quadratic in the document's size, so it is checked once below.
    document.set_lenient(true);
    for index in order {
        let placed = &gates[index];
        let line = placed.line;
        let refused = |error| match error {
            PlacementError::Occupied => ImportError::at(line, "This gate or its connector overlaps another in the same column."),
            PlacementError::CoveredConditionWire => {
                ImportError::at(line, "This gate's box would cover the classical wire that controls it.")
            }
            PlacementError::CoveredControlWire => {
                ImportError::at(line, "This gate's box would cover one of its control wires, which cannot be drawn.")
            }
            PlacementError::ControlOnOperand | PlacementError::RepeatedOperand => {
                ImportError::at(line, "A control is on a wire the gate already acts on.")
            }
            PlacementError::CrossingSwapCondition => {
                ImportError::at(line, "A crossing SWAP cannot be controlled from a wire between its wires.")
            }
            error => ImportError::at(line, format!("This gate cannot be placed ({error:?}).")),
        };
        let gate = &placed.gate;
        let id = if gate.operation == GateType::CNOT {
            document.place_cnot(placed.column, gate.wires.clone(), gate.control_count, &gate.label)
        } else {
            document.place(gate.operation.clone(), placed.column, gate.wires.clone(), &gate.label)
        }
        .map_err(refused)?;
        ids[index] = Some(id);
        document.set_gate_latex(id, gate.latex);
        if !gate.controls.is_empty() {
            document.set_controls(id, gate.controls.clone()).map_err(refused)?;
        }
        for &wire in &gate.open_controls {
            if !document.set_control_open(id, wire, true) {
                return Err(ImportError::at(line, "This open control is not on a control of the gate."));
            }
        }
        if gate.operation == GateType::Measurement {
            document.set_meter_output(id, placed.meter);
        }
        if let Some(route) = &placed.route {
            document.set_result_wire(id, Some(route.row)).map_err(refused)?;
            document.set_result_style(id, route.style);
        }
        if let Some(source) = &placed.condition {
            let measurement = ids.get(source.measurement).copied().flatten();
            let measurement = measurement.ok_or_else(|| ImportError::at(line, "This condition has no measurement."))?;
            document.set_condition_source(id, Some(measurement)).map_err(refused)?;
            document.set_condition_open(id, !source.value);
        }
        if !placed.connector_label.is_empty() {
            document.set_connector_label(id, &placed.connector_label);
        }
    }
    document.set_lenient(false);
    if let Some(gate) = document.first_broken_wire_rule() {
        let line = ids
            .iter()
            .position(|&id| id == Some(gate))
            .map_or(first_line, |index| gates[index].line);
        return Err(ImportError::at(line, "This gate acts on a wire that is classical or has ended."));
    }
    for PlacedLine { line, boundary, kind } in lines {
        let kind = match kind {
            PlacedLineKind::Barrier(wires) => {
                let (first, last) = wires.unwrap_or((0, rows - 1));
                LineKind::Barrier { first, last }
            }
            PlacedLineKind::Slice { title, latex } => LineKind::Slice { title, latex },
        };
        document.add_line(boundary, kind).map_err(|error| ImportError::at(line, error.message()))?;
    }
    Ok(document)
}
