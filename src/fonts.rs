//! Fonts shipped inside the binary, and the figure text font chooser. See THIRD_PARTY_FONTS.md for licences.

use std::{borrow::Cow, sync::{Arc, OnceLock}};

use anyhow::Result;
use gpui_kit::{TextStyle, TextSystem};

/// A font file compiled into the binary.
pub struct BundledFont {
    /// Family name as stored in the font's name table. Saved projects record this name.
    pub family: &'static str,
    /// Name shown in the font chooser.
    pub label: &'static str,
    /// What the font is styled after. Kept with the table as documentation of each choice.
    #[allow(dead_code)]
    pub description: &'static str,
    /// Whether the face is a serif design. Decides the generic family in SVG
    /// output, so viewers without the font fall back to a matching style.
    pub serif: bool,
    /// OpenType data for the regular face.
    pub data: &'static [u8],
}

/// Every bundled font, in the order the font chooser lists them.
pub const BUNDLED_FONTS: &[BundledFont] = &[
    BundledFont {
        family: "NewComputerModern10",
        label: "New Computer Modern",
        description: "LaTeX default serif",
        serif: true,
        data: include_bytes!("assets/fonts/NewCM10-Regular.otf"),
    },
    BundledFont {
        family: "NewComputerModernSans10",
        label: "New Computer Modern Sans",
        description: "LaTeX default sans-serif",
        serif: false,
        data: include_bytes!("assets/fonts/NewCMSans10-Regular.otf"),
    },
    BundledFont {
        family: "TeX Gyre Heros",
        label: "TeX Gyre Heros",
        description: "Helvetica-style",
        serif: false,
        data: include_bytes!("assets/fonts/texgyreheros-regular.otf"),
    },
    BundledFont {
        family: "TeX Gyre Termes",
        label: "TeX Gyre Termes",
        description: "Times-style",
        serif: true,
        data: include_bytes!("assets/fonts/texgyretermes-regular.otf"),
    },
    BundledFont {
        family: "TeX Gyre Pagella",
        label: "TeX Gyre Pagella",
        description: "Palatino-style",
        serif: true,
        data: include_bytes!("assets/fonts/texgyrepagella-regular.otf"),
    },
    BundledFont {
        family: "Inter",
        label: "Inter",
        description: "open sans-serif",
        serif: false,
        data: include_bytes!("assets/fonts/Inter-Regular.otf"),
    },
];

/// Family of the default figure text font: LaTeX's default serif. It is the
/// family name from the font file, which is what GPUI and fontdb match on.
pub const DEFAULT_FAMILY: &str = "NewComputerModern10";

/// Family used for generic sans-serif text in SVG, PNG and PDF export.
pub const SANS_FAMILY: &str = "NewComputerModernSans10";

/// A math font compiled into the binary, used by Typst for LaTeX labels.
pub struct BundledMathFont {
    /// Family name as stored in the font's name table. Saved projects record this name.
    pub family: &'static str,
    /// Name shown in the math font chooser.
    pub label: &'static str,
    /// OpenType data for the regular face, including its MATH table.
    pub data: &'static [u8],
}

/// Family of the default math font: LaTeX's New Computer Modern Math.
pub const DEFAULT_MATH_FAMILY: &str = "NewComputerModernMath";

/// Every bundled math font, in the order the math font chooser lists them.
/// The first entry is the default.
pub const BUNDLED_MATH_FONTS: &[BundledMathFont] = &[
    BundledMathFont {
        family: "NewComputerModernMath",
        label: "New Computer Modern Math (LaTeX default)",
        data: include_bytes!("assets/fonts/NewCMMath-Regular.otf"),
    },
    BundledMathFont {
        family: "TeX Gyre Termes Math",
        label: "TeX Gyre Termes Math (Times-style)",
        data: include_bytes!("assets/fonts/texgyretermes-math.otf"),
    },
    BundledMathFont {
        family: "STIX Two Math",
        label: "STIX Two Math",
        data: include_bytes!("assets/fonts/STIXTwoMath-Regular.otf"),
    },
];

