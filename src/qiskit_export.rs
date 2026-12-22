//! Serialize a circuit as a Qiskit (Python) script.
//!
//! The script builds a `QuantumCircuit` named `qc`. It shares the register
//! rules of the OpenQASM 3 exporter ([`crate::qasm_export`]): the top quantum
//! wire is qubit 0, and classical bits are numbered from the top wire among
//! the wires that are classical or receive a measurement result. The header
//! comments list which circuit wire each qubit or bit belongs to when the
//! numbering differs from the wire order. Gates are listed column by column,
//! and within a column from the top wire down.
//!
//! # Mappings
//!
//! | Circuit | Qiskit |
//! | --- | --- |
//! | Single-qubit gate labelled `H`, `X`, `Y`, `Z`, `S`, `T` | `qc.h(i)`, `x`, `y`, `z`, `s`, `t` |
//! | Label `S†`, `T†` (also `S^\dagger`, `S^{\dagger}`, `Sdg`, `Tdg`) | `qc.sdg(i)`, `qc.tdg(i)` |
//! | Label `Rx(θ)`, `Ry(θ)`, `Rz(θ)` (also `R_x(θ)`, `R_{x}(θ)`) | `qc.rx(angle, i)` and so on |
//! | CNOT, one control | `qc.cx(c, t)` |
//! | CNOT, two controls, and the legacy Toffoli | `qc.ccx(a, b, t)` |
//! | CNOT, three or more controls | `qc.mcx([...], t)` |
//! | CNOT with several targets | one statement per target |
//! | SWAP, CZ | `qc.swap(a, b)`, `qc.cz(a, b)` |
//! | Controlled phase | `qc.cp(angle, control, target)` |
//! | Open controls | the same calls with `ctrl_state`, little-endian in the control list |
//! | CZ with one open end | `qc.cz(open, filled, ctrl_state=0)` |
//! | CZ with both ends open | `qc.x(b)`, `qc.cz(a, b, ctrl_state=0)`, `qc.x(b)` |
//! | RXX, RYY, RZZ | `qc.rxx(angle, a, b)`, `ryy`, `rzz` |
//! | Added controls, where Qiskit has a method | `ch`, `cy`, `cz`, `ccz`, `cs`, `csdg`, `crx`, `cry`, `crz`, `cswap`, `mcp`, `cx`, `ccx`, `mcx` |
//! | Any other gate with added controls | `qc.append(HGate().control(n, ctrl_state=..), [controls, targets])` |
//! | Reset | `qc.reset(i)`, then `x`/`h` for a |1>, |+> or |-> label |
//! | Measurement | `qc.measure(i, j)` |
//! | A gate conditioned on a routed measurement | `with qc.if_test((qc.clbits[j], 1)):` around its statements, or `, 0)` for an open condition |
//!
//! # Angles
//!
//! Rotation angles are the gate's label text, evaluated here to a number of
//! radians. A label may use numbers, `pi` (also `\pi` and `π`), `+ - * /`,
//! parentheses, `^`, `\frac{a}{b}`, `\sqrt{a}` and implicit products such as
//! `2\pi`. The script holds the resulting number, written in full precision.
//!
//! # Refusals
//!
//! Each refusal is a [`QiskitError`] naming the feature, its 1-based column and
//! wire, exactly like the OpenQASM exporter: custom single-qubit gates, labelled
//! two- and multi-qubit blocks, angle gates whose label is not a number, gates on
//! classical or ended wires, a Reset with an unknown state label, and a gate
//! conditioned on a bit that a later measurement overwrote.

use crate::{
    models::{CircuitDocument, Gate},
    qasm_export::{QasmError, Registers, refuse, reset_state, top_wire},
    utils::{GateId, GateType, WireState},
};

/// A gate or feature with no Qiskit translation. Same shape as the OpenQASM error.
pub type QiskitError = QasmError;

