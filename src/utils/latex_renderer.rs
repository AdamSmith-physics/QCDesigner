//! Converts a LaTeX math string into an SVG image suitable for display in GPUI.
//!
//! # Pipeline
//!
//! ```text
//! LaTeX string
//!     │
//!     ▼  tex2typst_rs::tex2typst()
//! Typst math string
//!     │
//!     ▼  Typst compiler (StubWorld)
//! Typst PagedDocument
//!     │
//!     ▼  typst_svg::svg()
//! SVG string  ──►  LatexSvg { svg_bytes, width_pt, height_pt }
//! ```
//!
//! The caller (in `svg_store`) stores the bytes under a unique path key and
//! later hands that key to GPUI's `paint_svg`, which re-reads the bytes
//! through the `AssetSource` trait.  See `svg_store.rs` for why the
//! path-key indirection is required.

use std::path::PathBuf;
use std::collections::BTreeMap;
use std::sync::Mutex;
use tex2typst_rs::tex2typst;
use time::OffsetDateTime;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::layout::{Frame, FrameItem, Point, Rect, Transform};
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

use crate::fonts::{self, BundledMathFont};

// ---------------------------------------------------------------------------
// Public output type
// ---------------------------------------------------------------------------

/// The product of a successful LaTeX → SVG conversion.
///
/// `svg_bytes` is UTF-8–encoded SVG text ready to be stored in `SvgStore`.
/// `width_pt` / `height_pt` are the *intrinsic* dimensions reported by Typst
/// in its `width="…pt"` / `height="…pt"` SVG attributes.
///
/// Why pt == logical pixels in GPUI
/// ---------------------------------
/// Typst emits dimensions in typographic points (1 pt = 1/72 in).  GPUI's
/// `paint_svg` function works in *logical pixels*, and on a standard 72 dpi
/// mapping 1 pt ≡ 1 px.  On high-DPI (Retina) displays GPUI itself scales
/// the logical pixel rectangle up to physical pixels, so the caller never
/// needs to multiply by a device-pixel ratio — just pass `width_pt` directly
/// to `px(width_pt)`.
pub struct LatexSvg {
    /// Raw UTF-8 bytes of the generated SVG document.
    pub svg_bytes: Vec<u8>,

    /// Intrinsic SVG width expressed in typographic points.
    /// Treat this value as logical pixels when constructing a GPUI `Pixels`.
    pub width_pt: f32,

