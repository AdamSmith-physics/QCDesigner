//! Default file names derived from the circuit name.

use crate::figure_export::FigureFormat;

/// Stem used when the circuit has no name, or nothing usable is left of it.
pub const FALLBACK_STEM: &str = "circuit";

/// Longest stem in bytes. File systems limit a name to 255 bytes, and this
/// leaves room for the extension and a `-tikz` suffix.
const MAX_STEM_BYTES: usize = 100;

/// Names Windows reserves, with or without an extension, in any case.
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
    "COM\u{b9}", "COM\u{b2}", "COM\u{b3}", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7",
    "LPT8", "LPT9", "LPT\u{b9}", "LPT\u{b2}", "LPT\u{b3}",
];

/// Invisible formatting characters (bidi overrides and isolates, zero-width marks, byte order
/// mark) that could make a file name display with a different extension.
fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// The kinds of file the editor offers to save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Project,
    Svg,
    Png,
    Jpeg,
    Pdf,
    Latex,
    Tikz,
    OpenQasm,
    Python,
}

impl FileKind {
    /// Text that follows the stem, including the extension.
    const fn suffix(self) -> &'static str {
        match self {
            Self::Project => ".qcd",
            Self::Svg => ".svg",
            Self::Png => ".png",
            Self::Jpeg => ".jpg",
            Self::Pdf => ".pdf",
            Self::Latex => ".tex",
            Self::Tikz => "-tikz.tex",
            Self::OpenQasm => ".qasm",
            Self::Python => ".py",
        }
    }
}

impl From<FigureFormat> for FileKind {
    fn from(format: FigureFormat) -> Self {
        match format {
            FigureFormat::Svg => Self::Svg,
            FigureFormat::Png => Self::Png,
            FigureFormat::Jpeg => Self::Jpeg,
            FigureFormat::Pdf => Self::Pdf,
        }
    }
}

/// Turn a circuit name into a stem that is safe on Windows, macOS and Linux.
///
/// Path separators, characters Windows forbids and control characters become
/// `_` (tabs and line breaks become spaces). Leading and trailing dots and spaces are trimmed, the length is capped
/// and Windows device names are avoided. Falls back to `circuit` when nothing
/// is left.
pub fn file_stem(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| match c {
            // Tabs and line breaks read as spaces, so ones at the ends are trimmed.
            c if c.is_whitespace() && c.is_control() => ' ',
            c if c.is_control() || is_invisible_format(c) || "/\\:*?\"<>|".contains(c) => '_',
            c => c,
        })
        .collect();
    let trimmed = replaced.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let mut end = trimmed.len().min(MAX_STEM_BYTES);
    while !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    let capped = trimmed[..end].trim_matches(|c: char| c == '.' || c.is_whitespace());
    if capped.is_empty() {
        return FALLBACK_STEM.to_string();
    }
    // `CON.txt` is as reserved as `CON`, so test the part before the first dot.
    let base = capped.split('.').next().unwrap_or(capped).trim_end();
    if RESERVED.iter().any(|reserved| reserved.to_uppercase() == base.to_uppercase()) {
        // The underscore goes right after the device name, so `con.final` is not still `con.`.
        return format!("{base}_{}", &capped[base.len()..]);
    }
    capped.to_string()
}

/// Default file name for `kind`, such as `my circuit.svg`.
pub fn default_file_name(name: &str, kind: FileKind) -> String {
    format!("{}{}", file_stem(name), kind.suffix())
}

