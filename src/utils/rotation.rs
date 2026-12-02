/// Axis of a single-qubit rotation gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotationAxis {
    X,
    Y,
    Z,
}

impl RotationAxis {
    pub fn letter(self) -> char {
        match self {
            Self::X => 'x',
            Self::Y => 'y',
            Self::Z => 'z',
        }
    }
}

/// Parameter of a rotation gate. The angle is free text so symbolic values
/// such as `θ` or `\pi/4` work; it is never evaluated.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rotation {
    pub axis: RotationAxis,
    pub angle: String,
}

impl Rotation {
    pub const DEFAULT_ANGLE: &'static str = "θ";

    pub fn new(axis: RotationAxis) -> Self {
        Self { axis, angle: Self::DEFAULT_ANGLE.to_string() }
    }

    /// The LaTeX label generated from the axis and angle, e.g. `R_x(θ)`.
    pub fn label(&self) -> String {
        format!("R_{}({})", self.axis.letter(), self.angle)
    }
}