    /// Intrinsic SVG height expressed in typographic points.
    /// Treat this value as logical pixels when constructing a GPUI `Pixels`.
    pub height_pt: f32,
}

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Convert a LaTeX math expression to an SVG image.
///
/// # Arguments
///
/// * `latex`        – Raw LaTeX math source, e.g. `r"\frac{a}{b}"`.
///                    The surrounding `$…$` delimiters must *not* be included;
///                    they are added by this function when building the Typst
///                    document.
/// * `font_size_px` – Desired rendered font size in logical pixels / pt.
///                    This is forwarded verbatim to Typst's `#set text(size:)`.
/// * `math_family`  – Family of the bundled math font to typeset with (see
///                    `fonts::BUNDLED_MATH_FONTS`). An unknown name falls back to
///                    the default, New Computer Modern Math.
///
/// # Errors
///
/// Returns a human-readable `String` if:
/// * `tex2typst` cannot translate the LaTeX snippet, or
/// * the Typst compiler emits one or more diagnostics (syntax / type errors).
///
/// # DPI scaling
///
/// GPUI's `paint_svg` handles DPI-aware up-scaling automatically.  The caller
/// only needs to reserve a logical-pixel rectangle whose size matches the
/// returned `width_pt` / `height_pt`.
pub fn latex_to_svg(latex: &str, font_size_px: f32, math_family: &str) -> Result<LatexSvg, String> {
    // Step 1: Translate LaTeX syntax to Typst math syntax.
    // tex2typst is a best-effort converter; obscure LaTeX macros may fail here.
    let typst_math = tex2typst(latex).map_err(|e| e.to_string())?;
    let typst_math = replace_typst_angle_symbols(&typst_math);

    // Step 2: Wrap the translated math in a minimal Typst document.
    //
    // Page settings:
    //   width/height: auto  → the page shrinks to fit the content exactly,
    //                          so the resulting SVG has tight natural dimensions.
    //   margin: 1pt          → a tiny margin prevents the ink from touching the
    //                          SVG border, which would clip descenders / accents.
    //   fill: none           → transparent background; the GPUI tint colour is
    //                          applied at paint time instead.
    //
    // `$ … $` is Typst's inline-math delimiter (double `$$` for display math).
    // We use inline here so single-line equations stay on one line; the auto
    // page size adjusts regardless.
    // Typst looks the math face up by family name, and its equations default to
    // "New Computer Modern Math", so the chosen family is named explicitly.
    let math_font = fonts::math_font(math_family);
    let document_source = format!(
        r#"
        #set page(width: auto, height: auto, margin: 1pt, fill: none)
        #set text(size: {font_size_px}pt)
        #show math.equation: set text(font: "{}")
        $ {} $
        "#,
        typst_family(math_font),
        typst_math
    );

    // Step 3: Compile the Typst source through our minimal world stub.
    // `StubWorld` satisfies Typst's `World` trait with the bare minimum needed
    // to compile a self-contained math snippet (one font, no file system).
    let world = StubWorld::new(document_source, math_font);
    let result = typst::compile::<PagedDocument>(&world);

    // `result.output` is `Err` when *any* Typst diagnostic is an error.
    // Warnings are present in `result.warnings` but we ignore them here.
    let document = result
        .output
        .map_err(|diags| format!("Typst compilation error: {:?}", diags))?;

    // Step 4: Render the first (and only) page to an SVG string.
    // `typst_svg::svg` is Typst's own SVG back-end; it embeds the font glyphs
    // as paths so the output is fully self-contained (no external font needed
    // by the SVG renderer).
    let page = &document.pages()[0];
    let mut svg_str = typst_svg::svg(page, &typst_svg::SvgOptions::default());

    // Step 5: Crop horizontally to the visible ink. The page is as wide as the
    // glyphs' advance widths plus the margin, and italic math letters carry
    // side bearings, so without cropping a short label such as `H` is several
    // points wider than what is drawn. The height (and so the baseline) is kept.
    if let Some((left, right)) = ink_x_extent(&page.frame) {
        let x = left - INK_PADDING_PT;
        let width = right - left + 2.0 * INK_PADDING_PT;
        if let Some((_, height)) = parse_svg_dimensions(&svg_str) {
            svg_str = crop_svg_root(&svg_str, x as f32, width as f32, height);
        }
    }

    // Step 6: Extract the intrinsic dimensions from the SVG attributes so the
    // caller can size the GPUI element correctly without parsing the SVG again.
    // Fall back to a sensible default if the attributes are missing/malformed.
    let (width_pt, height_pt) = parse_svg_dimensions(&svg_str).unwrap_or((100.0, 30.0));

    Ok(LatexSvg {
        svg_bytes: svg_str.into_bytes(),
        width_pt,
        height_pt,
    })
}


/// The family name Typst looks a math font up by. Typst maps the bundled
/// New Computer Modern Math file to its own default math family, "New Computer
/// Modern Math", rather than the name table family, so that name is used here.
/// Other bundled files are found under their name table family.
fn typst_family(font: &BundledMathFont) -> &str {
    if font.family == fonts::DEFAULT_MATH_FAMILY { "New Computer Modern Math" } else { font.family }
}

/// tex2typst currently emits `angle.l` and `angle.r` for LaTeX's angle
/// delimiters, but Typst does not expose those as modifiers in math. Replace
/// only complete symbol tokens with Typst's current `chevron` symbols.
fn replace_typst_angle_symbols(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut index = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut previous = None;
    while index < source.len() {
        let rest = &source[index..];
        let ch = rest.chars().next().unwrap();
        if in_string {
            output.push(ch);
            index += ch.len_utf8();
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            previous = Some(ch);
            continue;
        }
        if ch == '"' {
            in_string = true;
            output.push(ch);
            index += 1;
            previous = Some(ch);
            continue;
        }
        let replacement = [("angle.l", "chevron.l"), ("angle.r", "chevron.r")]
            .into_iter()
            .find(|(token, _)| {
                rest.starts_with(token)
                    && previous.is_none_or(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '.'))
                    && rest[token.len()..].chars().next().is_none_or(|ch| !(ch.is_alphanumeric() || ch == '_' || ch == '.'))
            });
        if let Some((token, value)) = replacement {
            output.push_str(value);
            index += token.len();
            previous = value.chars().next_back();
        } else {
            output.push(ch);
            index += ch.len_utf8();
            previous = Some(ch);
        }
    }
    remove_mismatched_bra_lr_wrappers(&output)
}

