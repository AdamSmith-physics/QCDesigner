use gpui_kit::{Hsla, px, Point, BoxShadow};

pub mod titlebar {
    pub const TITLE_PLACEHOLDER: &str = "Circuit Title";
    pub const EXPORT_LABEL: &str = "Export";
}


pub mod root_view {
    pub const GATE_SETTINGS: &str = "Gate Settings";
    pub const CIRCUIT_SETTINGS: &str = "Circuit Settings";
}


pub mod gate_selector {
    pub const PANEL_TITLE: &str = "Gate Palette";
    pub const NO_PENDING_HINT: &str = "Click an empty cell to place a gate";
    pub const PENDING_HINT: &str = "Choose a gate for the highlighted cell";
}


pub mod pending_cell {
    use super::Hsla;

    /// Tint for the pending cell's wire and column.
    pub const HIGHLIGHT: Hsla = Hsla { h: 0.625, s: 0.73, l: 0.57, a: 0.18 };
}


pub mod add_gate_button {
    use super::*;

    // Colours used by gate_button — fixed regardless of theme.
    pub const BUTTON_BG: Hsla = Hsla { h: 0., s: 0., l: 1.0,  a: 0.95 }; // white
    pub const BUTTON_FG: Hsla = Hsla { h: 0., s: 0., l: 0.65, a: 1. };   // mid-grey
    
    pub const OPACITY_IDLE:  f32 = 0.05;
    pub const OPACITY_HOVER: f32 = 1.0;
    
    // Cross proportions relative to button_size.
    pub const CROSS_ARM_FRAC:       f32 = 0.50; // total arm length  (50 % of button)
    pub const CROSS_THICKNESS_FRAC: f32 = 0.05; // bar thickness     ( 5 % of button)
}


pub mod gate_button {
    use super::*;

    /// Font size (logical px / pt) used when rendering a gate's label as LaTeX.
    pub const LATEX_FONT_SIZE: f32 = 20.0;

    // Colours used by gate_button — fixed regardless of theme.
    pub const BUTTON_BG: Hsla = Hsla { h: 0., s: 0., l: 1.0,  a: 1.0 }; // white
    pub const BUTTON_FG: Hsla = Hsla { h: 0., s: 0., l: 0.0,  a: 1.0 }; // black
    pub const BUTTON_SELECTED: Hsla = Hsla { h: 0.625, s: 0.73, l: 0.57,  a: 1.0 };
    pub const BOX_SHADOW: BoxShadow = BoxShadow {
        color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 1.0 },
        offset: Point { x: px(0.0), y: px(1.0) },
        blur_radius: px(3.0),
        spread_radius: px(0.0),
        inset: false,
    };
    pub const BOX_BORDER: BoxShadow = BoxShadow {
        color: BUTTON_SELECTED,
        offset: Point { x: px(0.0), y: px(0.0) },
        blur_radius: px(0.0),
        spread_radius: px(1.0),
        inset: false,
    };
}