/// How a single-qubit gate label maps to Qiskit.
pub(crate) enum SingleQubit {
    Fixed(&'static str),
    Rotation(&'static str, f64),
}

/// A rotation label: `R`, an optional `_`, the axis (optionally braced) and a
/// parenthesised angle, for example `Rx(\pi/2)` or `R_{z}(0.3)`.
fn rotation_label(label: &str) -> Option<Result<(&'static str, f64), String>> {
    let text: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    let rest = text.strip_prefix('R')?;
    let rest = rest.strip_prefix('_').unwrap_or(rest);
    let (axis, rest) = match rest.strip_prefix('{') {
        Some(braced) => {
            let (axis, rest) = braced.split_once('}')?;
            (axis, rest)
        }
        None => rest.split_at_checked(1)?,
    };
    let name = match axis {
        "x" | "X" => "rx",
        "y" | "Y" => "ry",
        "z" | "Z" => "rz",
        _ => return None,
    };
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
    Some(parse_angle(inner).map(|angle| (name, angle)))
}

pub(crate) fn single_qubit(label: &str) -> Option<Result<SingleQubit, String>> {
    let text: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    let fixed = match text.as_str() {
        "H" => "h",
        "X" => "x",
        "Y" => "y",
        "Z" => "z",
        "S" => "s",
        "T" => "t",
        "S†" | "S^†" | "S^{†}" | r"S^\dagger" | r"S^{\dagger}" | "Sdg" => "sdg",
        "T†" | "T^†" | "T^{†}" | r"T^\dagger" | r"T^{\dagger}" | "Tdg" => "tdg",
        _ => {
            return rotation_label(label)
                .map(|parsed| parsed.map(|(name, angle)| SingleQubit::Rotation(name, angle)));
        }
    };
    Some(Ok(SingleQubit::Fixed(fixed)))
}

/// Evaluate an angle label to radians.
pub(crate) fn parse_angle(label: &str) -> Result<f64, String> {
    let mut text = String::new();
    let mut rest = label.trim();
    if rest.is_empty() {
        return Err("has no angle label".into());
    }
    // Normalise LaTeX and Unicode spellings to a small ASCII-ish alphabet.
    let replacements = [
        (r"\left", ""),
        (r"\right", ""),
        (r"\cdot", "*"),
        (r"\times", "*"),
        (r"\pi", "π"),
        ("pi", "π"),
        ("\u{2212}", "-"),
        ("·", "*"),
        ("×", "*"),
        ("÷", "/"),
    ];
    let mut owned = rest.to_string();
    for (from, to) in replacements {
        owned = owned.replace(from, to);
    }
    rest = &owned;
    let numeric = |c: char| c.is_ascii_digit() || c == '.';
    let chars: Vec<char> = rest.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_whitespace() && i > 0 && numeric(chars[i - 1]) {
            if let Some(&next) = chars[i..].iter().find(|c| !c.is_whitespace()) {
                if numeric(next) {
                    return Err(format!("has the angle \"{}\", which has a space inside a number", label.trim()));
                }
            }
        }
    }
    text.extend(rest.chars().filter(|c| !c.is_whitespace()));
    let mut parser = Parser { chars: text.chars().collect(), at: 0, depth: 0 };
    let value = parser.expression().map_err(|why| format!("has the angle \"{}\", which {why}", label.trim()))?;
    if parser.at != parser.chars.len() {
        return Err(format!("has the angle \"{}\", which is not a plain number of radians", label.trim()));
    }
    if !value.is_finite() {
        return Err(format!("has the angle \"{}\", which is not a finite number", label.trim()));
    }
    Ok(value)
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    depth: usize,
}

const NOT_NUMERIC: &str = "is not a plain number of radians";
const AMBIGUOUS: &str = "is ambiguous after a division; write 1/(2π) or 1/2*π";
const MAX_DEPTH: usize = 64;

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        if self.depth >= MAX_DEPTH {
            return Err("is nested too deeply".into());
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }

    fn expression(&mut self) -> Result<f64, String> {
        self.nested(Self::sum)
    }

    fn sum(&mut self) -> Result<f64, String> {
        let mut value = self.term()?;
        loop {
            if self.eat('+') {
                value += self.term()?;
            } else if self.eat('-') {
                value -= self.term()?;
            } else {
                return Ok(value);
            }
        }
    }

    fn term(&mut self) -> Result<f64, String> {
        let mut value = self.unary()?;
        let mut divided = false;
        loop {
            if self.eat('*') {
                value *= self.unary()?;
                divided = false;
            } else if self.eat('/') {
                value /= self.unary()?;
                divided = true;
            } else if matches!(self.peek(), Some(c) if c.is_ascii_digit() || matches!(c, '.' | 'π' | '(' | '\\')) {
                if divided {
                    return Err(AMBIGUOUS.into());
                }
                value *= self.power()?;
            } else {
                return Ok(value);
            }
        }
    }

    fn unary(&mut self) -> Result<f64, String> {
        self.nested(Self::signed)
    }

    fn signed(&mut self) -> Result<f64, String> {
        if self.eat('-') {
            Ok(-self.unary()?)
        } else if self.eat('+') {
            self.unary()
        } else {
            self.power()
        }
    }

    fn power(&mut self) -> Result<f64, String> {
        let base = self.atom()?;
        if self.eat('^') {
            let exponent = if self.eat('{') {
                let value = self.expression()?;
                if !self.eat('}') {
                    return Err(NOT_NUMERIC.into());
                }
                value
            } else {
                self.unary()?
            };
            Ok(base.powf(exponent))
        } else {
            Ok(base)
        }
    }

    fn braced(&mut self) -> Result<f64, String> {
        if !self.eat('{') {
            return Err(NOT_NUMERIC.into());
        }
        let value = self.expression()?;
        if self.eat('}') { Ok(value) } else { Err(NOT_NUMERIC.into()) }
    }