/// The bundled math fonts, in chooser order.
pub fn math_fonts() -> &'static [BundledMathFont] {
    BUNDLED_MATH_FONTS
}

/// The bundled math font named `family`, ignoring ASCII case, or `None`.
pub fn bundled_math_font(family: &str) -> Option<&'static BundledMathFont> {
    BUNDLED_MATH_FONTS.iter().find(|font| font.family.eq_ignore_ascii_case(family))
}

/// The math font drawn for `family`: the named bundled math font, or the
/// default when the name is unknown, so labels always render.
pub fn math_font(family: &str) -> &'static BundledMathFont {
    bundled_math_font(family).unwrap_or(&BUNDLED_MATH_FONTS[0])
}

/// The muted line shown under the math font chooser when the saved name is not
/// a bundled math font, or `None` when it is.
pub fn math_fallback_notice(name: &str) -> Option<String> {
    let default_label = math_font(DEFAULT_MATH_FAMILY).label;
    bundled_math_font(name).is_none().then(|| format!("{name} is not a bundled math font; using {default_label}."))
}

/// The bundled fonts, in chooser order.
pub fn bundled_fonts() -> &'static [BundledFont] {
    BUNDLED_FONTS
}

/// The generic family to append after a family name in CSS: `serif` for a
/// bundled serif face, otherwise `sans-serif` (bundled sans faces, and system
/// or unknown families).
pub fn generic_family(family: &str) -> &'static str {
    match bundled_font(family) {
        Some(font) if font.serif => "serif",
        _ => "sans-serif",
    }
}

/// The bundled font named `family`, ignoring ASCII case.
pub fn bundled_font(family: &str) -> Option<&'static BundledFont> {
    BUNDLED_FONTS.iter().find(|font| font.family.eq_ignore_ascii_case(family))
}

/// Register all bundled fonts with GPUI's text system. Call once at startup,
/// before any font list is read: the installed families are read on first use
/// and cached.
pub fn register_bundled(text_system: &TextSystem) -> Result<()> {
    text_system.add_fonts(BUNDLED_FONTS.iter().map(|font| Cow::Borrowed(font.data)).collect())
}

