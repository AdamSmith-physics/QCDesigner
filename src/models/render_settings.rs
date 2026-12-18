use crate::utils::defaults::render_settings as defaults;
use crate::utils::dimensions::render_settings as dimensions;

// --- End of imports ---


/// Settings for circuit-level rendering. 
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RenderSettings {
    pub gate_size: f32,
    #[serde(default = "default_gate_label_font_size")]
    gate_label_font_size: f32,
    pub line_thickness: f32,
    pub corner_radius: f32,
    pub row_gap: f32,
    pub column_gap: f32,
    /// Editor view scale. Always 1.0 in documents and exports; only the canvas
    /// uses `scaled` to obtain a zoomed copy, so it is never saved.
    #[serde(skip, default = "unit_zoom")]
    zoom: f32,
}

fn unit_zoom() -> f32 {
    1.0
}

fn default_gate_label_font_size() -> f32 {
    defaults::GATE_LABEL_FONT_SIZE
}

impl RenderSettings {
    pub fn new(gate_size: f32, line_thickness: f32, corner_radius:f32, row_gap: f32, column_gap: f32) -> Self {
        Self {
            gate_size: gate_size,
            gate_label_font_size: defaults::GATE_LABEL_FONT_SIZE,
            line_thickness: line_thickness,
            corner_radius: corner_radius,
            row_gap: row_gap,
            column_gap: column_gap,
            zoom: 1.0,
        }
    }

    /// The view scale these settings were produced for (1.0 unless `scaled`).
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// A copy with every dimension multiplied by `zoom`, for drawing the editor canvas.
    pub fn scaled(&self, zoom: f32) -> Self {
        Self {
            gate_size: self.gate_size * zoom,
            gate_label_font_size: self.gate_label_font_size * zoom,
            line_thickness: self.line_thickness * zoom,
            corner_radius: self.corner_radius * zoom,
            row_gap: self.row_gap * zoom,
            column_gap: self.column_gap * zoom,
            zoom: self.zoom * zoom,
        }
    }

    
    // --- Gate size management ---
    
    pub fn set_gate_size(&mut self, value: f32) {
        if value <= dimensions::GATE_SIZE_MAX && value >= dimensions::GATE_SIZE_MIN {
            self.gate_size = value;
        }
    }

    pub fn increase_gate_size(&mut self) {
        if self.gate_size + dimensions::GATE_SIZE_INCREMENT <= dimensions::GATE_SIZE_MAX {
            self.gate_size = self.gate_size + dimensions::GATE_SIZE_INCREMENT;
        }
    }

    pub fn decrease_gate_size(&mut self) {
        if self.gate_size - dimensions::GATE_SIZE_INCREMENT >= dimensions::GATE_SIZE_MIN {
            self.gate_size = self.gate_size - dimensions::GATE_SIZE_INCREMENT;
        }
    }

    pub fn gate_label_font_size(&self) -> f32 {
        self.gate_label_font_size
    }

    pub(super) fn set_gate_label_font_size(&mut self, value: f32) {
        if (dimensions::GATE_LABEL_FONT_SIZE_MIN..=dimensions::GATE_LABEL_FONT_SIZE_MAX).contains(&value) {
            self.gate_label_font_size = value;
        }
    }

    // --- Line thickeness management ---

    pub fn set_line_thickness(&mut self, value: f32) {
        if value <= dimensions::LINE_THICKNESS_MAX && value >= dimensions::LINE_THICKNESS_MIN {
            self.line_thickness = value;
        }
    }

    pub fn increase_line_thickness(&mut self) {
        if self.line_thickness + dimensions::LINE_THICKENSS_INCREMENT <= dimensions::LINE_THICKNESS_MAX {
            self.line_thickness = self.line_thickness + dimensions::LINE_THICKENSS_INCREMENT;
        }
    }

    pub fn decrease_line_thickness(&mut self) {
        if self.line_thickness - dimensions::LINE_THICKENSS_INCREMENT >= dimensions::LINE_THICKNESS_MIN {
            self.line_thickness = self.line_thickness - dimensions::LINE_THICKENSS_INCREMENT;
        }
    }

    // --- Corner radius management ---