    fn atom(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some('π') => {
                self.at += 1;
                Ok(std::f64::consts::PI)
            }
            Some('(') => {
                self.at += 1;
                let value = self.expression()?;
                if self.eat(')') { Ok(value) } else { Err(NOT_NUMERIC.into()) }
            }
            Some('\\') => {
                let word: String = self.chars[self.at..].iter().take_while(|c| **c == '\\' || c.is_ascii_alphabetic()).collect();
                match word.as_str() {
                    r"\frac" => {
                        self.at += word.len();
                        let numerator = self.braced()?;
                        Ok(numerator / self.braced()?)
                    }
                    r"\sqrt" => {
                        self.at += word.len();
                        Ok(self.braced()?.sqrt())
                    }
                    _ => Err(NOT_NUMERIC.into()),
                }
            }
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let start = self.at;
                while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == '.') {
                    self.at += 1;
                }
                if matches!(self.peek(), Some('e' | 'E'))
                    && matches!(self.chars.get(self.at + 1), Some(c) if c.is_ascii_digit() || matches!(c, '-' | '+'))
                {
                    self.at += 2;
                    while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                        self.at += 1;
                    }
                    if self.peek() == Some('.') {
                        return Err(NOT_NUMERIC.into());
                    }
                }
                let number: String = self.chars[start..self.at].iter().collect();
                number.parse().map_err(|_| NOT_NUMERIC.to_string())
            }
            _ => Err(NOT_NUMERIC.into()),
        }
    }
}

/// A Python float literal for `value`.
pub(crate) fn float(value: f64) -> String {
    let text = format!("{value:?}");
    if text.contains(['.', 'e', 'E']) { text } else { format!("{text}.0") }
}

/// Export the circuit as a Qiskit script that ends with a newline.
pub fn export_qiskit(document: &CircuitDocument) -> Result<String, QiskitError> {
    let registers = Registers::new(document);
    let mut gates: Vec<&Gate> = document.gates().collect();
    gates.sort_by_key(|gate| (gate.column(), top_wire(gate)));

    let mut writers: Vec<Option<GateId>> = vec![None; document.rows()];
    let mut body = Vec::new();
    // Barriers go after the gates left of their boundary. Slices are annotations only.
    let mut barriers = document.barrier_steps().into_iter().peekable();
    let barrier = |wires: Vec<usize>| {
        let qubits: Vec<String> = wires.iter().filter_map(|&wire| registers.qubits[wire]).map(|qubit| qubit.to_string()).collect();
        (!qubits.is_empty()).then(|| format!("qc.barrier({})", qubits.join(", ")))
    };
    for gate in gates {
        while let Some((_, wires)) = barriers.next_if(|(boundary, _)| *boundary <= gate.column()) {
            body.extend(barrier(wires));
        }
        let condition = match document.condition_wire(gate) {
            Some(wire) if writers[wire].is_some() && writers[wire] == gate.condition_source() => Some(bit(&registers, wire)),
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
                let value = u8::from(!gate.condition_open());
                body.push(format!("with qc.if_test((qc.clbits[{bit}], {value})):"));
                body.extend(statements.into_iter().map(|line| format!("    {line}")));
            }
            None => body.extend(statements),
        }
    }

    body.extend(barriers.filter_map(|(_, wires)| barrier(wires)));

    let qubits = registers.qubits.iter().flatten().count();
    let bits = registers.bits.iter().flatten().count();
    let exceptions = registers.qubits.iter().enumerate().any(|(wire, qubit)| qubit.is_some_and(|index| index != wire))
        || bits > 0;
    // The library gates that added controls are applied to.
    let library: Vec<&str> = GATE_CLASSES
        .iter()
        .map(|&(_, class)| class)
        .filter(|class| body.iter().any(|line| line.trim_start().starts_with(&format!("qc.append({class}("))))
        .collect();
    let mut out = String::from("# Exported by QCDesigner. Qubit k is the k-th quantum wire from the top (counting from 0)");
    out.push_str(if exceptions { ", with the exceptions listed below.\n" } else { ".\n" });
    for (wire, qubit) in registers.qubits.iter().enumerate() {
        if let Some(index) = qubit.filter(|&index| index != wire) {
            out.push_str(&format!("# Qubit {index} is circuit wire {} (counted from 1).\n", wire + 1));
        }
    }
    for (wire, index) in registers.bits.iter().enumerate() {
        if let Some(index) = index {
            out.push_str(&format!("# Classical bit {index} is circuit wire {} (counted from 1).\n", wire + 1));
        }
    }
    out.push_str("# Qiskit's measurement count bitstrings are little-endian: the rightmost character is classical bit 0.\n");
    out.push_str("from qiskit import QuantumCircuit\n");
    if !library.is_empty() {
        out.push_str(&format!("from qiskit.circuit.library import {}\n", library.join(", ")));
    }
    out.push('\n');
    out.push_str(&format!("qc = QuantumCircuit({qubits}, {bits})\n"));
    if !body.is_empty() {
        out.push('\n');
        for line in body {
            out.push_str(&line);
            out.push('\n');
        }
    }
    Ok(out)
}

fn bit(registers: &Registers, wire: usize) -> usize {
    registers.bits[wire].expect("every result wire has a bit")
}

fn qubit(registers: &Registers, gate: &Gate, wire: usize) -> Result<usize, QiskitError> {
    registers.qubits[wire]
        .ok_or_else(|| refuse(gate, gate.operation().display_name().into(), wire, "acts on a classical wire"))
}

/// A numeric angle from a gate's label, or the refusal naming the gate.
fn angle(gate: &Gate) -> Result<String, QiskitError> {
    angle_value(gate).map(float)
}

fn angle_value(gate: &Gate) -> Result<f64, QiskitError> {
    parse_angle(&gate.label)
        .map_err(|reason| refuse(gate, gate.operation().display_name().into(), top_wire(gate), &reason))
}

