//! Fonts shipped inside the binary. See THIRD_PARTY_FONTS.md for licences.

use std::{borrow::Cow, sync::OnceLock};

use anyhow::Result;
use gpui_kit::{TextStyle, TextSystem};

/// Family name of the bundled text font.
pub const BUNDLED_FAMILY: &str = "Inter";

/// Raw OpenType data for the bundled Inter Regular face.
pub fn bundled_font_data() -> &'static [u8] {
    include_bytes!("assets/fonts/Inter-Regular.otf")
}

/// Register the bundled fonts with GPUI's text system. Call once at startup,
/// before any font list is read: the installed families are read on first use
/// and cached.
pub fn register_bundled(text_system: &TextSystem) -> Result<()> {
    text_system.add_fonts(vec![Cow::Borrowed(bundled_font_data())])
}

/// Whether `family` names the bundled font, ignoring ASCII case.
pub fn is_bundled(family: &str) -> bool {
    family.eq_ignore_ascii_case(BUNDLED_FAMILY)
}

/// The installed family names reported by GPUI, read once and then reused, so
/// the canvas does not query the platform on every render. Fonts installed
/// while the app is running do not appear until it restarts.
fn installed_families(text_system: &TextSystem) -> &'static [String] {
    static INSTALLED: OnceLock<Vec<String>> = OnceLock::new();
    INSTALLED.get_or_init(|| text_system.all_font_names())
}

/// The spelling of `family` that can be drawn, given the `installed` family
/// names: the bundled family, or an installed family matched without regard to
/// case (so "arial" resolves to "Arial"). `None` when neither matches.
pub fn resolve_in(family: &str, installed: &[String]) -> Option<String> {
    if is_bundled(family) {
        return Some(BUNDLED_FAMILY.to_string());
    }
    let wanted = family.to_lowercase();
    installed
        .iter()
        .find(|name| name.to_lowercase() == wanted)
        .cloned()
}

/// The spelling of `family` that can be drawn on this machine, or `None`.
pub fn canonical_family(family: &str, text_system: &TextSystem) -> Option<String> {
    resolve_in(family, installed_families(text_system))
}

/// Whether `family` can be drawn on this machine: the bundled font, or an
/// installed family known to GPUI's text system.
pub fn available(family: &str, text_system: &TextSystem) -> bool {
    canonical_family(family, text_system).is_some()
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
    selectable_families_from(installed_families(text_system).to_vec())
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
    let family = canonical_family(requested, text_system).unwrap_or_else(|| BUNDLED_FAMILY.to_string());
    style.font_family = family.into();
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
    fn family_matching_ignores_case_and_returns_the_installed_spelling() {
        let installed = vec!["Arial".to_string(), "Georgia".to_string()];
        assert_eq!(resolve_in("arial", &installed).as_deref(), Some("Arial"));
        assert_eq!(resolve_in("GEORGIA", &installed).as_deref(), Some("Georgia"));
        assert_eq!(resolve_in("inter", &installed).as_deref(), Some(BUNDLED_FAMILY));
        assert_eq!(resolve_in("Comic Sans", &installed), None);
        assert!(is_bundled("INTER"));
        assert_eq!(selectable_families_from(vec!["inter".to_string(), "Arial".to_string()]), ["Inter", "Arial"]);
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
            assert!(available("inter", &text_system));
            assert_eq!(figure_text_style(&base, "Not A Real Font Family", &text_system).font_family, BUNDLED_FAMILY);
            assert_eq!(figure_text_style(&base, BUNDLED_FAMILY, &text_system).font_family, BUNDLED_FAMILY);
            if let Some(installed) = text_system.all_font_names().into_iter().find(|name| !name.starts_with('.')) {
                assert_eq!(figure_text_style(&base, &installed, &text_system).font_family, installed.as_str());
            }
        });
    }
}
