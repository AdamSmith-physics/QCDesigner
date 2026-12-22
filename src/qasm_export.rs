//! Serialize a circuit as an OpenQASM 3 program.
//!
//! The exporter works from the window-free [`CircuitDocument`], so it needs no
//! GPUI types and no text measurement. The program includes the standard
//! library (`include "stdgates.inc";`) and lists the gates column by column
//! (left to right), and within a column from the top wire down.
//!
//! # Registers
//!
//! * `qubit[n] q;` has one qubit per wire that is quantum at the start, in
//!   order from the top wire: the top quantum wire is `q[0]`. A wire labelled
//!   classical has no qubit.
//! * `bit[m] c;` has one bit per classical wire, in order from the top wire. A
//!   wire has a bit when it is labelled classical, when a measurement routes its
//!   result to it, or when a measurement on it has no routed result (a measured
//!   qubit that ends its wire, stays quantum or turns classical still gets a
//!   bit). The classical continuation of a meter whose result is routed
//!   elsewhere holds no bit of its own, because the routed bit carries the
//!   outcome and nothing can act on that continuation. A comment in the output
//!   header lists which circuit wire each bit belongs to.
//! * A register is omitted when it would be empty.
//!
//! # Mappings
//!
//! | Circuit | OpenQASM 3 |
//! | --- | --- |
//! | Single-qubit gate labelled `H`, `X`, `Y`, `Z`, `S`, `T` | `h`, `x`, `y`, `z`, `s`, `t` |
//! | CNOT, one control and one target | `cx q[c], q[t];` |
//! | CNOT, two controls and one target (also the legacy Toffoli, whose operands are two controls then the target) | `ccx q[a], q[b], q[t];` |
//! | CNOT, three or more controls | `ctrl(k) @ x q[..], q[t];` |
//! | Added controls, all filled | `ch`, `cy`, `cz`, `cx`, `ccx`, `cswap`, `crx`, `cry`, `crz`, or `ctrl(k) @` around the gate (`cp`, `cz` for those gates) |
//! | Added controls with some open | `ctrl`/`negctrl` modifiers around the gate |
//! | CNOT with several targets | one statement per target (the controls are unchanged, so the result is the same) |
//! | SWAP, whatever its drawing style | `swap q[a], q[b];` |
//! | CZ | `cz q[a], q[b];` |
//! | CNOT with open controls | `negctrl @` and `ctrl @` modifiers on `x`, in operand order, e.g. `negctrl @ ctrl(2) @ x q[..], q[t];` |
//! | CZ with one open end | `negctrl @ z q[open], q[filled];` |
//! | CZ with both ends open | `x q[b];`, `negctrl @ z q[a], q[b];`, `x q[b];` |
//! | Reset, label meaning \|0> (or empty) | `reset q[i];` |
//! | Reset, label meaning \|1> | `reset q[i];` then `x q[i];` |
//! | Reset, label meaning \|+> | `reset q[i];` then `h q[i];` |
//! | Reset, label meaning \|-> | `reset q[i];`, `x q[i];` then `h q[i];` |
//! | Measurement | `c[j] = measure q[i];` |
//! | A measurement with a routed result (whatever its output mode or result style) | `c[dest] = measure q[i];`, the destination wire's bit |
//! | A gate conditioned on a routed measurement | `if (c[j]) { ... }` around its statements |
//! | The same with an open condition (acts on 0) | `if (!c[j]) { ... }` |
//!
//! The control may lie on either side of the targets: wire order does not change
//! the program. A control wire with several measurements into the same bit
//! overwrites it, so a conditioned gate is refused when a later measurement has
//! replaced the bit it depends on. A Join result style is exported as the same
//! plain write. Deliberately, two measurements routed to one classical wire (for
//! example with a Join style) both write that wire's single bit, and the later
//! one overwrites the earlier; no separate bit is created for each.
//!
//! # Wire timeline
//!
//! A wire is quantum until a meter with classical output makes it classical (from
//! the next column) or a meter that ends it makes it inactive. A Reset starts a
//! wire again in its own column; it is exported as `reset q[i];` (followed by
//! gates preparing the labelled state) even on a wire that has ended. The program has no statement for a wire ending, because the
//! qubit still exists.
//!
//! # Not exported
//!
//! * Gate and connector text labels, wire labels, LaTeX settings, connection and
//!   swap styles, and meter result styles are cosmetic and are not exported.
//!   Wire labels, including ones showing an input state such as `|1>`, are
//!   cosmetic: the program always starts every qubit in the zero state. A
//!   single-qubit gate is identified by its label, as is a Reset, whose label is
//!   the state it restarts in. A Reset label (after trimming) is read as `0`,
//!   `|0>`, `|0\rangle`, `|0⟩`, `\ket{0}` or `\ket0` (or empty) for the zero
//!   state, likewise `1` for `x`, `+` for `h` and `-` for `x` then `h`. Whitespace
//!   is ignored, `\left|`, `\vert` and similar count as `|`, and `〉` and U+2212
//!   are accepted; matching is case-sensitive.
//!
//! # Refusals
//!
//! Each refusal is a [`QasmError`] naming the feature, its 1-based column and wire.
//!
//! * A single-qubit gate whose label is not one of the six names above (including
//!   a gate with no label), because it has no matrix or definition.
//! * Two-qubit gates and multi-qubit blocks: labelled custom blocks with no
//!   matrix or definition.
//! * Controlled phase, RXX, RYY and RZZ: arbitrary-angle gates whose angle is only
//!   text in the model.
//! * A gate on a wire that is classical or has ended at that column, a Reset on a
//!   classical wire, and a measurement result routed to a wire that is not
//!   classical there (possible only in files that bypass the editor's checks).
//! * A Reset whose label is not one of the states above.
//! * A gate conditioned on a measurement whose bit a later measurement has overwritten.

