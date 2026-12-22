//! Serialize a circuit as a standalone TikZ figure.
//!
//! The figure is drawn from the same layout and label measurements as the SVG
//! exporter ([`crate::svg_export::scene`]), so it matches the editor, SVG, PNG
//! and PDF output for every gate type, measurement, classical wire, reset,
//! routed result and feedback condition. It needs only TikZ, never `quantikz`.
//!
//! * Coordinates are the layout's logical pixels with the y axis pointing down,
//!   as in SVG. One pixel is `\qcscale` points (0.5 by default); line widths,
//!   radii and font sizes are written as multiples of `\qcscale` so a figure
//!   rescales as one. `\qcscale` and the colours `qcink` and `qcpaper` are
//!   defined in a settings block just before the picture.
//! * Gate boxes keep the layout's size and are drawn as paths, not nodes.
//!   Labels are centred nodes, so TikZ's own text widths never move a box.
//! * LaTeX labels are typeset as math (`$...$`) and plain-text labels as escaped
//!   text, both in the document's fonts. The editor's selected font is not
//!   embedded, which suits figures inserted into a paper.
//! * A label whose LaTeX would not compile in a figure (unbalanced braces or an
//!   unescaped `$` or `%`) is reported as an error naming the feature, column
//!   and wire instead of producing a broken file.
//!
//! Approximations: a plain-text label with several lines is joined onto one
//! line, and a LaTeX label is typeset by LaTeX, so its size follows LaTeX's
//! fonts rather than the editor's compiled preview.

use std::{collections::HashMap, fmt, fmt::Write as _};

use anyhow::Result;
use gpui_kit::{App, TextStyle, Window};

use crate::{
    end_labels::LabelKey,
    layout::{CONNECTOR_LABEL_FONT_SIZE, ControlDot, ControlledPhaseGeometry, CnotGeometry, FeedbackConnector, GateShape, Rect, SWAP_ERASE_MARGIN},
    models::{Circuit, CircuitDocument, Gate},
    quantikz_export::escape_text,
    svg_export::{Label, LabelSet, WireStroke, measure_labels, scene},
    utils::{GateId, GateType, SwapStyle, defaults::render_settings::WIRE_LABEL_FONT_SIZE},
};

/// Points per layout pixel in the generated settings block.
const SCALE: f32 = 0.5;

/// A label that cannot be typeset. Columns and wires are counted from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TikzError {
    pub feature: String,
    pub column: Option<usize>,
    pub wire: usize,
    pub reason: String,
}

impl fmt::Display for TikzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.feature)?;
        if let Some(column) = self.column {
            write!(f, " at column {column}")?;
        }
        write!(f, ", wire {} {}", self.wire, self.reason)
    }
}

impl std::error::Error for TikzError {}

/// Export the current figure as a standalone TikZ document.
pub fn circuit_tikz(circuit: &Circuit, style: &TextStyle, window: &Window, cx: &App) -> Result<String> {
    let LabelSet { gates, wires, connectors } = measure_labels(circuit, style, window, cx)?;
    Ok(write_tikz(circuit.document(), &gates, &wires, &connectors)?)
}

/// A number with at most three decimals and no trailing zeros.
fn n(value: f32) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded == 0.0 {
        return "0".into();
    }
    let mut text = format!("{rounded:.3}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

/// A coordinate pair in layout pixels.
fn at(x: f32, y: f32) -> String {
    format!("({},{})", n(x), n(y))
}

/// A length in layout pixels, as a TeX dimension following `\qcscale`.
fn len(value: f32) -> String {
    format!("{{{}*\\qcscale pt}}", n(value))
}

fn line_width(value: f32) -> String {
    format!("line width={}", len(value))
}

/// What the exported preamble must provide for the labels.
#[derive(Default, Clone, Copy)]
struct Needs {
    math: bool,
    scr: bool,
    abs: bool,
    norm: bool,
}

/// A typeset label: its node content and whether it has several lines.
struct Content {
    text: String,
    multiline: bool,
}

/// pdfLaTeX macro for a non-ASCII symbol, valid in math mode.
fn symbol(ch: char) -> Option<&'static str> {
    Some(match ch {
        'α' => r"\alpha", 'β' => r"\beta", 'γ' => r"\gamma", 'δ' => r"\delta", 'ε' => r"\epsilon",
        'ϵ' => r"\varepsilon", 'ζ' => r"\zeta", 'η' => r"\eta", 'θ' => r"\theta", 'ϑ' => r"\vartheta",
        'ι' => r"\iota", 'κ' => r"\kappa", 'λ' => r"\lambda", 'μ' => r"\mu", 'ν' => r"\nu",
        'ξ' => r"\xi", 'π' => r"\pi", 'ρ' => r"\rho", 'σ' => r"\sigma", 'ς' => r"\varsigma",
        'τ' => r"\tau", 'υ' => r"\upsilon", 'φ' => r"\varphi", 'ϕ' => r"\phi", 'χ' => r"\chi",
        'ψ' => r"\psi", 'ω' => r"\omega",
        'Γ' => r"\Gamma", 'Δ' => r"\Delta", 'Θ' => r"\Theta", 'Λ' => r"\Lambda", 'Ξ' => r"\Xi",
        'Π' => r"\Pi", 'Σ' => r"\Sigma", 'Υ' => r"\Upsilon", 'Φ' => r"\Phi", 'Ψ' => r"\Psi", 'Ω' => r"\Omega",
        '⟩' | '〉' => r"\rangle", '⟨' | '〈' => r"\langle", '⊗' => r"\otimes", '⊕' => r"\oplus",
        '†' => r"\dagger", '≠' => r"\neq", '≤' => r"\leq", '≥' => r"\geq", '→' => r"\to",
        '←' => r"\leftarrow", '↔' => r"\leftrightarrow", '⇒' => r"\Rightarrow", '·' | '⋅' => r"\cdot",
        '±' => r"\pm", '×' => r"\times", '∞' => r"\infty", '∈' => r"\in", '∂' => r"\partial",
        '∇' => r"\nabla", 'ℏ' => r"\hbar", 'ℓ' => r"\ell", '…' => r"\ldots", '⋯' => r"\cdots",
        '≈' => r"\approx", '∼' => r"\sim", '∘' => r"\circ", '⊥' => r"\perp", '∣' => r"\mid",
        '∑' => r"\sum", '∏' => r"\prod", '√' => r"\surd", '∗' => r"\ast", '−' => r"-", '′' => r"'",
        _ => return None,
    })
}

