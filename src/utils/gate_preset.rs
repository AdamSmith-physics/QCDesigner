use super::GateType;

/// A palette entry: what to place and how to present it.
pub struct GatePreset {
    pub id: &'static str,
    pub operation: GateType,
    /// Label the placed gate carries; the user edits it afterwards.
    pub label: &'static str,
    pub render_latex: bool,
    /// Palette-only subscript drawn after `R`, keeping rotation glyphs compact.
    pub subscript: Option<&'static str>,
    pub tooltip: &'static str,
}

const fn fixed(id: &'static str, label: &'static str, tooltip: &'static str) -> GatePreset {
    GatePreset { id, operation: GateType::SingleQubit, label, render_latex: false, subscript: None, tooltip }
}

const fn rotation(id: &'static str, label: &'static str, axis: &'static str, tooltip: &'static str) -> GatePreset {
    GatePreset { id, operation: GateType::SingleQubit, label, render_latex: true, subscript: Some(axis), tooltip }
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
    rotation("palette-rx", r"R_x(\theta)", "x", "Rotation about X"),
    rotation("palette-ry", r"R_y(\theta)", "y", "Rotation about Y"),
    rotation("palette-rz", r"R_z(\theta)", "z", "Rotation about Z"),
];

pub const CNOT_PRESET: GatePreset = GatePreset {
    id: "palette-cnot",
    operation: GateType::CNOT,
    label: "",
    render_latex: false,
    subscript: None,
    tooltip: "CNOT",
};

pub const SWAP_PRESET: GatePreset = GatePreset {
    id: "palette-swap",
    operation: GateType::Swap,
    label: "",
    render_latex: false,
    subscript: None,
    tooltip: "SWAP",
};

pub const CZ_PRESET: GatePreset = GatePreset {
    id: "palette-cz",
    operation: GateType::CZ,
    label: "",
    render_latex: false,
    subscript: None,
    tooltip: "CZ",
};

pub const CONTROLLED_PHASE_PRESET: GatePreset = GatePreset {
    id: "palette-cphase",
    operation: GateType::ControlledPhase,
    label: r"\phi",
    render_latex: true,
    subscript: None,
    tooltip: "Controlled phase",
};

pub const BLOCK_PRESET: GatePreset = GatePreset {
    id: "palette-block", operation: GateType::MultiQubit, label: "U",
    render_latex: false, subscript: None, tooltip: "Labeled block across connected wires",
};

pub const MEASUREMENT_PRESET: GatePreset = GatePreset { id: "palette-measurement", operation: GateType::Measurement, label: "M", render_latex: false, subscript: None, tooltip: "Measurement" };

pub const RESET_PRESET: GatePreset = GatePreset { id: "palette-reset", operation: GateType::Reset, label: r"|0\rangle", render_latex: true, subscript: None, tooltip: "Reset: restart the wire with a fresh state" };

pub const INTERACTION_PRESETS: [GatePreset; 3] = [
    GatePreset { id: "palette-rxx", operation: GateType::RXX, label: r"R_{XX}(\theta)", render_latex: true, subscript: Some("XX"), tooltip: "Rotation about XX" },
    GatePreset { id: "palette-ryy", operation: GateType::RYY, label: r"R_{YY}(\theta)", render_latex: true, subscript: Some("YY"), tooltip: "Rotation about YY" },
    GatePreset { id: "palette-rzz", operation: GateType::RZZ, label: r"R_{ZZ}(\theta)", render_latex: true, subscript: Some("ZZ"), tooltip: "Rotation about ZZ" },
];

/// A titled section of the gate palette.
pub struct PaletteGroup {
    pub title: &'static str,
    pub presets: Vec<&'static GatePreset>,
}

/// Presets kept out of the palette; loading and placing them elsewhere still works.
pub const HIDDEN_PALETTE_IDS: [&str; 1] = ["palette-i"];

/// Every palette entry, in display order, under its section heading.
pub fn palette_groups() -> Vec<PaletteGroup> {
    vec![
        PaletteGroup { title: "Single-qubit", presets: FIXED_PRESETS.iter().filter(|p| !HIDDEN_PALETTE_IDS.contains(&p.id)).collect() },
        PaletteGroup { title: "Rotations", presets: ROTATION_PRESETS.iter().collect() },
        PaletteGroup {
            title: "Multi-qubit",
            presets: [&CNOT_PRESET, &CZ_PRESET, &SWAP_PRESET, &CONTROLLED_PHASE_PRESET]
                .into_iter()
                .chain(INTERACTION_PRESETS.iter())
                .chain([&BLOCK_PRESET])
                .collect(),
        },
        PaletteGroup { title: "Measure and reset", presets: vec![&MEASUREMENT_PRESET, &RESET_PRESET] },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_preset_appears_exactly_once_in_the_palette_groups() {
        let mut expected: Vec<&str> = FIXED_PRESETS.iter().chain(ROTATION_PRESETS.iter()).chain(INTERACTION_PRESETS.iter())
            .map(|p| p.id)
            .filter(|id| !HIDDEN_PALETTE_IDS.contains(id))
            .chain([CNOT_PRESET.id, SWAP_PRESET.id, CZ_PRESET.id, CONTROLLED_PHASE_PRESET.id, BLOCK_PRESET.id, MEASUREMENT_PRESET.id, RESET_PRESET.id])
            .collect();
        let mut actual: Vec<&str> = palette_groups().iter().flat_map(|g| g.presets.iter().map(|p| p.id)).collect();
        assert_eq!(actual.iter().collect::<HashSet<_>>().len(), actual.len(), "duplicate palette entry");
        expected.sort();
        actual.sort();
        assert_eq!(actual, expected);
    }

    #[test]
    fn every_group_has_a_title_and_entries_have_tooltips() {
        for group in palette_groups() {
            assert!(!group.title.is_empty() && !group.presets.is_empty());
            assert!(group.presets.iter().all(|p| !p.tooltip.is_empty()));
        }
    }
}