use std::fmt;

use crate::{
    models::{CircuitDocument, Gate},
    utils::{GateId, GateType, MeterOutput, WireState},
};
use crate::qiskit_export::{Controlled, controlled_gate, float};

/// A gate or feature with no OpenQASM 3 translation. Columns and wires are
/// counted from 1, as users see them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QasmError {
    pub feature: String,
    pub column: usize,
    pub wire: usize,
    pub reason: String,
}

impl fmt::Display for QasmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at column {}, wire {} {}", self.feature, self.column, self.wire, self.reason)
    }
}

impl std::error::Error for QasmError {}

pub(crate) fn refuse(gate: &Gate, feature: String, wire: usize, reason: &str) -> QasmError {
    QasmError { feature, column: gate.column() + 1, wire: wire + 1, reason: reason.to_string() }
}

pub(crate) fn top_wire(gate: &Gate) -> usize {
    *gate.operands().iter().min().unwrap()
}

/// Standard-library name of a single-qubit gate's label.
fn single_qubit_name(label: &str) -> Option<&'static str> {
    Some(match label.trim() {
        "H" => "h",
        "X" => "x",
        "Y" => "y",
        "Z" => "z",
        "S" => "s",
        "T" => "t",
        _ => return None,
    })
}

/// The gates that follow `reset` to prepare the state a Reset's label names, or
/// `None` when the label is not one of |0>, |1>, |+> and |->. An empty label
/// means |0>. All whitespace is ignored, `\left|`, `\right|`, `\vert`, `\lvert`
/// and `\rvert` count as `|`, `\right\rangle` as `\rangle`, and `〉` and U+2212
/// are accepted as a ket closer and a minus sign. Matching is case-sensitive.
pub(crate) fn reset_state(label: &str) -> Option<&'static [&'static str]> {
    let mut text: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    for (from, to) in [
        (r"\left|", "|"),
        (r"\right|", "|"),
        (r"\lvert", "|"),
        (r"\rvert", "|"),
        (r"\vert", "|"),
        (r"\right\rangle", r"\rangle"),
        ("\u{3009}", "\u{27E9}"),
        ("\u{2212}", "-"),
    ] {
        text = text.replace(from, to);
    }
    let state = if text.is_empty() {
        "0"
    } else if let Some(rest) = text.strip_prefix(r"\ket") {
        rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')).unwrap_or(rest)
    } else if let Some(rest) = text.strip_prefix('|') {
        rest.strip_suffix('>')
            .or_else(|| rest.strip_suffix(r"\rangle"))
            .or_else(|| rest.strip_suffix('\u{27E9}'))?
    } else {
        &text
    };
    Some(match state {
        "0" => &[],
        "1" => &["x"],
        "+" => &["h"],
        "-" => &["x", "h"],
        _ => return None,
    })
}

/// Register slots: `q[k]` for quantum wires and `c[j]` for wires holding a bit.
pub(crate) struct Registers {
    pub(crate) qubits: Vec<Option<usize>>,
    pub(crate) bits: Vec<Option<usize>>,
}

impl Registers {
    pub(crate) fn new(document: &CircuitDocument) -> Self {
        let rows = document.rows();
        let mut needs_bit = vec![false; rows];
        for wire in 0..rows {
            needs_bit[wire] = document.is_classical_wire(wire);
        }
        for gate in document.gates() {
            if *gate.operation() != GateType::Measurement {
                continue;
            }
            let wire = gate.operands()[0];
            match gate.result_wire() {
                Some(dest) => needs_bit[dest] = true,
                None => needs_bit[wire] = true,
            }
        }
        let number = |keep: &dyn Fn(usize) -> bool| {
            let mut next = 0;
            (0..rows)
                .map(|wire| {
                    keep(wire).then(|| {
                        next += 1;
                        next - 1
                    })
                })
                .collect::<Vec<_>>()
        };
        Self {
            qubits: number(&|wire| !document.is_classical_wire(wire)),
            bits: number(&|wire| needs_bit[wire]),
        }
    }

    fn qubit(&self, gate: &Gate, wire: usize) -> Result<String, QasmError> {
        match self.qubits[wire] {
            Some(index) => Ok(format!("q[{index}]")),
            None => Err(refuse(gate, gate.operation().display_name().into(), wire, "acts on a classical wire")),
        }
    }

    fn bit(&self, wire: usize) -> String {
        format!("c[{}]", self.bits[wire].expect("every result wire has a bit"))
    }
}

