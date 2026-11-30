#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateType {
    SingleQubit,
    TwoQubit,
    CNOT,
    Toffoli,
    MultiQubit,
    Measurement,
    Reset,
}
impl GateType {
    pub fn accepts_operand_count(&self, count: usize) -> bool {
        match self {
            Self::SingleQubit | Self::Measurement | Self::Reset => count == 1,
            Self::TwoQubit | Self::CNOT => count == 2,
            Self::Toffoli => count == 3,
            Self::MultiQubit => count >= 2,
        }
    }
}