/// The statements for one gate, recording the bits a measurement writes.
fn statements(
    document: &CircuitDocument,
    registers: &Registers,
    writers: &mut [Option<GateId>],
    gate: &Gate,
) -> Result<Vec<String>, QiskitError> {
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
    let q = |wire: usize| qubit(registers, gate, wire);
    let operands = gate.operands();
    if !gate.added_controls().is_empty() {
        return controlled_statements(registers, gate);
    }
    Ok(match operation {
        GateType::SingleQubit => {
            let label = gate.label.trim();
            let parsed = match single_qubit(label) {
                Some(Ok(parsed)) => parsed,
                Some(Err(reason)) => return Err(refuse(gate, "Single-qubit gate".into(), operands[0], &reason)),
                None => return Err(refuse(gate, "Single-qubit gate".into(), operands[0], &unknown_label(label))),
            };
            let target = q(operands[0])?;
            vec![match parsed {
                SingleQubit::Fixed(name) => format!("qc.{name}({target})"),
                SingleQubit::Rotation(name, value) => format!("qc.{name}({}, {target})", float(value)),
            }]
        }
        GateType::TwoQubit => {
            return Err(refuse(gate, "Two-qubit gate".into(), top_wire(gate), "is a labelled custom block with no matrix or definition"));
        }
        GateType::MultiQubit => {
            return Err(refuse(gate, "Multi-qubit gate".into(), top_wire(gate), "is a labelled custom block with no matrix or definition"));
        }
        GateType::ControlledPhase => {
            let value = angle(gate)?;
            let state = control_state(gate);
            vec![format!("qc.cp({value}, {}, {}{state})", q(operands[0])?, q(operands[1])?)]
        }
        GateType::RXX | GateType::RYY | GateType::RZZ => {
            let value = angle(gate)?;
            let name = match operation {
                GateType::RXX => "rxx",
                GateType::RYY => "ryy",
                _ => "rzz",
            };
            vec![format!("qc.{name}({value}, {}, {})", q(operands[0])?, q(operands[1])?)]
        }
        GateType::CNOT => {
            let (controls, targets) = gate.cnot_wires();
            let controls = controls.iter().map(|&wire| q(wire)).collect::<Result<Vec<_>, _>>()?;
            let state = control_state(gate);
            targets
                .iter()
                .map(|&target| Ok(controlled_x(&controls, q(target)?, &state)))
                .collect::<Result<Vec<_>, QiskitError>>()?
        }
        GateType::Toffoli => vec![controlled_x(&[q(operands[0])?, q(operands[1])?], q(operands[2])?, &control_state(gate))],
        GateType::Swap => vec![format!("qc.swap({}, {})", q(operands[0])?, q(operands[1])?)],
        GateType::CZ => {
            let (a, b) = (q(operands[0])?, q(operands[1])?);
            match (gate.is_open(operands[0]), gate.is_open(operands[1])) {
                (false, false) => vec![format!("qc.cz({a}, {b})")],
                // The open end is the control, acting on 0.
                (true, false) => vec![format!("qc.cz({a}, {b}, ctrl_state=0)")],
                (false, true) => vec![format!("qc.cz({b}, {a}, ctrl_state=0)")],
                // The phase falls on 00, so the target is flipped around it.
                (true, true) => vec![format!("qc.x({b})"), format!("qc.cz({a}, {b}, ctrl_state=0)"), format!("qc.x({b})")],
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
            let mut lines = vec![format!("qc.reset({target})")];
            lines.extend(prepare.iter().map(|name| format!("qc.{name}({target})")));
            lines
        }
        GateType::Measurement => {
            let wire = operands[0];
            let source = q(wire)?;
            let dest = match gate.result_wire() {
                Some(dest) => {
                    if document.wire_state(dest, column) != WireState::Classical {
                        return Err(refuse(
                            gate,
                            "Measurement".into(),
                            dest,
                            "sends its result to a wire that is not classical there",
                        ));
                    }
                    dest
                }
                None => wire,
            };
            writers[dest] = Some(gate.id());
            vec![format!("qc.measure({source}, {})", bit(registers, dest))]
        }
    })
}

/// Why a single-qubit gate's label has no translation.
fn unknown_label(label: &str) -> String {
    if label.is_empty() {
        "has no label to identify it; only H, X, Y, Z, S, T, their daggers S† and T†, and Rx, Ry and Rz with an angle are exported".to_string()
    } else {
        format!(
            "is the custom gate \"{label}\" with no matrix or definition; only H, X, Y, Z, S, T, their daggers S† and T†, and Rx, Ry and Rz with an angle are exported"
        )
    }
}

/// The library class of each gate that added controls can be applied to.
const GATE_CLASSES: [(&str, &str); 16] = [
    ("x", "XGate"), ("y", "YGate"), ("z", "ZGate"), ("h", "HGate"), ("s", "SGate"), ("sdg", "SdgGate"),
    ("t", "TGate"), ("tdg", "TdgGate"), ("rx", "RXGate"), ("ry", "RYGate"), ("rz", "RZGate"), ("p", "PhaseGate"),
    ("swap", "SwapGate"), ("rxx", "RXXGate"), ("ryy", "RYYGate"), ("rzz", "RZZGate"),
];

/// A gate with added controls as one base gate under controls.
pub(crate) struct Controlled {
    /// The Qiskit name of the gate the controls act on.
    pub base: &'static str,
    pub angle: Option<f64>,
    /// Control wires in argument order, each with whether it is open.
    pub controls: Vec<(usize, bool)>,
    pub targets: Vec<usize>,
    /// Targets flipped before and after: a CZ whose every dot is open.
    pub flipped: Option<usize>,
}

/// What `gate`, which has added controls, is; or why it cannot be exported.
pub(crate) fn controlled_gate(gate: &Gate) -> Result<Controlled, QasmError> {
    let operands = gate.operands();
    let open = |wire: usize| (wire, gate.is_open(wire));
    let added = || gate.added_controls().iter().map(|&wire| open(wire)).collect::<Vec<_>>();
    let plain = |base, angle| Controlled { base, angle, controls: added(), targets: operands.to_vec(), flipped: None };
    Ok(match gate.operation() {
        GateType::SingleQubit => {
            let label = gate.label.trim();
            let refused = |reason: &str| refuse(gate, "Single-qubit gate".into(), operands[0], reason);
            match single_qubit(label) {
                Some(Ok(SingleQubit::Fixed(name))) => plain(name, None),
                Some(Ok(SingleQubit::Rotation(name, value))) => plain(name, Some(value)),
                Some(Err(reason)) => return Err(refused(&reason)),
                None => return Err(refused(&unknown_label(label))),
            }
        }
        GateType::Swap => plain("swap", None),
        GateType::RXX => plain("rxx", Some(angle_value(gate)?)),
        GateType::RYY => plain("ryy", Some(angle_value(gate)?)),
        GateType::RZZ => plain("rzz", Some(angle_value(gate)?)),
        GateType::ControlledPhase => {
            let mut controls = added();
            controls.push(open(operands[0]));
            Controlled { base: "p", angle: Some(angle_value(gate)?), controls, targets: vec![operands[1]], flipped: None }
        }
        GateType::CZ => {
            // Z on a filled dot, preferably one of the CZ's own, controlled by the rest.
            let mut controls = added();
            controls.extend(operands.iter().map(|&wire| open(wire)));
            let filled = controls.iter().rposition(|&(_, open)| !open);
            let (target, was_open) = controls.remove(filled.unwrap_or(controls.len() - 1));
            Controlled {
                base: "z",
                angle: None,
                controls,
                targets: vec![target],
                flipped: was_open.then_some(target),
            }
        }
        operation @ (GateType::TwoQubit | GateType::MultiQubit) => {
            return Err(refuse(gate, operation.display_name().into(), top_wire(gate), "is a labelled custom block with no matrix or definition"));
        }
        operation => {
            return Err(refuse(gate, operation.display_name().into(), top_wire(gate), "cannot take added controls"));
        }
    })
}

fn controlled_statements(registers: &Registers, gate: &Gate) -> Result<Vec<String>, QiskitError> {
    let Controlled { base, angle, controls, targets, flipped } = controlled_gate(gate)?;
    let q = |wire: usize| qubit(registers, gate, wire);
    let count = controls.len();
    let state = state_argument(&controls.iter().map(|&(_, open)| open).collect::<Vec<_>>());
    let wires = controls.iter().map(|&(wire, _)| q(wire)).collect::<Result<Vec<_>, _>>()?;
    let targets = targets.into_iter().map(q).collect::<Result<Vec<_>, _>>()?;
    let list = |items: &[usize]| items.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
    let arguments = list(&[wires.clone(), targets.clone()].concat());
    let angle = angle.map(float);
    let value = angle.as_ref().map(|value| format!("{value}, ")).unwrap_or_default();
    let statement = match (base, count) {
        ("x", _) => controlled_x(&wires, targets[0], &state),
        ("y" | "z" | "h" | "s" | "sdg" | "rx" | "ry" | "rz" | "swap", 1) => format!("qc.c{base}({value}{arguments}{state})"),
        ("z", 2) => format!("qc.ccz({arguments}{state})"),
        ("p", _) => format!("qc.mcp({value}[{}], {}{state})", list(&wires), targets[0]),
        _ => {
            let class = GATE_CLASSES.iter().find(|(name, _)| *name == base).expect("every base gate has a class").1;
            format!("qc.append({class}({}).control({count}{state}), [{arguments}])", angle.unwrap_or_default())
        }
    };
    let flip = flipped.map(q).transpose()?.map(|wire| format!("qc.x({wire})"));
    Ok(flip.clone().into_iter().chain([statement]).chain(flip).collect())
}

/// The `ctrl_state` argument for controls listed with whether each is open.
/// Qiskit reads the value little-endian: the first control is the rightmost digit.
fn state_argument(open: &[bool]) -> String {
    if !open.contains(&true) {
        return String::new();
    }
    if open.len() == 1 {
        return ", ctrl_state=0".into();
    }
    let digits: String = open.iter().rev().map(|&open| if open { '0' } else { '1' }).collect();
    format!(", ctrl_state=0b{digits}")
}

/// The `ctrl_state` argument for a gate's open controls, or nothing when every
/// control is filled. Qiskit reads the value little-endian: bit `k` is the
/// state of the `k`-th control, so the first control is the rightmost digit.
fn control_state(gate: &Gate) -> String {
    state_argument(&gate.control_wires().iter().map(|&wire| gate.is_open(wire)).collect::<Vec<_>>())
}

/// `cx`, `ccx` or `mcx`, depending on the control count.
fn controlled_x(controls: &[usize], target: usize, state: &str) -> String {
    match controls {
        [a] => format!("qc.cx({a}, {target}{state})"),
        [a, b] => format!("qc.ccx({a}, {b}, {target}{state})"),
        many => {
            let list = many.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
            format!("qc.mcx([{list}], {target}{state})")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::MeterOutput;

    fn doc(rows: usize, columns: usize) -> CircuitDocument {
        CircuitDocument::new(rows, columns).unwrap()
    }

    /// The script lines after the circuit constructor.
    fn body(document: &CircuitDocument) -> Vec<String> {
        let text = export_qiskit(document).unwrap();
        let (_, rest) = text.split_once("\n\nqc = ").unwrap();
        rest.lines().skip(2).map(str::to_string).collect()
    }

    fn error(document: &CircuitDocument) -> QiskitError {
        export_qiskit(document).unwrap_err()
    }

    #[test]
    fn single_qubit_gates_map_to_methods() {
        let labels = ["H", "X", "Y", "Z", "S", "T", "S†", r"S^\dagger", "T†", r"T^{\dagger}", "Sdg", "Tdg"];
        let mut d = doc(1, labels.len());
        for (column, label) in labels.into_iter().enumerate() {
            d.place(GateType::SingleQubit, column, vec![0], label).unwrap();
        }
        assert_eq!(
            body(&d),
            ["qc.h(0)", "qc.x(0)", "qc.y(0)", "qc.z(0)", "qc.s(0)", "qc.t(0)", "qc.sdg(0)", "qc.sdg(0)", "qc.tdg(0)", "qc.tdg(0)", "qc.sdg(0)", "qc.tdg(0)"]
        );
    }

    #[test]
    fn rotations_parse_numeric_angles() {
        let mut d = doc(1, 6);
        for (column, label) in ["Rx(0.5)", r"R_y(\pi/2)", "R_{z}(-π)", "Rx(2\\pi)", r"Ry(\frac{\pi}{4})", "Rz(pi / 2 + 1)"].into_iter().enumerate() {
            d.place(GateType::SingleQubit, column, vec![0], label).unwrap();
        }
        assert_eq!(
            body(&d),
            [
                "qc.rx(0.5, 0)",
                "qc.ry(1.5707963267948966, 0)",
                "qc.rz(-3.141592653589793, 0)",
                "qc.rx(6.283185307179586, 0)",
                "qc.ry(0.7853981633974483, 0)",
                "qc.rz(2.5707963267948966, 0)",
            ]
        );
    }

    #[test]
    fn angle_expressions() {
        assert_eq!(parse_angle("3").unwrap(), 3.0);
        assert_eq!(parse_angle(r"\sqrt{4}").unwrap(), 2.0);
        assert_eq!(parse_angle("2^3").unwrap(), 8.0);
        assert_eq!(parse_angle(r"\left(1+1\right)\cdot 2").unwrap(), 4.0);
        assert_eq!(parse_angle("1e-3").unwrap(), 0.001);
        assert!(parse_angle("").is_err());
        assert!(parse_angle(r"\phi").is_err());
        assert!(parse_angle("theta").is_err());
        assert!(parse_angle("1/0").is_err());
        assert!(parse_angle("1+").is_err());
        assert!(parse_angle("(1").is_err());
        assert_eq!(float(2.0), "2.0");
        // Implicit products after a division are ambiguous.
        for label in ["1/2π", r"a/2\pi", "1/π2", "4/2 π"] {
            assert!(parse_angle(label).is_err(), "{label}");
        }
        assert!(parse_angle("1/2π").unwrap_err().contains("1/2π"));
        assert_eq!(parse_angle("1/(2π)").unwrap(), 1.0 / (2.0 * std::f64::consts::PI));
        assert_eq!(parse_angle("π/2").unwrap(), std::f64::consts::FRAC_PI_2);
        assert_eq!(parse_angle("2π/3").unwrap(), 2.0 * std::f64::consts::PI / 3.0);
        assert_eq!(parse_angle("1/2*π").unwrap(), std::f64::consts::FRAC_PI_2);
        // Whitespace never joins two numbers.
        for label in ["2 3", "2 .5", "1.5 2", "1e5 3"] {
            assert!(parse_angle(label).is_err(), "{label}");
        }
        assert_eq!(parse_angle(" 2 π ").unwrap(), 2.0 * std::f64::consts::PI);
        assert!(parse_angle("1 + 2").is_ok());
        // An exponent may not be followed by a fraction.
        assert!(parse_angle("1e5.3").is_err());
        assert_eq!(parse_angle("1e5").unwrap(), 100000.0);
        // Deep nesting is an error, not a stack overflow.
        let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
        assert!(parse_angle(&deep).unwrap_err().contains("too deeply"));
        assert!(parse_angle(&"-".repeat(5000)).is_err());
        assert!(parse_angle(&format!("{}1{}", "(".repeat(30), ")".repeat(30))).is_ok());
    }

    #[test]
    fn cnot_with_control_on_either_side() {
        let mut d = doc(3, 3);
        d.place(GateType::CNOT, 0, vec![0, 2], "").unwrap();
        d.place(GateType::CNOT, 1, vec![2, 0], "").unwrap();
        assert_eq!(body(&d), ["qc.cx(0, 2)", "qc.cx(2, 0)"]);
    }

    #[test]
    fn multi_control_and_multi_target_cnot() {
        let mut d = doc(5, 4);
        d.place_cnot(0, vec![0, 1, 2], 2, "").unwrap();
        d.place_cnot(1, vec![0, 1, 2, 3], 3, "").unwrap();
        d.place_cnot(2, vec![0, 1, 2], 1, "").unwrap();
        assert_eq!(
            body(&d),
            ["qc.ccx(0, 1, 2)", "qc.mcx([0, 1, 2], 3)", "qc.cx(0, 1)", "qc.cx(0, 2)"]
        );
    }

    #[test]
    fn toffoli_takes_two_controls_then_the_target() {
        let mut d = doc(3, 1);
        d.place(GateType::Toffoli, 0, vec![2, 0, 1], "").unwrap();
        assert_eq!(body(&d), ["qc.ccx(2, 0, 1)"]);
    }

    #[test]
    fn swap_and_cz() {
        let mut d = doc(3, 2);
        d.place(GateType::Swap, 0, vec![0, 2], "").unwrap();
        d.place(GateType::CZ, 1, vec![2, 0], "").unwrap();
        assert_eq!(body(&d), ["qc.swap(0, 2)", "qc.cz(2, 0)"]);
    }

    #[test]
    fn angle_gates_map_to_their_methods() {
        let mut d = doc(3, 4);
        d.place(GateType::ControlledPhase, 0, vec![2, 0], r"\pi/2").unwrap();
        d.place(GateType::RXX, 1, vec![0, 2], "0.25").unwrap();
        d.place(GateType::RYY, 2, vec![1, 0], "1").unwrap();
        d.place(GateType::RZZ, 3, vec![0, 1], r"-\pi").unwrap();
        assert_eq!(
            body(&d),
            [
                "qc.cp(1.5707963267948966, 2, 0)",
                "qc.rxx(0.25, 0, 2)",
                "qc.ryy(1.0, 1, 0)",
                "qc.rzz(-3.141592653589793, 0, 1)",
            ]
        );
    }

    #[test]
    fn non_numeric_angles_are_refused_by_name() {
        for (operation, name) in [
            (GateType::ControlledPhase, "Controlled phase"),
            (GateType::RXX, "RXX"),
            (GateType::RYY, "RYY"),
            (GateType::RZZ, "RZZ"),
        ] {
            let mut d = doc(2, 1);
            d.place(operation.clone(), 0, vec![0, 1], r"\phi").unwrap();
            let e = error(&d);
            assert_eq!((e.feature.as_str(), e.column, e.wire), (name, 1, 1));
            assert!(e.reason.contains(r"\phi"), "{}", e.reason);
            let mut d = doc(2, 1);
            d.place(operation, 0, vec![0, 1], "").unwrap();
            assert!(error(&d).reason.contains("no angle"));
        }
        let mut d = doc(1, 1);
        d.place(GateType::SingleQubit, 0, vec![0], r"Rx(\theta)").unwrap();
        let e = error(&d);
        assert_eq!(e.feature, "Single-qubit gate");
        assert!(e.reason.contains(r"\theta"), "{}", e.reason);
    }

    #[test]
    fn reset_prepares_the_labelled_state() {
        for (label, expected) in [("0", vec!["qc.reset(0)"]), ("1", vec!["qc.reset(0)", "qc.x(0)"]), ("+", vec!["qc.reset(0)", "qc.h(0)"]), (r"|-\rangle", vec!["qc.reset(0)", "qc.x(0)", "qc.h(0)"])] {
            let mut d = doc(1, 1);
            d.place(GateType::Reset, 0, vec![0], label).unwrap();
            assert_eq!(body(&d), expected, "{label}");
        }
        let mut d = doc(1, 1);
        d.place(GateType::Reset, 0, vec![0], r"|\psi\rangle").unwrap();
        let e = error(&d);
        assert_eq!(e.feature, "Reset");
        assert!(e.reason.contains(r"|\psi\rangle"));
    }

    #[test]
    fn measurements_number_bits_from_the_top_wire() {
        let mut d = doc(2, 2);
        d.place(GateType::Measurement, 0, vec![1], "").unwrap();
        let text = export_qiskit(&d).unwrap();
        assert!(text.contains("QuantumCircuit(2, 1)"));
        assert!(text.contains("# Classical bit 0 is circuit wire 2 (counted from 1)."));
        assert_eq!(body(&d), ["qc.measure(1, 0)"]);
        let mut d = doc(2, 3);
        let end = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_meter_output(end, MeterOutput::End);
        assert_eq!(body(&d), ["qc.measure(0, 0)"]);
    }

    #[test]
    fn conditioned_gate_uses_if_test() {
        let d = feedback();
        let text = export_qiskit(&d).unwrap();
        assert!(text.contains("with qc.if_test((qc.clbits[0], 1)):\n    qc.x(0)\n"), "{text}");
        assert_eq!(body(&d), ["qc.measure(1, 0)", "with qc.if_test((qc.clbits[0], 1)):", "    qc.x(0)", "with qc.if_test((qc.clbits[0], 1)):", "    qc.z(2)"]);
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
    fn unsupported_operations_are_refused_by_name() {
        let mut d = doc(1, 1);
        d.place(GateType::SingleQubit, 0, vec![0], "Wide").unwrap();
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Single-qubit gate", 1, 1));
        assert!(e.reason.contains("\"Wide\""));
        let mut d = doc(1, 1);
        d.place(GateType::SingleQubit, 0, vec![0], "").unwrap();
        assert!(error(&d).reason.contains("no label"));
        let mut d = doc(3, 1);
        d.place(GateType::TwoQubit, 0, vec![1, 2], "U").unwrap();
        assert_eq!(error(&d).to_string(), "Two-qubit gate at column 1, wire 2 is a labelled custom block with no matrix or definition");
        let mut d = doc(3, 1);
        d.place(GateType::MultiQubit, 0, vec![0, 1, 2], "U").unwrap();
        assert_eq!(error(&d).feature, "Multi-qubit gate");
    }

    #[test]
    fn gates_on_classical_or_ended_wires_are_refused() {
        let mut d = doc(2, 3);
        let meter = d.place(GateType::Measurement, 0, vec![1], "").unwrap();
        d.set_meter_output(meter, MeterOutput::Classical);
        d.set_lenient(true);
        d.place(GateType::SingleQubit, 2, vec![1], "H").unwrap();
        let e = error(&d);
        assert_eq!((e.column, e.wire), (3, 2));
        assert!(e.reason.contains("classical wire"));
        let mut d = doc(1, 3);
        let end = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_meter_output(end, MeterOutput::End);
        d.set_lenient(true);
        d.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        assert!(error(&d).reason.contains("ended"));
        let mut d = doc(1, 3);
        d.set_wire_classical(0, true);
        d.set_lenient(true);
        d.place(GateType::Reset, 1, vec![0], "").unwrap();
        let e = error(&d);
        assert_eq!((e.feature.as_str(), e.column, e.wire), ("Reset", 2, 1));
    }

    #[test]
    fn empty_circuit_has_only_the_constructor() {
        let text = export_qiskit(&doc(2, 2)).unwrap();
        assert!(text.ends_with("qc = QuantumCircuit(2, 0)\n"), "{text}");
    }

    fn golden_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/qiskit")
    }

    fn check_golden(name: &str, text: &str) {
        let path = golden_dir().join(format!("{name}.py"));
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::create_dir_all(golden_dir()).unwrap();
            std::fs::write(&path, text).unwrap();
        }
        let golden = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("missing {}", path.display()));
        assert!(golden == text, "Qiskit script for the {name} reference circuit changed");
    }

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

    fn angles() -> CircuitDocument {
        let mut d = doc(3, 6);
        d.place(GateType::SingleQubit, 0, vec![0], r"R_x(\pi/2)").unwrap();
        d.place(GateType::SingleQubit, 0, vec![1], "S†").unwrap();
        d.place(GateType::ControlledPhase, 1, vec![0, 1], r"\pi/4").unwrap();
        d.place(GateType::RXX, 2, vec![0, 2], "0.5").unwrap();
        d.place_cnot(3, vec![0, 1, 2], 2, "").unwrap();
        d
    }

    #[test]
    fn reference_circuits_match_the_golden_files() {
        for (name, document) in crate::test_circuits::circuits() {
            match export_qiskit(&document) {
                Ok(text) => check_golden(name, &text),
                Err(error) => assert!(
                    matches!(name, "feedback" | "every_gate" | "special_text"),
                    "{name} should export: {error}"
                ),
            }
        }
        check_golden("feedback_supported", &export_qiskit(&feedback()).unwrap());
        check_golden("angles", &export_qiskit(&angles()).unwrap());
    }

    #[test]
    fn open_controls_use_little_endian_ctrl_state_and_conditions_test_zero() {
        let text = body(&crate::test_circuits::open_controls());
        assert_eq!(
            text,
            [
                "qc.h(0)",
                "qc.mcx([0, 1, 2], 3, ctrl_state=0b110)",
                "qc.ccx(1, 3, 0, ctrl_state=0b00)",
                "qc.ccx(1, 3, 2, ctrl_state=0b00)",
                "qc.x(2)",
                "qc.cz(0, 2, ctrl_state=0)",
                "qc.x(2)",
                "qc.cp(1.5707963267948966, 1, 3, ctrl_state=0)",
                "qc.measure(0, 0)",
                "with qc.if_test((qc.clbits[0], 0)):",
                "    qc.x(1)",
                "with qc.if_test((qc.clbits[0], 1)):",
                "    qc.z(2)",
            ]
        );
    }
}