/// Export the circuit as an OpenQASM 3 program that ends with a newline.
pub fn export_openqasm(document: &CircuitDocument) -> Result<String, QasmError> {
    let registers = Registers::new(document);
    let mut gates: Vec<&Gate> = document.gates().collect();
    gates.sort_by_key(|gate| (gate.column(), top_wire(gate)));

    // The measurement that last wrote each wire's bit, to catch overwritten conditions.
    let mut writers: Vec<Option<GateId>> = vec![None; document.rows()];
    let mut body = Vec::new();
    // Barriers go after the gates left of their boundary. Slices are annotations only.
    let mut barriers = document.barrier_steps().into_iter().peekable();
    let barrier = |wires: Vec<usize>| {
        let qubits: Vec<String> = wires.iter().filter_map(|&wire| registers.qubits[wire]).map(|qubit| format!("q[{qubit}]")).collect();
        (!qubits.is_empty()).then(|| format!("barrier {};", qubits.join(", ")))
    };
    for gate in gates {
        while let Some((_, wires)) = barriers.next_if(|(boundary, _)| *boundary <= gate.column()) {
            body.extend(barrier(wires));
        }
        let condition = match document.condition_wire(gate) {
            Some(wire) if writers[wire].is_some() && writers[wire] == gate.condition_source() => Some(registers.bit(wire)),
            Some(_) => {
                return Err(refuse(
                    gate,
                    gate.operation().display_name().into(),
                    top_wire(gate),
                    "depends on a measurement result that a later measurement overwrote",
                ));
            }
            None => None,
        };
        let statements = statements(document, &registers, &mut writers, gate)?;
        match condition {
            Some(bit) => {
                // `!c[j]` mirrors the filled form `c[j]`: a bit converts to bool.
                let not = if gate.condition_open() { "!" } else { "" };
                body.push(format!("if ({not}{bit}) {{"));
                body.extend(statements.into_iter().map(|line| format!("    {line}")));
                body.push("}".into());
            }
            None => body.extend(statements),
        }
    }

    body.extend(barriers.filter_map(|(_, wires)| barrier(wires)));

    let mut out = String::from("OPENQASM 3.0;\n");
    let exceptions = registers.qubits.iter().enumerate().any(|(wire, qubit)| qubit.is_some_and(|index| index != wire))
        || registers.bits.iter().any(Option::is_some);
    out.push_str("// Exported by QCDesigner. q[k] is the k-th quantum wire from the top (counting from 0)");
    out.push_str(if exceptions { ", with the exceptions listed below.\n" } else { ".\n" });
    for (wire, qubit) in registers.qubits.iter().enumerate() {
        if let Some(index) = qubit.filter(|&index| index != wire) {
            out.push_str(&format!("// q[{index}] is circuit wire {} (counted from 1).\n", wire + 1));
        }
    }
    for (wire, bit) in registers.bits.iter().enumerate() {
        if let Some(index) = bit {
            out.push_str(&format!("// c[{index}] is circuit wire {} (counted from 1).\n", wire + 1));
        }
    }
    out.push_str("include \"stdgates.inc\";\n\n");
    let qubits = registers.qubits.iter().flatten().count();
    let bits = registers.bits.iter().flatten().count();
    if qubits > 0 {
        out.push_str(&format!("qubit[{qubits}] q;\n"));
    }
    if bits > 0 {
        out.push_str(&format!("bit[{bits}] c;\n"));
    }
    if !body.is_empty() {
        out.push('\n');
        for line in body {
            out.push_str(&line);
            out.push('\n');
        }
    }
    Ok(out)
}