/// Latin letters that pdfLaTeX's default UTF-8 input and `T1` fonts typeset in text.
fn latin_text(ch: char) -> bool {
    matches!(ch, '\u{c0}'..='\u{24f}') && ch != '×' && ch != '÷'
}

/// Commands whose braces hold text rather than math.
const TEXT_COMMANDS: &[&str] = &["text", "textrm", "textit", "textbf", "textsf", "texttt", "mbox", "hbox"];

/// Replace non-ASCII characters by macros. `latex` text starts in math mode
/// and switches to text inside `\text{..}`; plain text is always text mode.
fn map_characters(text: &str, latex: bool, needs: &mut Needs) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    // Whether each open brace is in text mode, and whether a text command just ended.
    let mut stack: Vec<bool> = Vec::new();
    let mut pending_text = false;
    while let Some(ch) = chars.next() {
        let in_text = !latex || stack.last().copied().unwrap_or(false);
        match ch {
            '\\' if latex => {
                out.push('\\');
                match chars.peek().copied() {
                    Some(next) if next.is_ascii_alphabetic() => {
                        let mut name = String::new();
                        while let Some(&c) = chars.peek().filter(|c| c.is_ascii_alphabetic()) {
                            name.push(c);
                            out.push(c);
                            chars.next();
                        }
                        pending_text = TEXT_COMMANDS.contains(&name.as_str());
                    }
                    Some(next) => {
                        out.push(next);
                        chars.next();
                        pending_text = false;
                    }
                    None => {}
                }
            }
            '{' if latex => {
                stack.push(in_text || pending_text);
                pending_text = false;
                out.push('{');
            }
            '}' if latex => {
                stack.pop();
                out.push('}');
            }
            c if c.is_ascii() => {
                if !c.is_whitespace() {
                    pending_text = false;
                }
                out.push(c);
            }
            c => {
                pending_text = false;
                if let Some(mapped) = symbol(c) {
                    needs.math = true;
                    if in_text {
                        let _ = write!(out, "\\ensuremath{{{mapped}}}");
                    } else {
                        let _ = write!(out, "{mapped} ");
                    }
                } else if in_text && latin_text(c) {
                    out.push(c);
                } else {
                    return Err(format!("contains the character '{c}', which pdfLaTeX cannot typeset"));
                }
            }
        }
    }
    Ok(out)
}

/// LaTeX that cannot be placed between `$` signs without breaking the file.
fn check_latex(text: &str) -> Result<(), &'static str> {
    let mut depth = 0usize;
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if chars.next().is_none() {
                    return Err("ends with a lone backslash");
                }
            }
            '{' => depth += 1,
            '}' => {
                if depth == 0 {
                    return Err("has a closing brace without an opening one");
                }
                depth -= 1;
            }
            '$' => return Err("contains an unescaped $"),
            '%' => return Err("contains an unescaped %, which starts a LaTeX comment"),
            _ => {}
        }
    }
    if depth == 0 { Ok(()) } else { Err("has an opening brace that is never closed") }
}

/// Whether `text` uses the control word `\name`.
fn uses_command(text: &str, name: &str) -> bool {
    let pattern = format!("\\{name}");
    text.match_indices(&pattern).any(|(at, _)| {
        let before = &text[..at];
        // An even run of backslashes before it would make this a line break plus text.
        let slashes = before.chars().rev().take_while(|&c| c == '\\').count();
        slashes % 2 == 0 && !text[at + pattern.len()..].starts_with(|c: char| c.is_ascii_alphabetic())
    })
}

/// Trim a label without separating a backslash from the space it escapes.
fn trim_label(text: &str) -> String {
    let start_trimmed = text.trim_start();
    let trimmed = start_trimmed.trim_end();
    let slashes = trimmed.chars().rev().take_while(|&c| c == '\\').count();
    if slashes % 2 == 1 && trimmed.len() < start_trimmed.len() {
        format!("{trimmed} ")
    } else {
        trimmed.to_string()
    }
}

/// Source for a label node's content, or `Ok(None)` when the label is blank.
/// The error is the reason the label cannot be typeset.
fn typeset(text: &str, latex: bool, needs: &mut Needs) -> Result<Option<Content>, String> {
    let text = trim_label(text);
    if text.trim().is_empty() {
        return Ok(None);
    }
    if latex {
        check_latex(&text).map_err(str::to_string)?;
        let text = text.replace(['\n', '\r'], " ");
        needs.math = true;
        needs.scr |= uses_command(&text, "mathscr");
        needs.abs |= uses_command(&text, "abs");
        needs.norm |= uses_command(&text, "norm");
        Ok(Some(Content { text: format!("${}$", map_characters(&text, true, needs)?), multiline: false }))
    } else {
        let lines: Vec<String> = text
            .lines()
            .map(|line| map_characters(&escape_text(line.trim()), false, needs))
            .collect::<Result<_, _>>()?;
        Ok(Some(Content { multiline: lines.len() > 1, text: lines.join(r" \\ ") }))
    }
}

struct Writer {
    out: String,
}

impl Writer {
    fn line(&mut self, text: impl AsRef<str>) {
        self.out.push_str("  ");
        self.out.push_str(text.as_ref());
        self.out.push('\n');
    }

    /// A gate box: the outline is inset by half the stroke, as in SVG.
    fn gate_box(&mut self, Rect { x, y, width, height }: Rect, stroke: f32, corner_radius: f32) {
        let inset = stroke / 2.0;
        let radius = (corner_radius.min(width.min(height) / 2.0) - inset).max(0.0);
        let corners = if radius > 0.0 { format!(", rounded corners={}", len(radius)) } else { String::new() };
        self.line(format!(
            "\\filldraw[fill=qcpaper, draw=qcink, {}{corners}] {} rectangle {};",
            line_width(stroke),
            at(x + inset, y + inset),
            at(x + width - inset, y + height - inset),
        ));
    }