/// Remove only `lr(...)` wrappers that contain the common mismatched bra
/// pairing (left angle bracket followed by a right bar before any right angle
/// bracket). Work recursively so composite and nested expressions retain all
/// neighboring text and valid groups.
fn remove_mismatched_bra_lr_wrappers(source: &str) -> String {
    fn group_end(source: &str, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut quoted = false;
        let mut escaped = false;
        for (offset, ch) in source[open..].char_indices() {
            if quoted {
                if escaped { escaped = false; }
                else if ch == '\\' { escaped = true; }
                else if ch == '"' { quoted = false; }
                continue;
            }
            if ch == '"' { quoted = true; }
            else if ch == '(' { depth += 1; }
            else if ch == ')' {
                depth -= 1;
                if depth == 0 { return Some(open + offset); }
            }
        }
        None
    }

    fn has_mismatched_bra(body: &str) -> bool {
        let mut rest = body;
        let mut quoted = false;
        let mut escaped = false;
        let mut pending_bra = false;
        while !rest.is_empty() {
            let ch = rest.chars().next().unwrap();
            if quoted {
                if escaped { escaped = false; }
                else if ch == '\\' { escaped = true; }
                else if ch == '"' { quoted = false; }
                rest = &rest[ch.len_utf8()..];
                continue;
            }
            if ch == '"' {
                quoted = true;
                rest = &rest[1..];
            } else if rest.starts_with("chevron.l") {
                pending_bra = true;
                rest = &rest["chevron.l".len()..];
            } else if rest.starts_with("chevron.r") {
                pending_bra = false;
                rest = &rest["chevron.r".len()..];
            } else {
                if ch == '|' && pending_bra { return true; }
                rest = &rest[ch.len_utf8()..];
            }
        }
        false
    }

    fn visit(source: &str) -> String {
        let mut output = String::with_capacity(source.len());
        let mut index = 0;
        let mut quoted = false;
        let mut escaped = false;
        while index < source.len() {
            let rest = &source[index..];
            let ch = rest.chars().next().unwrap();
            if quoted {
                output.push(ch);
                index += ch.len_utf8();
                if escaped { escaped = false; }
                else if ch == '\\' { escaped = true; }
                else if ch == '"' { quoted = false; }
                continue;
            }
            if ch == '"' {
                quoted = true;
                output.push(ch);
                index += 1;
            } else if rest.starts_with("lr(") {
                let open = index + 2;
                let Some(end) = group_end(source, open) else {
                    output.push(ch);
                    index += ch.len_utf8();
                    continue;
                };
                let body = visit(&source[open + 1..end]);
                if has_mismatched_bra(&body) {
                    output.push_str(&body);
                } else {
                    output.push_str("lr(");
                    output.push_str(&body);
                    output.push(')');
                }
                index = end + 1;
            } else {
                output.push(ch);
                index += ch.len_utf8();
            }
        }
        output
    }

    visit(source)
}

// ---------------------------------------------------------------------------
// Ink cropping
// ---------------------------------------------------------------------------

/// Space kept on each side of the ink so anti-aliased edges are not clipped.
const INK_PADDING_PT: f64 = 0.5;

/// Horizontal extent, in points, of everything drawn on `frame`: glyph
/// outlines (not advance widths), shapes such as fraction lines, and images.
fn ink_x_extent(frame: &Frame) -> Option<(f64, f64)> {
    fn visit(frame: &Frame, ts: Transform, extent: &mut Option<(f64, f64)>) {
        for (pos, item) in frame.items() {
            let ts = ts.pre_concat(Transform::translate(pos.x, pos.y));
            let rect = match item {
                FrameItem::Group(group) => {
                    visit(&group.frame, ts.pre_concat(group.transform), extent);
                    continue;
                }
                FrameItem::Text(text) => text.bbox(),
                FrameItem::Shape(shape, _) => shape.bbox(true),
                FrameItem::Image(_, size, _) => Rect::new(Point::zero(), size.to_point()),
                FrameItem::Link(..) | FrameItem::Tag(_) => continue,
            };
            if !rect.min.x.to_pt().is_finite() || !rect.max.x.to_pt().is_finite() {
                continue;
            }
            for corner in [rect.min, rect.max, Point::new(rect.min.x, rect.max.y), Point::new(rect.max.x, rect.min.y)] {
                let x = corner.transform(ts).x.to_pt();
                *extent = Some(match *extent {
                    Some((left, right)) => (left.min(x), right.max(x)),
                    None => (x, x),
                });
            }
        }
    }

    let mut extent = None;
    visit(frame, Transform::identity(), &mut extent);
    extent.filter(|(left, right)| right > left)
}

