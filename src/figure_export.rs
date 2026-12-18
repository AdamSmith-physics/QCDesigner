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

use crate::svg_export::EXPORT_MARGIN as SVG_PADDING;

/// Largest raster export, in total pixels.
pub const MAX_RASTER_PIXELS: u64 = 16_000_000;
/// Largest raster export along either side, in pixels.
pub const MAX_RASTER_DIMENSION: u32 = u16::MAX as u32;
/// One SVG pixel is one point, so scale 1 is 72 dpi (as in the PDF export).
pub const BASE_DPI: f32 = 72.0;
/// Default raster margin, in figure units.
pub const DEFAULT_MARGIN: f32 = 10.0;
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

/// Background behind the figure in a PNG or JPEG export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterBackground {
    /// Alpha 0 outside the ink. JPEG has no alpha and falls back to white.
    Transparent,
    Solid([u8; 3]),
}

impl RasterBackground {
    pub const WHITE: Self = Self::Solid([255; 3]);

    fn fill_color(self, format: FigureFormat) -> Option<tiny_skia::Color> {
        match self {
            Self::Solid([r, g, b]) => Some(tiny_skia::Color::from_rgba8(r, g, b, 255)),
            Self::Transparent if matches!(format, FigureFormat::Jpeg) => Some(tiny_skia::Color::WHITE),
            Self::Transparent => None,
        }
    }
}

/// How the figure is rasterized for PNG and JPEG: 2x scale, a 10 unit margin,
/// transparent PNG, white JPEG at quality 95 by default.
///
/// The SVG already carries a built-in `EXPORT_MARGIN` of padding. A raster export
/// crops that away, so `margin` is the only space around the figure: 0 is a tight
/// crop of the figure's bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterOptions {
    /// Output pixels per SVG pixel.
    pub scale: f32,
    pub background: RasterBackground,
    /// Space around the figure's bounding box, in figure units (SVG pixels).
    pub margin: f32,
    /// JPEG quality, 1 to 100. Ignored for PNG.
    pub jpeg_quality: u8,
}

impl Default for RasterOptions {
    fn default() -> Self {
        Self {
            scale: 2.0,
            background: RasterBackground::Transparent,
            margin: DEFAULT_MARGIN,
            jpeg_quality: 95,
        }
    }
}

impl RasterOptions {
    pub fn dpi(&self) -> f32 {
        self.scale * BASE_DPI
    }

    /// Pixel size of a `width` by `height` figure SVG (including its built-in
    /// padding, as `figure_size` reports it) exported with these options.
    pub fn pixel_size(&self, width: f32, height: f32) -> (u32, u32) {
        let pixels = |length: f32| {
            let ink = (length - 2.0 * SVG_PADDING).max(0.0);
            ((ink + 2.0 * self.margin) * self.scale).ceil() as u32
        };
        (pixels(width), pixels(height))
    }
}

/// Whether a raster of this size is within the export limits.
pub fn raster_size_allowed(width: u32, height: u32) -> bool {
    width <= MAX_RASTER_DIMENSION
        && height <= MAX_RASTER_DIMENSION
        && u64::from(width) * u64::from(height) <= MAX_RASTER_PIXELS
}