    fn label(&mut self, style: &str, content: &Content, x: f32, y: f32) {
        // Several lines are centred (or right-aligned beside a wire) on one another.
        let align = match (content.multiline, style.contains("anchor=east")) {
            (false, _) => "",
            (true, false) => ", align=center",
            (true, true) => ", align=right",
        };
        self.line(format!("\\node[{style}{align}] at {} {{{}}};", at(x, y), content.text));
    }

    fn brace(&mut self, brace: &crate::end_labels::Brace, stroke: f32) {
        use crate::end_labels::BraceSegment;
        let mut from = brace.start;
        // The tip doubles back on itself, where a mitre would spike out into the label.
        let mut path = format!("\\draw[qcink, {}, line join=bevel] {}", line_width(stroke), at(from.x, from.y));
        for segment in brace.segments {
            from = match segment {
                BraceSegment::Line(to) => {
                    let _ = write!(path, " -- {}", at(to.x, to.y));
                    to
                }
                // TikZ curves are cubic: the same quadratic curve, raised.
                BraceSegment::Curve { control, to } => {
                    let raised = |end: crate::layout::Point| at(end.x + 2.0 / 3.0 * (control.x - end.x), end.y + 2.0 / 3.0 * (control.y - end.y));
                    let _ = write!(path, " .. controls {} and {} .. {}", raised(from), raised(to), at(to.x, to.y));
                    to
                }
            };
        }
        path.push(';');
        self.line(path);
    }

    fn segment(&mut self, stroke: f32, from: (f32, f32), to: (f32, f32)) {
        self.line(format!("\\draw[qcink, {}] {} -- {};", line_width(stroke), at(from.0, from.1), at(to.0, to.1)));
    }

    /// A control dot, or a ring with the same outer radius when `ring` gives its stroke.
    fn dot(&mut self, x: f32, y: f32, radius: f32, ring: Option<f32>) {
        match ring {
            None => self.line(format!("\\fill[qcink] {} circle ({});", at(x, y), n(radius))),
            Some(stroke) => self.line(format!("\\draw[qcink, {}] {} circle ({});", line_width(stroke), at(x, y), n(radius - stroke / 2.0))),
        }
    }

    fn control(&mut self, dot: &ControlDot, line_thickness: f32) {
        let ring = dot.open.then(|| crate::layout::ring_stroke(dot.radius, line_thickness));
        self.dot(dot.center.x, dot.center.y, dot.radius, ring);
    }

    /// A gate's classical condition: its rails, then its dot or ring.
    fn condition(&mut self, condition: &FeedbackConnector) {
        for Rect { x, y, width, height } in condition.rails.into_iter().flatten() {
            self.line(format!("\\fill[qcink] {} rectangle {};", at(x, y), at(x + width, y + height)));
        }
        self.dot(condition.control.x, condition.control.y, condition.radius, condition.ring);
    }

    fn connector(&mut self, g: &CnotGeometry, stroke: f32) {
        for (from, to) in g.connector_runs() {
            self.segment(stroke, (g.connector.x, from), (g.connector.x, to));
        }
    }

    fn dots_and_connector(&mut self, g: &CnotGeometry, stroke: f32) {
        self.connector(g, stroke);
        for dot in &g.controls {
            self.control(dot, stroke);
        }
    }
}

fn label_error(feature: &str, gate: &Gate, reason: String) -> TikzError {
    TikzError {
        feature: feature.into(),
        column: Some(gate.column() + 1),
        wire: gate.span().start() + 1,
        reason,
    }
}