/// The statements for one gate, recording the bits a measurement writes.
fn statements(
    document: &CircuitDocument,
    registers: &Registers,
    writers: &mut [Option<GateId>],
    gate: &Gate,
) -> Result<Vec<String>, QasmError> {
    let operation = gate.operation();
    let column = gate.column();
    for wire in gate.wires() {
        let reset = *operation == GateType::Reset;
        match document.wire_state(wire, column) {
            WireState::Quantum => {}
            WireState::Inactive if reset => {}
            WireState::Classical => {
                let reason = if reset { "resets a classical wire" } else { "acts on a classical wire" };
                return Err(refuse(gate, operation.display_name().into(), wire, reason));
            }
            WireState::Inactive => {
                return Err(refuse(
                    gate,
                    operation.display_name().into(),
                    wire,
                    "acts on a wire that has ended; restart it with a Reset first",
                ));
            }
        }
    }
    let q = |wire: usize| registers.qubit(gate, wire);
    let operands = gate.operands();
    // RXX, RYY and RZZ have no name here, controlled or not.
    if !gate.added_controls().is_empty() && !operation.is_interaction_rotation() {
        return controlled_statements(registers, gate);
    }
    Ok(match operation {
        GateType::SingleQubit => {
            let label = gate.label.trim();
            let Some(name) = single_qubit_name(label) else {
                let reason = if label.is_empty() {
                    "has no label to identify it; only H, X, Y, Z, S and T are exported".to_string()
                } else {
                    format!("is the custom gate \"{label}\" with no matrix or definition; only H, X, Y, Z, S and T are exported")
                };
                return Err(refuse(gate, "Single-qubit gate".into(), operands[0], &reason));
            };
            vec![format!("{name} {};", q(operands[0])?)]
        }
        GateType::TwoQubit => {
            return Err(refuse(gate, "Two-qubit gate".into(), top_wire(gate), "is a labelled custom block with no matrix or definition"));
        }
        GateType::MultiQubit => {
            return Err(refuse(gate, "Multi-qubit gate".into(), top_wire(gate), "is a labelled custom block with no matrix or definition"));
        }
        GateType::ControlledPhase | GateType::RXX | GateType::RYY | GateType::RZZ => {
            return Err(refuse(
                gate,
                operation.display_name().into(),
                top_wire(gate),
                "needs an arbitrary angle, which the circuit stores only as label text",
            ));
        }
        GateType::CNOT => {
            let (controls, targets) = gate.cnot_wires();
            let controls = controls.iter().map(|&wire| q(wire)).collect::<Result<Vec<_>, _>>()?;
            let open: Vec<bool> = gate.control_wires().iter().map(|&wire| gate.is_open(wire)).collect();
            targets
                .iter()
                .map(|&target| Ok(controlled_x(&controls, &open, &q(target)?)))
                .collect::<Result<Vec<_>, QasmError>>()?
        }
        GateType::Toffoli => {
            let controls = vec![q(operands[0])?, q(operands[1])?];
            let open = [gate.is_open(operands[0]), gate.is_open(operands[1])];
            vec![controlled_x(&controls, &open, &q(operands[2])?)]
        }
        GateType::Swap => vec![format!("swap {}, {};", q(operands[0])?, q(operands[1])?)],
        GateType::CZ => {
            let (a, b) = (q(operands[0])?, q(operands[1])?);
            match (gate.is_open(operands[0]), gate.is_open(operands[1])) {
                (false, false) => vec![format!("cz {a}, {b};")],
                // The open end is the control of `z` on the filled one.
                (true, false) => vec![format!("negctrl @ z {a}, {b};")],
                (false, true) => vec![format!("negctrl @ z {b}, {a};")],
                // The phase falls on 00, so the target is flipped around it.
                (true, true) => vec![format!("x {b};"), format!("negctrl @ z {a}, {b};"), format!("x {b};")],
            }
        }
        GateType::Reset => {
            let label = gate.label.trim();
            let Some(prepare) = reset_state(label) else {
                return Err(refuse(
                    gate,
                    "Reset".into(),
                    operands[0],
                    &format!("restarts the wire in the state \"{label}\", which is not |0>, |1>, |+> or |->; only those are exported"),
                ));
            };
            let target = q(operands[0])?;
            let mut lines = vec![format!("reset {target};")];
            lines.extend(prepare.iter().map(|name| format!("{name} {target};")));
            lines
        }
        GateType::Measurement => {
            let wire = operands[0];
            let source = q(wire)?;
            let mut lines = Vec::new();
            match gate.result_wire() {
                Some(dest) => {
                    if document.wire_state(dest, column) != WireState::Classical {
                        return Err(refuse(
                            gate,
                            "Measurement".into(),
                            dest,
                            "sends its result to a wire that is not classical there",
                        ));
                    }
                    lines.push(format!("{} = measure {source};", registers.bit(dest)));
                    writers[dest] = Some(gate.id());
                }
                None => {
                    lines.push(format!("{} = measure {source};", registers.bit(wire)));
                    writers[wire] = Some(gate.id());
                }
            }
            lines
        }
    })
}

/// A gate with added controls: a standard name where one says exactly this and
/// every control is filled, otherwise `ctrl`/`negctrl` modifiers.
fn controlled_statements(registers: &Registers, gate: &Gate) -> Result<Vec<String>, QasmError> {
    let Controlled { base, angle, mut controls, mut targets, mut flipped } = controlled_gate(gate)?;
    let mut name = match angle {
        Some(value) => format!("{base}({})", float(value)),
        None => base.to_string(),
    };
    let operands = gate.operands();
    // A controlled phase keeps its own control with it as `cp`, and a CZ its two
    // ends as `cz`, when they are filled.
    let kept = match gate.operation() {
        GateType::ControlledPhase if !gate.is_open(operands[0]) => {
            name = name.replacen('p', "cp", 1);
            1
        }
        GateType::CZ if operands.iter().all(|&wire| !gate.is_open(wire)) => {
            name = "cz".into();
            flipped = None;
            targets = vec![operands[1]];
            controls = gate.added_controls().iter().map(|&wire| (wire, gate.is_open(wire))).collect();
            controls.push((operands[0], false));
            1
        }
        _ => 0,
    };
    let q = |wire: usize| registers.qubit(gate, wire);
    let arguments = controls.iter().map(|&(wire, _)| wire).chain(targets.iter().copied())
        .map(q)
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    let open: Vec<bool> = controls[..controls.len() - kept].iter().map(|&(_, open)| open).collect();
    let standard = match (base, controls.len()) {
        _ if open.contains(&true) || kept > 0 => None,
        ("x", 1) => Some("cx"),
        ("x", 2) => Some("ccx"),
        ("y", 1) => Some("cy"),
        ("z", 1) => Some("cz"),
        ("h", 1) => Some("ch"),
        ("swap", 1) => Some("cswap"),
        ("rx", 1) => Some("crx"),
        ("ry", 1) => Some("cry"),
        ("rz", 1) => Some("crz"),
        _ => None,
    };
    let statement = match standard {
        Some(standard) => {
            let name = name.replacen(base, standard, 1);
            format!("{name} {arguments};")
        }
        None => format!("{}{name} {arguments};", modifiers(&open)),
    };
    let flip = flipped.map(q).transpose()?.map(|wire| format!("x {wire};"));
    Ok(flip.clone().into_iter().chain([statement]).chain(flip).collect())
}

