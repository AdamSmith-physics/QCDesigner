

pub mod render_settings {
    pub const GATE_SIZE: f32 = 40.0;
    /// Family name of the bundled text font used for plain-text labels.
    pub const TEXT_FONT: &str = "Inter";
    /// Plain text uses logical pixels and LaTeX is typeset at the same size in points.
    pub const GATE_LABEL_FONT_SIZE: f32 = 16.0;
    pub const WIRE_LABEL_FONT_SIZE: f32 = 16.0;
    pub const LINE_THICKNESS: f32 = 2.0;
    pub const CORNER_RADIUS: f32 = 4.0;
    pub const ROW_GAP: f32 = 8.0;
    pub const COLUMN_GAP: f32 = 8.0;
}