    pub fn set_corner_radius(&mut self, value: f32) {
        if value <= dimensions::CORNER_RADIUS_MAX && value >= dimensions::CORNER_RADIUS_MIN {
            self.corner_radius = value;
        }
    }

    pub fn increase_corner_radius(&mut self) {
        if self.corner_radius + dimensions::CORNER_RADIUS_INCREMENT <= dimensions::CORNER_RADIUS_MAX {
            self.corner_radius = self.corner_radius + dimensions::CORNER_RADIUS_INCREMENT;
        }
    }

    pub fn decrease_corner_radius(&mut self) {
        if self.corner_radius - dimensions::CORNER_RADIUS_INCREMENT >= dimensions::CORNER_RADIUS_MIN {
            self.corner_radius = self.corner_radius - dimensions::CORNER_RADIUS_INCREMENT;
        }
    }

    // --- Row gap management ---

    pub fn set_row_gap(&mut self, value: f32) {
        if value <= dimensions::ROW_GAP_MAX && value >= dimensions::ROW_GAP_MIN {
            self.row_gap = value;
        }
    }

    pub fn increase_row_gap(&mut self) {
        if self.row_gap + dimensions::ROW_GAP_INCREMENT <= dimensions::ROW_GAP_MAX {
            self.row_gap = self.row_gap + dimensions::ROW_GAP_INCREMENT;
        }
    }

    pub fn decrease_row_gap(&mut self) {
        if self.row_gap - dimensions::ROW_GAP_INCREMENT >= dimensions::ROW_GAP_MIN {
            self.row_gap = self.row_gap - dimensions::ROW_GAP_INCREMENT;
        }
    }

    // --- Column gap management ---

    pub fn set_column_gap(&mut self, value: f32) {
        if value <= dimensions::COLUMN_GAP_MAX && value >= dimensions::COLUMN_GAP_MIN {
            self.column_gap = value;
        }
    }

    pub fn increase_column_gap(&mut self) {
        if self.column_gap + dimensions::COLUMN_GAP_INCREMENT <= dimensions::COLUMN_GAP_MAX {
            self.column_gap = (self.column_gap + dimensions::COLUMN_GAP_INCREMENT).max(dimensions::COLUMN_GAP_MIN);
        }
    }

    pub fn decrease_column_gap(&mut self) {
        if self.column_gap - dimensions::COLUMN_GAP_INCREMENT >= dimensions::COLUMN_GAP_MIN {
            self.column_gap = self.column_gap - dimensions::COLUMN_GAP_INCREMENT;
        }
    }
    
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self::new(
            defaults::GATE_SIZE,
            defaults::LINE_THICKNESS,
            defaults::CORNER_RADIUS,
            defaults::ROW_GAP,
            defaults::COLUMN_GAP,
        )
    }
}
#[cfg(test)]
mod column_gap_tests {
    use super::*;

    #[test]
    fn edits_enforce_minimum_and_legacy_steps_are_predictable() {
        let mut settings = RenderSettings::default();
        assert_eq!(settings.column_gap, 8.0);
        settings.set_column_gap(5.0);
        assert_eq!(settings.column_gap, 8.0);
        settings.set_column_gap(6.0);
        settings.decrease_column_gap();
        assert_eq!(settings.column_gap, 6.0);
        for legacy in 1..=5 {
            settings.column_gap = legacy as f32;
            settings.decrease_column_gap();
            assert_eq!(settings.column_gap, legacy as f32);
            settings.increase_column_gap();
            assert_eq!(settings.column_gap, 6.0);
        }
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::*;

    #[test]
    fn unit_zoom_is_the_identity_and_zoom_is_not_serialized() {
        let settings = RenderSettings::default();
        assert_eq!(settings.scaled(1.0), settings);
        let scaled = settings.scaled(2.0);
        assert_eq!(scaled.gate_size, settings.gate_size * 2.0);
        assert_eq!(scaled.gate_label_font_size(), settings.gate_label_font_size() * 2.0);
        assert_eq!(scaled.zoom(), 2.0);
        assert!(!serde_json::to_string(&scaled).unwrap().contains("zoom"));
        let back: RenderSettings = serde_json::from_str(&serde_json::to_string(&scaled).unwrap()).unwrap();
        assert_eq!(back.zoom(), 1.0);
    }
}
