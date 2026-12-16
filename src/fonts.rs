//! Fonts shipped inside the binary. See THIRD_PARTY_FONTS.md for licences.
#![allow(dead_code)]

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