/// Replace the root element's `viewBox`, `width` and `height` so it shows
/// `width` points starting at `x`. The root is the first element, so its
/// attributes are the first occurrences.
fn crop_svg_root(svg: &str, x: f32, width: f32, height: f32) -> String {
    let mut out = svg.to_owned();
    for (attr, value) in [
        ("viewBox", format!("{x} 0 {width} {height}")),
        ("width", format!("{width}pt")),
    ] {
        let needle = format!(" {attr}=\"");
        let Some(start) = out.find(&needle).map(|i| i + needle.len()) else { return svg.to_owned() };
        let Some(end) = out[start..].find('"').map(|i| start + i) else { return svg.to_owned() };
        out.replace_range(start..end, &value);
    }
    out
}

// ---------------------------------------------------------------------------
// SVG dimension helpers
// ---------------------------------------------------------------------------

/// Parse both `width="…pt"` and `height="…pt"` from the SVG root element.
/// Returns `None` if either attribute is absent or non-numeric.
fn parse_svg_dimensions(svg: &str) -> Option<(f32, f32)> {
    // Both must succeed; if either is missing we fall back to the caller's default.
    Some((parse_pt_attr(svg, "width")?, parse_pt_attr(svg, "height")?))
}

/// Extract the numeric pt value from a single SVG attribute of the form
/// `attr="123.45pt"`.
///
/// The function does a simple string search rather than a full XML parse
/// because:
///   1. The SVG is machine-generated by Typst and has a stable format.
///   2. A full XML parse would add a dependency for two attribute reads.
fn parse_pt_attr(svg: &str, attr: &str) -> Option<f32> {
    // Build the opening token, e.g. `width="`.
    let needle = format!("{}=\"", attr);
    // Find where the value starts (just after the opening quote).
    let start = svg.find(&needle)? + needle.len();
    // Find the closing quote relative to `start` and convert to an absolute index.
    let end = start + svg[start..].find('"')?;
    // Strip the "pt" suffix and parse the remaining digits.
    svg[start..end].strip_suffix("pt")?.parse().ok()
}

// ---------------------------------------------------------------------------
// Minimal Typst World implementation
// ---------------------------------------------------------------------------

/// A bare-minimum implementation of Typst's [`World`] trait.
///
/// Typst requires a `World` to supply:
/// * the standard library,
/// * a font book (index of available fonts),
/// * the fonts themselves,
/// * the main source file to compile, and
/// * an optional current date.
///
/// For our use case (compiling a single self-contained math snippet) we do
/// not need a real file system, package registry, or multi-file project.
/// Any request for an *external* file is answered with `FileError::NotFound`.
struct StubWorld {
    /// The Typst standard library (built-in functions, types, modules).
    /// `LazyHash` defers hashing until Typst actually needs the hash, which
    /// avoids paying the hashing cost when the library is constructed.
    library: LazyHash<Library>,

    /// Metadata index of all fonts available to this world.
    /// Typst uses the book to select a font family by name/style; it then
    /// requests the actual `Font` object via `font(index)`.
    book: LazyHash<FontBook>,

    /// The actual loaded font objects, indexed the same way as `book`.
    /// Holds one bundled math font, the one the label is typeset with.
    fonts: Vec<Font>,

    /// The single source file to compile.
    /// `Source::detached` creates a synthetic file with no real path on disk.
    source: Source,

    /// Current wall-clock time, captured once at world-construction time.
    /// Typst exposes `datetime.today()` to documents; our stub uses a real UTC
    /// timestamp so that Typst's date/time functions don't error out.
    time: OffsetDateTime,
}

/// The system clock panics on `wasm32-unknown-unknown`, so the web build
/// pins the date; labels never read it in practice.
#[cfg(target_family = "wasm")]
fn now_utc() -> OffsetDateTime { OffsetDateTime::UNIX_EPOCH }
#[cfg(not(target_family = "wasm"))]
fn now_utc() -> OffsetDateTime { OffsetDateTime::now_utc() }

