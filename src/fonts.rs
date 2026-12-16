//! Fonts shipped inside the binary. See THIRD_PARTY_FONTS.md for licences.

use gpui_kit::{TextStyle, TextSystem};

/// Family name of the bundled text font.
pub const BUNDLED_FAMILY: &str = "Inter";

/// Raw OpenType data for the bundled Inter Regular face.
pub fn bundled_font_data() -> &'static [u8] {
    include_bytes!("assets/fonts/Inter-Regular.otf")
}

/// Whether `family` names the bundled font.
pub fn is_bundled(family: &str) -> bool {
    family == BUNDLED_FAMILY
}

/// Whether `family` can be drawn on this machine: the bundled font, or an
/// installed family known to GPUI's text system.
pub fn available(family: &str, text_system: &TextSystem) -> bool {
    is_bundled(family) || text_system.all_font_names().iter().any(|name| name == family)
}

/// `base` with its family set to `requested` when that family is available,
/// otherwise to the bundled font, so figure text is measured and drawn in the
/// same family.
pub fn figure_text_style(base: &TextStyle, requested: &str, text_system: &TextSystem) -> TextStyle {
    let mut style = base.clone();
    let family = if available(requested, text_system) { requested } else { BUNDLED_FAMILY };
    style.font_family = family.to_string().into();
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn figure_text_style_keeps_available_families_and_falls_back_to_inter(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let base = TextStyle::default();
            let text_system = cx.text_system().clone();
            assert!(available(BUNDLED_FAMILY, &text_system));
            assert_eq!(figure_text_style(&base, "Not A Real Font Family", &text_system).font_family, BUNDLED_FAMILY);
            assert_eq!(figure_text_style(&base, BUNDLED_FAMILY, &text_system).font_family, BUNDLED_FAMILY);
            if let Some(installed) = text_system.all_font_names().into_iter().find(|name| !name.starts_with('.')) {
                assert_eq!(figure_text_style(&base, &installed, &text_system).font_family, installed.as_str());
            }
        });
    }
}
