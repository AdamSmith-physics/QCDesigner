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
    #[serde(rename = "cz")]
    CZ,
    ControlledPhase,
    RXX,
    RYY,
    RZZ,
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
            Self::CZ => "CZ",
            Self::ControlledPhase => "Controlled phase",
            Self::RXX => "RXX",
            Self::RYY => "RYY",
            Self::RZZ => "RZZ",
            Self::MultiQubit => "Multi-qubit gate",
            Self::Measurement => "Measurement",
            Self::Reset => "Reset",
        }
    }

    /// Two distinct wires joined by a connector: SWAP and CZ (symmetric, so
    /// order carries no meaning) and controlled phase (control first, then target).
    pub fn is_wire_pair(&self) -> bool {
        matches!(self, Self::Swap | Self::CZ | Self::ControlledPhase | Self::RXX | Self::RYY | Self::RZZ)
    }

    /// Drawn as a spanning element (dots, crosses or a control joined to a
    /// gate box) rather than a plain gate box.
    pub fn is_symbol(&self) -> bool {
        matches!(self, Self::Swap | Self::CZ | Self::ControlledPhase | Self::CNOT)
    }

    /// Every gate can depend on a measured bit; measurements and Resets are
    /// operations rather than gates.
    pub fn can_be_conditioned(&self) -> bool {
        !matches!(self, Self::Measurement | Self::Reset)
    }

    /// Whether quantum controls can be added. A CNOT has its own controls, and
    /// measurements and Resets are operations rather than gates.
    pub fn can_take_controls(&self) -> bool {
        !matches!(self, Self::CNOT | Self::Toffoli | Self::Measurement | Self::Reset)
    }

    pub fn is_interaction_rotation(&self) -> bool {
        matches!(self, Self::RXX | Self::RYY | Self::RZZ)
    }

    pub fn has_connection_style(&self) -> bool {
        self.is_interaction_rotation() || matches!(self, Self::MultiQubit)
    }

    pub fn accepts_operand_count(&self, count: usize) -> bool {
        match self {
            Self::SingleQubit | Self::Measurement | Self::Reset => count == 1,
            Self::TwoQubit | Self::CNOT | Self::Swap | Self::CZ | Self::ControlledPhase | Self::RXX | Self::RYY | Self::RZZ => count == 2,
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

/// How a labeled spanning box meets its operand wires and wires passing through it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStyle {
    /// Leave visible breaks in passing wires on both sides of the box.
    #[default]
    WireBreaks,
    /// Mark operand wires with semicircular tabs at each side of the box.
    ConnectionMarkers,
}

/// How a routed measurement's connector ends on its destination wire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultStyle {
    /// The connector ends in an arrowhead on the destination wire.
    #[default]
    Arrow,
    /// The rails merge into the destination wire.
    Join,
}

/// What a measurement does to its own wire after the meter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeterOutput {
    /// The wire stays quantum.
    #[default]
    Quantum,
    /// The rest of the wire is classical.
    Classical,
    /// The quantum wire ends here. Nothing is drawn after the meter until a Reset.
    End,
}

/// What a wire holds in one column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireState {
    Quantum,
    Classical,
    /// Not drawn: the wire has ended and no Reset has restarted it yet.
    Inactive,
}