impl StubWorld {
    /// Create a new `StubWorld` that will compile `source_text` with `math_font`.
    ///
    /// Each bundled math font is parsed only **once** per process and cached by
    /// family, so repeated labels only clone the already-loaded handles inside
    /// `LazyHash` / `Vec`. The world's font book holds that single font, which
    /// is how Typst resolves the math face (as it did with the default font).
    fn new(source_text: String, math_font: &'static BundledMathFont) -> Self {
        // `Font` and `LazyHash<FontBook>` are `Clone + Send + Sync`, so a
        // process-wide cache is safe when `latex_to_svg` runs on several threads.
        static FONTS: Mutex<BTreeMap<&'static str, (LazyHash<FontBook>, Vec<Font>)>> =
            Mutex::new(BTreeMap::new());

        let (book, fonts) = FONTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(math_font.family)
            .or_insert_with(|| {
                // `Font::new` parses the binary font data.  Index 0 selects
                // the first (and only) face in a single-face OTF file.  The
                // font is compiled into the binary, so no font installation is
                // needed on the end-user's machine.
                let font = Font::new(Bytes::new(math_font.data), 0)
                    .expect("Failed to load embedded font");

                // Build the font book by registering the font's metadata.
                // The book maps family/style names to numeric indices; Typst
                // calls `font(index)` to retrieve the matching `Font` object.
                let mut book = FontBook::new();
                book.push(font.info().clone());

                (LazyHash::new(book), vec![font])
            })
            // Clone is cheap: `LazyHash<FontBook>` wraps an `Arc`, and `Vec<Font>`
            // clones the `Arc`-backed `Font` handles, not the raw glyph data.
            .clone();

        Self {
            // `Library::default()` builds the full Typst standard library.
            // Wrapping it in `LazyHash` defers the (relatively expensive)
            // hash computation until Typst's incremental-compilation layer
            // actually needs to invalidate a cached result.
            library: LazyHash::new(Library::default()),
            book,
            fonts,
            // `Source::detached` creates a virtual file with an auto-generated
            // `FileId`.  Because our document never `#import`s anything, we
            // never need a real on-disk path.
            source: Source::detached(source_text),
            // Snapshot the current time once; Typst may query it multiple
            // times during compilation and expects a stable value.
            time: now_utc(),
        }
    }
}

impl World for StubWorld {
    /// Return the Typst standard library.
    fn library(&self) -> &LazyHash<Library> { &self.library }

    /// Return the font metadata index.
    fn book(&self) -> &LazyHash<FontBook> { &self.book }

    /// Return the `FileId` of the entry-point source file.
    fn main(&self) -> FileId { self.source.id() }

    /// Return the source for a given `FileId`.
    ///
    /// Because our world contains exactly one source file, we return it
    /// unconditionally for any id.  A real world would look up a file table.
    fn source(&self, _id: FileId) -> FileResult<Source> { Ok(self.source.clone()) }

    /// Return raw bytes for a file path (used for `#include` / images etc.).
    ///
    /// We never reference external files in the generated Typst source, so
    /// this always returns `NotFound`.  Returning an error here rather than
    /// panicking keeps Typst's error-reporting path intact.
    fn file(&self, _id: FileId) -> FileResult<Bytes> {
        Err(FileError::NotFound(PathBuf::from("missing")))
    }

    /// Return the font at the given index in the font book.
    ///
    /// Typst calls this after selecting a font via `book()`.  We have exactly
    /// one font, so `index` will always be 0 for valid lookups.
    fn font(&self, index: usize) -> Option<Font> { self.fonts.get(index).cloned() }

