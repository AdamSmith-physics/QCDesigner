//! Save the standalone circuit SVG, rasterize it for PNG and JPEG export, or convert it to a vector PDF.

#[cfg(not(target_family = "wasm"))]
use std::path::Path;
use std::sync::{Arc, OnceLock};

use anyhow::{Context as _, Result, anyhow, ensure};
use image::{
    ExtendedColorType, ImageEncoder as _,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use resvg::{tiny_skia, usvg};
use svg2pdf::{ConversionOptions, PageOptions};

const RASTER_SCALE: f32 = 2.0;
const MAX_RASTER_PIXELS: u64 = 16_000_000;
const MAX_RASTER_DIMENSION: u32 = u16::MAX as u32;
const JPEG_QUALITY: u8 = 95;
const PLACEHOLDER_FAMILIES: &[&str] = &[".LastResort", "LastResort", "Last Resort"];

#[derive(Clone, Copy)]
pub enum FigureFormat {
    Svg,
    Png,
    Jpeg,
    Pdf,
}

impl FigureFormat {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Svg => "SVG",
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Pdf => "PDF",
        }
    }

    /// Default file name of an unnamed circuit.
    #[cfg(test)]
    pub const fn filename(self) -> &'static str {
        match self {
            Self::Svg => "circuit.svg",
            Self::Png => "circuit.png",
            Self::Jpeg => "circuit.jpg",
            Self::Pdf => "circuit.pdf",
        }
    }

    #[cfg(any(test, target_family = "wasm"))]
    pub const fn mime(self) -> &'static str {
        match self {
            Self::Svg => "image/svg+xml",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Pdf => "application/pdf",
        }
    }
}

/// Render the figure to the bytes of a file in `format`.
pub fn render_figure(svg: &str, format: FigureFormat) -> Result<Vec<u8>> {
    match format {
        FigureFormat::Svg => Ok(svg.as_bytes().to_vec()),
        FigureFormat::Png => {
            let pixels = rasterize(svg, None)?;
            let (width, height) = (pixels.width(), pixels.height());
            let mut bytes = Vec::new();
            PngEncoder::new(&mut bytes)
                .write_image(
                    &pixels.take_demultiplied(),
                    width,
                    height,
                    ExtendedColorType::Rgba8,
                )
                .context("encode PNG")?;
            Ok(bytes)
        }
        FigureFormat::Jpeg => {
            let pixels = rasterize(svg, Some(tiny_skia::Color::WHITE))?;
            let rgb: Vec<u8> = pixels
                .data()
                .chunks_exact(4)
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect();
            let mut bytes = Vec::new();
            JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
                .encode(
                    &rgb,
                    pixels.width(),
                    pixels.height(),
                    ExtendedColorType::Rgb8,
                )
                .context("encode JPEG")?;
            Ok(bytes)
        }
        FigureFormat::Pdf => convert_to_pdf(svg),
    }
}

#[cfg(not(target_family = "wasm"))]
pub fn save_figure(path: &Path, svg: &str, format: FigureFormat) -> Result<()> {
    crate::file_io::write_atomic(path, &render_figure(svg, format)?)
}

#[cfg(not(target_family = "wasm"))]
pub fn save_text(path: &Path, source: &str) -> Result<()> {
    crate::file_io::write_atomic(path, source.as_bytes())
}

/// Convert the circuit SVG to a single-page PDF whose page is the SVG's logical size
/// (one SVG pixel is one point, as svg2pdf's default 72 dpi page options assume).
///
/// Text is embedded as selectable fonts, except when it contains emoji: colour emoji
/// fonts are bitmap-only and would vanish from an embedded font, so such figures
/// convert their text to outlines and images instead.
fn convert_to_pdf(svg: &str) -> Result<Vec<u8>> {
    // svg2pdf re-exports its own usvg, which shares the fontdb crate with resvg.
    let options = svg2pdf::usvg::Options {
        fontdb: Arc::clone(system_fonts()),
        ..Default::default()
    };
    let tree = svg2pdf::usvg::Tree::from_str(svg, &options).context("parse circuit SVG")?;
    let conversion = ConversionOptions {
        embed_text: !contains_emoji(svg),
        ..ConversionOptions::default()
    };
    svg2pdf::to_pdf(&tree, conversion, PageOptions { dpi: 72.0 })
        .map_err(|error| anyhow!("convert circuit SVG to PDF: {error}"))
}

/// Whether `text` holds a character that renders from a colour emoji font.
fn contains_emoji(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F | 0x200D | 0x20E3
        )
    })
}