/// What the title field must show after the name is committed or an edit is
/// abandoned: the stored name when the field differs from it (untrimmed text,
/// text the document rejected or normalised, an abandoned edit), else nothing.
pub fn name_field_correction<'a>(shown: &str, stored: &'a str) -> Option<&'a str> {
    (shown != stored).then_some(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_are_kept() {
        assert_eq!(file_stem("Bell pair"), "Bell pair");
        assert_eq!(file_stem("teleport-v2_final"), "teleport-v2_final");
    }

    #[test]
    fn empty_or_unusable_names_fall_back() {
        for name in ["", "   ", ".", "...", " . . ", "\t\n"] {
            assert_eq!(file_stem(name), "circuit", "{name:?}");
        }
    }

    #[test]
    fn separators_and_reserved_characters_are_replaced() {
        assert_eq!(file_stem("a/b\\c"), "a_b_c");
        assert_eq!(file_stem("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(file_stem(r#"a:b*c?d"e<f>g|h"#), "a_b_c_d_e_f_g_h");
        assert_eq!(file_stem("tab\there\nnew\0nul"), "tab here new_nul");
        assert_eq!(file_stem("///"), "___");
    }

    #[test]
    fn dots_and_spaces_are_trimmed_at_both_ends() {
        assert_eq!(file_stem("  .hidden. "), "hidden");
        assert_eq!(file_stem("name. ."), "name");
        assert_eq!(file_stem("v1.2"), "v1.2");
    }

    #[test]
    fn windows_device_names_are_avoided() {
        assert_eq!(file_stem("con"), "con_");
        assert_eq!(file_stem("NUL"), "NUL_");
        assert_eq!(file_stem("com1.final"), "com1_.final");
        assert_eq!(file_stem("Lpt0"), "Lpt0_");
        assert_eq!(file_stem("COM\u{b2}.x"), "COM\u{b2}_.x");
        assert_eq!(file_stem("console"), "console");
    }

    #[test]
    fn invisible_format_characters_are_replaced() {
        assert_eq!(file_stem("report\u{202e}gnp.exe"), "report_gnp.exe");
        assert_eq!(file_stem("a\u{200b}b\u{feff}c"), "a_b_c");
    }

    #[test]
    fn unicode_is_kept_and_the_cap_respects_characters() {
        assert_eq!(file_stem("Schrödinger — 猫"), "Schrödinger — 猫");
        let long = "é".repeat(200);
        let stem = file_stem(&long);
        assert!(stem.len() <= MAX_STEM_BYTES);
        assert_eq!(stem, "é".repeat(MAX_STEM_BYTES / 2));
        assert_eq!(file_stem(&"a".repeat(300)).len(), MAX_STEM_BYTES);
        // A cut that lands on a space does not leave it trailing.
        let spaced = format!("{} b", "a".repeat(MAX_STEM_BYTES - 1));
        assert_eq!(file_stem(&spaced), "a".repeat(MAX_STEM_BYTES - 1));
    }

    #[test]
    fn every_other_control_character_is_replaced_and_the_rest_of_the_name_is_kept() {
        assert_eq!(file_stem("a\u{7}b\u{1b}c\u{7f}d\u{85}e"), "a_b_c_d e");
        assert_eq!(file_stem("\u{7}"), "_");
        assert_eq!(file_stem("a\r\nb"), "a  b");
    }

    #[test]
    fn invisible_characters_on_their_own_do_not_leave_an_empty_stem() {
        assert_eq!(file_stem("\u{202e}"), "_");
        assert_eq!(file_stem("\u{2066}x\u{2069}"), "_x_");
    }

    #[test]
    fn device_names_are_matched_before_the_first_dot_only() {
        assert_eq!(file_stem("aux .txt"), "aux_ .txt");
        assert_eq!(file_stem("nul.tar.gz"), "nul_.tar.gz");
        assert_eq!(file_stem("com10"), "com10");
        assert_eq!(file_stem("x.con"), "x.con");
        // Long names are cut to the cap without trailing whitespace.
        assert_eq!(file_stem(&format!("{} x", "a".repeat(MAX_STEM_BYTES - 1))).len(), MAX_STEM_BYTES - 1);
    }

    #[test]
    fn default_names_use_the_stem_and_kind() {
        let expected = [
            (FileKind::Project, "Bell.qcd"),
            (FileKind::Svg, "Bell.svg"),
            (FileKind::Png, "Bell.png"),
            (FileKind::Jpeg, "Bell.jpg"),
            (FileKind::Pdf, "Bell.pdf"),
            (FileKind::Latex, "Bell.tex"),
            (FileKind::Tikz, "Bell-tikz.tex"),
            (FileKind::OpenQasm, "Bell.qasm"),
            (FileKind::Python, "Bell.py"),
        ];
        for (kind, name) in expected {
            assert_eq!(default_file_name("Bell", kind), name);
        }
        assert_eq!(default_file_name("", FileKind::Tikz), "circuit-tikz.tex");
        assert_eq!(default_file_name("", FileKind::Project), "circuit.qcd");
    }

    #[test]
    fn figure_formats_map_to_their_kinds() {
        assert_eq!(default_file_name("x", FigureFormat::Jpeg.into()), "x.jpg");
        assert_eq!(default_file_name("", FigureFormat::Pdf.into()), FigureFormat::Pdf.filename());
    }

    #[test]
    fn the_name_field_is_corrected_only_when_it_differs_from_the_stored_name() {
        assert_eq!(name_field_correction("Bell", "Bell"), None);
        assert_eq!(name_field_correction("", ""), None);
        // Surrounding whitespace is trimmed away on commit.
        assert_eq!(name_field_correction("  Bell ", "Bell"), Some("Bell"));
        // An abandoned edit restores the stored name, and an emptied field an existing one.
        assert_eq!(name_field_correction("Draft", "Bell"), Some("Bell"));
        assert_eq!(name_field_correction("", "Bell"), Some("Bell"));
        // Whitespace only unnames the circuit, and the field empties.
        assert_eq!(name_field_correction("   ", ""), Some(""));
    }
}