/// Whether `family` names a bundled font, ignoring ASCII case.
pub fn is_bundled(family: &str) -> bool {
    bundled_font(family).is_some()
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
    if let Some(font) = bundled_font(family) {
        return Some(font.family.to_string());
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

/// Whether `family` can be drawn on this machine: a bundled font, or an
/// installed family known to GPUI's text system.
pub fn available(family: &str, text_system: &TextSystem) -> bool {
    canonical_family(family, text_system).is_some()
}

/// Header of the bundled section in the text font chooser.
pub const BUNDLED_SECTION: &str = "Bundled";

/// Header of the system section in the text font chooser.
pub const SYSTEM_SECTION: &str = "System";

/// The families the text font chooser offers, in two sections.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChooserFamilies {
    /// Bundled families, in table order.
    pub bundled: Vec<String>,
    /// Installed families, sorted case-insensitively, without duplicates,
    /// without names starting with '.' (system UI faces) and without a bundled family.
    pub system: Vec<String>,
}

/// The chooser's families given the names GPUI reports as installed.
pub fn chooser_families_from(installed: Vec<String>) -> ChooserFamilies {
    let mut system: Vec<String> =
        installed.into_iter().filter(|name| !name.starts_with('.') && !is_bundled(name)).collect();
    system.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    system.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    let bundled = bundled_fonts().iter().map(|font| font.family.to_string()).collect();
    ChooserFamilies { bundled, system }
}

/// The families offered in the font chooser on this machine.
pub fn chooser_families(text_system: &TextSystem) -> ChooserFamilies {
    chooser_families_from(installed_families(text_system).to_vec())
}

/// One titled section of the text font chooser: its header and its
/// (family, label) entries.
pub type ChooserSection = (&'static str, Vec<(String, String)>);

/// The chooser's sections and the family to select for the `saved` name. The
/// saved name is first matched to the installed spelling, so "arial" selects
/// "Arial". Bundled entries carry their plain label. When the family is not
/// available, the saved name is added first in the System section, labelled
/// "(not installed)", so the control still shows it. A section with no entries
/// is left out.
pub fn chooser_sections(families: &ChooserFamilies, saved: &str) -> (Vec<ChooserSection>, String) {
    let all: Vec<String> = families.bundled.iter().chain(&families.system).cloned().collect();
    let selected = resolve_in(saved, &all).unwrap_or_else(|| saved.to_string());
    let bundled: Vec<(String, String)> = families
        .bundled
        .iter()
        .map(|family| (family.clone(), bundled_font(family).map_or_else(|| family.clone(), |font| font.label.to_string())))
        .collect();
    let mut system: Vec<(String, String)> = families.system.iter().map(|family| (family.clone(), family.clone())).collect();
    if !all.iter().any(|family| *family == selected) {
        system.insert(0, (selected.clone(), format!("{selected} (not installed)")));
    }
    let sections = [(BUNDLED_SECTION, bundled), (SYSTEM_SECTION, system)]
        .into_iter()
        .filter(|(_, entries)| !entries.is_empty())
        .collect();
    (sections, selected)
}

/// The muted line shown under the font chooser when the saved family is not
/// available, or `None` when it is.
pub fn fallback_notice(name: &str, available: bool) -> Option<String> {
    let default_label = bundled_font(DEFAULT_FAMILY).map_or(DEFAULT_FAMILY, |font| font.label);
    (!available).then(|| format!("{name} is not installed; using {default_label}."))
}

/// `base` with its family set to `requested` when that family is available,
/// otherwise to the default font, so figure text is measured and drawn in the
/// same family.
pub fn figure_text_style(base: &TextStyle, requested: &str, text_system: &TextSystem) -> TextStyle {
    let mut style = base.clone();
    let family = canonical_family(requested, text_system).unwrap_or_else(|| DEFAULT_FAMILY.to_string());
    style.font_family = family.into();
    style
}

/// Loads every bundled font into a fontdb database used for SVG, PNG and PDF
/// export, so figures render the same without the fonts being installed.
pub fn load_bundled_into(database: &mut resvg::usvg::fontdb::Database) {
    for font in BUNDLED_FONTS {
        // Share the font's static bytes rather than copying them into the database.
        database.load_font_source(resvg::usvg::fontdb::Source::Binary(Arc::new(StaticFontData(font.data))));
    }
}

/// Font bytes borrowed from the binary, for `fontdb::Source::Binary`.
struct StaticFontData(&'static [u8]);

impl AsRef<[u8]> for StaticFontData {
    fn as_ref(&self) -> &[u8] {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::usvg::fontdb::{Database, Family, Query};

    #[test]
    fn bundled_family_names_are_the_names_fontdb_reads_from_each_file() {
        for font in BUNDLED_FONTS {
            let mut database = Database::new();
            database.load_font_data(font.data.to_vec());
            let found = database.query(&Query {
                families: &[Family::Name(font.family)],
                ..Default::default()
            });
            assert!(found.is_some(), "{} should resolve by its family name {:?}", font.label, font.family);
        }
        assert_eq!(bundled_font(DEFAULT_FAMILY).map(|font| font.label), Some("New Computer Modern"));
        assert_eq!(bundled_font(SANS_FAMILY).map(|font| font.label), Some("New Computer Modern Sans"));
    }

    #[test]
    fn bundled_fonts_are_in_chooser_order_with_the_default_first() {
        let labels: Vec<&str> = BUNDLED_FONTS.iter().map(|font| font.label).collect();
        assert_eq!(
            labels,
            [
                "New Computer Modern",
                "New Computer Modern Sans",
                "TeX Gyre Heros",
                "TeX Gyre Termes",
                "TeX Gyre Pagella",
                "Inter",
            ],
        );
        assert_eq!(BUNDLED_FONTS[0].family, DEFAULT_FAMILY);
    }

    #[test]
    fn chooser_families_list_bundled_fonts_then_sorted_unique_system_names() {
        let installed = vec![
            "Helvetica".to_string(),
            ".SF NS".to_string(),
            "arial".to_string(),
            "Inter".to_string(),
            "tex gyre heros".to_string(),
            "Arial".to_string(),
            "Arial".to_string(),
            "zapf dingbats".to_string(),
            ".AppleSystemUIFont".to_string(),
        ];
        let families = chooser_families_from(installed);
        assert_eq!(
            families.bundled,
            ["NewComputerModern10", "NewComputerModernSans10", "TeX Gyre Heros", "TeX Gyre Termes", "TeX Gyre Pagella", "Inter"],
        );
        assert_eq!(families.system, ["Arial", "Helvetica", "zapf dingbats"]);
        assert!(chooser_families_from(Vec::new()).system.is_empty());
        assert_eq!(chooser_families_from(Vec::new()).bundled.len(), BUNDLED_FONTS.len());
    }

    #[test]
    fn family_matching_ignores_case_and_returns_the_installed_spelling() {
        let installed = vec!["Arial".to_string(), "Georgia".to_string()];
        assert_eq!(resolve_in("arial", &installed).as_deref(), Some("Arial"));
        assert_eq!(resolve_in("GEORGIA", &installed).as_deref(), Some("Georgia"));
        assert_eq!(resolve_in("inter", &installed).as_deref(), Some("Inter"));
        assert_eq!(resolve_in("newcomputermodern10", &installed).as_deref(), Some(DEFAULT_FAMILY));
        assert_eq!(resolve_in("Comic Sans", &installed), None);
        assert!(is_bundled("INTER"));
        assert!(is_bundled("tex gyre termes"));
        assert!(!is_bundled("Arial"));
    }

    #[test]
    fn generic_family_is_serif_only_for_bundled_serif_faces() {
        assert_eq!(generic_family(DEFAULT_FAMILY), "serif");
        assert_eq!(generic_family("tex gyre termes"), "serif");
        assert_eq!(generic_family("TeX Gyre Pagella"), "serif");
        assert_eq!(generic_family("TeX Gyre Heros"), "sans-serif");
        assert_eq!(generic_family(SANS_FAMILY), "sans-serif");
        assert_eq!(generic_family("Inter"), "sans-serif");
        assert_eq!(generic_family("Georgia"), "sans-serif");
    }

    #[test]
    fn chooser_has_bundled_then_system_sections_with_plain_bundled_labels() {
        let families = chooser_families_from(vec!["Georgia".to_string()]);
        let (sections, selected) = chooser_sections(&families, DEFAULT_FAMILY);
        assert_eq!(selected, DEFAULT_FAMILY);
        let titles: Vec<&str> = sections.iter().map(|(title, _)| *title).collect();
        assert_eq!(titles, ["Bundled", "System"]);
        let bundled_labels: Vec<&str> = sections[0].1.iter().map(|(_, label)| label.as_str()).collect();
        assert_eq!(
            bundled_labels,
            [
                "New Computer Modern",
                "New Computer Modern Sans",
                "TeX Gyre Heros",
                "TeX Gyre Termes",
                "TeX Gyre Pagella",
                "Inter",
            ],
        );
        assert!(sections.iter().flat_map(|(_, entries)| entries).all(|(_, label)| !label.contains("(bundled)")));
        assert_eq!(sections[1].1, [("Georgia".to_string(), "Georgia".to_string())]);
    }

    #[test]
    fn saved_names_select_the_installed_spelling_without_a_not_installed_item() {
        let families = chooser_families_from(vec!["Arial".to_string(), "Georgia".to_string()]);
        let total: usize = families.bundled.len() + families.system.len();
        for saved in ["arial", "ARIAL", "Arial"] {
            let (sections, selected) = chooser_sections(&families, saved);
            assert_eq!(selected, "Arial", "saved {saved:?}");
            let entries: usize = sections.iter().map(|(_, entries)| entries.len()).sum();
            assert_eq!(entries, total, "saved {saved:?} must not add an item");
        }
        assert_eq!(chooser_sections(&families, "inter").1, "Inter");
        assert_eq!(chooser_sections(&families, "newcomputermodern10").1, DEFAULT_FAMILY);
    }

    #[test]
    fn a_missing_family_is_kept_as_a_not_installed_item_in_the_system_section() {
        let families = chooser_families_from(vec!["Georgia".to_string()]);
        let (sections, selected) = chooser_sections(&families, "Comic Sans");
        assert_eq!(selected, "Comic Sans");
        let system = &sections[1].1;
        assert_eq!(system.len(), 2);
        assert_eq!(system[0], ("Comic Sans".to_string(), "Comic Sans (not installed)".to_string()));
        assert_eq!(sections[0].0, "Bundled", "the bundled section is unchanged");
    }

    #[test]
    fn an_empty_system_section_is_left_out() {
        let (sections, _) = chooser_sections(&chooser_families_from(Vec::new()), DEFAULT_FAMILY);
        let titles: Vec<&str> = sections.iter().map(|(title, _)| *title).collect();
        assert_eq!(titles, ["Bundled"]);
    }

    #[test]
    fn fallback_notice_names_the_default_family_only_when_unavailable() {
        assert_eq!(fallback_notice("Georgia", true), None);
        assert_eq!(
            fallback_notice("Georgia", false).as_deref(),
            Some("Georgia is not installed; using New Computer Modern."),
        );
    }

    #[test]
    fn bundled_math_family_names_resolve_in_fontdb() {
        for font in BUNDLED_MATH_FONTS {
            let mut database = Database::new();
            database.load_font_data(font.data.to_vec());
            let found = database.query(&Query {
                families: &[Family::Name(font.family)],
                ..Default::default()
            });
            assert!(found.is_some(), "{} should resolve by its family name {:?}", font.label, font.family);
        }
    }

    #[test]
    fn math_fonts_default_is_the_existing_new_computer_modern_math() {
        assert_eq!(math_fonts()[0].family, DEFAULT_MATH_FAMILY);
        assert_eq!(math_fonts()[0].label, "New Computer Modern Math (LaTeX default)");
        assert_eq!(math_font(DEFAULT_MATH_FAMILY).family, "NewComputerModernMath");
        let labels: Vec<&str> = math_fonts().iter().map(|font| font.label).collect();
        assert_eq!(
            labels,
            [
                "New Computer Modern Math (LaTeX default)",
                "TeX Gyre Termes Math (Times-style)",
                "STIX Two Math",
            ],
        );
    }

    #[test]
    fn math_font_lookup_ignores_case_and_falls_back_to_the_default() {
        assert_eq!(math_font("stix two math").family, "STIX Two Math");
        assert_eq!(math_font("TEX GYRE TERMES MATH").family, "TeX Gyre Termes Math");
        assert_eq!(math_font("Not A Math Font").family, DEFAULT_MATH_FAMILY);
        assert!(bundled_math_font("Cambria Math").is_none());
    }

    #[test]
    fn math_fallback_notice_appears_only_for_unknown_names() {
        assert_eq!(math_fallback_notice("STIX Two Math"), None);
        assert_eq!(math_fallback_notice(DEFAULT_MATH_FAMILY), None);
        assert_eq!(
            math_fallback_notice("Cambria Math").as_deref(),
            Some("Cambria Math is not a bundled math font; using New Computer Modern Math (LaTeX default)."),
        );
    }

    #[gpui::test]
    fn figure_text_style_keeps_available_families_and_falls_back_to_the_default(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let base = TextStyle::default();
            let text_system = cx.text_system().clone();
            assert!(available(DEFAULT_FAMILY, &text_system));
            assert!(available("inter", &text_system));
            assert_eq!(figure_text_style(&base, "Not A Real Font Family", &text_system).font_family, DEFAULT_FAMILY);
            assert_eq!(figure_text_style(&base, "TeX Gyre Heros", &text_system).font_family, "TeX Gyre Heros");
            if let Some(installed) = text_system.all_font_names().into_iter().find(|name| !name.starts_with('.')) {
                assert_eq!(figure_text_style(&base, &installed, &text_system).font_family, installed.as_str());
            }
        });
    }
}