    /// Return a `Datetime` representing today, optionally shifted by `offset`
    /// hours from UTC.
    ///
    /// `offset: None` means "use UTC".  We ignore the offset for simplicity
    /// because our math documents never call `datetime.today()`, but Typst
    /// may invoke this method during library initialisation.
    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        Some(Datetime::Date(self.time.date()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_brackets_and_bra_ket_notation_render() {
        for input in [
            r"\rangle",
            r"\langle 0|",
            r"|0\rangle",
            r"\left|0\right\rangle",
            r"\left\langle 0\right|",
            r"\left\langle 0\right\rangle",
            r"\left\langle 0\right| + \left|1\right|",
            r"\left(\left\langle 0\right|\right)",
            r"\langle\psi|\phi\rangle",
            r"\langle 0|\psi\rangle + \alpha|1\rangle",
            r"x \rangle y",
            r"\rangle + \langle",
        ] {
            let rendered = latex_to_svg(input, 20.0, fonts::DEFAULT_MATH_FAMILY).unwrap_or_else(|error| panic!("{input}: {error}"));
            assert!(rendered.width_pt > 0.0 && rendered.height_pt > 0.0, "{input}");
            assert!(String::from_utf8(rendered.svg_bytes).unwrap().contains("<path"), "{input}");
        }
        assert_eq!(replace_typst_angle_symbols("x angle.r + angle.l y"), "x chevron.r + chevron.l y");
        assert_eq!(replace_typst_angle_symbols("myangle.right"), "myangle.right");
        assert_eq!(replace_typst_angle_symbols("angle.r_alt + angle.l"), "angle.r_alt + chevron.l");
        assert_eq!(replace_typst_angle_symbols("angle.l + angle.r"), "chevron.l + chevron.r");
        assert_eq!(replace_typst_angle_symbols(r#"text("angle.r") angle.l"#), r#"text("angle.r") chevron.l"#);
        assert_eq!(replace_typst_angle_symbols("lr(chevron.l 0|) + lr(|1|)"), "chevron.l 0| + lr(|1|)");
        assert_eq!(replace_typst_angle_symbols("lr((chevron.l 0|) + x)"), "(chevron.l 0|) + x");
        assert_eq!(replace_typst_angle_symbols("lr(chevron.l 0 chevron.r)"), "lr(chevron.l 0 chevron.r)");
    }

    #[test]
    fn crops_to_ink_and_keeps_height() {
        let h = latex_to_svg("H", 20.0, fonts::DEFAULT_MATH_FAMILY).unwrap();
        // Uncropped, the page is the advance width plus a 1 pt margin on each side (20.18 pt).
        assert!(h.width_pt < 19.0, "{}", h.width_pt);
        assert!(h.width_pt > 15.0, "{}", h.width_pt);
        assert!((h.height_pt - 15.66).abs() < 0.01, "{}", h.height_pt);
        let svg = String::from_utf8(h.svg_bytes).unwrap();
        assert!(svg.starts_with("<svg viewBox=\""));
        assert_eq!(parse_svg_dimensions(&svg), Some((h.width_pt, h.height_pt)));

        // Fractions include their rule; wider content stays wider.
        let frac = latex_to_svg(r"\frac{a}{b}", 20.0, fonts::DEFAULT_MATH_FAMILY).unwrap();
        let wide = latex_to_svg(r"\frac{a+b}{c}", 20.0, fonts::DEFAULT_MATH_FAMILY).unwrap();
        assert!(wide.width_pt > frac.width_pt + 5.0);
    }

    /// FNV-1a over the bytes, so the golden values below are stable across Rust versions.
    fn fnv1a(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
    }

    #[test]
    fn default_math_font_output_is_unchanged() {
        // Hashes of the SVG the default math font produced before the math font
        // setting existed, at 16 pt. Any change here means existing figures change.
        let golden = [
            ("H", 0x93d7_42a7_0ffd_0462_u64),
            (r"\frac{a}{b}", 0x13aa_070c_87f7_6304),
        ];
        for (label, expected) in golden {
            let rendered = latex_to_svg(label, 16.0, fonts::DEFAULT_MATH_FAMILY).unwrap();
            assert_eq!(fnv1a(&rendered.svg_bytes), expected, "{label}");
        }
    }

    #[test]
    fn unknown_math_family_draws_with_the_default_font() {
        let default = latex_to_svg(r"\theta", 16.0, fonts::DEFAULT_MATH_FAMILY).unwrap();
        let unknown = latex_to_svg(r"\theta", 16.0, "Not A Math Font").unwrap();
        assert_eq!(default.svg_bytes, unknown.svg_bytes);
    }

    #[test]
    fn each_bundled_math_font_draws_its_own_svg() {
        let label = r"\theta + \sum_{i} x_i = \frac{a}{b}";
        let outputs: Vec<(&str, Vec<u8>)> = fonts::math_fonts()
            .iter()
            .map(|font| (font.family, latex_to_svg(label, 16.0, font.family).unwrap().svg_bytes))
            .collect();
        for (family, svg) in &outputs {
            assert!(String::from_utf8_lossy(svg).contains("<path"), "{family}");
        }
        for (index, (family, svg)) in outputs.iter().enumerate() {
            for (other_family, other) in &outputs[index + 1..] {
                assert_ne!(svg, other, "{family} and {other_family} should differ");
            }
        }
    }

    #[test]
    fn math_family_lookup_is_case_insensitive() {
        let lower = latex_to_svg(r"\theta", 16.0, "stix two math").unwrap();
        let exact = latex_to_svg(r"\theta", 16.0, "STIX Two Math").unwrap();
        assert_eq!(lower.svg_bytes, exact.svg_bytes);
    }
}