/// A `ctrl` or `negctrl` modifier for each run of like controls, in order.
fn modifiers(open: &[bool]) -> String {
    open.chunk_by(|a, b| a == b)
        .map(|run| {
            let name = if run[0] { "negctrl" } else { "ctrl" };
            if run.len() == 1 { format!("{name} @ ") } else { format!("{name}({}) @ ", run.len()) }
        })
        .collect()
}

/// `cx`, `ccx` or a `ctrl` modifier around `x`, depending on the control count.
/// With open controls, a `ctrl` or `negctrl` modifier for each run of like
/// controls, in operand order.
fn controlled_x(controls: &[String], open: &[bool], target: &str) -> String {
    let list = controls.join(", ");
    if open.contains(&true) {
        return format!("{}x {list}, {target};", modifiers(open));
    }
    match controls.len() {
        1 => format!("cx {list}, {target};"),
        2 => format!("ccx {list}, {target};"),
        count => format!("ctrl({count}) @ x {list}, {target};"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::WireLabel;

    fn doc(rows: usize, columns: usize) -> CircuitDocument {
        CircuitDocument::new(rows, columns).unwrap()
    }

    /// The program lines after the declarations.
    fn body(document: &CircuitDocument) -> Vec<String> {
        let text = export_openqasm(document).unwrap();
        let (_, rest) = text.split_once("\n\n").unwrap().1.split_once("\n\n").unwrap_or(("", ""));
        rest.lines().map(str::to_string).collect()
    }

    fn error(document: &CircuitDocument) -> QasmError {
        export_openqasm(document).unwrap_err()
    }

    #[test]
    fn single_qubit_gates_use_the_standard_library() {
        let mut d = doc(1, 6);
        for (column, label) in ["H", "X", "Y", "Z", "S", "T"].into_iter().enumerate() {
            d.place(GateType::SingleQubit, column, vec![0], label).unwrap();
        }
        assert_eq!(body(&d), ["h q[0];", "x q[0];", "y q[0];", "z q[0];", "s q[0];", "t q[0];"]);
    }

    #[test]
    fn output_is_deterministic_and_ends_with_a_newline() {
        let mut d = doc(2, 2);
        d.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
        d.place(GateType::SingleQubit, 0, vec![0], "X").unwrap();
        let text = export_openqasm(&d).unwrap();
        assert_eq!(text, export_openqasm(&d).unwrap());
        assert!(text.ends_with('\n') && !text.ends_with("\n\n"));
        assert!(text.starts_with("OPENQASM 3.0;\n"));
        assert!(text.contains("include \"stdgates.inc\";"));
        assert!(text.contains("q[k] is the k-th quantum wire from the top"));
        assert_eq!(body(&d), ["x q[0];", "h q[1];"]);
    }

    #[test]
    fn cnot_with_control_on_either_side() {
        let mut d = doc(3, 3);
        d.place(GateType::CNOT, 0, vec![0, 2], "").unwrap();
        d.place(GateType::CNOT, 1, vec![2, 0], "").unwrap();
        assert_eq!(body(&d), ["cx q[0], q[2];", "cx q[2], q[0];"]);
    }

    #[test]
    fn multi_control_and_multi_target_cnot() {
        let mut d = doc(5, 4);
        d.place_cnot(0, vec![0, 1, 2], 2, "").unwrap();
        d.place_cnot(1, vec![0, 1, 2, 3], 3, "").unwrap();
        d.place_cnot(2, vec![0, 1, 2], 1, "").unwrap();
        d.place_cnot(3, vec![4, 0, 1], 1, "").unwrap();
        assert_eq!(
            body(&d),
            [
                "ccx q[0], q[1], q[2];",
                "ctrl(3) @ x q[0], q[1], q[2], q[3];",
                "cx q[0], q[1];",
                "cx q[0], q[2];",
                "cx q[4], q[0];",
                "cx q[4], q[1];",
            ]
        );
    }

    #[test]
    fn toffoli_takes_two_controls_then_the_target() {
        let mut d = doc(3, 1);
        d.place(GateType::Toffoli, 0, vec![2, 0, 1], "").unwrap();
        assert_eq!(body(&d), ["ccx q[2], q[0], q[1];"]);
    }

    #[test]
    fn swap_and_cz_in_either_order() {
        let mut d = doc(3, 4);
        d.place(GateType::Swap, 0, vec![0, 2], "").unwrap();
        let crossing = d.place(GateType::Swap, 1, vec![2, 1], "").unwrap();
        d.set_swap_style(crossing, crate::utils::SwapStyle::Crossing);
        d.place(GateType::CZ, 2, vec![2, 0], "").unwrap();
        assert_eq!(body(&d), ["swap q[0], q[2];", "swap q[2], q[1];", "cz q[2], q[0];"]);
    }

    #[test]
    fn measurement_that_stays_quantum_keeps_a_bit() {
        let mut d = doc(2, 2);
        d.place(GateType::Measurement, 0, vec![1], "").unwrap();
        let text = export_openqasm(&d).unwrap();
        assert!(text.contains("qubit[2] q;\nbit[1] c;"));
        assert!(text.contains("// c[0] is circuit wire 2 (counted from 1)."));
        assert_eq!(body(&d), ["c[0] = measure q[1];"]);
    }

    #[test]
    fn measurement_that_ends_the_wire_still_gets_a_bit() {
        let mut d = doc(2, 3);
        let end = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_meter_output(end, MeterOutput::End);
        assert_eq!(body(&d), ["c[0] = measure q[0];"]);
        assert!(export_openqasm(&d).unwrap().contains("bit[1] c;"));
    }

    #[test]
    fn classical_output_meter_makes_the_wire_a_bit() {
        let mut d = doc(2, 3);
        let meter = d.place(GateType::Measurement, 0, vec![1], "").unwrap();
        d.set_meter_output(meter, MeterOutput::Classical);
        assert_eq!(body(&d), ["c[0] = measure q[1];"]);
    }

    #[test]
    fn routed_result_writes_the_destination_bit() {
        let mut d = doc(3, 3);
        d.set_wire_classical(2, true);
        let meter = d.place(GateType::Measurement, 0, vec![1], "").unwrap();
        d.set_result_wire(meter, Some(2)).unwrap();
        let text = export_openqasm(&d).unwrap();
        assert!(text.contains("qubit[2] q;\nbit[1] c;"));
        assert!(text.contains("// c[0] is circuit wire 3") && !text.contains("// q["));
        assert_eq!(body(&d), ["c[0] = measure q[1];"]);
    }

    #[test]
    fn routed_classical_meter_writes_only_the_destination() {
        let mut d = doc(3, 3);
        d.set_wire_classical(2, true);
        let meter = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_meter_output(meter, MeterOutput::Classical);
        d.set_result_wire(meter, Some(2)).unwrap();
        assert_eq!(body(&d), ["c[0] = measure q[0];"]);
        assert!(export_openqasm(&d).unwrap().contains("bit[1] c;"));
    }

    #[test]
    fn reset_restarts_a_wire_that_ended() {
        let mut d = doc(1, 4);
        let end = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_meter_output(end, MeterOutput::End);
        d.place(GateType::Reset, 1, vec![0], "0").unwrap();
        d.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        assert_eq!(body(&d), ["c[0] = measure q[0];", "reset q[0];", "h q[0];"]);
    }

    fn reset_body(label: &str) -> Vec<String> {
        let mut d = doc(1, 2);
        d.place(GateType::Reset, 0, vec![0], label).unwrap();
        body(&d)
    }

    #[test]
    fn reset_label_selects_the_prepared_state() {
        let zero = [r"|0\rangle", "|0⟩", "|0〉", r"\ket{0}", r"\ket0", "|0>", "0", "", "  0 ", r"\ket{ 0 }", r"\left|0\right\rangle", r"\vert 0\rangle", r"\lvert0\rangle"];
        let one = ["1", r"|1\rangle", "|1⟩", r"\ket{1}", r"\ket1", "|1>", r"| 1 \rangle", r"\rvert1\rangle"];
        let plus = ["+", r"|+\rangle", "|+⟩", r"\ket{+}", r"\ket+", "|+>", "| + >", "|+〉"];
        let minus = ["-", "−", r"|-\rangle", "|−⟩", "|-〉", r"\ket{-}", r"\ket-", r"\ket{−}", "|->", r"\left| - \right\rangle"];
        for label in zero {
            assert_eq!(reset_body(label), ["reset q[0];"], "{label:?}");
        }
        for label in one {
            assert_eq!(reset_body(label), ["reset q[0];", "x q[0];"], "{label:?}");
        }
        for label in plus {
            assert_eq!(reset_body(label), ["reset q[0];", "h q[0];"], "{label:?}");
        }
        for label in minus {
            assert_eq!(reset_body(label), ["reset q[0];", "x q[0];", "h q[0];"], "{label:?}");
        }
    }

    #[test]
    fn reset_with_an_unknown_label_is_refused() {
        let mut d = doc(2, 2);
        d.place(GateType::Reset, 1, vec![1], r"|\psi\rangle").unwrap();
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Reset", 2, 2));
        assert!(e.reason.contains(r"|\psi\rangle"), "{}", e.reason);
    }

    #[test]
    fn reset_labels_are_case_sensitive_and_must_be_well_formed() {
        for label in [r"\KET0", r"\ket{0", "|0", r"|0\rangl", "|00>", r"\ket{}", "||", r"\psi", "O"] {
            let mut d = doc(1, 2);
            d.place(GateType::Reset, 0, vec![0], label).unwrap();
            assert!(export_openqasm(&d).is_err(), "{label:?}");
        }
    }

    #[test]
    fn the_editors_default_reset_label_is_a_plain_reset() {
        assert_eq!(reset_body(crate::utils::gate_preset::RESET_PRESET.label), ["reset q[0];"]);
    }

    #[test]
    fn conditioned_gate_is_wrapped_in_if() {
        let mut d = doc(3, 4);
        d.set_wire_classical(2, true);
        let meter = d.place(GateType::Measurement, 0, vec![1], "").unwrap();
        d.set_result_wire(meter, Some(2)).unwrap();
        let x = d.place(GateType::SingleQubit, 1, vec![0], "X").unwrap();
        d.set_condition_source(x, Some(meter)).unwrap();
        let z = d.place(GateType::SingleQubit, 2, vec![0], "Z").unwrap();
        d.set_condition_source(z, Some(meter)).unwrap();
        assert_eq!(
            body(&d),
            ["c[0] = measure q[1];", "if (c[0]) {", "    x q[0];", "}", "if (c[0]) {", "    z q[0];", "}"]
        );
    }

    #[test]
    fn overwritten_condition_is_refused() {
        let mut d = doc(3, 5);
        d.set_wire_classical(2, true);
        let first = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_meter_output(first, MeterOutput::Quantum);
        d.set_result_wire(first, Some(2)).unwrap();
        let second = d.place(GateType::Measurement, 1, vec![1], "").unwrap();
        d.set_result_wire(second, Some(2)).unwrap();
        let x = d.place(GateType::SingleQubit, 2, vec![0], "X").unwrap();
        d.set_condition_source(x, Some(first)).unwrap();
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Single-qubit gate", 3, 1));
        assert!(e.reason.contains("overwrote"));
    }

    #[test]
    fn classical_wire_label_gets_a_bit_even_when_unused() {
        let mut d = doc(2, 1);
        d.set_wire_label(1, WireLabel { text: String::new(), render_latex: false, classical: true });
        let text = export_openqasm(&d).unwrap();
        assert!(text.ends_with("qubit[1] q;\nbit[1] c;\n"));
    }

    #[test]
    fn empty_circuit_has_only_declarations() {
        let text = export_openqasm(&doc(2, 2)).unwrap();
        assert!(text.ends_with("qubit[2] q;\n"));
    }

    #[test]
    fn unknown_single_qubit_label_is_refused() {
        let mut d = doc(3, 3);
        d.place(GateType::SingleQubit, 2, vec![1], "U").unwrap();
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Single-qubit gate", 3, 2));
        assert!(e.reason.contains("\"U\""));
        assert_eq!(
            e.to_string(),
            "Single-qubit gate at column 3, wire 2 is the custom gate \"U\" with no matrix or definition; only H, X, Y, Z, S and T are exported"
        );
    }

    #[test]
    fn unlabelled_single_qubit_gate_is_refused() {
        let mut d = doc(1, 1);
        d.place(GateType::SingleQubit, 0, vec![0], "  ").unwrap();
        assert!(error(&d).reason.contains("no label"));
    }

    #[test]
    fn custom_blocks_are_refused_at_their_top_wire() {
        let mut d = doc(4, 2);
        d.place(GateType::TwoQubit, 1, vec![3, 2], "U").unwrap();
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Two-qubit gate", 2, 3));
        let mut d = doc(4, 2);
        d.place(GateType::MultiQubit, 0, vec![1, 3], "V").unwrap();
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Multi-qubit gate", 1, 2));
    }

    #[test]
    fn arbitrary_angle_gates_are_refused() {
        for (operation, name) in [
            (GateType::ControlledPhase, "Controlled phase"),
            (GateType::RXX, "RXX"),
            (GateType::RYY, "RYY"),
            (GateType::RZZ, "RZZ"),
        ] {
            let mut d = doc(3, 3);
            d.place(operation, 1, vec![2, 1], "theta").unwrap();
            let e = error(&d);
            assert_eq!((e.feature.as_str(), e.column, e.wire), (name, 2, 2));
            assert!(e.reason.contains("arbitrary angle"));
        }
    }

    #[test]
    fn gate_after_a_classical_meter_is_refused() {
        let mut d = doc(2, 3);
        let meter = d.place(GateType::Measurement, 0, vec![1], "").unwrap();
        d.set_meter_output(meter, MeterOutput::Classical);
        d.place(GateType::SingleQubit, 2, vec![1], "H").unwrap_err();
        let mut lenient = d.clone();
        lenient.set_lenient(true);
        lenient.place(GateType::SingleQubit, 2, vec![1], "H").unwrap();
        let e = error(&lenient);
        assert_eq!((e.column, e.wire), (3, 2));
        assert!(e.reason.contains("classical wire"));
    }

    #[test]
    fn gate_on_an_ended_wire_is_refused() {
        let mut d = doc(1, 3);
        let end = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_meter_output(end, MeterOutput::End);
        d.set_lenient(true);
        d.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        let e = error(&d);
        assert_eq!((e.column, e.wire), (2, 1));
        assert!(e.reason.contains("ended"));
    }

    #[test]
    fn reset_on_a_classical_wire_is_refused() {
        let mut d = doc(1, 3);
        d.set_wire_classical(0, true);
        d.set_lenient(true);
        d.place(GateType::Reset, 1, vec![0], "").unwrap();
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Reset", 2, 1));
    }

    #[test]
    fn result_to_a_quantum_wire_is_refused_at_the_destination() {
        let mut d = doc(3, 2);
        d.set_wire_classical(2, true);
        let meter = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_result_wire(meter, Some(2)).unwrap();
        d.set_wire_classical(2, false);
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Measurement", 1, 3));
    }

    fn golden_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/qasm")
    }

    fn check_golden(name: &str, text: &str) {
        let path = golden_dir().join(format!("{name}.qasm"));
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::create_dir_all(golden_dir()).unwrap();
            std::fs::write(&path, text).unwrap();
        }
        let golden = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("missing {}", path.display()));
        assert!(golden == text, "OpenQASM for the {name} reference circuit changed");
    }

    /// Every gate kind the exporter translates, once.
    fn supported_gates() -> CircuitDocument {
        let mut d = doc(5, 9);
        for (wire, label) in ["H", "X", "Y", "Z", "S"].into_iter().enumerate() {
            d.place(GateType::SingleQubit, 0, vec![wire], label).unwrap();
        }
        d.place(GateType::SingleQubit, 1, vec![0], "T").unwrap();
        d.place(GateType::CNOT, 2, vec![0, 1], "").unwrap();
        d.place_cnot(3, vec![0, 1, 2], 2, "").unwrap();
        d.place_cnot(4, vec![4, 3, 2, 0], 3, "").unwrap();
        d.place(GateType::Swap, 5, vec![0, 2], "").unwrap();
        d.place(GateType::CZ, 6, vec![3, 1], "").unwrap();
        d.place(GateType::Measurement, 7, vec![0], "").unwrap();
        let end = d.place(GateType::Measurement, 7, vec![2], "").unwrap();
        d.set_meter_output(end, MeterOutput::End);
        d.place(GateType::Reset, 8, vec![2], "0").unwrap();
        d
    }

    /// Feedback from a routed measurement, with a gate above and below it.
    fn feedback() -> CircuitDocument {
        let mut d = doc(4, 5);
        d.set_wire_classical(3, true);
        let source = d.place(GateType::Measurement, 0, vec![1], "").unwrap();
        d.set_result_wire(source, Some(3)).unwrap();
        let above = d.place(GateType::SingleQubit, 2, vec![0], "X").unwrap();
        d.set_condition_source(above, Some(source)).unwrap();
        let below = d.place(GateType::SingleQubit, 3, vec![2], "Z").unwrap();
        d.set_condition_source(below, Some(source)).unwrap();
        d
    }

    #[test]
    fn reference_circuits_match_the_golden_files() {
        for (name, document) in crate::test_circuits::circuits() {
            match export_openqasm(&document) {
                Ok(text) => check_golden(name, &text),
                Err(error) => {
                    let expected = match name {
                        "feedback" => "Single-qubit gate at column 4, wire 3 is the custom gate \"Wide gate\" with no matrix or definition; only H, X, Y, Z, S and T are exported",
                        "every_gate" => "Two-qubit gate at column 1, wire 3 is a labelled custom block with no matrix or definition",
                        "special_text" => "Single-qubit gate at column 1, wire 1 is the custom gate \"a_b & 50% #1\" with no matrix or definition; only H, X, Y, Z, S and T are exported",
                        other => panic!("{other} should export: {error}"),
                    };
                    assert_eq!(error.to_string(), expected, "{name}");
                }
            }
        }
        check_golden("supported_gates", &export_openqasm(&supported_gates()).unwrap());
        check_golden("feedback_supported", &export_openqasm(&feedback()).unwrap());
    }

    #[test]
    fn open_controls_and_conditions_use_negctrl_and_not() {
        let mut d = doc(4, 7);
        let one = d.place(GateType::CNOT, 0, vec![0, 1], "").unwrap();
        d.set_control_open(one, 0, true);
        let mixed = d.place_cnot(1, vec![0, 1, 2, 3], 3, "").unwrap();
        d.set_control_open(mixed, 0, true);
        let targets = d.place_cnot(2, vec![2, 0, 1], 1, "").unwrap();
        d.set_control_open(targets, 2, true);
        for (column, open) in [(3, &[0][..]), (4, &[1]), (5, &[0, 1])] {
            let cz = d.place(GateType::CZ, column, vec![0, 1], "").unwrap();
            for &wire in open {
                d.set_control_open(cz, wire, true);
            }
        }
        assert_eq!(
            body(&d),
            [
                "negctrl @ x q[0], q[1];",
                "negctrl @ ctrl(2) @ x q[0], q[1], q[2], q[3];",
                "negctrl @ x q[2], q[0];",
                "negctrl @ x q[2], q[1];",
                "negctrl @ z q[0], q[1];",
                "negctrl @ z q[1], q[0];",
                "x q[1];",
                "negctrl @ z q[0], q[1];",
                "x q[1];",
            ]
        );

        // Two gates on one measurement with opposite conditions, one of them
        // beside a gate with an open control.
        let mut d = doc(4, 4);
        let meter = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_wire_classical(3, true);
        d.set_result_wire(meter, Some(3)).unwrap();
        let cnot = d.place(GateType::CNOT, 1, vec![1, 2], "").unwrap();
        d.set_control_open(cnot, 1, true);
        for (column, label, open) in [(2, "X", true), (3, "Z", false)] {
            let gate = d.place(GateType::SingleQubit, column, vec![1], label).unwrap();
            d.set_condition_source(gate, Some(meter)).unwrap();
            d.set_condition_open(gate, open);
        }
        let text = export_openqasm(&d).unwrap();
        assert!(text.ends_with("negctrl @ x q[1], q[2];\nif (!c[0]) {\n    x q[1];\n}\nif (c[0]) {\n    z q[1];\n}\n"), "{text}");
    }
}
