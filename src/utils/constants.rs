use gpui_kit::{Hsla, px, Point, BoxShadow};

pub mod titlebar {
    pub const TITLE_PLACEHOLDER: &str = "Circuit Title";
    pub const EXPORT_LABEL: &str = "Export";
    pub const EXPORT_SVG_LABEL: &str = "SVG";
    pub const EXPORT_LATEX_LABEL: &str = "LaTeX (Quantikz)";
}


pub mod root_view {
    pub const GATE_SETTINGS: &str = "Gate Settings";
    pub const CIRCUIT_SETTINGS: &str = "Circuit Settings";
}


pub mod gate_selector {
    pub const PANEL_TITLE: &str = "Gate Palette";
    /// Palette boxes use fixed styling, independent of the figure's render settings.
    pub const BOX_SIZE: f32 = 40.0;
    pub const BOX_BORDER_WIDTH: f32 = 1.5;
    pub const BOX_CORNER_RADIUS: f32 = 4.0;
    /// Border, label and glyph colour of a disabled entry, drawn at full opacity
    /// so overlapping glyph strokes don't darken.
    pub const DISABLED_FG: super::Hsla = super::Hsla { h: 0., s: 0., l: 0.78, a: 1.0 };
    /// Font size of the axis subscript on a rotation's palette box.
    pub const SUBSCRIPT_FONT_SIZE: f32 = 11.0;
    /// Palette CNOT glyph, in the 40 px box's coordinates.
    pub const CNOT_GLYPH_CONTROL_Y: f32 = 11.0;
    pub const CNOT_GLYPH_CONTROL_RADIUS: f32 = 3.0;
    pub const CNOT_GLYPH_TARGET_Y: f32 = 26.0;
    pub const CNOT_GLYPH_TARGET_RADIUS: f32 = 6.5;
    pub const CNOT_UNAVAILABLE: &str = "CNOT needs a free wire directly above or below";
    pub const SWAP_UNAVAILABLE: &str = "SWAP needs a free wire directly above or below";
    /// Palette SWAP glyph, in the 40 px box's coordinates: crosses at these y values.
    pub const SWAP_GLYPH_TOP_Y: f32 = 11.0;
    pub const SWAP_GLYPH_BOTTOM_Y: f32 = 29.0;
    pub const SWAP_GLYPH_HALF_EXTENT: f32 = 3.8;
    pub const CZ_UNAVAILABLE: &str = "CZ needs a free wire directly above or below";
    pub const CONTROLLED_PHASE_UNAVAILABLE: &str = "Controlled phase needs a free wire directly above or below";
    pub const INTERACTION_UNAVAILABLE: &str = "Interaction rotation needs a free wire directly above or below";
    pub const BLOCK_UNAVAILABLE: &str = "Block needs a free wire directly above or below";
    /// Palette CZ glyph, in the 40 px box's coordinates: dots at these y values.
    pub const CZ_GLYPH_TOP_Y: f32 = 11.0;
    pub const CZ_GLYPH_BOTTOM_Y: f32 = 29.0;
    pub const CZ_GLYPH_DOT_RADIUS: f32 = 3.0;
    /// Palette controlled-phase glyph: the dot's y, and the small box's
    /// left, top, width and height, in the 40 px box's coordinates.
    pub const CPHASE_GLYPH_DOT_Y: f32 = 10.0;
    pub const CPHASE_GLYPH_BOX_LEFT: f32 = 11.0;
    pub const CPHASE_GLYPH_BOX_TOP: f32 = 18.0;
    pub const CPHASE_GLYPH_BOX_WIDTH: f32 = 18.0;
    pub const CPHASE_GLYPH_BOX_HEIGHT: f32 = 16.0;
    pub const NO_PENDING_HINT: &str = "Click an empty cell to place a gate";
    pub const PENDING_HINT: &str = "Choose a gate for the marked cell";
}


pub mod pending_cell {
    use super::Hsla;

    // Faint blue marker for the pending cell's add-gate button.
    pub const BG: Hsla = Hsla { h: 0.625, s: 0.73, l: 0.57, a: 0.12 };
    pub const BORDER: Hsla = Hsla { h: 0.625, s: 0.73, l: 0.57, a: 0.6 };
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

    /// Font size of gate labels in logical px, for plain text and LaTeX alike.
    /// The single source of truth until a user setting replaces it (#26).
    /// LaTeX is typeset at this many pt, and `LatexLabel` draws 1 pt as 1 px,
    /// so both kinds of label come out the same size. It matches the theme's
    /// default 16 px text that plain labels used to inherit.
    pub const LABEL_FONT_SIZE: f32 = 16.0;

    // Colours used by gate_button — fixed regardless of theme.
    pub const BUTTON_BG: Hsla = Hsla { h: 0., s: 0., l: 1.0,  a: 1.0 }; // white
    pub const BUTTON_FG: Hsla = Hsla { h: 0., s: 0., l: 0.0,  a: 1.0 }; // black
    pub const BUTTON_SELECTED: Hsla = Hsla { h: 0.625, s: 0.73, l: 0.57,  a: 1.0 };
    /// Hover lift for gate boxes, CNOTs and palette entries.
    pub const BOX_SHADOW: BoxShadow = BoxShadow {
        color: Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.3 },
        offset: Point { x: px(0.0), y: px(1.0) },
        blur_radius: px(2.0),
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