/// Build the TikZ source. `labels` and the other maps give the measured sizes
/// that drive the layout; the label text itself comes from `document`.
pub(crate) fn write_tikz(
    document: &CircuitDocument,
    labels: &HashMap<GateId, Label>,
    wire_labels: &HashMap<LabelKey, Label>,
    connector_labels: &HashMap<GateId, Label>,
) -> Result<String, TikzError> {
    // Typeset every label before drawing, so a label that cannot compile is an error.
    let mut needs = Needs::default();
    let mut gate_text: HashMap<GateId, Content> = HashMap::new();
    let mut connector_text: HashMap<GateId, Content> = HashMap::new();
    let mut wire_text: HashMap<LabelKey, Content> = HashMap::new();
    for gate in document.gates() {
        if labels.contains_key(&gate.id()) {
            let feature = if gate.render_latex { "LaTeX label" } else { "Label" };
            if let Some(content) = typeset(&gate.label, gate.render_latex, &mut needs).map_err(|reason| label_error(feature, gate, reason))? {
                gate_text.insert(gate.id(), content);
            }
        }
        if connector_labels.contains_key(&gate.id()) {
            if let Some(content) = typeset(gate.connector_label(), false, &mut needs).map_err(|reason| label_error("Connector label", gate, reason))? {
                connector_text.insert(gate.id(), content);
            }
        }
    }
    for line in document.lines() {
        if labels.contains_key(&line.id()) {
            let feature = if line.latex() { "LaTeX slice title" } else { "Slice title" };
            let content = typeset(line.title(), line.latex(), &mut needs)
                .map_err(|reason| TikzError { feature: feature.into(), column: Some(line.boundary() + 1), wire: 1, reason })?;
            if let Some(content) = content {
                gate_text.insert(line.id(), content);
            }
        }
    }
    for (wire, label) in document.wire_labels().iter().enumerate() {
        if wire_labels.contains_key(&LabelKey::Wire(wire)) {
            let feature = if label.render_latex { "LaTeX wire label" } else { "Wire label" };
            let content = typeset(&label.text, label.render_latex, &mut needs)
                .map_err(|reason| TikzError { feature: feature.into(), column: None, wire: wire + 1, reason })?;
            if let Some(content) = content {
                wire_text.insert(LabelKey::Wire(wire), content);
            }
        }
    }

    for (index, label) in document.span_labels().iter().enumerate() {
        let key = LabelKey::Span(index);
        if wire_labels.contains_key(&key) {
            let feature = if label.render_latex { "LaTeX wire label" } else { "Wire label" };
            let content = typeset(&label.text, label.render_latex, &mut needs)
                .map_err(|reason| TikzError { feature: feature.into(), column: None, wire: label.first + 1, reason })?;
            if let Some(content) = content {
                wire_text.insert(key, content);
            }
        }
    }

    let sc = scene(document, labels, wire_labels, connector_labels);
    let settings = sc.settings;
    let stroke = settings.line_thickness;
    let gate_font = settings.gate_label_font_size();

    let mut out = String::new();
    out.push_str("% Standalone TikZ figure exported by QCDesigner.\n");
    out.push_str("% Coordinates come from the editor's layout (logical pixels, y pointing down),\n");
    out.push_str("% so the figure matches the editor, SVG, PNG and PDF exports. Gate boxes keep the\n");
    out.push_str("% editor's size; labels are centred and typeset in the document's own fonts, so\n");
    out.push_str("% the editor's selected font is not used. Only core TikZ is needed.\n");
    out.push_str("% To reuse the figure, copy the settings block and the tikzpicture into your\n");
    out.push_str("% document; change \\qcscale to resize everything together, and qcink/qcpaper\n");
    out.push_str("% to recolour it. Labels with \\abs, \\norm or \\mathscr need the definitions\n");
    out.push_str("% in the settings block, and mathrsfs for \\mathscr.\n");
    out.push_str("\\documentclass[tikz,border=2pt]{standalone}\n");
    out.push_str("\\usepackage[T1]{fontenc}\n");
    if needs.math {
        out.push_str("\\usepackage{amsmath,amssymb}\n");
    }
    if needs.scr {
        out.push_str("\\usepackage{mathrsfs}\n");
    }
    out.push_str("\\begin{document}\n");
    out.push_str("% --- settings ---\n");
    let _ = writeln!(out, "\\def\\qcscale{{{}}} % points per editor pixel", n(SCALE));
    out.push_str("\\colorlet{qcink}{black}\n\\colorlet{qcpaper}{white}\n");
    if needs.abs {
        out.push_str("\\providecommand{\\abs}[1]{\\left\\lvert#1\\right\\rvert}\n");
    }
    if needs.norm {
        out.push_str("\\providecommand{\\norm}[1]{\\left\\lVert#1\\right\\rVert}\n");
    }
    for (name, size) in [("gate", gate_font), ("wire", WIRE_LABEL_FONT_SIZE), ("conn", CONNECTOR_LABEL_FONT_SIZE)] {
        let _ = writeln!(out, "\\pgfmathsetmacro\\qc{name}font{{{}*\\qcscale}}", n(size));
        let _ = writeln!(out, "\\pgfmathsetmacro\\qc{name}skip{{{}*\\qcscale}}", n(size * 1.2));
    }
    out.push_str("\\tikzset{\n");
    for (style, name) in [("gate", "gate"), ("wire", "wire"), ("connector", "conn")] {
        let _ = writeln!(
            out,
            "  qc {style} label/.style={{inner sep=0pt, outer sep=0pt, text=qcink, font=\\fontsize{{\\qc{name}font}}{{\\qc{name}skip}}\\selectfont}},"
        );
    }
    out.push_str("}\n");
    out.push_str("% --- figure ---\n");
    out.push_str("\\begin{tikzpicture}[x={\\qcscale pt}, y={-\\qcscale pt}, line cap=butt, line join=miter]\n");
    let mut w = Writer { out };

    // Keep at least the editor's extent, whatever TikZ makes of the text sizes.
    w.line(format!("\\path {} rectangle {};", at(sc.view_x, sc.view_y), at(sc.view_right, sc.view_bottom)));

    // Wires.
    for WireStroke { y, start, end, width } in &sc.wire_strokes {
        w.segment(*width, (*start, *y), (*end, *y));
    }
    for tick in crate::layout::wire_end_ticks(document, &sc.layout) {
        w.line(format!("\\fill[qcink] {} rectangle {};", at(tick.x, tick.y), at(tick.x + tick.width, tick.y + tick.height)));
    }
    for (_, connector) in &sc.connectors {
        for x in [connector.x - connector.rail_offset, connector.x + connector.rail_offset] {
            w.segment(connector.rail_stroke, (x, connector.y_start), (x, connector.y_end));
        }
        if let Some(arrow) = connector.arrow {
            w.line(format!(
                "\\fill[qcink] {} -- {} -- {} -- cycle;",
                at(connector.x - arrow.half_width, arrow.base_y),
                at(connector.x + arrow.half_width, arrow.base_y),
                at(arrow.tip.x, arrow.tip.y),
            ));
        }
    }

    for line in &sc.layout.lines {
        for dash in line.dashes(&settings) {
            w.line(format!("\\fill[qcink] {} rectangle {};", at(dash.x, dash.y), at(dash.x + dash.width, dash.y + dash.height)));
        }
        if let Some((content, title)) = gate_text.get(&line.id).zip(line.title) {
            w.label("qc gate label", content, title.x + title.width / 2.0, title.y + title.height / 2.0);
        }
    }

    // Gates, in the SVG's drawing order.
    for gate in &sc.layout.gates {
        let source = sc.gates_by_id.get(&gate.id).copied();
        let gate_label = |w: &mut Writer, cx: f32, cy: f32| {
            if let Some(content) = gate_text.get(&gate.id) {
                w.label("qc gate label", content, cx, cy);
            }
        };
        if let (Some(content), Some(bounds)) = (connector_text.get(&gate.id), gate.connector_label) {
            w.label("qc connector label", content, bounds.x + bounds.width / 2.0, bounds.y + bounds.height / 2.0);
        }
        match &gate.shape {
            GateShape::Reset(Rect { x, y, width, height }) => gate_label(&mut w, x + width / 2.0, y + height / 2.0),
            GateShape::Box(bounds @ Rect { x, y, width, height }) => {
                let measurement = source.is_some_and(|item| *item.operation() == GateType::Measurement);
                if measurement {
                    let metrics = crate::layout::measurement_box_metrics(&settings);
                    w.gate_box(*bounds, metrics.border, settings.corner_radius);
                    let s = metrics.content_size;
                    let k = s / 24.0;
                    let sw = metrics.border.min(s / 6.0).max(0.6) * k;
                    let (mx, my) = (x + (width - s) / 2.0, y + (height - s) / 2.0);
                    w.line(format!(
                        "\\draw[qcink, {}] {} arc[start angle=180, end angle=360, radius={}] -- cycle;",
                        line_width(sw), at(mx + 3.0 * k, my + 19.0 * k), n(9.0 * k),
                    ));
                    w.segment(sw, (mx + 12.0 * k, my + 19.0 * k), (mx + 17.0 * k, my + 12.0 * k));
                } else {
                    for side in &gate.controls {
                        w.dots_and_connector(side, stroke);
                    }
                    if let Some(condition) = &gate.condition {
                        w.condition(condition);
                    }
                    w.gate_box(*bounds, stroke, settings.corner_radius);
                    gate_label(&mut w, x + width / 2.0, y + height / 2.0);
                }
            }
            GateShape::ConnectedBox(geometry) => {
                for side in &gate.controls {
                    w.dots_and_connector(side, stroke);
                }
                if let Some(condition) = &gate.condition {
                    w.condition(condition);
                }
                let radius = crate::layout::box_connection_corner_radius(&settings);
                let b = geometry.gate_box;
                w.gate_box(b, stroke, radius);
                gate_label(&mut w, b.x + b.width / 2.0, b.y + b.height / 2.0);
                if !geometry.markers.is_empty() {
                    let clip_radius = radius.min(b.width.min(b.height) / 2.0);
                    w.line("\\begin{scope}");
                    w.line(format!("\\clip[rounded corners={}] {} rectangle {};", len(clip_radius), at(b.x, b.y), at(b.x + b.width, b.y + b.height)));
                    for marker in &geometry.markers {
                        let (from, to) = if marker.side == crate::layout::BoxSide::Left { (-90, 90) } else { (270, 90) };
                        w.line(format!(
                            "\\fill[qcink] {} arc[start angle={from}, end angle={to}, radius={}] -- cycle;",
                            at(marker.edge_x, marker.center_y - marker.radius), n(marker.radius),
                        ));
                    }
                    w.line("\\end{scope}");
                    // Redraw the outline so the tabs cannot cover it.
                    let inset = stroke / 2.0;
                    let outline = (clip_radius - inset).max(0.0);
                    let corners = if outline > 0.0 { format!(", rounded corners={}", len(outline)) } else { String::new() };
                    w.line(format!(
                        "\\draw[qcink, {}{corners}] {} rectangle {};",
                        line_width(stroke), at(b.x + inset, b.y + inset), at(b.x + b.width - inset, b.y + b.height - inset),
                    ));
                }
            }
            GateShape::Cnot(g) => {
                let x = g.connector.x;
                w.connector(g, stroke);
                for dot in &g.controls {
                    w.control(dot, stroke);
                }
                for target in &g.targets {
                    let (y, r) = (target.center.y, target.radius);
                    w.line(format!("\\draw[qcink, {}] {} circle ({});", line_width(stroke), at(x, y), n(r)));
                    w.segment(stroke, (x - r, y), (x + r, y));
                    w.segment(stroke, (x, y - r), (x, y + r));
                }
            }
            GateShape::Cz(g) => w.dots_and_connector(g, stroke),
            GateShape::ControlledPhase(ControlledPhaseGeometry { symbol, gate_box: b }) => {
                w.dots_and_connector(symbol, stroke);
                w.gate_box(*b, stroke, settings.corner_radius);
                gate_label(&mut w, b.x + b.width / 2.0, b.y + b.height / 2.0);
            }
            GateShape::Swap(g) if g.style == SwapStyle::Crossing => {
                for cross in &g.crosses {
                    let (rail_offset, rail_stroke) = crate::layout::classical_rail_geometry_for(g.bounds.width, stroke);
                    let half = (stroke / 2.0 + SWAP_ERASE_MARGIN).max(rail_offset + rail_stroke / 2.0 + SWAP_ERASE_MARGIN);
                    w.line(format!("\\fill[qcpaper] {} rectangle {};", at(g.bounds.x, cross.center.y - half), at(g.bounds.x + g.bounds.width, cross.center.y + half)));
                }
                for s in &g.strands {
                    let path = format!(
                        "{} .. controls {} and {} .. {}",
                        at(s.start.x, s.start.y), at(s.control_a.x, s.control_a.y), at(s.control_b.x, s.control_b.y), at(s.end.x, s.end.y),
                    );
                    w.line(format!("\\draw[qcpaper, {}] {path};", line_width(g.break_width)));
                    w.line(format!("\\draw[qcink, {}] {path};", line_width(stroke)));
                }
            }
            GateShape::Swap(g) => {
                let x = g.connector.x;
                for (from, to) in g.connector_runs() {
                    w.segment(stroke, (x, from), (x, to));
                }
                for cross in &g.crosses {
                    let (y, h) = (cross.center.y, cross.half_extent);
                    w.segment(stroke, (x - h, y - h), (x + h, y + h));
                    w.segment(stroke, (x - h, y + h), (x + h, y - h));
                }
            }
        }
        // Over a symbol, as in SVG.
        if matches!(gate.shape, GateShape::Cnot(_) | GateShape::Cz(_) | GateShape::ControlledPhase(_) | GateShape::Swap(_)) {
            for side in &gate.controls {
                w.dots_and_connector(side, stroke);
            }
            if let Some(condition) = &gate.condition {
                w.condition(condition);
            }
        }
    }

    // Wire labels, right-aligned against the figure.
    for wire in 0..document.rows() {
        if let Some(content) = wire_text.get(&LabelKey::Wire(wire)) {
            w.label("qc wire label, anchor=east", content, sc.label_right, sc.layout.wire_ys[wire]);
        }
    }
    for placed in &sc.span_labels {
        if let Some(brace) = &placed.brace {
            w.brace(brace, stroke);
        }
        if let Some(content) = wire_text.get(&placed.key) {
            let anchor = match placed.side {
                crate::models::LabelSide::Left => "east",
                crate::models::LabelSide::Right => "west",
            };
            w.label(&format!("qc wire label, anchor={anchor}"), content, placed.x, placed.y);
        }
    }
    w.out.push_str("\\end{tikzpicture}\n\\end{document}\n");
    Ok(w.out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext as _;
    use crate::{
        models::{WireLabel, test_support::lock_ids},
        svg_export::TextLine,
        test_circuits,
    };

    fn export(document: &CircuitDocument) -> String {
        let labels = test_circuits::labels(document);
        write_tikz(document, &labels.gates, &labels.wires, &labels.connectors).unwrap()
    }

    fn reference(name: &str) -> CircuitDocument {
        test_circuits::circuits().into_iter().find(|(n, _)| *n == name).unwrap().1
    }

    fn count(source: &str, needle: &str) -> usize {
        source.matches(needle).count()
    }

    #[test]
    fn output_is_a_standalone_document_without_quantikz() {
        let _guard = lock_ids();
        for (name, document) in test_circuits::circuits() {
            let tikz = export(&document);
            assert!(tikz.contains("\\documentclass[tikz,border=2pt]{standalone}"), "{name}");
            assert_eq!(count(&tikz, "\\begin{tikzpicture}"), 1, "{name}");
            assert_eq!(count(&tikz, "\\end{tikzpicture}"), 1, "{name}");
            assert!(tikz.ends_with("\\end{document}\n"), "{name}");
            assert!(!tikz.to_lowercase().contains("quantikz"), "{name}");
            assert!(tikz.contains("\\def\\qcscale{0.5}"), "{name}");
            assert!(tikz.contains("\\colorlet{qcink}{black}"), "{name}");
        }
    }

    #[test]
    fn output_is_deterministic() {
        let _guard = lock_ids();
        for (name, document) in test_circuits::circuits() {
            assert_eq!(export(&document), export(&document), "{name}");
        }
    }

    #[test]
    fn empty_circuit_draws_only_wires() {
        let _guard = lock_ids();
        let tikz = export(&reference("empty"));
        assert_eq!(count(&tikz, "\\draw[qcink"), 2);
        assert_eq!(count(&tikz, "\\node"), 0);
        assert!(!tikz.contains("amsmath"));
    }

    #[test]
    fn bell_circuit_has_a_labelled_box_a_control_dot_and_a_target_circle() {
        let _guard = lock_ids();
        let tikz = export(&reference("bell"));
        assert_eq!(count(&tikz, "\\filldraw[fill=qcpaper"), 1);
        assert_eq!(count(&tikz, "{H};"), 1);
        assert_eq!(count(&tikz, "\\fill[qcink] ("), 1);
        assert_eq!(count(&tikz, "circle ("), 2);
    }

    #[test]
    fn measurements_draw_a_meter_classical_rails_a_routed_arrow_and_its_label() {
        let _guard = lock_ids();
        let tikz = export(&reference("measured"));
        assert_eq!(count(&tikz, "arc[start angle=180, end angle=360"), 2);
        assert_eq!(count(&tikz, "-- cycle;"), 3, "two meter arcs and one arrowhead");
        assert!(tikz.contains("{m\\_0};"));
        // The classical destination wire is drawn as two rails.
        let (_, rail) = crate::layout::classical_rail_geometry(&reference("measured").render_settings);
        assert!(count(&tikz, &format!("line width={{{}*\\qcscale pt}}", n(rail))) >= 4);
    }

    #[test]
    fn feedback_conditions_draw_rails_and_a_control_dot() {
        let _guard = lock_ids();
        let tikz = export(&reference("feedback"));
        // Two conditioned gates: a pair of rails and a control dot each, plus the arrowhead.
        assert_eq!(count(&tikz, "\\fill[qcink] ("), 2 * 2 + 2 + 1);
    }

    #[test]
    fn reset_and_ended_wire_draw_a_tick_and_stop_the_wire() {
        let _guard = lock_ids();
        let tikz = export(&reference("reset_and_end"));
        assert!(tikz.contains("{$q_0$};"), "LaTeX wire labels are math");
        assert!(tikz.contains("{Anc};"));
        assert!(tikz.contains("anchor=east"));
        assert!(tikz.contains("amsmath"));
        // Ended wire 0 has nothing drawn between its meter and its reset.
        let document = reference("reset_and_end");
        let labels = test_circuits::labels(&document);
        let sc = scene(&document, &labels.gates, &labels.wires, &labels.connectors);
        let y = sc.layout.wire_ys[0];
        let strokes: Vec<_> = sc.wire_strokes.iter().filter(|s| s.y == y).collect();
        assert_eq!(strokes.len(), 2, "before the meter, and from the reset on");
        assert!(strokes[0].end < strokes[1].start);
        assert_eq!(count(&tikz, "\\fill[qcink] ("), 1, "one end tick");
    }

    #[test]
    fn every_gate_family_is_drawn() {
        let _guard = lock_ids();
        let tikz = export(&reference("every_gate"));
        // Crossing SWAP: white erase patches and spline strands.
        assert_eq!(count(&tikz, ".. controls"), 4);
        assert_eq!(count(&tikz, "\\fill[qcpaper]"), 2);
        // Block with connection markers: clipped scope and four tabs.
        assert_eq!(count(&tikz, "\\begin{scope}"), 1);
        assert_eq!(count(&tikz, "arc[start angle=-90, end angle=90"), 2);
        assert_eq!(count(&tikz, "arc[start angle=270, end angle=90"), 2);
        // Every labelled box is drawn once.
        for label in ["{H};", "{U};", "{V};", "{W};", "{XX};", "{YY};", "{ZZ};"] {
            assert_eq!(count(&tikz, label), 1, "{label}");
        }
        assert!(tikz.contains("{\\textbackslash{}phi};"));
    }

    #[test]
    fn plain_text_special_characters_are_escaped_and_latex_is_math() {
        let _guard = lock_ids();
        let tikz = export(&reference("special_text"));
        assert!(tikz.contains(r"{a\_b \& 50\% \#1};"));
        assert!(tikz.contains(r"{\{x\}\textasciitilde{}\textasciicircum{}\textbackslash{}y\$};"));
        assert!(tikz.contains(r"{$\frac{a+b}{\sqrt{2}}$};"));
        assert!(tikz.contains("\\usepackage{amsmath,amssymb}"));
    }

    #[test]
    fn wide_labels_keep_the_layout_box_width() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(1, 1).unwrap();
        let id = document.place(GateType::SingleQubit, 0, vec![0], r"\frac{a}{b}+\frac{c}{d}+e").unwrap();
        document.set_gate_latex(id, true);
        let label = |width| Label::Text {
            family: "serif".into(),
            lines: vec![TextLine { text: String::new(), width, baseline: 12.0 }],
            line_height: 20.0,
        };
        let wide = write_tikz(&document, &HashMap::from([(id, label(150.0))]), &HashMap::new(), &HashMap::new()).unwrap();
        let narrow = write_tikz(&document, &HashMap::from([(id, label(10.0))]), &HashMap::new(), &HashMap::new()).unwrap();
        let width = |tikz: &str| {
            let line = tikz.lines().find(|line| line.contains("\\filldraw")).unwrap();
            let corners: Vec<f32> = line.split(['(', ',', ')']).filter_map(|part| part.parse().ok()).collect();
            corners[2] - corners[0]
        };
        assert!(width(&wide) > 150.0, "the box grows with the label: {}", width(&wide));
        assert!(width(&narrow) < 60.0);
    }

    #[test]
    fn broken_latex_is_reported_with_its_feature_column_and_wire() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(2, 3).unwrap();
        let id = document.place(GateType::SingleQubit, 2, vec![1], r"\frac{a}{").unwrap();
        document.set_gate_latex(id, true);
        let labels = test_circuits::labels(&document);
        let error = write_tikz(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap_err();
        assert_eq!(error.feature, "LaTeX label");
        assert_eq!((error.column, error.wire), (Some(3), 2));
        assert_eq!(error.to_string(), "LaTeX label at column 3, wire 2 has an opening brace that is never closed");

        let mut document = CircuitDocument::new(2, 1).unwrap();
        document.set_wire_label(1, WireLabel { text: "a$b".into(), render_latex: true, classical: false });
        let labels = test_circuits::labels(&document);
        let error = write_tikz(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap_err();
        assert_eq!(error.to_string(), "LaTeX wire label, wire 2 contains an unescaped $");
    }

    #[test]
    fn numbers_drop_noise_and_negative_zero() {
        assert_eq!(n(20.0), "20");
        assert_eq!(n(-0.0001), "0");
        assert_eq!(n(1.23449), "1.234");
        assert_eq!(n(-3.5), "-3.5");
    }

    /// The numbers on a drawing line, outside its options.
    fn coordinates(line: &str) -> Vec<f32> {
        let drawn = line.split_once("] ").map_or(line, |(_, rest)| rest);
        drawn.split(['(', ',', ')', ';', ' ']).filter_map(|part| part.parse().ok()).collect()
    }

    fn drawn_width(line: &str) -> f32 {
        line.split_once("line width={").and_then(|(_, rest)| rest.split_once('*')).unwrap().0.parse().unwrap()
    }

    #[test]
    fn open_rings_are_drawn_and_no_line_enters_them() {
        let _guard = lock_ids();
        for thickness in [0.5, 2.0, 5.0] {
            let mut document = test_circuits::open_controls();
            document.render_settings.line_thickness = thickness;
            let tikz = export(&document);
            let gate_size = document.render_settings.gate_size;
            // Centre and hole radius. CNOT targets are circles too, but much larger.
            let rings: Vec<(f32, f32, f32)> = tikz.lines()
                .filter(|line| line.contains("\\draw[qcink") && line.contains(" circle ("))
                .filter_map(|line| match coordinates(line)[..] {
                    [x, y, radius] if radius < gate_size * 0.2 => Some((x, y, radius - drawn_width(line) / 2.0)),
                    _ => None,
                })
                .collect();
            // Six open controls and one open condition.
            assert_eq!(rings.len(), 7, "lt {thickness}:\n{tikz}");

            // Every wire, rail and connector, as the rectangle it covers.
            let mut lines = Vec::new();
            for line in tikz.lines() {
                if line.contains("\\draw[qcink") && line.contains(" -- ") && !line.contains("arc[") {
                    let [x0, y0, x1, y1] = coordinates(line)[..] else { panic!("{line}") };
                    let half = drawn_width(line) / 2.0;
                    // Butt caps: the stroke widens the line sideways only.
                    let (dx, dy) = if y0 == y1 { (0.0, half) } else if x0 == x1 { (half, 0.0) } else { (0.0, 0.0) };
                    lines.push((x0.min(x1) - dx, y0.min(y1) - dy, x0.max(x1) + dx, y0.max(y1) + dy, line));
                } else if line.contains("\\fill[qcink]") && line.contains(" rectangle ") {
                    let [x0, y0, x1, y1] = coordinates(line)[..] else { panic!("{line}") };
                    lines.push((x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1), line));
                }
            }
            for &(x, y, hole) in &rings {
                for &(left, top, right, bottom, line) in &lines {
                    let distance = (x - x.clamp(left, right)).hypot(y - y.clamp(top, bottom));
                    assert!(distance >= hole - 0.01, "lt {thickness}: ring at ({x},{y}) is crossed by {line}");
                }
            }
        }
    }

    /// Compile `source` with plain `pdflatex` in `directory`.
    fn compile(pdflatex: &str, directory: &std::path::Path, name: &str, source: &str) -> Result<(), String> {
        std::fs::write(directory.join(format!("{name}.tex")), source).unwrap();
        let output = std::process::Command::new(pdflatex)
            .args(["-interaction=nonstopmode", "-halt-on-error", "-no-shell-escape"])
            .arg(format!("{name}.tex"))
            .current_dir(directory)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        if output.status.success() && directory.join(format!("{name}.pdf")).exists() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stdout).into_owned())
        }
    }

    /// Compiles every reference circuit, which together use every gate family,
    /// with plain `pdflatex`. Skipped when `pdflatex` is not installed.
    #[test]
    fn exports_compile_with_pdflatex() {
        let Some(pdflatex) = test_circuits::find_pdflatex() else {
            eprintln!("skipping: pdflatex is not installed");
            return;
        };
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let open = [("open_controls", test_circuits::open_controls())];
        for (name, document) in test_circuits::circuits().into_iter().chain(open) {
            if let Err(log) = compile(pdflatex, directory.path(), name, &export(&document)) {
                panic!("pdflatex failed for {name}:\n{log}");
            }
        }
    }

    fn tricky_labels() -> CircuitDocument {
        let mut document = CircuitDocument::new(6, 3).unwrap();
        let latex = [r"\abs{x}", r"\norm{x}", r"\mathscr{H}", "ψ", r"\text{ψ}", "a\\ ", r"|ψ⟩ \otimes \langle 0|", r"\left|\psi\right\rangle ≠ α†"];
        for (row, label) in latex.iter().enumerate().take(6) {
            let id = document.place(GateType::SingleQubit, 0, vec![row], label).unwrap();
            document.set_gate_latex(id, true);
        }
        document.place(GateType::SingleQubit, 1, vec![0], "<0|").unwrap();
        document.place(GateType::SingleQubit, 1, vec![1], "ψ ≤ 1, é").unwrap();
        document.place(GateType::SingleQubit, 1, vec![2], "two\nlines").unwrap();
        let id = document.place(GateType::SingleQubit, 2, vec![3], latex[6]).unwrap();
        document.set_gate_latex(id, true);
        let id = document.place(GateType::SingleQubit, 2, vec![4], latex[7]).unwrap();
        document.set_gate_latex(id, true);
        document.set_wire_label(0, WireLabel { text: r"|\psi\rangle".into(), render_latex: true, classical: false });
        document.set_wire_label(1, WireLabel { text: "|ψ⟩".into(), render_latex: true, classical: false });
        document.set_wire_label(2, WireLabel { text: "<in>|x|".into(), render_latex: false, classical: false });
        document.set_wire_label(3, WireLabel { text: "a\nb".into(), render_latex: false, classical: false });
        document
    }

    #[test]
    fn labels_the_editor_renders_compile_with_pdflatex() {
        let Some(pdflatex) = test_circuits::find_pdflatex() else {
            eprintln!("skipping: pdflatex is not installed");
            return;
        };
        let _guard = lock_ids();
        let document = tricky_labels();
        let tikz = export(&document);
        assert!(tikz.contains("\\usepackage[T1]{fontenc}"));
        assert!(tikz.contains("\\usepackage{mathrsfs}"));
        assert!(tikz.contains("\\providecommand{\\abs}"));
        assert!(tikz.contains("\\providecommand{\\norm}"));
        assert!(tikz.contains(r"{$\mathscr{H}$};"));
        assert!(tikz.contains(r"{$\psi $};"));
        assert!(tikz.contains(r"{$\text{\ensuremath{\psi}}$};"));
        assert!(tikz.contains("{$a\\ $};"), "the space after a backslash is kept");
        assert!(tikz.contains(r"{\ensuremath{\psi} \ensuremath{\leq} 1, é};"));
        assert!(tikz.contains(r"align=center] at"));
        assert!(tikz.contains(r"{two \\ lines};"));
        assert!(tikz.contains("align=right"));
        let directory = tempfile::tempdir().unwrap();
        if let Err(log) = compile(pdflatex, directory.path(), "tricky", &tikz) {
            panic!("pdflatex failed:\n{log}");
        }
    }

    #[test]
    fn preamble_extras_appear_only_when_needed() {
        let _guard = lock_ids();
        let tikz = export(&reference("bell"));
        assert!(tikz.contains("\\usepackage[T1]{fontenc}"));
        for absent in ["\\usepackage{mathrsfs}", "\\providecommand", "amsmath"] {
            assert!(!tikz.contains(absent), "{absent}");
        }
    }

    #[test]
    fn labels_pdflatex_cannot_typeset_are_errors_with_one_based_positions() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(4, 3).unwrap();
        // A controlled phase's wire is its topmost one.
        let id = document.place(GateType::ControlledPhase, 1, vec![3, 1], "😀").unwrap();
        let labels = test_circuits::labels(&document);
        let error = write_tikz(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap_err();
        assert_eq!((error.column, error.wire), (Some(2), 2), "{id:?}");
        assert!(error.reason.contains("😀"));

        let mut document = CircuitDocument::new(1, 1).unwrap();
        let id = document.place(GateType::SingleQubit, 0, vec![0], "a\\").unwrap();
        document.set_gate_latex(id, true);
        let labels = test_circuits::labels(&document);
        let error = write_tikz(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap_err();
        assert_eq!(error.to_string(), "LaTeX label at column 1, wire 1 ends with a lone backslash");

        document.set_gate_latex(id, false);
        document.set_wire_label(0, WireLabel { text: "日本".into(), render_latex: false, classical: false });
        let labels = test_circuits::labels(&document);
        let error = write_tikz(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap_err();
        assert_eq!(error.feature, "Wire label");
    }

    #[gpui::test]
    fn circuit_tikz_measures_labels_from_the_editor(cx: &mut gpui::TestAppContext) {
        struct TestView;

        impl gpui::Render for TestView {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                gpui::div()
            }
        }

        let _guard = lock_ids();
        let window = cx.add_window(|_, _| TestView);
        cx.update_window(window.into(), |_, window, cx| {
            let mut document = CircuitDocument::new(2, 2).unwrap();
            document.place(GateType::SingleQubit, 0, vec![0], "Plain & simple").unwrap();
            let math = document.place(GateType::SingleQubit, 1, vec![1], r"\frac{H}{2}").unwrap();
            document.set_gate_latex(math, true);
            let mut circuit = Circuit::default();
            circuit.replace_document(document, cx);
            let tikz = circuit_tikz(&circuit, &TextStyle::default(), window, cx).unwrap();
            assert!(tikz.contains(r"{Plain \& simple};"));
            assert!(tikz.contains(r"{$\frac{H}{2}$};"));
            assert!(!tikz.contains("quantikz"));
        }).unwrap();
    }
}
