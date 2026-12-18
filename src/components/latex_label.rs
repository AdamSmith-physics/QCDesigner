use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::Arc,
};
use gpui_kit::*;

use crate::components::SvgInlineElement;
use crate::utils::latex_renderer::latex_to_svg;



/// A GPUI component that displays one LaTeX equation as an SVG image.
///
/// Rendering is *eager*: the LaTeX is compiled to SVG immediately in `new` (or
/// whenever the latex string / font size changes) rather than lazily in
/// `render`.  This means `render` is always fast and allocation-free — it just
/// reads from the pre-computed `cached` result.
pub struct LatexLabel {
    /// The raw LaTeX math source currently displayed, e.g. `r"\frac{a}{b}"`.
    latex: SharedString,

    /// Font size in logical pixels (== typographic points at 72 dpi).
    /// Passed to Typst's `#set text(size: …pt)`.
    font_size: f32,

    /// Family of the bundled math font the equation is typeset with. Part of
    /// the cache key, so changing it recompiles the label.
    math_family: SharedString,

    /// Tint colour applied by GPUI's `paint_svg` to the SVG.
    /// Because the SVG background is transparent (`fill: none`), this becomes
    /// the foreground colour of the rendered glyphs.
    color: Hsla,

    /// Display scale for the editor zoom. The SVG is vector, so this does not recompile.
    zoom: f32,

    /// Pre-compiled render result.
    ///
    /// * `Ok((key, bytes, width_pt, height_pt))` — compilation succeeded.
    ///   `key` is a content-addressed path key used by GPUI's sprite atlas for
    ///   caching, and `bytes` are the raw SVG bytes passed directly to
    ///   `SvgInlineElement` / `paint_svg`.
    /// * `Err(msg)` — compilation failed; `msg` is shown as red text.
    ///
    /// Storing the result avoids re-compiling on every frame.  Typst
    /// compilation is synchronous and CPU-intensive, so doing it in `render`
    /// would stall the UI thread.
    cached: Result<(SharedString, Arc<[u8]>, f32, f32), String>,
}

impl LatexLabel {
    /// Create a new `LatexLabel` and immediately compile the equation.
    ///
    /// `compile` is called here (at construction time) so that `render` never
    /// has to block on Typst.  If compilation fails the error is stored in
    /// `cached` and displayed as red text at render time.
    pub fn new(
        latex: impl Into<SharedString>,
        font_size: f32,
        math_family: impl Into<SharedString>,
        color: impl Into<Hsla>,
    ) -> Self {
        let latex: SharedString = latex.into();
        let math_family: SharedString = math_family.into();
        // Compile eagerly so the first `render` call has a result ready.
        let cached = Self::compile(&latex, font_size, &math_family);
        Self { latex, font_size, math_family, color: color.into(), zoom: 1.0, cached }
    }

    /// Compile a LaTeX string into an SVG and compute its content-hash cache key.
    fn compile(
        latex: &str,
        font_size: f32,
        math_family: &str,
    ) -> Result<(SharedString, Arc<[u8]>, f32, f32), String> {
        // Runs the full LaTeX → Typst → SVG pipeline.
        let svg = latex_to_svg(latex, font_size, math_family)?;
        let mut hasher = DefaultHasher::new();
        svg.svg_bytes.hash(&mut hasher);
        let path: SharedString = format!("latex-svg/{:016x}.svg", hasher.finish()).into();
        let data: Arc<[u8]> = Arc::from(svg.svg_bytes);
        Ok((path, data, svg.width_pt, svg.height_pt))
    }

    /// Scale the displayed size (not the compiled size reported by `compiled_svg`).
    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        if self.zoom != zoom {
            self.zoom = zoom;
            cx.notify();
        }
    }

    pub fn compiled_svg(&self) -> anyhow::Result<(Arc<[u8]>, f32, f32)> {
        match &self.cached {
            Ok((_, bytes, width, height)) => Ok((bytes.clone(), *width, *height)),
            Err(error) => Err(anyhow::anyhow!("{error}")),
        }
    }

    /// Replace the displayed equation with new LaTeX source.
    ///
    /// Skips recompilation if the new string equals the current one.
    /// After updating `cached`, calls `cx.notify()` to schedule a re-render.
    ///
    /// # Why `cx.notify()`?
    /// GPUI only re-renders a component when it is explicitly marked dirty.
    /// Without `cx.notify()`, the cached result would update in memory but the
    /// screen would not refresh until something else triggered a repaint.
    /// Recompiles only when the LaTeX, font size or math font differ from the
    /// current ones, so callers may pass the same values on every sync.
    pub fn set_source(
        &mut self,
        latex: impl Into<SharedString>,
        font_size: f32,
        math_family: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let latex = latex.into();
        let math_family: SharedString = math_family.into();
        if self.latex != latex || self.font_size != font_size || self.math_family != math_family {
            self.latex = latex;
            self.font_size = font_size;
            self.math_family = math_family;
            self.cached = Self::compile(&self.latex, self.font_size, &self.math_family);
            // Mark this entity dirty so GPUI calls `render` on the next frame.
            cx.notify();
        }
    }
}

impl Render for LatexLabel {
    /// Paint the equation (or an error message) for the current frame.
    ///
    /// This method runs on every repaint, so it must be cheap.  All heavy work
    /// (Typst compilation) is pre-done in `compile`; here we just branch on the
    /// cached result and build the lightweight element tree.
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        match &self.cached {
            Ok((path, data, width_pt, height_pt)) => {
                SvgInlineElement::new(
                    path.clone(),
                    data.clone(),
                    px(*width_pt * self.zoom),  // logical width: pt == px at 72 dpi
                    px(*height_pt * self.zoom), // logical height: same reasoning
                    self.color,
                )
                .into_any()
            }
            Err(e) => {
                // Compilation failed — show a red error badge instead of crashing.
                // This lets the user see what went wrong without taking down the
                // whole window.
                div()
                    .child(format!("LaTeX Error: {}", e))
                    .text_color(rgb(0xFF0000))
                    .into_any()
            }
        }
    }
}