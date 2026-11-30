#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateType {
    Hadamard,
    SingleQubit,
    TwoQubit,
    CNOT,
    Toffoli,
    MultiQubit,
    Measurement,
    Reset,
}
impl GateType {
    /// Label a newly placed gate of this operation starts with.
    pub fn default_label(&self) -> &'static str {
        match self {
            Self::Hadamard => "H",
            Self::SingleQubit => "U",
            Self::TwoQubit => "U",
            Self::CNOT => "CX",
            Self::Toffoli => "CCX",
            Self::MultiQubit => "U",
            Self::Measurement => "M",
            Self::Reset => "|0>",
        }
    }

    /// Whether the user may change the gate's label.
    pub fn label_editable(&self) -> bool {
        !matches!(self, Self::Hadamard)
    }

    /// Human-readable name for the inspector.
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Hadamard => "Hadamard (H)",
            Self::SingleQubit => "Custom single-qubit gate",
            Self::TwoQubit => "Two-qubit gate",
            Self::CNOT => "CNOT",
            Self::Toffoli => "Toffoli",
            Self::MultiQubit => "Multi-qubit gate",
            Self::Measurement => "Measurement",
            Self::Reset => "Reset",
        }
    }

    pub fn accepts_operand_count(&self, count: usize) -> bool {
        match self {
            Self::Hadamard | Self::SingleQubit | Self::Measurement | Self::Reset => count == 1,
            Self::TwoQubit | Self::CNOT => count == 2,
            Self::Toffoli => count == 3,
            Self::MultiQubit => count >= 2,
        }
    }
}
