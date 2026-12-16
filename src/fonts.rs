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

/// Label shown for `family` in the font chooser.
pub fn choice_label(family: &str) -> String {
    if is_bundled(family) { format!("{family} (bundled)") } else { family.to_string() }
}

/// The families offered in the font chooser, given the names GPUI reports as
/// installed: the bundled family first, then the rest sorted
/// case-insensitively, without duplicates and without names starting with '.'
/// (system UI faces) or a second copy of the bundled family.
pub fn selectable_families_from(installed: Vec<String>) -> Vec<String> {
    let mut names: Vec<String> =
        installed.into_iter().filter(|name| !name.starts_with('.') && !is_bundled(name)).collect();
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    let mut families = vec![BUNDLED_FAMILY.to_string()];
    families.extend(names);
    families
}

/// The families offered in the font chooser on this machine.
pub fn selectable_families(text_system: &TextSystem) -> Vec<String> {
    selectable_families_from(text_system.all_font_names())
}

/// The muted line shown under the font chooser when the saved family is not
/// available, or `None` when it is.
pub fn fallback_notice(name: &str, available: bool) -> Option<String> {
    (!available).then(|| format!("{name} is not installed; using {BUNDLED_FAMILY}."))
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

    #[test]
    fn selectable_families_lists_inter_first_then_sorted_unique_names() {
        let installed = vec![
            "Helvetica".to_string(),
            ".SF NS".to_string(),
            "arial".to_string(),
            "Inter".to_string(),
            "Arial".to_string(),
            "Arial".to_string(),
            "zapf dingbats".to_string(),
            ".AppleSystemUIFont".to_string(),
        ];
        assert_eq!(
            selectable_families_from(installed),
            ["Inter", "Arial", "Helvetica", "zapf dingbats"],
        );
        assert_eq!(selectable_families_from(Vec::new()), ["Inter"]);
    }

    #[test]
    fn choice_labels_mark_the_bundled_family() {
        assert_eq!(choice_label(BUNDLED_FAMILY), "Inter (bundled)");
        assert_eq!(choice_label("Georgia"), "Georgia");
    }

    #[test]
    fn fallback_notice_names_the_missing_family_only_when_unavailable() {
        assert_eq!(fallback_notice("Georgia", true), None);
        assert_eq!(
            fallback_notice("Georgia", false).as_deref(),
            Some("Georgia is not installed; using Inter."),
        );
    }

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
