use gpui_kit::{Pixels, px};

// --- Global dimensions ---

pub const PADDING: Pixels = px(16.0);
/// Canvas margin above and below the circuit at 100% zoom.
pub const CANVAS_MARGIN_Y: f32 = 28.0;
/// Fraction of `CANVAS_MARGIN_Y` that scales with zoom: margin = base * (1 - w + w * zoom).
pub const CANVAS_MARGIN_Y_ZOOM_WEIGHT: f32 = 0.5;

/// Top and bottom canvas margin at `zoom`: grows gently with it, never below half the base.
pub fn canvas_margin_y(zoom: f32) -> Pixels {
    px((CANVAS_MARGIN_Y * (1.0 - CANVAS_MARGIN_Y_ZOOM_WEIGHT + CANVAS_MARGIN_Y_ZOOM_WEIGHT * zoom)).round())
}

pub const NUMBER_INPUT_WIDTH: Pixels = px(120.0);
/// Narrowest and widest the circuit name field in the title bar gets.
pub const TITLE_NAME_MIN_WIDTH: f32 = 110.0;
pub const TITLE_NAME_MAX_WIDTH: f32 = 340.0;
/// Font size, in rems, of the small `Input` (its `text_sm`); the measurement must match it.
pub const TITLE_NAME_FONT_REMS: f32 = 0.875;
/// Room around the text in the name field, tied to the small `Input`: 2 px border
/// + 16 px padding (8 each side) + 10 px reserved right margin + 2 px spare.
/// A different input size needs a different value.
pub const TITLE_NAME_EXTRA_WIDTH: f32 = 30.0;

/// Width of the name field for text that measures `text_width` pixels. Longer
/// names are clamped to the maximum and scroll inside the field.
pub fn title_name_width(text_width: f32) -> Pixels {
    px((text_width + TITLE_NAME_EXTRA_WIDTH).clamp(TITLE_NAME_MIN_WIDTH, TITLE_NAME_MAX_WIDTH).ceil())
}

// --- RootView panel sizes ---

pub mod root_view {
    use super::*;

    pub const RIGHT_PANEL_SIZE: Pixels = px(280.);
    pub const RIGHT_PANEL_MIN: Pixels = px(200.);  
    pub const RIGHT_PANEL_MAX: Pixels = px(400.);  

    pub const BOTTOM_PANEL_SIZE: Pixels = px(280.);
    pub const BOTTOM_PANEL_MIN: Pixels = px(SETTINGS_PANEL_MIN_WIDTH);
    pub const BOTTOM_PANEL_MAX: Pixels = px(420.);

    /// The settings tab headers are default-variant `TabBar` tabs at `text_sm`
    /// (14 px): each tab has 12 px of padding either side, with no gap between.
    pub const TAB_PADDING_X: f32 = 12.0;
    /// Estimated width per character of the header text at 14 px (a slight
    /// over-estimate for the proportional UI font, not measured at runtime).
    pub const TAB_CHAR_WIDTH: f32 = 7.0;
    /// Spare room so the headers never sit tight against the panel edge.
    pub const TAB_BAR_MARGIN: f32 = 12.0;
    /// Number of tab headers and their total character count
    /// ("Gate Settings" + "Circuit Settings").
    pub const TAB_COUNT: usize = 2;
    pub const TAB_LABEL_CHARS: usize = 13 + 16;

    /// Narrowest the settings panel can be while showing every tab header.
    pub const fn tab_bar_min_width(tabs: usize, label_chars: usize) -> f32 {
        (label_chars as f32) * TAB_CHAR_WIDTH + (tabs as f32) * 2.0 * TAB_PADDING_X + TAB_BAR_MARGIN
    }

    /// 203 + 48 + 12 = 263, rounded up to a multiple of 10.
    pub const SETTINGS_PANEL_MIN_WIDTH: f32 =
        (tab_bar_min_width(TAB_COUNT, TAB_LABEL_CHARS) / 10.0).ceil() * 10.0;
}


pub mod render_settings {
    pub const GATE_SIZE_MAX: f32 = 100.0;
    pub const GATE_SIZE_MIN: f32 = 10.0;
    pub const GATE_SIZE_INCREMENT: f32 = 5.0;

    pub const GATE_LABEL_FONT_SIZE_MIN: f32 = 6.0;
    pub const GATE_LABEL_FONT_SIZE_MAX: f32 = 72.0;
    pub const GATE_LABEL_FONT_SIZE_INCREMENT: f32 = 1.0;

    pub const LINE_THICKNESS_MAX: f32 = 5.0;
    pub const LINE_THICKNESS_MIN: f32 = 0.1;
    pub const LINE_THICKENSS_INCREMENT: f32 = 0.5;

    pub const CORNER_RADIUS_MAX: f32 = 50.0;
    pub const CORNER_RADIUS_MIN: f32 = 0.0;
    pub const CORNER_RADIUS_INCREMENT: f32 = 1.0;

    pub const ROW_GAP_MAX: f32 = 20.0;
    pub const ROW_GAP_MIN: f32 = 1.0;
    pub const ROW_GAP_INCREMENT: f32 = 1.0;

    pub const COLUMN_GAP_MAX: f32 = 20.0;
    pub const COLUMN_GAP_MIN: f32 = 6.0;
    /// Older projects may retain gaps below the current editing minimum.
    pub const COLUMN_GAP_LEGACY_MIN: f32 = 1.0;
    pub const COLUMN_GAP_INCREMENT: f32 = 1.0;
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_panel_fits_tab_headers() {
        use root_view::*;
        assert!(SETTINGS_PANEL_MIN_WIDTH >= tab_bar_min_width(TAB_COUNT, TAB_LABEL_CHARS));
        assert_eq!(SETTINGS_PANEL_MIN_WIDTH, 270.0);
        assert!(BOTTOM_PANEL_MIN <= BOTTOM_PANEL_SIZE && BOTTOM_PANEL_SIZE < BOTTOM_PANEL_MAX);
        assert_eq!(
            TAB_LABEL_CHARS,
            crate::utils::constants::root_view::GATE_SETTINGS.len() + crate::utils::constants::root_view::CIRCUIT_SETTINGS.len()
        );
    }

    #[test]
    fn name_width_follows_text_within_limits() {
        assert_eq!(title_name_width(0.0), px(TITLE_NAME_MIN_WIDTH));
        assert_eq!(title_name_width(150.0), px(180.0));
        assert!(title_name_width(151.0) > title_name_width(150.0));
        assert_eq!(title_name_width(10_000.0), px(TITLE_NAME_MAX_WIDTH));
    }

    #[test]
    fn vertical_margin_grows_gently_with_zoom() {
        assert_eq!(canvas_margin_y(1.0), px(CANVAS_MARGIN_Y));
        assert!(canvas_margin_y(0.25) < canvas_margin_y(1.0));
        assert!(canvas_margin_y(4.0) > canvas_margin_y(1.0));
        assert!(canvas_margin_y(4.0) < px(CANVAS_MARGIN_Y * 4.0));
        assert!(canvas_margin_y(0.25) > px(CANVAS_MARGIN_Y / 2.0 - 1.0));
    }
}