fn rasterize(svg: &str, background: Option<tiny_skia::Color>) -> Result<tiny_skia::Pixmap> {
    let options = usvg::Options {
        fontdb: Arc::clone(system_fonts()),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).context("parse circuit SVG")?;
    let width = (tree.size().width() * RASTER_SCALE).ceil() as u32;
    let height = (tree.size().height() * RASTER_SCALE).ceil() as u32;
    ensure!(
        width <= MAX_RASTER_DIMENSION
            && height <= MAX_RASTER_DIMENSION
            && u64::from(width) * u64::from(height) <= MAX_RASTER_PIXELS,
        "the figure is too large to export as a raster image ({width} × {height} pixels)"
    );
    let mut pixels = tiny_skia::Pixmap::new(width, height).context("allocate raster image")?;
    if let Some(background) = background {
        pixels.fill(background);
    }
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(RASTER_SCALE, RASTER_SCALE),
        &mut pixels.as_mut(),
    );
    Ok(pixels)
}

fn system_fonts() -> &'static Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS.get_or_init(|| {
        use usvg::fontdb::{Database, Family, Query};

        let mut fonts = Database::new();
        #[cfg(not(target_family = "wasm"))]
        fonts.load_system_fonts();

        // macOS LastResort supplies placeholders for whole scripts. Let real
        // fallback faces such as Apple Color Emoji take precedence over it.
        let placeholder_faces: Vec<_> = fonts
            .faces()
            .filter(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| PLACEHOLDER_FAMILIES.contains(&name.as_str()))
            })
            .map(|face| face.id)
            .collect();
        for id in placeholder_faces {
            fonts.remove_face(id);
        }
        // The bundled fonts work without being installed. The default serif is the
        // serif fallback, and the bundled sans is preferred for generic sans-serif.
        crate::fonts::load_bundled_into(&mut fonts);

        // usvg recognizes sans-serif but not the CSS system-ui alias. Keep the
        // bundled sans first, then installed UI fonts for lean font sets.
        let family = [
            crate::fonts::SANS_FAMILY,
            ".SF NS",
            "Segoe UI",
            "Helvetica Neue",
            "Arial",
            "DejaVu Sans",
            "Liberation Sans",
            "Noto Sans",
        ]
        .into_iter()
        .find(|family| {
            fonts
                .query(&Query {
                    families: &[Family::Name(family)],
                    ..Default::default()
                })
                .is_some()
        })
        .map(str::to_owned)
        .or_else(|| {
            fonts
                .faces()
                .find_map(|face| face.families.first().map(|(name, _)| name.clone()))
        });
        if let Some(family) = family {
            fonts.set_sans_serif_family(family);
        }
        fonts.set_serif_family(crate::fonts::DEFAULT_FAMILY);
        Arc::new(fonts)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_have_matching_extensions_and_mime_types() {
        let expected = [
            (FigureFormat::Svg, "circuit.svg", "image/svg+xml"),
            (FigureFormat::Png, "circuit.png", "image/png"),
            (FigureFormat::Jpeg, "circuit.jpg", "image/jpeg"),
            (FigureFormat::Pdf, "circuit.pdf", "application/pdf"),
        ];
        for (format, name, mime) in expected {
            assert_eq!((format.filename(), format.mime()), (name, mime));
        }
    }

    #[test]
    fn rasterize_scales_fractional_dimensions_and_negative_origin() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20.25" height="16.125" viewBox="-6 -8 20.25 16.125">
          <rect x="-4" y="-5" width="2" height="3" fill="black"/>
        </svg>"#;
        let pixels = rasterize(svg, None).unwrap();
        assert_eq!((pixels.width(), pixels.height()), (41, 33));
        assert_eq!(pixels.pixel(4, 6).unwrap().alpha(), 255);
        assert_eq!(pixels.pixel(3, 6).unwrap().alpha(), 0);
        assert_eq!(pixels.pixel(4, 5).unwrap().alpha(), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn rasterize_ignores_placeholder_faces_when_rendering_emoji() {
        assert!(!system_fonts().faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| PLACEHOLDER_FAMILIES.contains(&name.as_str()))
        }));
        if !system_fonts().faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name == "Apple Color Emoji")
        }) {
            return;
        }

        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="150" height="50">
          <text x="10" y="25" font-family="system-ui, sans-serif" font-size="16">😁</text>
        </svg>"#;
        let pixels = rasterize(svg, None).unwrap();
        assert!(pixels.pixels().iter().any(|pixel| pixel.alpha() > 0));
    }

    #[test]
    fn oversized_raster_preserves_existing_export() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("circuit.png");
        let original = b"existing export";
        std::fs::write(&path, original).unwrap();

        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="3000" height="3000"/>"#;
        let error = save_figure(&path, svg, FigureFormat::Png).unwrap_err();
        assert!(error.to_string().contains("too large"));
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }

    #[test]
    fn pdf_is_single_page_at_svg_size_with_embedded_font() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60" viewBox="0 0 120 60">
          <rect x="5" y="5" width="20" height="10" fill="black"/>
          <line x1="5" y1="40" x2="110" y2="40" stroke="black"/>
          <text x="30" y="30" font-family="system-ui, sans-serif" font-size="12">Wire</text>
        </svg>"#;
        let pdf = convert_to_pdf(svg).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));

        let text = String::from_utf8_lossy(&pdf);
        let pages = text
            .match_indices("/Type /Page")
            .filter(|(index, _)| text.as_bytes().get(index + "/Type /Page".len()) != Some(&b's'))
            .count();
        assert_eq!(pages, 1);
        assert!(
            text.contains("/MediaBox [0 0 120 60]"),
            "unexpected media box"
        );
        assert!(
            text.contains("/FontFile"),
            "text should use an embedded font file"
        );
    }

    /// Names declared by `/BaseFont` and `/FontName` entries, which svg2pdf writes
    /// uncompressed. Scanning only these avoids matching unrelated bytes.
    fn pdf_font_names(pdf: &[u8]) -> Vec<String> {
        let text = String::from_utf8_lossy(pdf);
        let mut names = Vec::new();
        for key in ["/BaseFont /", "/FontName /"] {
            for (index, _) in text.match_indices(key) {
                names.push(
                    text[index + key.len()..]
                        .chars()
                        .take_while(|c| !c.is_whitespace() && !"/[]<>(){}%".contains(*c))
                        .collect(),
                );
            }
        }
        names
    }

    /// A one-line figure label in `family`, on a white background for ink checks.
    fn label_svg(family: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="60" viewBox="0 0 160 60">
          <rect width="160" height="60" fill="white"/>
          <text x="10" y="40" font-family="'{family}', sans-serif" font-size="30">Hamburg</text>
        </svg>"#
        )
    }

    /// Pixels in `pixels` that are dark enough to count as ink on a white background.
    fn ink_pixels(pixels: &tiny_skia::Pixmap) -> usize {
        pixels.data().chunks_exact(4).filter(|pixel| pixel[0] < 128).count()
    }

    #[test]
    fn pdf_embeds_the_default_bundled_family_and_no_system_face() {
        let pdf = convert_to_pdf(&label_svg(crate::fonts::DEFAULT_FAMILY)).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/FontFile"), "text should use an embedded font file");

        let names = pdf_font_names(&pdf);
        assert!(
            // The embedded PostScript name is NewCM10-Regular (subset-tagged), not the family name.
            names.iter().any(|name| name.contains("NewCM10-Regular")),
            "the embedded font should be New Computer Modern: {names:?}"
        );
        for system_face in ["SF", "SystemUI"] {
            assert!(
                names.iter().all(|name| !name.contains(system_face)),
                "no system UI face may be embedded ({system_face}): {names:?}"
            );
        }
    }

    #[test]
    fn a_non_default_bundled_font_is_used_by_svg_png_and_pdf() {
        let svg = label_svg("TeX Gyre Heros");
        assert!(svg.contains("font-family=\"'TeX Gyre Heros', sans-serif\""));

        let pdf = convert_to_pdf(&svg).unwrap();
        let names = pdf_font_names(&pdf);
        assert!(
            names.iter().any(|name| name.contains("TeXGyreHeros")),
            "the embedded font should be TeX Gyre Heros: {names:?}"
        );

        let heros = rasterize(&svg, Some(tiny_skia::Color::WHITE)).unwrap();
        let default = rasterize(&label_svg(crate::fonts::DEFAULT_FAMILY), Some(tiny_skia::Color::WHITE)).unwrap();
        assert!(ink_pixels(&heros) > 0, "the label should draw ink");
        assert_ne!(
            heros.data(),
            default.data(),
            "a different bundled family should change the rendered glyphs"
        );
    }

    #[test]
    fn render_figure_produces_files_with_the_expected_signatures() {
        let svg = label_svg(crate::fonts::DEFAULT_FAMILY);
        assert!(render_figure(&svg, FigureFormat::Svg).unwrap().starts_with(b"<svg"));
        assert!(render_figure(&svg, FigureFormat::Png).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(render_figure(&svg, FigureFormat::Jpeg).unwrap().starts_with(&[0xFF, 0xD8, 0xFF]));
        assert!(render_figure(&svg, FigureFormat::Pdf).unwrap().starts_with(b"%PDF"));
    }

    #[test]
    fn failed_pdf_export_preserves_existing_export() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("circuit.pdf");
        let original = b"existing export";
        std::fs::write(&path, original).unwrap();

        let error = save_figure(&path, "<svg", FigureFormat::Pdf).unwrap_err();
        assert!(error.to_string().contains("parse circuit SVG"));
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }

    #[test]
    fn emoji_figures_convert_text_to_outlines_so_the_emoji_still_show() {
        assert!(contains_emoji("A😀B") && contains_emoji("☀️") && !contains_emoji("Input ½ ψ"));
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60" viewBox="0 0 120 60">
          <text x="10" y="30" font-family="system-ui, sans-serif" font-size="16">A😀B</text>
        </svg>"#;
        let pdf = convert_to_pdf(svg).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(
            !text.contains("/FontFile"),
            "emoji text must not rely on an embedded font"
        );
    }
}
