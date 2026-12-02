use super::{GateType, RotationAxis};

/// A palette entry: what to place and how to present it.
#[derive(Debug, PartialEq)]
pub struct GatePreset {
    pub id: &'static str,
    pub operation: GateType,
    /// Palette face and, for fixed gates, the placed label. Rotations are
    /// placed with a label generated from their axis and angle.
    pub label: &'static str,
    pub render_latex: bool,
    pub rotation: Option<RotationAxis>,
    pub tooltip: &'static str,
}

const fn fixed(id: &'static str, label: &'static str, tooltip: &'static str) -> GatePreset {
    GatePreset { id, operation: GateType::SingleQubit, label, render_latex: false, rotation: None, tooltip }
}

const fn rotation(id: &'static str, label: &'static str, axis: RotationAxis, tooltip: &'static str) -> GatePreset {
    GatePreset { id, operation: GateType::SingleQubit, label, render_latex: true, rotation: Some(axis), tooltip }
}

pub const FIXED_PRESETS: [GatePreset; 10] = [
    fixed("palette-i", "I", "Identity"),
    fixed("palette-x", "X", "Pauli-X"),
    fixed("palette-y", "Y", "Pauli-Y"),
    fixed("palette-z", "Z", "Pauli-Z"),
    fixed("palette-h", "H", "Hadamard"),
    fixed("palette-s", "S", "S, phase π/2"),
    fixed("palette-sdg", "S†", "S†, inverse of S"),
    fixed("palette-t", "T", "T, π/8 phase"),
    fixed("palette-tdg", "T†", "T†, inverse of T"),
    fixed("palette-custom", "U", "Custom single-qubit gate"),
];

pub const ROTATION_PRESETS: [GatePreset; 3] = [
    rotation("palette-rx", "Rx", RotationAxis::X, "Rotation about X"),
    rotation("palette-ry", "Ry", RotationAxis::Y, "Rotation about Y"),
    rotation("palette-rz", "Rz", RotationAxis::Z, "Rotation about Z"),
];

pub const CNOT_PRESET: GatePreset = GatePreset {
    id: "palette-cnot",
    operation: GateType::CNOT,
    label: "",
    render_latex: false,
    rotation: None,
    tooltip: "CNOT",
};

impl GatePreset {
    /// The label a newly placed gate carries.
    pub fn initial_label(&self) -> String {
        match self.rotation {
            Some(axis) => super::Rotation::new(axis).label(),
            None => self.label.to_string(),
        }
    }
}
