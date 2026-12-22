//! Gate names shared by OpenQASM and Qiskit, and what each is drawn as.

use super::{ImportError, Notes, builder::GateOp, lex::short};
use crate::{qiskit_export::parse_angle, utils::GateType};

/// Longest label given to a box.
const MAX_LABEL_CHARS: usize = 200;

#[derive(Clone, Copy)]
enum Shape {
    Fixed(&'static str),
    Rotation(&'static str),
    Phase,
    ControlledPhase,
    Interaction(Axis),
    /// NOT with this many controls.
    Cnot(usize),
    /// NOT with every qubit but the last as a control.
    MultiCnot,
    Cz,
    Swap,
    /// No gate of its own: a labelled box.
    Box(&'static str),
    /// The named gate with this many controls before its own qubits.
    Controlled(&'static str, usize),
}

/// The interaction rotations, as a `Copy` tag.
#[derive(Clone, Copy)]
enum Axis {
    Xx,
    Yy,
    Zz,
}

/// `(angle count, qubit count, shape)`; a qubit count of 0 means two or more.
fn standard(name: &str) -> Option<(usize, usize, Shape)> {
    use Shape::*;
    Some(match name {
        "h" => (0, 1, Fixed("H")),
        "x" => (0, 1, Fixed("X")),
        "y" => (0, 1, Fixed("Y")),
        "z" => (0, 1, Fixed("Z")),
        "s" => (0, 1, Fixed("S")),
        "t" => (0, 1, Fixed("T")),
        "sdg" => (0, 1, Fixed("S†")),
        "tdg" => (0, 1, Fixed("T†")),
        "id" | "i" => (0, 1, Fixed("I")),
        "rx" => (1, 1, Rotation("Rx")),
        "ry" => (1, 1, Rotation("Ry")),
        "rz" => (1, 1, Rotation("Rz")),
        "p" | "u1" | "phase" => (1, 1, Phase),
        "cp" | "cu1" | "cphase" => (1, 2, ControlledPhase),
        "rxx" => (1, 2, Interaction(Axis::Xx)),
        "ryy" => (1, 2, Interaction(Axis::Yy)),
        "rzz" => (1, 2, Interaction(Axis::Zz)),
        "cx" | "CX" | "cnot" => (0, 2, Cnot(1)),
        "ccx" | "toffoli" => (0, 3, Cnot(2)),
        "c3x" => (0, 4, Cnot(3)),
        "c4x" => (0, 5, Cnot(4)),
        "mcx" | "mct" => (0, 0, MultiCnot),
        "cz" => (0, 2, Cz),
        "swap" => (0, 2, Swap),
        "sx" => (0, 1, Box("√X")),
        "sxdg" => (0, 1, Box("√X†")),
        "u2" => (2, 1, Box("U2")),
        "u" | "U" | "u3" => (3, 1, Box("U")),
        "cy" => (0, 2, Controlled("y", 1)),
        "ch" => (0, 2, Controlled("h", 1)),
        "cs" => (0, 2, Controlled("s", 1)),
        "csdg" => (0, 2, Controlled("sdg", 1)),
        "csx" => (0, 2, Controlled("sx", 1)),
        "crx" => (1, 2, Controlled("rx", 1)),
        "cry" => (1, 2, Controlled("ry", 1)),
        "crz" => (1, 2, Controlled("rz", 1)),
        "cu3" => (3, 2, Controlled("u3", 1)),
        // Its fourth angle is a phase on the control: see `gate`.
        "cu" => (4, 2, Box("CU")),
        "cswap" | "fredkin" => (0, 3, Controlled("swap", 1)),
        "ccz" => (0, 3, Controlled("z", 2)),
        // Controls, then the target, as `mcx`.
        "mcp" => (1, 0, ControlledPhase),
        "iswap" => (0, 2, Box("iSWAP")),
        "dcx" => (0, 2, Box("DCX")),
        "ecr" => (0, 2, Box("ECR")),
        "rzx" => (1, 2, Box("RZX")),
        _ => return None,
    })
}

/// The gate name of a Qiskit library class that controls can be added to.
pub(super) fn library_gate(class: &str) -> Option<&'static str> {
    Some(match class {
        "XGate" => "x",
        "YGate" => "y",
        "ZGate" => "z",
        "HGate" => "h",
        "SGate" => "s",
        "SdgGate" => "sdg",
        "TGate" => "t",
        "TdgGate" => "tdg",
        "RXGate" => "rx",
        "RYGate" => "ry",
        "RZGate" => "rz",
        "PhaseGate" => "p",
        "SwapGate" => "swap",
        "RXXGate" => "rxx",
        "RYYGate" => "ryy",
        "RZZGate" => "rzz",
        _ => return None,
    })
}

pub(super) fn is_standard(name: &str) -> bool {
    standard(name).is_some()
}

/// Whether `name` is drawn as a gate of the editor's, not as a labelled box.
pub(super) fn is_drawn(name: &str) -> bool {
    standard(name).is_some_and(|(.., shape)| !matches!(shape, Shape::Box(_)))
}

/// Keep a box's label from reading as a gate the code exporters know.
fn box_label(label: String) -> String {
    let compact: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    let fixed = [
        "H", "X", "Y", "Z", "S", "T", "S†", "S^†", "S^{†}", r"S^\dagger", r"S^{\dagger}", "Sdg", "T†", "T^†",
        "T^{†}", r"T^\dagger", r"T^{\dagger}", "Tdg",
    ];
    if fixed.contains(&compact.as_str()) || compact.starts_with('R') && compact.contains('(') {
        format!("{label} gate")
    } else {
        label
    }
}

fn labelled_box(name: &str, angles: &[String], wires: Vec<usize>, line: usize) -> Result<GateOp, ImportError> {
    let label = if angles.is_empty() { name.to_string() } else { format!("{name}({})", angles.join(", ")) };
    if label.chars().count() > MAX_LABEL_CHARS {
        return Err(ImportError::at(line, "This gate's name and arguments are too long for a label."));
    }
    let operation = if wires.len() == 1 { GateType::SingleQubit } else { GateType::MultiQubit };
    let label = if wires.len() == 1 { box_label(label) } else { label };
    Ok(GateOp::new(operation, wires, label))
}

/// The gate for one application of `name` to distinct qubits. A name that is
/// not a standard gate becomes a labelled box, with a note.
pub(super) fn gate(
    name: &str,
    angles: &[String],
    wires: Vec<usize>,
    line: usize,
    notes: &mut Notes,
) -> Result<GateOp, ImportError> {
    let shown = short(name);
    if wires.is_empty() {
        return Err(ImportError::at(line, format!("\"{shown}\" has no qubits.")));
    }
    if (1..wires.len()).any(|i| wires[..i].contains(&wires[i])) {
        return Err(ImportError::at(line, format!("\"{shown}\" uses the same qubit twice.")));
    }
    let Some((angle_count, qubit_count, shape)) = standard(name) else {
        notes.add(line, format!("\"{shown}\" is not a gate the editor knows; it is drawn as a labelled box."));
        return labelled_box(name, angles, wires, line);
    };
    if angles.len() != angle_count {
        return Err(ImportError::at(line, format!("\"{shown}\" takes {angle_count} angle(s), not {}.", angles.len())));
    }
    if qubit_count == 0 && wires.len() < 2 || qubit_count != 0 && wires.len() != qubit_count {
        return Err(ImportError::at(line, format!("\"{shown}\" is used with the wrong number of qubits.")));
    }
    let angle = || angles.first().cloned().unwrap_or_default();
    Ok(match shape {
        Shape::Fixed(label) => GateOp::new(GateType::SingleQubit, wires, label),
        Shape::Rotation(prefix) => GateOp::new(GateType::SingleQubit, wires, format!("{prefix}({})", angle())),
        Shape::Phase => {
            notes.add(line, "Phase gates are drawn as boxes labelled P(..), which code export cannot write.");
            GateOp::new(GateType::SingleQubit, wires, format!("P({})", angle()))
        }
        Shape::ControlledPhase => {
            // `mcp` lists further controls before the phase's own.
            let mut wires = wires;
            let own = wires.split_off(wires.len() - 2);
            let mut gate = GateOp::new(GateType::ControlledPhase, own, angle());
            gate.controls = wires;
            gate
        }
        Shape::Controlled(base, count) => {
            let mut wires = wires;
            let own = wires.split_off(count);
            add_controls(self::gate(base, angles, own, line, notes)?, wires)
        }
        Shape::Interaction(axis) => {
            let operation = match axis {
                Axis::Xx => GateType::RXX,
                Axis::Yy => GateType::RYY,
                Axis::Zz => GateType::RZZ,
            };
            GateOp::new(operation, wires, angle())
        }
        Shape::Cnot(_) | Shape::MultiCnot => {
            let controls = match shape {
                Shape::Cnot(controls) => controls,
                _ => wires.len() - 1,
            };
            let mut gate = GateOp::new(GateType::CNOT, wires, "");
            gate.control_count = controls;
            gate
        }
        Shape::Cz => GateOp::new(GateType::CZ, wires, ""),
        Shape::Swap => GateOp::new(GateType::Swap, wires, ""),
        // Without that phase, `cu` is a controlled U box.
        Shape::Box("CU") if angles.last().is_some_and(|phase| parse_angle(phase).is_ok_and(|value| value == 0.0)) => {
            let mut wires = wires;
            let own = wires.split_off(1);
            add_controls(self::gate("u3", &angles[..3], own, line, notes)?, wires)
        }
        Shape::Box(label) => {
            notes.add(line, format!("\"{shown}\" has no gate of its own; it is drawn as a labelled box."));
            labelled_box(label, angles, wires, line)?
        }
    })
}

/// `gate` with `controls` as further controls. A NOT or a Z box becomes a
/// CNOT or CZ, and a phase box a controlled phase.
pub(super) fn add_controls(mut gate: GateOp, mut controls: Vec<usize>) -> GateOp {
    let Some(&last) = controls.last() else { return gate };
    let label = if gate.operation == GateType::SingleQubit { gate.label.as_str() } else { "" };
    if label == "X" || gate.operation == GateType::CNOT {
        let count = controls.len() + if gate.operation == GateType::CNOT { gate.control_count } else { 0 };
        controls.extend(gate.wires);
        let mut cnot = GateOp::new(GateType::CNOT, controls, "");
        cnot.control_count = count;
        cnot.open_controls = gate.open_controls;
        return cnot;
    }
    let phase = label.strip_prefix("P(").and_then(|rest| rest.strip_suffix(')')).map(str::to_string);
    if label == "Z" || phase.is_some() {
        controls.pop();
        let mut pair = match phase {
            Some(angle) => GateOp::new(GateType::ControlledPhase, vec![last, gate.wires[0]], angle),
            None => GateOp::new(GateType::CZ, vec![last, gate.wires[0]], ""),
        };
        pair.controls = controls;
        pair.open_controls = gate.open_controls;
        return pair;
    }
    gate.controls.splice(0..0, controls);
    gate
}

/// A user's own gate: a box labelled with its name, whatever that name is.
pub(super) fn custom(
    name: &str,
    angles: &[String],
    wires: Vec<usize>,
    line: usize,
    notes: &mut Notes,
) -> Result<GateOp, ImportError> {
    let shown = short(name);
    if wires.is_empty() || (1..wires.len()).any(|i| wires[..i].contains(&wires[i])) {
        return Err(ImportError::at(line, format!("\"{shown}\" needs qubits, each used once.")));
    }
    notes.add(line, format!("\"{shown}\" is the source's own gate; it is drawn as a labelled box."));
    labelled_box(name, angles, wires, line)
}

/// A Reset to |0>, or a measurement, on one qubit.
pub(super) fn reset(qubit: usize) -> GateOp {
    let mut gate = GateOp::new(GateType::Reset, vec![qubit], crate::utils::gate_preset::RESET_PRESET.label);
    gate.latex = true;
    gate
}

pub(super) fn measurement(qubit: usize) -> GateOp {
    GateOp::new(GateType::Measurement, vec![qubit], crate::utils::gate_preset::MEASUREMENT_PRESET.label)
}