/// Logical size of the figure SVG, read from its root `width` and `height`.
pub fn figure_size(svg: &str) -> Result<(f32, f32)> {
    let document = roxmltree::Document::parse(svg).context("parse circuit SVG")?;
    let root = document.root_element();
    let length = |name: &str| {
        root.attribute(name)
            .and_then(|value| value.trim_end_matches("px").parse::<f32>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
            .with_context(|| format!("the circuit SVG has no usable {name}"))
    };
    Ok((length("width")?, length("height")?))
}

/// Render the figure to the bytes of a file in `format`.
pub fn render_figure(svg: &str, format: FigureFormat, options: &RasterOptions) -> Result<Vec<u8>> {
    match format {
        FigureFormat::Svg => Ok(svg.as_bytes().to_vec()),
        FigureFormat::Png => {
            let pixels = rasterize(svg, options, format)?;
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
            let pixels = rasterize(svg, options, format)?;
            let rgb: Vec<u8> = pixels
                .data()
                .chunks_exact(4)
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect();
            let mut bytes = Vec::new();
            JpegEncoder::new_with_quality(&mut bytes, options.jpeg_quality.clamp(1, 100))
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
pub fn save_figure(path: &Path, svg: &str, format: FigureFormat, options: &RasterOptions) -> Result<()> {
    crate::file_io::write_atomic(path, &render_figure(svg, format, options)?)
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

fn rasterize(svg: &str, options: &RasterOptions, format: FigureFormat) -> Result<tiny_skia::Pixmap> {
    ensure!(
        options.scale.is_finite() && options.scale > 0.0 && options.margin.is_finite() && options.margin >= 0.0,
        "the export scale and margin must be positive numbers"
    );
    let usvg_options = usvg::Options {
        fontdb: Arc::clone(system_fonts()),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &usvg_options).context("parse circuit SVG")?;
    let (width, height) = options.pixel_size(tree.size().width(), tree.size().height());
    ensure!(
        raster_size_allowed(width, height),
        "the figure is too large to export as a raster image ({width} × {height} pixels)"
    );
    let mut pixels = tiny_skia::Pixmap::new(width, height).context("allocate raster image")?;
    if let Some(background) = options.background.fill_color(format) {
        pixels.fill(background);
    }
    // Shift the figure so its built-in padding falls outside the canvas.
    let offset = (options.margin - SVG_PADDING) * options.scale;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_row(options.scale, 0.0, 0.0, options.scale, offset, offset),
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
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="36.25" height="32.125" viewBox="-14 -16 36.25 32.125">
          <rect x="-4" y="-5" width="2" height="3" fill="black"/>
        </svg>"#;
        let pixels = rasterize(svg, &tight(), FigureFormat::Png).unwrap();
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
        let pixels = rasterize(svg, &RasterOptions::default(), FigureFormat::Png).unwrap();
        assert!(pixels.pixels().iter().any(|pixel| pixel.alpha() > 0));
    }

    #[test]
    fn oversized_raster_preserves_existing_export() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("circuit.png");
        let original = b"existing export";
        std::fs::write(&path, original).unwrap();

        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="3000" height="3000"/>"#;
        let error = save_figure(&path, svg, FigureFormat::Png, &RasterOptions::default()).unwrap_err();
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

        let heros = rasterize(&svg, &white(), FigureFormat::Png).unwrap();
        let default = rasterize(&label_svg(crate::fonts::DEFAULT_FAMILY), &white(), FigureFormat::Png).unwrap();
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
        assert!(render_figure(&svg, FigureFormat::Svg, &RasterOptions::default()).unwrap().starts_with(b"<svg"));
        assert!(render_figure(&svg, FigureFormat::Png, &RasterOptions::default()).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(render_figure(&svg, FigureFormat::Jpeg, &RasterOptions::default()).unwrap().starts_with(&[0xFF, 0xD8, 0xFF]));
        assert!(render_figure(&svg, FigureFormat::Pdf, &RasterOptions::default()).unwrap().starts_with(b"%PDF"));
    }

    #[test]
    fn failed_pdf_export_preserves_existing_export() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("circuit.pdf");
        let original = b"existing export";
        std::fs::write(&path, original).unwrap();

        let error = save_figure(&path, "<svg", FigureFormat::Pdf, &RasterOptions::default()).unwrap_err();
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

    fn white() -> RasterOptions {
        RasterOptions { background: RasterBackground::WHITE, ..tight() }
    }

    fn decode(bytes: &[u8]) -> image::RgbaImage {
        image::load_from_memory(bytes).unwrap().into_rgba8()
    }

    fn tight() -> RasterOptions {
        RasterOptions { margin: 0.0, ..RasterOptions::default() }
    }

    /// A 40 x 20 figure with one black 10 x 10 square at (10, 5), inside the
    /// 8 unit padding every exported figure SVG carries.
    const SQUARE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="56" height="36" viewBox="-8 -8 56 36">
      <rect x="10" y="5" width="10" height="10" fill="black"/>
    </svg>"#;

    #[test]
    fn transparent_png_has_no_alpha_outside_the_ink() {
        let png = render_figure(SQUARE_SVG, FigureFormat::Png, &tight()).unwrap();
        let pixels = decode(&png);
        assert_eq!(pixels.get_pixel(0, 0)[3], 0);
        assert_eq!(pixels.get_pixel(50, 10)[3], 0);
        assert_eq!(pixels.get_pixel(30, 15), &image::Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn white_and_custom_backgrounds_fill_the_canvas() {
        let png = render_figure(SQUARE_SVG, FigureFormat::Png, &white()).unwrap();
        assert_eq!(decode(&png).get_pixel(0, 0), &image::Rgba([255, 255, 255, 255]));

        let options = RasterOptions { background: RasterBackground::Solid([18, 52, 86]), ..tight() };
        let png = render_figure(SQUARE_SVG, FigureFormat::Png, &options).unwrap();
        assert_eq!(decode(&png).get_pixel(0, 0), &image::Rgba([18, 52, 86, 255]));
    }

    #[test]
    fn jpeg_treats_transparent_as_white() {
        let jpeg = render_figure(SQUARE_SVG, FigureFormat::Jpeg, &tight()).unwrap();
        let corner = *decode(&jpeg).get_pixel(0, 0);
        assert!(corner.0[..3].iter().all(|&channel| channel >= 250), "{corner:?}");
    }

    #[test]
    fn scale_multiplies_the_pixel_dimensions_exactly() {
        for scale in [1.0, 2.0, 4.0] {
            let options = RasterOptions { scale, ..tight() };
            let png = render_figure(SQUARE_SVG, FigureFormat::Png, &options).unwrap();
            assert_eq!(decode(&png).dimensions(), ((40.0 * scale) as u32, (20.0 * scale) as u32));
        }
        let single = decode(&render_figure(SQUARE_SVG, FigureFormat::Png, &RasterOptions { scale: 1.0, ..tight() }).unwrap());
        let double = decode(&render_figure(SQUARE_SVG, FigureFormat::Png, &tight()).unwrap());
        assert_eq!(double.dimensions(), (single.width() * 2, single.height() * 2));
    }

    #[test]
    fn margin_pads_every_side_and_shifts_the_ink() {
        let options = RasterOptions { margin: 5.0, scale: 2.0, ..Default::default() };
        let png = render_figure(SQUARE_SVG, FigureFormat::Png, &options).unwrap();
        let pixels = decode(&png);
        // (40 + 10) x (20 + 10) figure units at 2x.
        assert_eq!(pixels.dimensions(), (100, 60));
        // The square starts at (10 + 5) * 2 = 30 and (5 + 5) * 2 = 20.
        assert_eq!(pixels.get_pixel(30, 20)[3], 255);
        assert_eq!(pixels.get_pixel(29, 20)[3], 0);
        assert_eq!(pixels.get_pixel(30, 19)[3], 0);
        assert_eq!(pixels.get_pixel(99, 59)[3], 0);

        let filled = RasterOptions { background: RasterBackground::WHITE, ..options };
        let pixels = decode(&render_figure(SQUARE_SVG, FigureFormat::Png, &filled).unwrap());
        assert_eq!(pixels.get_pixel(0, 0), &image::Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn margin_zero_is_a_tight_crop_and_ten_adds_exactly_twice_the_margin() {
        let dimensions = |margin| {
            let options = RasterOptions { margin, scale: 2.0, ..Default::default() };
            decode(&render_figure(SQUARE_SVG, FigureFormat::Png, &options).unwrap())
        };
        let zero = dimensions(0.0);
        // The ink is the whole 40 x 20 figure box (the padding is cropped), at 2x.
        assert_eq!(zero.dimensions(), (80, 40));
        // The square at (10, 5) is not the whole box, so check the box itself:
        // the crop starts exactly at the ink bounds of the square layout, which
        // places the square 10 * 2 and 5 * 2 pixels from the top-left corner.
        assert_eq!(zero.get_pixel(20, 10)[3], 255);
        assert_eq!(zero.get_pixel(19, 10)[3], 0);

        let ten = dimensions(10.0);
        assert_eq!(ten.dimensions(), (zero.width() + 40, zero.height() + 40));
        assert_eq!(ten.get_pixel(20 + 20, 10 + 20)[3], 255);
        assert_eq!(ten.get_pixel(20 + 19, 10 + 20)[3], 0);
    }

    #[test]
    fn margin_zero_touches_the_ink_bounding_box_on_every_side() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="56" height="36" viewBox="-8 -8 56 36">
          <rect x="0" y="0" width="40" height="20" fill="black"/>
        </svg>"#;
        let pixels = decode(&render_figure(svg, FigureFormat::Png, &tight()).unwrap());
        let (w, h) = pixels.dimensions();
        assert_eq!((w, h), (80, 40));
        for x in 0..w {
            assert_eq!(pixels.get_pixel(x, 0)[3], 255);
            assert_eq!(pixels.get_pixel(x, h - 1)[3], 255);
        }
        for y in 0..h {
            assert_eq!(pixels.get_pixel(0, y)[3], 255);
            assert_eq!(pixels.get_pixel(w - 1, y)[3], 255);
        }
    }

    #[test]
    fn dialog_pixel_size_equals_the_exported_dimensions() {
        let (width, height) = figure_size(SQUARE_SVG).unwrap();
        for scale in [1.0, 2.0, 3.0, 4.5] {
            for margin in [0.0, 5.0, 10.0, 20.0, 3.3] {
                let options = RasterOptions { scale, margin, ..Default::default() };
                let predicted = options.pixel_size(width, height);
                for format in [FigureFormat::Png, FigureFormat::Jpeg] {
                    let bytes = render_figure(SQUARE_SVG, format, &options).unwrap();
                    let actual = image::load_from_memory(&bytes).unwrap();
                    assert_eq!((actual.width(), actual.height()), predicted, "scale {scale} margin {margin}");
                }
            }
        }
    }

    #[test]
    fn default_margin_is_ten() {
        assert_eq!(RasterOptions::default().margin, 10.0);
    }

    #[test]
    fn higher_jpeg_quality_gives_a_larger_file() {
        let svg = label_svg(crate::fonts::DEFAULT_FAMILY);
        let size = |jpeg_quality| {
            let options = RasterOptions { jpeg_quality, ..Default::default() };
            render_figure(&svg, FigureFormat::Jpeg, &options).unwrap().len()
        };
        assert!(size(95) > size(50));
        assert!(size(50) > size(5));
    }

    #[test]
    fn pixel_size_and_limits_match_what_rasterizing_enforces() {
        assert_eq!(figure_size(SQUARE_SVG).unwrap(), (56.0, 36.0));
        let options = RasterOptions { scale: 8.0, margin: 10.0, ..Default::default() };
        assert_eq!(options.pixel_size(56.0, 36.0), (480, 320));
        assert!(raster_size_allowed(4000, 4000));
        assert!(!raster_size_allowed(4001, 4000));
        assert!(!raster_size_allowed(70_000, 10));

        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="1016" height="1016"/>"#;
        let ok = RasterOptions { scale: 4.0, margin: 0.0, ..Default::default() };
        assert!(render_figure(svg, FigureFormat::Png, &ok).is_ok());
        let too_big = RasterOptions { scale: 5.0, margin: 0.0, ..Default::default() };
        assert!(render_figure(svg, FigureFormat::Png, &too_big).unwrap_err().to_string().contains("too large"));
    }
}
