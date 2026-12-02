#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateType {
    SingleQubit,
    TwoQubit,
    #[serde(rename = "cnot")]
    CNOT,
    Toffoli,
    Swap,
    MultiQubit,
    Measurement,
    Reset,
}
impl GateType {
    /// Human-readable name for the inspector.
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::SingleQubit => "Single-qubit gate",
            Self::TwoQubit => "Two-qubit gate",
            Self::CNOT => "CNOT",
            Self::Toffoli => "Toffoli",
            Self::Swap => "SWAP",
            Self::MultiQubit => "Multi-qubit gate",
            Self::Measurement => "Measurement",
            Self::Reset => "Reset",
        }
    }

    pub fn accepts_operand_count(&self, count: usize) -> bool {
        match self {
            Self::SingleQubit | Self::Measurement | Self::Reset => count == 1,
            Self::TwoQubit | Self::CNOT | Self::Swap => count == 2,
            Self::Toffoli => count == 3,
            Self::MultiQubit => count >= 2,
        }
    }
}

/// How a SWAP is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwapStyle {
    /// A cross on each wire joined by a connector.
    #[default]
    Cross,
    /// The two wires trade places along crossing splines.
    Crossing,
}
