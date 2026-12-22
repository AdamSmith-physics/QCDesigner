//! Serialize the editor's logical circuit geometry as a standalone SVG.

use std::{collections::HashMap, fmt::Write as _, sync::Arc};

use anyhow::{Context as _, Result};
use gpui_kit::{App, TextStyle, Window, px};

#[cfg(test)]
use crate::layout::layout;

use crate::{
    layout::{CnotGeometry, ControlDot, ControlledPhaseGeometry, FeedbackConnector, GateShape, LabelSize, Point, Rect, SWAP_ERASE_MARGIN, CONNECTOR_LABEL_FONT_SIZE, layout_with_connector_labels, row_pitch},
    end_labels::LabelKey,
    models::{Circuit, CircuitDocument, RenderSettings},
    utils::{GateId, GateType, SwapStyle, defaults::render_settings::WIRE_LABEL_FONT_SIZE},
};

pub(crate) enum Label {
    Text {
        family: String,
        lines: Vec<TextLine>,
        line_height: f32,
    },
    Math {
        size: LabelSize,
        svg: Arc<[u8]>,
    },
}

pub(crate) struct TextLine {
    pub(crate) text: String,
    pub(crate) width: f32,
    pub(crate) baseline: f32,
}

impl Label {
    pub(crate) fn size(&self) -> LabelSize {
        match self {
            Self::Text {
                lines, line_height, ..
            } => LabelSize {
                width: lines
                    .iter()
                    .map(|line| line.width)
                    .fold(0.0, f32::max)
                    .ceil(),
                height: lines.len() as f32 * line_height,
            },
            Self::Math { size, .. } => *size,
        }
    }

    fn write(&self, svg: &mut String, index: usize, cx: f32, cy: f32, font_size: f32) -> Result<()> {
        let size = self.size();
        match self {
            Self::Text {
                family,
                lines,
                line_height,
            } => {
                let family = escape_xml(family);
                let x = cx - size.width / 2.0;
                let top = cy - size.height / 2.0;
                for (index, line) in lines
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| line.width > 0.0)
                {
                    let y = top + index as f32 * line_height + line.baseline;
                    let width = line.width;
                    let text = escape_xml(&line.text);
                    writeln!(svg, r#"<text x="{x}" y="{y}" font-family="{family}" font-size="{font_size}" xml:space="preserve" textLength="{width}" lengthAdjust="spacingAndGlyphs">{text}</text>"#).unwrap();
                }
            }
            Self::Math { svg: bytes, .. } => {
                let x = cx - size.width / 2.0;
                let y = cy - size.height / 2.0;
                write_math(svg, bytes, index, x, y, size)?;
            }
        }
        Ok(())
    }
}

impl Label {
    fn write_right(&self, svg: &mut String, index: usize, right: f32, cy: f32) -> Result<()> {
        let size = self.size();
        match self {
            Self::Text { family, lines, line_height } => {
                let family = escape_xml(family);
                let top = cy - size.height / 2.0;
                for (line_index, line) in lines.iter().enumerate().filter(|(_, line)| line.width > 0.0) {
                    let y = top + line_index as f32 * line_height + line.baseline;
                    let text = escape_xml(&line.text);
                    writeln!(svg, r#"<text x="{right}" y="{y}" text-anchor="end" font-family="{family}" font-size="{WIRE_LABEL_FONT_SIZE}" xml:space="preserve" textLength="{}" lengthAdjust="spacingAndGlyphs">{text}</text>"#, line.width).unwrap();
                }
            }
            Self::Math { svg: bytes, .. } => write_math(svg, bytes, index, right - size.width, cy - size.height / 2.0, size)?,
        }
        Ok(())
    }

    /// As `write_right`, for a wire label starting at `left`.
    fn write_left(&self, svg: &mut String, index: usize, left: f32, cy: f32) -> Result<()> {
        let size = self.size();
        match self {
            Self::Text { family, lines, line_height } => {
                let family = escape_xml(family);
                let top = cy - size.height / 2.0;
                for (line_index, line) in lines.iter().enumerate().filter(|(_, line)| line.width > 0.0) {
                    let y = top + line_index as f32 * line_height + line.baseline;
                    let text = escape_xml(&line.text);
                    writeln!(svg, r#"<text x="{left}" y="{y}" font-family="{family}" font-size="{WIRE_LABEL_FONT_SIZE}" xml:space="preserve" textLength="{}" lengthAdjust="spacingAndGlyphs">{text}</text>"#, line.width).unwrap();
                }
            }
            Self::Math { svg: bytes, .. } => write_math(svg, bytes, index, left, cy - size.height / 2.0, size)?,
        }
        Ok(())
    }
}

fn write_math(
    svg: &mut String,
    bytes: &[u8],
    index: usize,
    x: f32,
    y: f32,
    size: LabelSize,
) -> Result<()> {
    let source = std::str::from_utf8(bytes)?;
    let document = roxmltree::Document::parse(source)?;
    let root = document.root_element();
    let root_range = root.range();
    let prefix = format!("label{index}-");
    let mut edits = Vec::new();
    for node in root.descendants().filter(|node| node.is_element()) {
        for attr in node.attributes() {
            let range = attr.range_value();
            let value = &source[range.clone()];
            match attr.name() {
                "width" if node == root => edits.push((range, size.width.to_string())),
                "height" if node == root => edits.push((range, size.height.to_string())),
                "id" => edits.push((range.start..range.start, prefix.clone())),
                "href" if value.starts_with('#') => {
                    edits.push((range.start + 1..range.start + 1, prefix.clone()));
                }
                _ => {
                    for (offset, _) in value.match_indices("url(#") {
                        let start = range.start + offset + "url(#".len();
                        edits.push((start..start, prefix.clone()));
                    }
                }
            }
        }
    }

    // Inline the original vector paths. Preserve Typst's viewBox and shift
    // definition IDs and their references into this label's namespace.
    let mut cursor = root_range.start + "<svg".len();
    svg.push_str(&source[root_range.start..cursor]);
    write!(svg, r#" x="{x}" y="{y}""#)?;
    edits.sort_by_key(|(range, _)| range.start);
    for (range, replacement) in edits {
        svg.push_str(&source[cursor..range.start]);
        svg.push_str(&replacement);
        cursor = range.end;
    }
    svg.push_str(&source[cursor..root_range.end]);
    svg.push('\n');
    Ok(())
}

/// A CSS `font-family` list naming `family` as one quoted string, then the
/// generic family from the bundled table (`serif` or `sans-serif`). Backslashes, quotes and control characters are escaped
/// for the CSS string; the caller XML-escapes the attribute.
fn css_font_family(family: &str) -> String {
    let mut css = String::with_capacity(family.len() + 16);
    css.push('\'');
    for ch in family.chars() {
        match ch {
            '\\' => css.push_str("\\\\"),
            '\'' => css.push_str("\\'"),
            '\u{0}'..='\u{1f}' | '\u{7f}' => write!(css, "\\{:x} ", ch as u32).unwrap(),
            _ => css.push(ch),
        }
    }
    css.push_str("', ");
    css.push_str(crate::fonts::generic_family(family));
    css
}

fn escape_xml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\t' | '\n' | '\r' => escaped.push(ch),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => escaped.push('\u{fffd}'),
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// The measured labels of a figure.
pub(crate) struct LabelSet {
    pub gates: HashMap<GateId, Label>,
    pub wires: HashMap<LabelKey, Label>,
    pub connectors: HashMap<GateId, Label>,
}

/// Snapshot the current figure, including the text metrics used by GPUI.
pub fn circuit_svg(
    circuit: &Circuit,
    style: &TextStyle,
    window: &Window,
    cx: &App,
) -> Result<String> {
    let LabelSet { gates, wires, connectors } = measure_labels(circuit, style, window, cx)?;
    write_svg_with_connectors(circuit.document(), &gates, &wires, &connectors)
}

/// Measure every label with the editor's text metrics and compile LaTeX labels.
pub(crate) fn measure_labels(
    circuit: &Circuit,
    style: &TextStyle,
    window: &Window,
    cx: &App,
) -> Result<LabelSet> {
    let document = circuit.document();
    let font_size = px(document.render_settings.gate_label_font_size());
    let line_height = crate::components::label_line_height(style, font_size, window);
    let family = css_font_family(&style.font_family);
    let mut labels = HashMap::new();
    for gate in document
        .gates()
        .filter(|gate| crate::layout::has_gate_label(gate))
    {
        let label = if gate.render_latex {
            let (svg, width, height) = circuit
                .latex_label(gate.id())
                .read(cx)
                .compiled_svg()
                .with_context(|| {
                    format!(
                        "LaTeX label on wire {}, column {}",
                        gate.body_span().start() + 1,
                        gate.column() + 1
                    )
                })?;
            Label::Math {
                size: LabelSize { width, height },
                svg,
            }
        } else {
            let lines = window.text_system().shape_text(
                gate.label.clone().into(),
                font_size,
                &[style.to_run(gate.label.len())],
                None,
                None,
            )?;
            Label::Text {
                family: family.clone(),
                lines: lines
                    .iter()
                    .map(|line| {
                        let metrics = &line.unwrapped_layout;
                        TextLine {
                            text: line.text.to_string(),
                            width: f32::from(metrics.width),
                            baseline: f32::from(
                                (line_height - metrics.ascent - metrics.descent) / 2.0
                                    + metrics.ascent,
                            ),
                        }
                    })
                    .collect(),
                line_height: f32::from(line_height),
            }
        };
        labels.insert(gate.id(), label);
    }
    // Slice titles go with the gate labels, under their line's ID.
    for line in document.lines().filter(|line| !line.title().is_empty()) {
        let label = if line.latex() {
            let (svg, width, height) = circuit
                .latex_label(line.id())
                .read(cx)
                .compiled_svg()
                .with_context(|| format!("LaTeX slice title before column {}", line.boundary() + 1))?;
            Label::Math { size: LabelSize { width, height }, svg }
        } else {
            let lines = window.text_system().shape_text(line.title().to_string().into(), font_size, &[style.to_run(line.title().len())], None, None)?;
            Label::Text { family: family.clone(), lines: lines.iter().map(|line| { let metrics = &line.unwrapped_layout; TextLine { text: line.text.to_string(), width: f32::from(metrics.width), baseline: f32::from((line_height - metrics.ascent - metrics.descent) / 2.0 + metrics.ascent) } }).collect(), line_height: f32::from(line_height) }
        };
        labels.insert(line.id(), label);
    }
    let mut wire_labels = HashMap::new();
    let font_size = px(WIRE_LABEL_FONT_SIZE);
    let line_height = crate::components::label_line_height(style, font_size, window);
    let plain = document.wire_labels().iter().enumerate()
        .filter(|(_, label)| !label.text.is_empty())
        .map(|(wire, label)| (LabelKey::Wire(wire), wire, &label.text, label.render_latex));
    let spans = document.span_labels().iter().enumerate()
        .map(|(index, label)| (LabelKey::Span(index), label.first, &label.text, label.render_latex));
    for (key, wire, text, render_latex) in plain.chain(spans) {
        let rendered = if render_latex {
            let compiled = crate::utils::latex_renderer::latex_to_svg(text, WIRE_LABEL_FONT_SIZE, document.math_font())
                .map_err(|error| anyhow::anyhow!("LaTeX label on wire {}: {error}", wire + 1))?;
            Label::Math { size: LabelSize { width: compiled.width_pt, height: compiled.height_pt }, svg: Arc::from(compiled.svg_bytes) }
        } else {
            let lines = window.text_system().shape_text(text.clone().into(), font_size, &[style.to_run(text.len())], None, None)?;
            Label::Text { family: family.clone(), lines: lines.iter().map(|line| { let metrics = &line.unwrapped_layout; TextLine { text: line.text.to_string(), width: f32::from(metrics.width), baseline: f32::from((line_height - metrics.ascent - metrics.descent) / 2.0 + metrics.ascent) } }).collect(), line_height: f32::from(line_height) }
        };
        wire_labels.insert(key, rendered);
    }
    let mut connector_labels = HashMap::new();
    for gate in document.gates().filter(|gate| !gate.connector_label().is_empty()) {
        let text = gate.connector_label();
        let font_size = px(CONNECTOR_LABEL_FONT_SIZE);
        let line_height = crate::components::label_line_height(style, font_size, window);
        let lines = window.text_system().shape_text(text.to_string().into(), font_size, &[style.to_run(text.len())], None, None)?;
        let label = Label::Text {
            family: family.clone(),
            lines: lines.iter().map(|line| {
                let metrics = &line.unwrapped_layout;
                TextLine {
                    text: line.text.to_string(),
                    width: metrics.width.into(),
                    baseline: ((line_height - metrics.ascent - metrics.descent) / 2.0 + metrics.ascent).into(),
                }
            }).collect(),
            line_height: line_height.into(),
        };
        connector_labels.insert(gate.id(), label);
    }
    Ok(LabelSet { gates: labels, wires: wire_labels, connectors: connector_labels })
}

/// A gate box: SVG centres the border on the path, so inset the path to keep
/// the outside edge where the GPUI box has it.
fn write_box(svg: &mut String, Rect { x, y, width, height }: Rect, settings: &RenderSettings) {
    let stroke = settings.line_thickness;
    let inset = stroke / 2.0;
    let radius = (settings.corner_radius.min(width.min(height) / 2.0) - inset).max(0.0);
    writeln!(svg, r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="white" stroke="black" stroke-width="{stroke}"/>"#, x + inset, y + inset, width - stroke, height - stroke).unwrap();
}

/// Redraw a gate-box outline after connection markers so tabs cannot cover it.
fn write_box_outline(svg: &mut String, Rect { x, y, width, height }: Rect, settings: &RenderSettings) {
    let stroke = settings.line_thickness;
    let inset = stroke / 2.0;
    let radius = (settings.corner_radius.min(width.min(height) / 2.0) - inset).max(0.0);
    writeln!(svg, r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="none" stroke="black" stroke-width="{stroke}"/>"#, x + inset, y + inset, width - stroke, height - stroke).unwrap();
}

/// The path data of a symbol's connector, broken at its open controls.
fn connector_path(g: &CnotGeometry) -> String {
    let x = g.connector.x;
    let runs: Vec<String> = g.connector_runs().iter().map(|(from, to)| format!("M{x} {from}V{to}")).collect();
    runs.join(" ")
}

fn write_brace(svg: &mut String, brace: &crate::end_labels::Brace, stroke: f32) {
    use crate::end_labels::BraceSegment;
    let mut path = format!("M{} {}", brace.start.x, brace.start.y);
    for segment in brace.segments {
        match segment {
            BraceSegment::Line(to) => write!(path, "L{} {}", to.x, to.y).unwrap(),
            BraceSegment::Curve { control, to } => write!(path, "Q{} {} {} {}", control.x, control.y, to.x, to.y).unwrap(),
        }
    }
    writeln!(svg, r#"<path d="{path}" fill="none" stroke="black" stroke-width="{stroke}"/>"#).unwrap();
}

/// A control dot, or a ring with the same outer radius when `ring` gives its stroke.
fn write_dot(svg: &mut String, x: f32, y: f32, radius: f32, ring: Option<f32>) {
    match ring {
        None => writeln!(svg, r#"<circle cx="{x}" cy="{y}" r="{radius}"/>"#),
        Some(stroke) => writeln!(svg, r#"<circle cx="{x}" cy="{y}" r="{}" fill="none" stroke="black" stroke-width="{stroke}"/>"#, radius - stroke / 2.0),
    }
    .unwrap();
}

fn write_control(svg: &mut String, dot: &ControlDot, line_thickness: f32) {
    let ring = dot.open.then(|| crate::layout::ring_stroke(dot.radius, line_thickness));
    write_dot(svg, dot.center.x, dot.center.y, dot.radius, ring);
}

/// A gate's classical condition: its rails, then its dot or ring.
fn write_condition(svg: &mut String, condition: &FeedbackConnector) {
    for Rect { x, y, width, height } in condition.rails.into_iter().flatten() {
        writeln!(svg, r#"<rect x="{x}" y="{y}" width="{width}" height="{height}"/>"#).unwrap();
    }
    let Point { x, y } = condition.control;
    write_dot(svg, x, y, condition.radius, condition.ring);
}

/// The connector and control dots of a CNOT-style symbol without targets.
fn write_dots_and_connector(svg: &mut String, g: &CnotGeometry, stroke: f32) {
    let path = connector_path(g);
    if !path.is_empty() {
        writeln!(svg, r#"<path d="{path}" stroke="black" stroke-width="{stroke}"/>"#).unwrap();
    }
    for dot in &g.controls {
        write_control(svg, dot, stroke);
    }
}

#[cfg(test)]
fn write_svg(document: &CircuitDocument, labels: &HashMap<GateId, Label>) -> Result<String> {
    write_svg_labeled(document, labels, &HashMap::new())
}

#[cfg(test)]
fn write_svg_labeled(document: &CircuitDocument, labels: &HashMap<GateId, Label>, wire_labels: &HashMap<LabelKey, Label>) -> Result<String> {
    write_svg_with_connectors(document, labels, wire_labels, &HashMap::new())
}

/// One stroked wire piece: a horizontal line at `y` from `start` to `end`.
#[derive(Clone, Copy)]
pub(crate) struct WireStroke {
    pub y: f32,
    pub start: f32,
    pub end: f32,
    pub width: f32,
}

/// What both exporters take from the layout: positions, the extent of the
/// figure, the wires split into drawn strokes and the routed connectors.
pub(crate) struct Scene<'a> {
    pub layout: crate::layout::CircuitLayout,
    pub gates_by_id: HashMap<GateId, &'a crate::models::Gate>,
    pub settings: RenderSettings,
    pub label_right: f32,
    /// Right-hand labels and braced labels.
    pub span_labels: Vec<crate::end_labels::PlacedLabel>,
    /// Extent of the content, before the export margin.
    pub view_x: f32,
    pub view_y: f32,
    pub view_right: f32,
    pub view_bottom: f32,
    pub wire_strokes: Vec<WireStroke>,
    pub connectors: Vec<(usize, crate::layout::ResultConnector)>,
}

/// Margin added around the figure in exports.
pub(crate) const EXPORT_MARGIN: f32 = 8.0;

pub(crate) fn scene<'a>(
    document: &'a CircuitDocument,
    labels: &HashMap<GateId, Label>,
    wire_labels: &HashMap<LabelKey, Label>,
    connector_labels: &HashMap<GateId, Label>,
) -> Scene<'a> {
    let sizes = labels
        .iter()
        .map(|(&id, label)| (id, label.size()))
        .collect();
    let connector_sizes = connector_labels.iter().map(|(&id, label)| (id, label.size())).collect();
    let layout = layout_with_connector_labels(document, &sizes, &connector_sizes);
    let gates_by_id: HashMap<GateId, &crate::models::Gate> = document.gates().map(|gate| (gate.id(), gate)).collect();
    let settings = layout.render_settings;
    let gap = settings.column_gap;
    let stroke = settings.line_thickness;
    let first = document.gates().map(|gate| gate.column()).min();
    let last = document.gates().map(|gate| gate.column()).max();
    let (left, right) = match (first, last) {
        (Some(first), Some(last)) => {
            let first = layout.columns[first];
            let last = layout.columns[last];
            (first.x - gap, last.x + last.width + gap)
        }
        _ => layout.wire_x,
    };
    // Include barriers and slices beyond the outermost gates.
    let (left, right) = layout.lines.iter().filter(|_| first.is_some()).fold((left, right), |(left, right), line| {
        (left.min(line.x - gap / 2.0), right.max(line.x + gap / 2.0))
    });
    let plain_labels = || wire_labels.iter().filter_map(|(&key, label)| match key {
        LabelKey::Wire(wire) => Some((wire, label)),
        LabelKey::Span(_) => None,
    });
    let has_wire_labels = plain_labels().next().is_some();
    let label_right = left - crate::end_labels::LABEL_GAP;
    let wire_label_width = plain_labels().map(|(_, label)| label.size().width).fold(0.0, f32::max);
    let mut view_x = if has_wire_labels { label_right - wire_label_width } else { left };
    let mut view_y = 0.0_f32;
    let mut view_right = right;
    let mut view_bottom = layout.height;
    macro_rules! extend_with_dots {
        ($dots:expr) => {
            for dot in $dots {
                view_x = view_x.min(dot.center.x - dot.radius);
                view_y = view_y.min(dot.center.y - dot.radius);
                view_right = view_right.max(dot.center.x + dot.radius);
                view_bottom = view_bottom.max(dot.center.y + dot.radius);
            }
        };
    }
    for (wire, label) in plain_labels() {
        let cy = layout.wire_ys[wire];
        view_y = view_y.min(cy - label.size().height / 2.0);
        view_bottom = view_bottom.max(cy + label.size().height / 2.0);
    }
    let span_labels = crate::end_labels::place(document, &layout, left, right);
    for placed in &span_labels {
        let size = wire_labels.get(&placed.key).map_or_else(Default::default, Label::size);
        let extent = placed.extent(size);
        view_x = view_x.min(extent.x);
        view_y = view_y.min(extent.y);
        view_right = view_right.max(extent.x + extent.width);
        view_bottom = view_bottom.max(extent.y + extent.height);
    }
    for gate in &layout.gates {
        if let Some(bounds) = gate.connector_label {
            view_x = view_x.min(bounds.x);
            view_y = view_y.min(bounds.y);
            view_right = view_right.max(bounds.x + bounds.width);
            view_bottom = view_bottom.max(bounds.y + bounds.height);
        }
        for side in &gate.controls {
            extend_with_dots!(&side.controls);
        }
        match &gate.shape {
            GateShape::Box(bounds) | GateShape::Reset(bounds) => {
                if let Some(label) = labels.get(&gate.id) {
                    let center = bounds.y + bounds.height / 2.0;
                    let half_height = label.size().height / 2.0;
                    view_y = view_y.min(center - half_height);
                    view_bottom = view_bottom.max(center + half_height);
                }
            }
            GateShape::ConnectedBox(geometry) => {
                if let Some(label) = labels.get(&gate.id) {
                    let center = geometry.gate_box.y + geometry.gate_box.height / 2.0;
                    let half_height = label.size().height / 2.0;
                    view_y = view_y.min(center - half_height);
                    view_bottom = view_bottom.max(center + half_height);
                }
            }
            GateShape::Cnot(geometry) => {
                for target in &geometry.targets {
                    let radius = target.radius + geometry.stroke / 2.0;
                    view_x = view_x.min(target.center.x - radius);
                    view_y = view_y.min(target.center.y - radius);
                    view_right = view_right.max(target.center.x + radius);
                    view_bottom = view_bottom.max(target.center.y + radius);
                }
            }
            GateShape::Cz(geometry) => extend_with_dots!(&geometry.controls),
            GateShape::ControlledPhase(geometry) => {
                extend_with_dots!(&geometry.symbol.controls);
                // The label is centred in the box, as in a box gate.
                if let Some(label) = labels.get(&gate.id) {
                    let center = geometry.gate_box.y + geometry.gate_box.height / 2.0;
                    let half_height = label.size().height / 2.0;
                    view_y = view_y.min(center - half_height);
                    view_bottom = view_bottom.max(center + half_height);
                }
            }
            GateShape::Swap(geometry) if geometry.style == SwapStyle::Cross => {
                for cross in &geometry.crosses {
                    // Conservative stroke extent for the diagonal arms.
                    let reach = cross.half_extent + geometry.stroke / 2.0;
                    view_x = view_x.min(cross.center.x - reach);
                    view_y = view_y.min(cross.center.y - reach);
                    view_right = view_right.max(cross.center.x + reach);
                    view_bottom = view_bottom.max(cross.center.y + reach);
                }
            }
            // Strands stay inside the element, between the wires' own extents.
            GateShape::Swap(_) => {}
        }
    }
    for line in &layout.lines {
        view_x = view_x.min(line.x - stroke / 2.0);
        view_right = view_right.max(line.x + stroke / 2.0);
        view_y = view_y.min(line.y_start);
        view_bottom = view_bottom.max(line.y_end);
        if let Some(title) = line.title {
            view_x = view_x.min(title.x);
            view_y = view_y.min(title.y);
            view_right = view_right.max(title.x + title.width);
        }
    }
    let mut wire_gaps = vec![Vec::<(f32, f32)>::new(); layout.wire_ys.len()];
    for gate in &layout.gates {
        if let GateShape::ConnectedBox(geometry) = &gate.shape {
            let pitch = row_pitch(&settings);
            for gaps in geometry.wire_breaks.chunks_exact(2) {
                let center_y = gaps[0].y + gaps[0].height / 2.0;
                let row = ((center_y - settings.gate_size / 2.0) / pitch).round() as usize;
                if row < wire_gaps.len() {
                    wire_gaps[row].push((geometry.bounds.x, geometry.bounds.x + geometry.bounds.width));
                }
            }
        }
    }
    let active_rows: Vec<_> = wire_gaps.iter().enumerate().filter_map(|(row, gaps)| (!gaps.is_empty()).then_some(row)).collect();
    let mut occupied = vec![Vec::new(); wire_gaps.len()];
    for (rect, _) in &layout.hit_regions {
        let first = active_rows.partition_point(|&row| layout.wire_ys[row] < rect.y);
        let last = active_rows.partition_point(|&row| layout.wire_ys[row] <= rect.y + rect.height);
        for &row in &active_rows[first..last] {
            occupied[row].push((rect.x, rect.x + rect.width));
        }
    }
    // Result connectors, with the destination rail each one opens.
    let mut connectors: Vec<(usize, crate::layout::ResultConnector)> = Vec::new();
    for placed in &layout.gates {
        let Some(gate) = gates_by_id.get(&placed.id).copied() else { continue };
        if *gate.operation() != GateType::Measurement { continue; }
        let (Some(dest), Some(&measured), GateShape::Box(bounds)) = (gate.result_wire(), gate.operands().first(), &placed.shape) else { continue };
        connectors.push((dest, crate::layout::result_connector(
            bounds.x + bounds.width / 2.0,
            bounds.y,
            bounds.y + bounds.height,
            layout.wire_ys[measured],
            layout.wire_ys[dest],
            settings.gate_size,
            settings.line_thickness,
            gate.result_style(),
        )));
    }
    let transitions = crate::layout::wire_transitions(document, &layout);
    // Open controls and conditions, which wires stop at: centre and outer radius.
    let mut rings: Vec<(crate::layout::Point, f32)> = Vec::new();
    for placed in &layout.gates {
        if let Some(condition) = placed.condition.filter(|condition| condition.ring.is_some()) {
            rings.push((condition.control, condition.radius));
        }
        let dots = match &placed.shape {
            GateShape::Cnot(geometry) | GateShape::Cz(geometry) => &geometry.controls,
            GateShape::ControlledPhase(geometry) => &geometry.symbol.controls,
            _ => continue,
        };
        rings.extend(dots.iter().filter(|dot| dot.open).map(|dot| (dot.center, dot.radius)));
    }
    for side in layout.gates.iter().flat_map(|placed| &placed.controls) {
        rings.extend(side.controls.iter().filter(|dot| dot.open).map(|dot| (dot.center, dot.radius)));
    }
    let mut wire_strokes = Vec::new();
    for (row, y) in layout.wire_ys.iter().copied().enumerate() {
        let rings: Vec<_> = rings.iter().filter(|(center, _)| (center.y - y).abs() < 0.5).collect();
        let mut draw = |y_stroke: f32, start: f32, end: f32, width: f32| {
            if rings.is_empty() {
                wire_strokes.push(WireStroke { y: y_stroke, start, end, width });
                return;
            }
            let cuts: Vec<(f32, f32)> = rings.iter().map(|(center, radius)| {
                let reach = crate::layout::ring_reach(*radius, stroke, y_stroke - center.y, width);
                (center.x - reach, center.x + reach)
            }).collect();
            for (start, end) in crate::layout::subtract_ranges(start, end, &cuts) {
                wire_strokes.push(WireStroke { y: y_stroke, start, end, width });
            }
        };
        let runs = crate::layout::wire_runs(left, right, document.initial_wire_state(row), &transitions[row]);
        for segment in crate::layout::wire_segments(left, right, crate::layout::box_connection_padding(&settings), &wire_gaps[row], &occupied[row]) {
            for run in crate::layout::clip_runs(segment, &runs) {
                let (start, end) = (run.start, run.end);
                match run.state {
                    // An ended wire is not drawn.
                    crate::utils::WireState::Inactive => {}
                    crate::utils::WireState::Quantum => draw(y, start, end, stroke),
                    crate::utils::WireState::Classical => {
                        let (offset, rail_stroke) = crate::layout::classical_rail_geometry(&settings);
                        for rail_y in [y - offset, y + offset] {
                            // The rail nearest a routed meter is opened between the connector rails.
                            let cuts: Vec<(f32, f32)> = connectors.iter().filter(|(dest, c)| *dest == row && c.cut.is_some() && c.near_rail_y == rail_y).filter_map(|(_, c)| c.cut).collect();
                            for (a, b) in crate::layout::subtract_ranges(start, end, &cuts) {
                                draw(rail_y, a, b, rail_stroke);
                            }
                        }
                    }
                }
            }
        }
    }
    Scene { layout, gates_by_id, settings, label_right, span_labels, view_x, view_y, view_right, view_bottom, wire_strokes, connectors }
}

pub(crate) fn write_svg_with_connectors(
    document: &CircuitDocument,
    labels: &HashMap<GateId, Label>,
    wire_labels: &HashMap<LabelKey, Label>,
    connector_labels: &HashMap<GateId, Label>,
) -> Result<String> {
    let Scene { layout, gates_by_id, settings, label_right, span_labels, view_x, view_y, view_right, view_bottom, wire_strokes, connectors } = scene(document, labels, wire_labels, connector_labels);
    let stroke = settings.line_thickness;
    // Expand only the viewport so the diagram keeps its original geometry.
    let view_x = view_x - EXPORT_MARGIN;
    let view_y = view_y - EXPORT_MARGIN;
    let width = view_right + EXPORT_MARGIN - view_x;
    let height = view_bottom + EXPORT_MARGIN - view_y;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{width}" height="{height}" viewBox="{view_x} {view_y} {width} {height}">"#
    );
    svg.push('\n');
    for WireStroke { y, start, end, width } in wire_strokes {
        writeln!(svg, r#"<path d="M{start} {y}H{end}" stroke="black" stroke-width="{width}"/>"#).unwrap();
    }
    for tick in crate::layout::wire_end_ticks(document, &layout) {
        writeln!(svg, r#"<rect x="{}" y="{}" width="{}" height="{}"/>"#, tick.x, tick.y, tick.width, tick.height).unwrap();
    }
    for (_, connector) in &connectors {
        for x in [connector.x - connector.rail_offset, connector.x + connector.rail_offset] {
            writeln!(svg, r#"<path d="M{x} {}V{}" stroke="black" stroke-width="{}"/>"#, connector.y_start, connector.y_end, connector.rail_stroke).unwrap();
        }
        if let Some(arrow) = connector.arrow {
            writeln!(svg, r#"<path d="M{} {}H{}L{} {}Z"/>"#, connector.x - arrow.half_width, arrow.base_y, connector.x + arrow.half_width, arrow.tip.x, arrow.tip.y).unwrap();
        }
    }
    for (index, line) in layout.lines.iter().enumerate() {
        for Rect { x, y, width, height } in line.dashes(&settings) {
            writeln!(svg, r#"<rect x="{x}" y="{y}" width="{width}" height="{height}"/>"#).unwrap();
        }
        if let Some((label, title)) = labels.get(&line.id).zip(line.title) {
            label.write(&mut svg, usize::MAX / 4 + index, title.x + title.width / 2.0, title.y + title.height / 2.0, settings.gate_label_font_size())?;
        }
    }
    for (index, gate) in layout.gates.clone().into_iter().enumerate() {
        if let Some((label, bounds)) = connector_labels.get(&gate.id).zip(gate.connector_label) {
            label.write(&mut svg, index, bounds.x + bounds.width / 2.0, bounds.y + bounds.height / 2.0, CONNECTOR_LABEL_FONT_SIZE)?;
        }
        let symbol = matches!(gate.shape, GateShape::Cnot(_) | GateShape::Cz(_) | GateShape::ControlledPhase(_) | GateShape::Swap(_));
        match gate.shape {
            GateShape::Reset(Rect { x, y, width, height }) => {
                if let Some(label) = labels.get(&gate.id) {
                    label.write(&mut svg, index, x + width / 2.0, y + height / 2.0, settings.gate_label_font_size())?;
                }
            }
            GateShape::Box(Rect {
                x,
                y,
                width,
                height,
            }) => {
                let measurement = gates_by_id.get(&gate.id).is_some_and(|item| *item.operation() == GateType::Measurement);
                if measurement {
                    let metrics = crate::layout::measurement_box_metrics(&settings);
                    let mut box_settings = settings;
                    box_settings.line_thickness = metrics.border;
                    write_box(&mut svg, Rect { x, y, width, height }, &box_settings);
                    let s = metrics.content_size;
                    let sw = metrics.border.min(s / 6.0).max(0.6);
                    let mx = x + (width - s) / 2.0;
                    let my = y + (height - s) / 2.0;
                    let paths = crate::components::measurement_meter_paths(sw);
                    writeln!(svg, r#"<svg x="{mx}" y="{my}" width="{s}" height="{s}" viewBox="0 0 24 24">{paths}</svg>"#).unwrap();
                } else {
                    let bounds = Rect { x, y, width, height };
                    for side in &gate.controls {
                        write_dots_and_connector(&mut svg, side, stroke);
                    }
                    if let Some(condition) = &gate.condition {
                        write_condition(&mut svg, condition);
                    }
                    write_box(&mut svg, bounds, &settings);
                    if let Some(label) = labels.get(&gate.id) {
                        label.write(&mut svg, index, x + width / 2.0, y + height / 2.0, settings.gate_label_font_size())?;
                    }
                }
            }
            GateShape::ConnectedBox(geometry) => {
                // Drawn first, under the box, as for a single-qubit gate.
                for side in &gate.controls {
                    write_dots_and_connector(&mut svg, side, stroke);
                }
                if let Some(condition) = &gate.condition {
                    write_condition(&mut svg, condition);
                }
                let mut connection_settings = settings;
                connection_settings.corner_radius = crate::layout::box_connection_corner_radius(&settings);
                write_box(&mut svg, geometry.gate_box, &connection_settings);
                if let Some(label) = labels.get(&gate.id) {
                    let b = geometry.gate_box;
                    label.write(&mut svg, index, b.x + b.width / 2.0, b.y + b.height / 2.0, settings.gate_label_font_size())?;
                }
                if !geometry.markers.is_empty() {
                    let clip_id = format!("box-connection-clip-{index}");
                    let bounds = geometry.gate_box;
                    let radius = connection_settings.corner_radius.min(bounds.width.min(bounds.height) / 2.0);
                    writeln!(
                        svg,
                        r#"<defs><clipPath id="{clip_id}"><rect x="{}" y="{}" width="{}" height="{}" rx="{radius}"/></clipPath></defs>"#,
                        bounds.x, bounds.y, bounds.width, bounds.height
                    ).unwrap();
                    writeln!(svg, r#"<g clip-path="url(#{clip_id})">"#).unwrap();
                    for marker in &geometry.markers {
                        let sweep = if marker.side == crate::layout::BoxSide::Left { 1 } else { 0 };
                        writeln!(
                            svg,
                            r#"<path d="M{} {}A{} {} 0 0 {} {} {}L{} {}Z" fill="black"/>"#,
                            marker.edge_x,
                            marker.center_y - marker.radius,
                            marker.radius,
                            marker.radius,
                            sweep,
                            marker.edge_x,
                            marker.center_y + marker.radius,
                            marker.edge_x,
                            marker.center_y - marker.radius,
                        ).unwrap();
                    }
                    svg.push_str("</g>\n");
                    write_box_outline(&mut svg, geometry.gate_box, &connection_settings);
                }
            }
            GateShape::Cnot(g) => {
                let x = g.connector.x;
                write!(svg, r#"<path d="{}"#, connector_path(&g)).unwrap();
                for target in &g.targets {
                    let y = target.center.y;
                    let r = target.radius;
                    write!(svg, " M{} {y}H{} M{x} {}V{}", x - r, x + r, y - r, y + r).unwrap();
                }
                writeln!(svg, r#"" stroke="black" stroke-width="{stroke}"/>"#).unwrap();
                for dot in &g.controls {
                    write_control(&mut svg, dot, stroke);
                }
                for target in &g.targets {
                    writeln!(svg, r#"<circle cx="{x}" cy="{}" r="{}" fill="none" stroke="black" stroke-width="{stroke}"/>"#, target.center.y, target.radius).unwrap();
                }
            }
            GateShape::Cz(g) => write_dots_and_connector(&mut svg, &g, stroke),
            GateShape::ControlledPhase(ControlledPhaseGeometry { symbol, gate_box: b }) => {
                // The box is drawn over the connector's end, as a gate box.
                write_dots_and_connector(&mut svg, &symbol, stroke);
                write_box(&mut svg, b, &settings);
                if let Some(label) = labels.get(&gate.id) {
                    label.write(&mut svg, index, b.x + b.width / 2.0, b.y + b.height / 2.0, settings.gate_label_font_size())?;
                }
            }
            GateShape::Swap(g) if g.style == SwapStyle::Crossing => {
                // Blank the operand wires inside the element, then draw each
                // strand on a white break; the over strand comes last.
                for cross in &g.crosses {
                    // Taller than the wire, so antialiasing leaves no halo.
                    let (rail_offset, rail_stroke) = crate::layout::classical_rail_geometry_for(g.bounds.width, stroke);
                    let half = (stroke / 2.0 + SWAP_ERASE_MARGIN)
                        .max(rail_offset + rail_stroke / 2.0 + SWAP_ERASE_MARGIN);
                    writeln!(svg, r#"<rect x="{}" y="{}" width="{}" height="{}" fill="white"/>"#, g.bounds.x, cross.center.y - half, g.bounds.width, 2.0 * half).unwrap();
                }
                for s in &g.strands {
                    let d = format!("M{} {}C{} {} {} {} {} {}", s.start.x, s.start.y, s.control_a.x, s.control_a.y, s.control_b.x, s.control_b.y, s.end.x, s.end.y);
                    writeln!(svg, r#"<path d="{d}" fill="none" stroke="white" stroke-width="{}"/>"#, g.break_width).unwrap();
                    writeln!(svg, r#"<path d="{d}" fill="none" stroke="black" stroke-width="{stroke}"/>"#).unwrap();
                }
            }
            GateShape::Swap(g) => {
                let x = g.connector.x;
                let runs: Vec<String> = g.connector_runs().iter().map(|(from, to)| format!("M{x} {from}V{to}")).collect();
                write!(svg, r#"<path d="{}"#, runs.join(" ")).unwrap();
                for cross in &g.crosses {
                    let (y, h) = (cross.center.y, cross.half_extent);
                    // Rounded so float noise does not reach the file.
                    let r = |v: f32| (v * 1000.0).round() / 1000.0;
                    write!(svg, " M{} {}L{} {} M{} {}L{} {}", r(x - h), r(y - h), r(x + h), r(y + h), r(x - h), r(y + h), r(x + h), r(y - h)).unwrap();
                }
                writeln!(svg, r#"" stroke="black" stroke-width="{stroke}"/>"#).unwrap();
            }
        }
        // Over a symbol, so a dot lies on its connector and a crossing SWAP's
        // blanking does not cut the rails. Boxes have drawn theirs already.
        if symbol {
            for side in &gate.controls {
                write_dots_and_connector(&mut svg, side, stroke);
            }
            if let Some(condition) = &gate.condition {
                write_condition(&mut svg, condition);
            }
        }
    }
    for wire in 0..document.rows() {
        if let Some(label) = wire_labels.get(&LabelKey::Wire(wire)) {
            label.write_right(&mut svg, usize::MAX / 2 + wire, label_right, layout.wire_ys[wire])?;
        }
    }
    for placed in &span_labels {
        if let Some(brace) = &placed.brace {
            write_brace(&mut svg, brace, stroke);
        }
        let Some(label) = wire_labels.get(&placed.key) else { continue };
        // Span labels' id prefixes follow those of the plain labels, one per wire.
        let LabelKey::Span(index) = placed.key else { continue };
        let index = usize::MAX / 2 + document.rows() + index;
        match placed.side {
            crate::models::LabelSide::Left => label.write_right(&mut svg, index, placed.x, placed.y)?,
            crate::models::LabelSide::Right => label.write_left(&mut svg, index, placed.x, placed.y)?,
        }
    }
    svg.push_str("</svg>\n");
    Ok(svg)
}

#[cfg(test)]
mod line_tests;

#[cfg(test)]
mod tests {
    use gpui::AppContext;
    use crate::utils::defaults::render_settings::GATE_LABEL_FONT_SIZE as LABEL_FONT_SIZE;
    use super::*;
    use crate::{models::test_support::lock_ids, utils::{ConnectionStyle, latex_renderer::latex_to_svg}};
    use roxmltree::Document;

    #[gpui::test]
    fn gate_font_size_updates_cached_math_and_svg(cx: &mut gpui::TestAppContext) {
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
            document.place(GateType::SingleQubit, 0, vec![0], "Plain").unwrap();
            let math_id = document.place(GateType::SingleQubit, 0, vec![1], r"\frac{H}{2}").unwrap();
            document.set_gate_latex(math_id, true);
            document.set_wire_label(0, crate::models::WireLabel {
                text: "Wire".into(), render_latex: false, classical: false,
            });

            let mut circuit = Circuit::default();
            circuit.replace_document(document, cx);
            let style = TextStyle::default();
            let initial = circuit_svg(&circuit, &style, window, cx).unwrap();
            let (_, _, initial_height) = circuit.latex_label(math_id).read(cx).compiled_svg().unwrap();

            circuit.set_gate_label_font_size(36.0, cx);
            let enlarged = circuit_svg(&circuit, &style, window, cx).unwrap();
            let (math, _, enlarged_height) = circuit.latex_label(math_id).read(cx).compiled_svg().unwrap();
            assert!(enlarged_height > initial_height);
            let xml = Document::parse(&enlarged).unwrap();
            let font_size = |label| xml.descendants().find(|node| node.has_tag_name("text") && node.text() == Some(label))
                .and_then(|node| node.attribute("font-size")).unwrap();
            assert_eq!(font_size("Plain"), "36");
            assert_eq!(font_size("Wire"), "16");
            let math_svg = xml.descendants().find(|node| node.has_tag_name("svg") && node.attribute("x").is_some()).unwrap();
            assert_eq!(math_svg.attribute("height").unwrap().parse::<f32>().unwrap(), enlarged_height);

            circuit.set_gate_label_font_size(36.0, cx);
            let (reused_math, _, _) = circuit.latex_label(math_id).read(cx).compiled_svg().unwrap();
            assert!(Arc::ptr_eq(&math, &reused_math));

            // Whole-value replacement through the geometry editor preserves the font.
            *circuit.render_settings_mut() = RenderSettings::default();
            assert_eq!(circuit.document().render_settings.gate_label_font_size(), 36.0);
            assert!(circuit.undo(cx));
            assert_eq!(circuit_svg(&circuit, &style, window, cx).unwrap(), initial);
            assert!(circuit.redo(cx));
            assert_eq!(circuit_svg(&circuit, &style, window, cx).unwrap(), enlarged);
        }).unwrap();
    }

    #[gpui::test]
    fn raster_exports_preserve_svg_crop_and_label_ink(cx: &mut gpui::TestAppContext) {
        use crate::figure_export::{FigureFormat, save_figure};
        use image::{ImageFormat, ImageReader};

        struct TestView;

        impl gpui::Render for TestView {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                gpui::div()
            }
        }

        let _guard = lock_ids();
        let window = cx.add_window(|_, _| TestView);
        let svg = cx.update_window(window.into(), |_, window, cx| {
            let mut document = CircuitDocument::new(2, 5).unwrap();
            document.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
            document.set_wire_label(0, crate::models::WireLabel {
                text: "Input".into(), render_latex: false, classical: false,
            });
            document.set_wire_label(1, crate::models::WireLabel {
                text: r"\frac{1}{2}".into(), render_latex: true, classical: false,
            });
            let mut circuit = Circuit::default();
            circuit.replace_document(document, cx);
            let style = crate::fonts::figure_text_style(&TextStyle::default(), crate::fonts::DEFAULT_FAMILY, cx.text_system());
            circuit_svg(&circuit, &style, window, cx).unwrap()
        }).unwrap();

        let xml = Document::parse(&svg).unwrap();
        let root = xml.root_element();
        let dimension = |name| (root.attribute(name).unwrap().parse::<f32>().unwrap() * 2.0).ceil() as u32;
        let (width, height) = (dimension("width"), dimension("height"));
        let view_x = root.attribute("viewBox").unwrap().split_whitespace().next().unwrap().parse::<f32>().unwrap();
        assert!(view_x > 0.0, "the figure should stay cropped around column 2");
        let text = root.children().find(|node| node.text() == Some("Input")).unwrap();
        assert_eq!(text.attribute("font-family"), Some("'NewComputerModern10', serif"));
        let gutter_end = ((text.attribute("x").unwrap().parse::<f32>().unwrap() - view_x) * 2.0).ceil() as u32;

        let directory = tempfile::tempdir().unwrap();
        for (format, encoded_format, corner_alpha) in [
            (FigureFormat::Png, ImageFormat::Png, 0),
            (FigureFormat::Jpeg, ImageFormat::Jpeg, 255),
        ] {
            let path = directory.path().join(format.filename());
            save_figure(&path, &svg, format, &crate::figure_export::RasterOptions { margin: EXPORT_MARGIN, ..Default::default() }).unwrap();
            let reader = ImageReader::open(path).unwrap().with_guessed_format().unwrap();
            assert_eq!(reader.format(), Some(encoded_format));
            let pixels = reader.decode().unwrap().into_rgba8();
            assert_eq!(pixels.dimensions(), (width, height));
            let corner = pixels.get_pixel(0, 0);
            assert_eq!(corner[3], corner_alpha);
            if encoded_format == ImageFormat::Jpeg {
                assert!(corner.0[..3].iter().all(|&channel| channel >= 250));
            }
            let label_has_ink = |rows: std::ops::Range<u32>| {
                rows.flat_map(|y| (0..gutter_end).map(move |x| (x, y))).any(|(x, y)| {
                    let pixel = pixels.get_pixel(x, y);
                    pixel[3] >= 128 && pixel.0[..3].iter().all(|&channel| channel < 160)
                })
            };
            assert!(label_has_ink(0..height / 2), "plain text missing from {encoded_format:?}");
            assert!(label_has_ink(height / 2..height), "LaTeX missing from {encoded_format:?}");
        }
    }

    #[gpui::test]
    fn bundled_fonts_name_their_generic_family_in_svg(cx: &mut gpui::TestAppContext) {
        struct TestView;

        impl gpui::Render for TestView {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                gpui::div()
            }
        }

        let _guard = lock_ids();
        let window = cx.add_window(|_, _| TestView);
        // The figure's "Input" label, drawn in each family through circuit_svg.
        let mut svg_for = |family: &str| {
            cx.update_window(window.into(), |_, window, cx| {
                let mut document = CircuitDocument::new(1, 1).unwrap();
                document.set_wire_label(0, crate::models::WireLabel {
                    text: "Input".into(), render_latex: false, classical: false,
                });
                let mut circuit = Circuit::default();
                circuit.replace_document(document, cx);
                let style = crate::fonts::figure_text_style(&TextStyle::default(), family, cx.text_system());
                circuit_svg(&circuit, &style, window, cx).unwrap()
            })
            .unwrap()
        };
        let font_family_of_label = |svg: &str| {
            let xml = Document::parse(svg).unwrap();
            let text = xml.descendants().find(|node| node.text() == Some("Input")).unwrap();
            text.attribute("font-family").unwrap().to_string()
        };

        assert_eq!(font_family_of_label(&svg_for(crate::fonts::DEFAULT_FAMILY)), "'NewComputerModern10', serif");
        assert_eq!(font_family_of_label(&svg_for("TeX Gyre Heros")), "'TeX Gyre Heros', sans-serif");
    }

    #[test]
    fn text_font_family_is_escaped_for_css_and_xml() {
        let family = r#"A&B "C" <D> 'E' \F"#;
        let label = Label::Text {
            family: css_font_family(family),
            lines: vec![TextLine { text: "x".to_string(), width: 10.0, baseline: 5.0 }],
            line_height: 10.0,
        };
        let mut svg = String::new();
        label.write(&mut svg, 0, 20.0, 20.0, 12.0).unwrap();
        let source = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">{svg}</svg>"#);
        let document = Document::parse(&source).expect("escaped labels must stay well formed");
        let text = document.descendants().find(|node| node.has_tag_name("text")).unwrap();
        assert_eq!(text.attribute("font-family"), Some(r#"'A&B "C" <D> \'E\' \\F', sans-serif"#));
        assert_eq!(text.text(), Some("x"));
    }

    #[test]
    fn wire_labels_render_in_svg_with_math_and_label_only_figures() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(2, 1).unwrap();
        document.set_wire_label(0, crate::models::WireLabel { text: "input".into(), render_latex: false, classical: false });
        document.set_wire_label(1, crate::models::WireLabel { text: r"|0\rangle".into(), render_latex: true, classical: false });
        let math = crate::utils::latex_renderer::latex_to_svg(r"|0\rangle", LABEL_FONT_SIZE, crate::fonts::DEFAULT_MATH_FAMILY).unwrap();
        let wire_labels = HashMap::from([
            (LabelKey::Wire(0), Label::Text { family: "system-ui".into(), lines: vec![TextLine { text: "input".into(), width: 30.0, baseline: 12.0 }], line_height: 16.0 }),
            (LabelKey::Wire(1), Label::Math { size: LabelSize { width: math.width_pt, height: math.height_pt }, svg: Arc::from(math.svg_bytes) }),
        ]);
        let svg = write_svg_labeled(&document, &HashMap::new(), &wire_labels).unwrap();
        assert!(svg.contains("text-anchor=\"end\""));
        let text_position = svg.find(">input</text>").unwrap();
        let math_position = svg.find("<svg x=").unwrap();
        assert!(text_position < math_position, "wire labels should render in row order");
        assert!(svg.contains("<path"));
        let parsed = Document::parse(&svg).unwrap();
        assert_eq!(parsed.root_element().tag_name().name(), "svg");
        assert!(svg.contains("viewBox=\"-"));
    }

    #[test]
    fn measurement_meter_exports_and_classical_transition_uses_first_enabled_meter() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(2, 4).unwrap();
        document.render_settings.set_line_thickness(0.5);
        document.place(GateType::Measurement, 1, vec![0], "M").unwrap();
        // A later meter on the other wire, with classical output off. A later
        // meter on wire 0 would be refused, since that wire is classical after its first meter.
        let second = document.place(GateType::Measurement, 3, vec![1], "M").unwrap();
        document.set_classical_output(second, false);
        let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();
        assert!(svg.contains(r#"d="M3 19a9 9 0 0 1 18 0Z""#));
        let positions = layout(&document, &HashMap::new());
        let measurement = document.gates().find(|gate| *gate.operation() == GateType::Measurement).unwrap();
        let meter = positions.gates.iter().find(|placed| placed.id == measurement.id()).unwrap();
        let GateShape::Box(bounds) = meter.shape else { panic!("measurement box expected") };
        let transition = bounds.x + bounds.width;
        assert!(svg.contains(&format!("M{transition}")), "double rail should start at the first enabled meter's right edge");
        assert!(svg.contains("stroke-width=\"0.5\""), "thin classical rails use visible half-weight strokes");
        assert!(svg.contains("<path d=\"M"), "wires should remain present around gates");
    }

    #[test]
    fn routed_measurement_draws_a_double_rail_connector_down() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(3, 2).unwrap();
        let id = document.place(GateType::Measurement, 0, vec![0], "M").unwrap();
        assert!(document.set_wire_classical(2, true));
        document.set_result_wire(id, Some(2)).unwrap();
        let routed = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();

        let mut plain = CircuitDocument::new(3, 2).unwrap();
        plain.place(GateType::Measurement, 0, vec![0], "M").unwrap();
        let plain = write_svg_labeled(&plain, &HashMap::new(), &HashMap::new()).unwrap();

        assert_eq!(routed.matches("V").count(), plain.matches("V").count() + 2, "a routed measurement adds two vertical rails");
    }

    #[test]
    fn routed_measurement_draws_upward() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(3, 2).unwrap();
        let id = document.place(GateType::Measurement, 0, vec![2], "M").unwrap();
        assert!(document.set_wire_classical(0, true));
        document.set_result_wire(id, Some(0)).unwrap();
        let routed = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();

        let mut plain = CircuitDocument::new(3, 2).unwrap();
        plain.place(GateType::Measurement, 0, vec![2], "M").unwrap();
        let plain = write_svg_labeled(&plain, &HashMap::new(), &HashMap::new()).unwrap();

        assert_eq!(routed.matches("V").count(), plain.matches("V").count() + 2, "an upward routed measurement adds two vertical rails");
    }

    #[test]
    fn routing_does_not_depend_on_the_classical_output_flag() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(3, 2).unwrap();
        let id = document.place(GateType::Measurement, 0, vec![0], "M").unwrap();
        assert!(document.set_wire_classical(2, true));
        document.set_result_wire(id, Some(2)).unwrap();
        document.set_classical_output(id, false);
        let routed = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();

        let mut plain = CircuitDocument::new(3, 2).unwrap();
        plain.place(GateType::Measurement, 0, vec![0], "M").unwrap();
        let plain = write_svg_labeled(&plain, &HashMap::new(), &HashMap::new()).unwrap();

        assert_eq!(routed.matches("V").count(), plain.matches("V").count() + 2, "the connector is drawn even when the classical output flag is off");
    }

    #[test]
    fn unrouted_measurement_svg_is_unchanged_by_the_feature() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(3, 2).unwrap();
        document.place(GateType::Measurement, 0, vec![0], "M").unwrap();
        let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();

        let parsed = Document::parse(&svg).unwrap();
        assert_eq!(parsed.root_element().tag_name().name(), "svg");
        let vertical_commands = parsed.descendants().filter(|node| node.has_tag_name("path"))
            .filter(|node| node.attribute("d").is_some_and(|d| d.contains('V')))
            .count();
        assert_eq!(vertical_commands, 0, "an unrouted measurement draws no vertical rails");
        assert!(!svg.contains("<circle"), "an unrouted measurement draws no join dot");
    }

    #[test]
    fn minimum_measurement_box_keeps_meter_visible_with_maximum_border() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(1, 1).unwrap();
        document.render_settings.set_gate_size(10.0);
        document.render_settings.set_line_thickness(5.0);
        document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();
        let metrics = crate::layout::measurement_box_metrics(&document.render_settings);
        assert!(metrics.content_size >= 1.0);
        assert!(svg.contains("fill=\"white\""));
        assert!(svg.contains(&format!("stroke-width=\"{}\"", metrics.border)));
        assert!(svg.contains(&format!("width=\"{}\" height=\"{}\"", metrics.content_size, metrics.content_size)));
        let xml = Document::parse(&svg).unwrap();
        let symbol = xml.root_element().children().find(|node| node.has_tag_name("svg")).unwrap();
        let paths: Vec<_> = symbol.children().filter_map(|node| node.attribute("d")).collect();
        assert_eq!(paths, ["M3 19a9 9 0 0 1 18 0Z", "M12 19l5-7"]);
    }

    #[test]
    fn reopening_a_bell_project_preserves_the_svg() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::default();
        document.render_settings.set_row_gap(12.0);
        let id = document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        document.set_gate_latex(id, true);
        document.place(GateType::CNOT, 1, vec![1, 0], "").unwrap();

        let file = tempfile::tempdir().unwrap();
        let path = file.path().join("bell.qcd");
        crate::project_file::Project::capture(&document).write(&path).unwrap();
        let reopened = crate::project_file::Project::read(&path).unwrap();

        let draw = |document: &CircuitDocument| {
            let gate = document.gates().find(|gate| gate.render_latex).unwrap();
            let math = latex_to_svg(&gate.label, LABEL_FONT_SIZE, crate::fonts::DEFAULT_MATH_FAMILY).unwrap();
            let labels = HashMap::from([(gate.id(), Label::Math {
                size: LabelSize { width: math.width_pt, height: math.height_pt },
                svg: math.svg_bytes.into(),
            })]);
            write_svg(document, &labels).unwrap()
        };
        assert_eq!(draw(&document), draw(&reopened));
    }

    #[test]
    fn interaction_rotations_export_as_labeled_spanning_boxes() {
        let _guard = lock_ids();
        for (operation, subscript) in [(GateType::RXX, "XX"), (GateType::RYY, "YY"), (GateType::RZZ, "ZZ")] {
            for style in [ConnectionStyle::WireBreaks, ConnectionStyle::ConnectionMarkers] {
                let mut document = CircuitDocument::default();
                document.render_settings.set_gate_size(10.0);
                document.render_settings.set_row_gap(1.0);
                document.render_settings.column_gap = 1.0;
                document.render_settings.set_line_thickness(5.0);
                document.render_settings.set_corner_radius(50.0);
                document.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
                document.place(GateType::SingleQubit, 2, vec![1], "X").unwrap();
                let label = format!(r"R_{{{subscript}}}(\theta)");
                let id = document.place(operation.clone(), 1, vec![2, 0], &label).unwrap();
                document.set_gate_latex(id, true);
                document.set_connection_style(id, style);
                let math = latex_to_svg(&label, LABEL_FONT_SIZE, crate::fonts::DEFAULT_MATH_FAMILY).unwrap();
                let labels = HashMap::from([(id, Label::Math {
                    size: LabelSize { width: math.width_pt, height: math.height_pt },
                    svg: math.svg_bytes.into(),
                })]);
                let svg = write_svg(&document, &labels).unwrap();
                assert!(svg.contains("<g"));
                assert!(svg.contains("viewBox"));
                let parsed = Document::parse(&svg).unwrap();
                let wire_segments = parsed.descendants().filter(|node| {
                    node.has_tag_name("path")
                        && node.attribute("stroke") == Some("black")
                        && node.attribute("d").is_some_and(|path| path.contains('H'))
                }).count();
                match style {
                    ConnectionStyle::WireBreaks => {
                        assert!(!svg.contains("fill=\"white\"/>"));
                        assert!(!svg.contains("clipPath"));
                        assert_eq!(wire_segments, 4);
                    }
                    ConnectionStyle::ConnectionMarkers => {
                        assert_eq!(svg.matches("fill=\"black\"/>").count(), 4);
                        assert!(svg.contains("A4.5 4.5 0 0 1"));
                        assert!(svg.contains("A4.5 4.5 0 0 0"));
                        assert!(svg.contains("clipPath"));
                        assert!(svg.contains("rx=\"0.5\""));
                        assert!(svg.contains("fill=\"none\" stroke=\"black\""));
                        assert_eq!(wire_segments, 3);
                    }
                }
            }
        }
    }

    #[test]
    fn multi_qubit_block_svg_supports_skipped_wires_and_both_connection_styles() {
        let _guard = lock_ids();
        for style in [ConnectionStyle::WireBreaks, ConnectionStyle::ConnectionMarkers] {
            let mut document = CircuitDocument::new(4, 1).unwrap();
            let id = document.place(GateType::MultiQubit, 0, vec![0, 2], "U").unwrap();
            document.set_connection_style(id, style);
            let labels = HashMap::from([(id, Label::Text {
                family: "system-ui".into(),
                lines: vec![TextLine { text: "U".into(), width: 12.0, baseline: 14.0 }],
                line_height: 20.0,
            })]);
            let svg = write_svg(&document, &labels).unwrap();
            assert!(svg.contains("U"));
            match style {
                ConnectionStyle::WireBreaks => assert_eq!(svg.matches("stroke=\"black\"").count(), 6),
                ConnectionStyle::ConnectionMarkers => assert_eq!(svg.matches("fill=\"black\"/>").count(), 4),
            }
            assert!(Document::parse(&svg).is_ok());
        }
    }

    #[test]
    fn wire_breaks_use_global_rows_for_nonzero_span_starts() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(5, 3).unwrap();
        document.place(GateType::SingleQubit, 0, vec![3], "H").unwrap();
        document.place(GateType::SingleQubit, 2, vec![3], "X").unwrap();
        let id = document.place(GateType::RYY, 1, vec![4, 2], r"R_{YY}(\theta)").unwrap();
        document.set_gate_latex(id, true);
        let math = latex_to_svg(r"R_{YY}(\theta)", LABEL_FONT_SIZE, crate::fonts::DEFAULT_MATH_FAMILY).unwrap();
        let labels = HashMap::from([(id, Label::Math {
            size: LabelSize { width: math.width_pt, height: math.height_pt },
            svg: math.svg_bytes.into(),
        })]);
        let svg = write_svg(&document, &labels).unwrap();
        let parsed = Document::parse(&svg).unwrap();
        let logical = layout(&document, &labels.iter().map(|(&id, label)| (id, label.size())).collect());
        let segments_at_row = |row: usize| parsed.descendants().filter(|node| {
            if !node.has_tag_name("path") || node.attribute("stroke") != Some("black") {
                return false;
            }
            let Some(path) = node.attribute("d") else { return false };
            let Some((_, coordinates)) = path.strip_prefix('M').and_then(|path| path.split_once(' ')) else { return false };
            let Some((y, _)) = coordinates.split_once('H') else { return false };
            y.parse::<f32>().is_ok_and(|y| (y - logical.wire_ys[row]).abs() < 1e-4)
        }).count();

        assert_eq!(segments_at_row(2), 1, "connected top wire remains present");
        assert_eq!(segments_at_row(3), 2, "the unconnected wire has a transparent gap");
        assert_eq!(segments_at_row(4), 1, "connected bottom wire remains present");
    }

    #[test]
    fn preset_and_rotation_labels_export_in_their_cells() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(3, 10).unwrap();
        let mut labels = HashMap::new();
        let rotations = [r"R_x(\theta)", r"R_y(\pi/2)", r"R_z(\pi/4)"];
        for (column, label) in ["I", "S†", "T†"].into_iter().chain(rotations).enumerate() {
            let id = document.place(GateType::SingleQubit, column, vec![0], label).unwrap();
            if rotations.contains(&label) {
                document.set_gate_latex(id, true);
            }
            labels.insert(id, if rotations.contains(&label) {
                let math = latex_to_svg(label, LABEL_FONT_SIZE, crate::fonts::DEFAULT_MATH_FAMILY).unwrap();
                Label::Math {
                    size: LabelSize { width: math.width_pt, height: math.height_pt },
                    svg: math.svg_bytes.into(),
                }
            } else {
                Label::Text {
                    family: "system-ui".into(),
                    lines: vec![TextLine { text: label.into(), width: 12.0, baseline: 14.0 }],
                    line_height: 20.0,
                }
            });
        }
        let svg = write_svg(&document, &labels).unwrap();
        let xml = Document::parse(&svg).unwrap();
        assert!(svg.contains("S†") && svg.contains("T†"));
        let xs: Vec<f32> = xml
            .descendants()
            .filter(|n| n.has_tag_name("rect"))
            .map(|n| n.attribute("x").unwrap().parse().unwrap())
            .collect();
        assert_eq!(xs.len(), 6);
        // One box per column, left to right, in placement order.
        assert!(xs.windows(2).all(|pair| pair[0] < pair[1]), "{xs:?}");
        // Three embedded math SVGs (inside the root) and three text labels.
        let nested = xml
            .descendants()
            .filter(|n| n.has_tag_name("svg") && n != &xml.root_element())
            .count();
        assert_eq!(nested, 3);
        assert_eq!(xml.descendants().filter(|n| n.has_tag_name("text")).count(), 3);
    }

    #[test]
    fn empty_document_exports_every_wire() {
        let svg = write_svg(&CircuitDocument::new(3, 10).unwrap(), &HashMap::new()).unwrap();
        let xml = Document::parse(&svg).unwrap();
        let root = xml.root_element();
        assert_eq!(root.attribute("viewBox"), Some("-8 -8 504 152"));
        assert_eq!(root.attribute("width"), Some("504"));
        assert_eq!(root.attribute("height"), Some("152"));
        let wires: Vec<_> = root
            .children()
            .filter(|node| node.has_tag_name("path"))
            .collect();
        assert_eq!(wires.len(), 3);
        assert_eq!(wires[0].attribute("d"), Some("M0 20H488"));
        assert_eq!(wires[2].attribute("d"), Some("M0 116H488"));
    }

    #[test]
    fn crop_keeps_interior_gaps_and_respects_wide_labels_and_reversed_operands() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 10).unwrap();
        let h = doc
            .place(GateType::SingleQubit, 2, vec![0], "<&> 'x'")
            .unwrap();
        doc.place(GateType::CNOT, 4, vec![2, 0], "").unwrap();
        let labels = HashMap::from([(
            h,
            Label::Text {
                family: "system-ui".into(),
                lines: vec![TextLine {
                    text: "<&> 'x'".into(),
                    width: 60.0,
                    baseline: 14.0,
                }],
                line_height: 20.0,
            },
        )]);

        let svg = write_svg(&doc, &labels).unwrap();
        let xml = Document::parse(&svg).unwrap();
        let root = xml.root_element();
        assert_eq!(root.attribute("viewBox"), Some("88 -8 204 152"));
        let find = |tag| root.children().find(|node| node.has_tag_name(tag)).unwrap();
        assert_eq!(find("rect").attribute("width"), Some("74"));
        assert_eq!(find("text").text(), Some("<&> 'x'"));
        assert_eq!(find("text").attribute("y"), Some("24"));
        let circles: Vec<_> = root
            .children()
            .filter(|node| node.has_tag_name("circle"))
            .collect();
        assert_eq!(circles[0].attribute("cx"), Some("256"));
        assert_eq!(circles[0].attribute("cy"), Some("116"));
        assert_eq!(circles[1].attribute("cy"), Some("20"));
        assert_eq!(circles[1].attribute("r"), Some("12"));
    }

    #[test]
    fn generalized_cnot_exports_all_controls_and_targets_with_one_connector() {
        use crate::utils::dimensions::render_settings::{GATE_SIZE_MIN, LINE_THICKNESS_MAX};

        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(5, 1).unwrap();
        doc.render_settings.set_gate_size(GATE_SIZE_MIN);
        doc.render_settings.set_line_thickness(LINE_THICKNESS_MAX);
        doc.place_cnot(0, vec![3, 1, 4, 0], 2, "").unwrap();
        let svg = write_svg(&doc, &HashMap::new()).unwrap();
        let xml = Document::parse(&svg).unwrap();
        let root = xml.root_element();
        assert_eq!(root.attribute("viewBox"), Some("-8 -8.5 42 99"));
        let circles: Vec<_> = root.children().filter(|n| n.has_tag_name("circle"))
            .map(|n| (n.attribute("cy").unwrap(), n.attribute("fill")))
            .collect();
        assert_eq!(circles, [("59", None), ("23", None), ("77", Some("none")), ("5", Some("none"))]);
        let paths: Vec<_> = root.children().filter(|n| n.has_tag_name("path")).collect();
        assert_eq!(paths.len(), 6);
        assert_eq!(paths[5].attribute("d"), Some("M13 5V77 M10 77H16 M13 74V80 M10 5H16 M13 2V8"));
    }

    #[test]
    fn swap_exports_crosses_and_one_connector_with_stroke_bounds() {
        use crate::utils::dimensions::render_settings::{GATE_SIZE_MIN, LINE_THICKNESS_MAX};

        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        doc.place(GateType::Swap, 0, vec![2, 0], "").unwrap();
        let svg = write_svg(&doc, &HashMap::new()).unwrap();
        let xml = Document::parse(&svg).unwrap();
        let root = xml.root_element();
        let paths: Vec<_> = root.children().filter(|n| n.has_tag_name("path")).collect();
        assert_eq!(paths.len(), 4);
        assert_eq!(
            paths[3].attribute("d"),
            Some("M28 20V116 M17.8 9.8L38.2 30.2 M17.8 30.2L38.2 9.8 M17.8 105.8L38.2 126.2 M17.8 126.2L38.2 105.8")
        );
        assert_eq!(paths[3].attribute("fill"), None);
        assert!(root.children().all(|n| !n.has_tag_name("circle")));

        // Thick strokes on the outer wires extend the viewport past the wire.
        let mut doc = CircuitDocument::new(2, 1).unwrap();
        doc.render_settings.set_gate_size(GATE_SIZE_MIN);
        doc.render_settings.set_line_thickness(LINE_THICKNESS_MAX);
        doc.place(GateType::Swap, 0, vec![1, 0], "").unwrap();
        let svg = write_svg(&doc, &HashMap::new()).unwrap();
        let xml = Document::parse(&svg).unwrap();
        assert_eq!(xml.root_element().attribute("viewBox"), Some("-8 -8.05 42 44.1"));
    }

    #[test]
    fn cz_exports_dots_and_one_connector_with_dot_bounds() {
        use crate::utils::dimensions::render_settings::{GATE_SIZE_MIN, LINE_THICKNESS_MAX};

        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        doc.place(GateType::CZ, 0, vec![2, 0], "").unwrap();
        let svg = write_svg(&doc, &HashMap::new()).unwrap();
        let xml = Document::parse(&svg).unwrap();
        let root = xml.root_element();
        let paths: Vec<_> = root.children().filter(|n| n.has_tag_name("path")).collect();
        assert_eq!(paths.len(), 4);
        assert_eq!(paths[3].attribute("d"), Some("M28 20V116"));
        let circles: Vec<_> = root.children().filter(|n| n.has_tag_name("circle"))
            .map(|n| (n.attribute("cx").unwrap(), n.attribute("cy").unwrap(), n.attribute("r").unwrap().parse::<f32>().unwrap()))
            .collect();
        assert_eq!(circles.iter().map(|c| (c.0, c.1)).collect::<Vec<_>>(), [("28", "20"), ("28", "116")]);
        assert!(circles.iter().all(|c| (c.2 - 4.8).abs() < 1e-4));
        assert!(root.children().all(|n| !n.has_tag_name("text") && !n.has_tag_name("rect")));

        // Tiny gates with a thick line: the dot is still inside the viewport.
        let mut doc = CircuitDocument::new(2, 1).unwrap();
        doc.render_settings.set_gate_size(GATE_SIZE_MIN);
        doc.render_settings.set_line_thickness(LINE_THICKNESS_MAX);
        doc.place(GateType::CZ, 0, vec![0, 1], "").unwrap();
        let svg = write_svg(&doc, &HashMap::new()).unwrap();
        let xml = Document::parse(&svg).unwrap();
        assert!(xml.root_element().attribute("viewBox").is_some());
    }

    #[test]
    fn controlled_phase_exports_a_dot_a_connector_and_a_labelled_box() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        // Control on wire 2, target on wire 0: the box is at the top.
        let id = doc.place(GateType::ControlledPhase, 0, vec![2, 0], r"\phi").unwrap();
        doc.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        let label = |width| HashMap::from([(id, Label::Text {
            family: "system-ui".into(),
            lines: vec![TextLine { text: "ab".into(), width, baseline: 14.0 }],
            line_height: 20.0,
        })]);
        let svg = write_svg(&doc, &label(60.0)).unwrap();
        let xml = Document::parse(&svg).unwrap();
        let root = xml.root_element();
        // Element: 60 + 2 * (6 + 2) = 76 wide from x = 8; dot on its centre line.
        let circles: Vec<_> = root.children().filter(|n| n.has_tag_name("circle")).collect();
        assert_eq!(circles.len(), 1);
        assert_eq!(circles[0].attribute("cx"), Some("46"));
        assert_eq!(circles[0].attribute("cy"), Some("116"));
        let connector = root.children().filter(|n| n.has_tag_name("path")).last().unwrap();
        // From the box's bottom edge, half a stroke inside its border, to the dot.
        assert_eq!(connector.attribute("d"), Some("M46 39V116"));
        // The box is a gate box on wire 0, 76 wide, with the label at its centre.
        let rects: Vec<_> = root.children().filter(|n| n.has_tag_name("rect")).collect();
        assert_eq!(rects[0].attribute("x"), Some("9"));
        assert_eq!(rects[0].attribute("y"), Some("1"));
        assert_eq!(rects[0].attribute("width"), Some("74"));
        assert_eq!(rects[0].attribute("height"), Some("38"));
        assert_eq!(rects[0].attribute("fill"), Some("white"));
        let text = root.children().find(|n| n.has_tag_name("text")).unwrap();
        assert_eq!(text.attribute("x"), Some("16"));
        // The column is as wide as the box: the next gate follows it.
        let next: f32 = rects[1].attribute("x").unwrap().parse().unwrap();
        assert_eq!(next, 8.0 + 76.0 + 8.0 + 1.0);
        // The viewBox covers the label; a narrower label gives a different figure.
        assert_ne!(svg, write_svg(&doc, &label(8.0)).unwrap());
    }

    #[test]
    fn crossing_swap_exports_breaks_and_splines() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::Swap, 0, vec![0, 2], "").unwrap();
        let cross_svg = write_svg(&doc, &HashMap::new()).unwrap();
        doc.set_swap_style(id, SwapStyle::Crossing);
        let svg = write_svg(&doc, &HashMap::new()).unwrap();
        let xml = Document::parse(&svg).unwrap();
        let root = xml.root_element();
        // The viewport is unchanged by the style: the strands stay in the element.
        let view_box = |svg: &str| Document::parse(svg).unwrap().root_element().attribute("viewBox").map(String::from);
        assert_eq!(view_box(&svg), view_box(&cross_svg));
        // Operand wires are blanked inside the 40 px element at x = 8.
        let rects: Vec<_> = root.children().filter(|n| n.has_tag_name("rect")).collect();
        assert_eq!(rects.len(), 2);
        assert_eq!((rects[0].attribute("x"), rects[0].attribute("y"), rects[0].attribute("width")), (Some("8"), Some("16"), Some("40")));
        assert_eq!(rects[0].attribute("height"), Some("8"));
        assert_eq!(rects[1].attribute("y"), Some("112"));
        // 3 wires, then white/black pairs: the strand leaving the bottom wire is under.
        let paths: Vec<_> = root.children().filter(|n| n.has_tag_name("path")).skip(3).collect();
        let look: Vec<_> = paths.iter().map(|p| (p.attribute("stroke").unwrap(), p.attribute("stroke-width").unwrap())).collect();
        assert_eq!(look, [("white", "6"), ("black", "2"), ("white", "6"), ("black", "2")]);
        assert_eq!(paths[0].attribute("d"), Some("M8 116C28 116 28 20 48 20"));
        assert_eq!(paths[2].attribute("d"), Some("M8 20C28 20 28 116 48 116"));
        assert!(root.children().all(|n| !n.has_tag_name("circle")));
    }

    #[test]
    fn thin_and_thick_crossing_breaks_keep_a_visible_gap_inside_the_viewport() {
        use crate::utils::dimensions::render_settings::{GATE_SIZE_MIN, LINE_THICKNESS_MAX};

        let _guard = lock_ids();
        for (stroke, break_width) in [(0.5, "3.5"), (1.0, "4"), (LINE_THICKNESS_MAX, "15")] {
            let mut doc = CircuitDocument::new(2, 1).unwrap();
            doc.render_settings.set_gate_size(GATE_SIZE_MIN.max(30.0));
            doc.render_settings.set_line_thickness(stroke);
            let id = doc.place(GateType::Swap, 0, vec![0, 1], "").unwrap();
            doc.set_swap_style(id, SwapStyle::Crossing);
            let svg = write_svg(&doc, &HashMap::new()).unwrap();
            let xml = Document::parse(&svg).unwrap();
            let white: Vec<_> = xml.root_element().children()
                .filter(|n| n.attribute("stroke") == Some("white"))
                .map(|n| n.attribute("stroke-width").unwrap())
                .collect();
            assert_eq!(white, [break_width, break_width], "stroke {stroke}");
            // The gap on each side is at least 1.5 px, and the viewport still
            // holds the wire strokes.
            let bw: f32 = break_width.parse().unwrap();
            assert!((bw - stroke) / 2.0 >= 1.5, "stroke {stroke}");
            let view_box = xml.root_element().attribute("viewBox").unwrap();
            let vb: Vec<f32> = view_box.split(' ').map(|v| v.parse().unwrap()).collect();
            assert!(vb[0] <= -stroke / 2.0 && vb[1] <= -stroke / 2.0, "stroke {stroke}");
        }
    }

    #[test]
    fn viewport_keeps_tall_labels_at_the_outer_wires() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(1, 1).unwrap();
        let id = doc.place(GateType::SingleQubit, 0, vec![0], "U").unwrap();
        let labels = HashMap::from([(
            id,
            Label::Text {
                family: "system-ui".into(),
                lines: (0..3)
                    .map(|_| TextLine {
                        text: "U".into(),
                        width: 10.0,
                        baseline: 14.0,
                    })
                    .collect(),
                line_height: 20.0,
            },
        )]);
        let svg = write_svg(&doc, &labels).unwrap();
        let xml = Document::parse(&svg).unwrap();
        assert_eq!(xml.root_element().attribute("viewBox"), Some("-8 -18 72 76"));
    }

    #[test]
    fn viewport_keeps_thick_cnot_rings_on_either_outer_wire() {
        use crate::utils::dimensions::render_settings::{GATE_SIZE_MIN, LINE_THICKNESS_MAX};

        let _guard = lock_ids();
        for (operands, expected) in [(vec![1, 0], "-8 -8.5 42 44.5"), (vec![0, 1], "-8 -8 42 44.5")] {
            let mut doc = CircuitDocument::new(2, 1).unwrap();
            doc.render_settings.set_gate_size(GATE_SIZE_MIN);
            doc.render_settings.set_line_thickness(LINE_THICKNESS_MAX);
            doc.place(GateType::CNOT, 0, operands, "").unwrap();

            let svg = write_svg(&doc, &HashMap::new()).unwrap();
            let xml = Document::parse(&svg).unwrap();
            assert_eq!(xml.root_element().attribute("viewBox"), Some(expected));
        }
    }

    #[test]
    fn repeated_math_labels_have_independent_vector_definitions() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let first = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let second = doc.place(GateType::SingleQubit, 1, vec![1], "H").unwrap();
        let math = latex_to_svg("H", LABEL_FONT_SIZE, crate::fonts::DEFAULT_MATH_FAMILY).unwrap();
        let bytes = Arc::from(math.svg_bytes);
        let labels = [first, second]
            .into_iter()
            .map(|id| {
                (
                    id,
                    Label::Math {
                        size: LabelSize {
                            width: math.width_pt,
                            height: math.height_pt,
                        },
                        svg: Arc::clone(&bytes),
                    },
                )
            })
            .collect();

        let svg = write_svg(&doc, &labels).unwrap();
        let xml = Document::parse(&svg).unwrap();
        let embedded: Vec<_> = xml
            .root_element()
            .children()
            .filter(|node| node.has_tag_name("svg"))
            .collect();
        assert_eq!(embedded.len(), 2);
        for (i, label) in embedded.into_iter().enumerate() {
            assert_eq!(
                label.attribute("width"),
                Some(math.width_pt.to_string().as_str())
            );
            let glyph = label
                .descendants()
                .find(|node| node.has_tag_name("use"))
                .unwrap();
            let href = glyph
                .attribute(("http://www.w3.org/1999/xlink", "href"))
                .unwrap();
            let id = href.strip_prefix('#').unwrap();
            assert!(id.starts_with(&format!("label{i}-")));
            assert!(
                label
                    .descendants()
                    .any(|node| node.attribute("id") == Some(id))
            );
        }
    }

    #[test]
    fn feedback_svg_keeps_the_gate_box_and_draws_a_clickable_control_in_both_directions() {
        let _guard = lock_ids();
        for (operand, control) in [(0, 3), (3, 0)] {
            let mut document = CircuitDocument::new(4, 3).unwrap();
            document.set_wire_classical(control, true);
            let source = document.place(GateType::Measurement, 0, vec![1], "").unwrap();
            document.set_result_wire(source, Some(control)).unwrap();
            let target = document.place(GateType::SingleQubit, 2, vec![operand], "Wide feedback gate").unwrap();
            let label_size = LabelSize { width: 120.0, height: 18.0 };
            let sizes = HashMap::from([(target, label_size)]);
            let labels = HashMap::from([(target, Label::Text {
                family: "serif".into(),
                lines: vec![TextLine { text: "Wide feedback gate".into(), width: label_size.width, baseline: 14.0 }],
                line_height: label_size.height,
            })]);

            let unconditional = crate::layout::layout(&document, &sizes);
            document.set_condition_source(target, Some(source)).unwrap();
            let layout = crate::layout::layout(&document, &sizes);
            let GateShape::Box(gate) = layout.gates[1].shape else { panic!("expected gate box") };
            let GateShape::Box(plain) = unconditional.gates[1].shape else { panic!("expected gate box") };
            assert_eq!(gate, plain);
            assert!(gate.width > layout.render_settings.gate_size);
            let centre = gate.x + gate.width / 2.0;
            let control_y = layout.wire_ys[control];
            let edge = if control < operand { gate.y } else { gate.y + gate.height };
            assert_eq!(layout.gate_at_point(crate::layout::Point { x: centre, y: control_y }), Some(target));
            assert_eq!(layout.gate_at_point(crate::layout::Point { x: centre, y: (edge + control_y) / 2.0 }), Some(target));

            let svg = write_svg(&document, &labels).unwrap();
            let xml = Document::parse(&svg).unwrap();
            let number = |node: roxmltree::Node, attr| node.attribute(attr).and_then(|value| value.parse::<f32>().ok());
            assert!(xml.descendants().any(|node| node.has_tag_name("circle")
                && number(node, "cx") == Some(centre) && number(node, "cy") == Some(control_y)));
            let rails: Vec<_> = xml.descendants().filter(|node| node.has_tag_name("rect")
                && number(*node, "y") == Some(control_y.min(edge))
                && number(*node, "height") == Some((control_y - edge).abs())).collect();
            assert_eq!(rails.len(), 2);
            assert!(number(rails[0], "x").unwrap() < centre);
            assert!(number(rails[1], "x").unwrap() > centre);
        }
    }

    #[test]
    fn connector_labels_fit_the_export_viewport_without_resizing_gates() {
        use crate::utils::dimensions::render_settings::{GATE_SIZE_MIN, GATE_SIZE_MAX};

        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 4).unwrap();
        doc.set_wire_classical(0, true);
        let source = doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        doc.set_result_wire(source, Some(0)).unwrap();
        let target = doc.place(GateType::SingleQubit, 3, vec![2], "X").unwrap();
        doc.set_condition_source(target, Some(source)).unwrap();
        let label = |text: &str, width| Label::Text {
            family: "Example".into(),
            lines: vec![TextLine { text: text.into(), width, baseline: 11.0 }],
            line_height: 14.0,
        };
        let labels = HashMap::from([(source, label("result & bit", 75.0)), (target, label("if <value> is one", 140.0))]);
        let sizes = labels.iter().map(|(&id, label)| (id, label.size())).collect();

        for gate_size in [GATE_SIZE_MIN, GATE_SIZE_MAX] {
            doc.render_settings.set_gate_size(gate_size);
            let geometry = layout_with_connector_labels(&doc, &HashMap::new(), &sizes);
            let svg = write_svg_with_connectors(&doc, &HashMap::new(), &HashMap::new(), &labels).unwrap();
            let xml = Document::parse(&svg).unwrap();
            let viewport: Vec<f32> = xml.root_element().attribute("viewBox").unwrap()
                .split_whitespace().map(|value| value.parse().unwrap()).collect();
            let (offset, stroke) = crate::layout::classical_rail_geometry(&geometry.render_settings);
            assert_eq!(geometry.render_settings.gate_size, gate_size);
            for (gate, escaped) in geometry.gates.iter().zip(["result &amp; bit", "if &lt;value&gt; is one"]) {
                let bounds = gate.connector_label.unwrap();
                let GateShape::Box(symbol) = gate.shape else { panic!("a gate box is expected"); };
                let column = geometry.columns[doc.gate(gate.id).unwrap().column()];
                assert_eq!(symbol.height, gate_size);
                assert!(bounds.x > symbol.x + symbol.width / 2.0);
                assert!(bounds.y + bounds.height < geometry.wire_ys[0] - offset - stroke / 2.0);
                assert!(bounds.x + bounds.width <= column.x + column.width);
                assert_eq!(bounds.y < 0.0, gate_size == GATE_SIZE_MIN);
                assert!(viewport[0] <= bounds.x && viewport[1] <= bounds.y);
                assert!(bounds.x + bounds.width <= viewport[0] + viewport[2]);
                assert!(bounds.y + bounds.height <= viewport[1] + viewport[3]);
                assert!(svg.contains(&format!(r#"<text x="{}" y="{}""#, bounds.x, bounds.y + 11.0)));
                assert!(svg.contains(&format!(">{escaped}</text>")));
            }
        }
    }

    #[test]
    fn routed_measurement_connector_and_destination_rails_use_layout_coordinates() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(3, 2).unwrap();
        let id = document.place(GateType::Measurement, 0, vec![0], "M").unwrap();
        assert!(document.set_wire_classical(2, true));
        document.set_result_wire(id, Some(2)).unwrap();
        document.set_result_style(id, crate::utils::ResultStyle::Join);
        let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();

        let geometry = crate::layout::layout(&document, &HashMap::new());
        let GateShape::Box(meter) = geometry.gates[0].shape else { panic!("measurement box expected") };
        let centre = meter.x + meter.width / 2.0;
        let connector = crate::layout::result_connector(
            centre, meter.y, meter.y + meter.height, geometry.wire_ys[0], geometry.wire_ys[2],
            geometry.render_settings.gate_size, geometry.render_settings.line_thickness, crate::utils::ResultStyle::Join,
        );
        // The meter stays one cell tall on its own wire; the connector leaves its bottom edge and ends on the destination wire.
        assert_eq!(meter.height, geometry.render_settings.gate_size);
        assert_eq!(connector.y_start, meter.y + meter.height);
        // The rails run into the destination and end at the outer edge of its far (lower) rail.
        assert_eq!(connector.y_end, geometry.wire_ys[2] + connector.rail_offset + connector.rail_stroke / 2.0);
        for x in [centre - connector.rail_offset, centre + connector.rail_offset] {
            let path = format!(r#"<path d="M{x} {}V{}" stroke="black" stroke-width="{}"/>"#, connector.y_start, connector.y_end, connector.rail_stroke);
            assert!(svg.contains(&path), "missing connector rail {path} in {svg}");
        }
        // The destination is classical from the start, so its double rails run from the wire's left end.
        let (offset, _) = crate::layout::classical_rail_geometry(&geometry.render_settings);
        let destination = geometry.wire_ys[2];
        let start = geometry.wire_x.0;
        assert!(svg.contains(&format!(r#"<path d="M{start} {}H"#, destination - offset)));
        assert!(svg.contains(&format!(r#"<path d="M{start} {}H"#, destination + offset)));
        assert!(!svg.contains(&format!(r#"<path d="M{start} {destination}H"#)), "no single-rail stretch on a classical destination");
        // The unrouted middle wire is untouched, and the measured wire is double only after the meter.
        assert!(svg.contains(&format!(r#"<path d="M0 {}H"#, geometry.wire_ys[1])));
        assert!(svg.contains(&format!(r#"<path d="M{} {}H"#, meter.x + meter.width, geometry.wire_ys[0] - offset)));
    }

    #[test]
    fn routed_measurement_merges_into_the_destination_rails() {
        let _guard = lock_ids();
        for (measured, dest, below) in [(0usize, 2usize, true), (2, 0, false)] {
            let mut document = CircuitDocument::new(3, 2).unwrap();
            let id = document.place(GateType::Measurement, 0, vec![measured], "M").unwrap();
            assert!(document.set_wire_classical(dest, true));
            document.set_result_wire(id, Some(dest)).unwrap();
            document.set_result_style(id, crate::utils::ResultStyle::Join);
            let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();

            let geometry = crate::layout::layout(&document, &HashMap::new());
            let GateShape::Box(meter) = geometry.gates[0].shape else { panic!("measurement box expected") };
            let c = crate::layout::result_connector(
                meter.x + meter.width / 2.0, meter.y, meter.y + meter.height, geometry.wire_ys[measured], geometry.wire_ys[dest],
                geometry.render_settings.gate_size, geometry.render_settings.line_thickness, crate::utils::ResultStyle::Join,
            );
            assert_eq!(svg.matches("<circle").count(), 0, "no join dot: {svg}");
            let y = geometry.wire_ys[dest];
            let (near, far) = if below { (y - c.rail_offset, y + c.rail_offset) } else { (y + c.rail_offset, y - c.rail_offset) };
            assert_eq!(c.near_rail_y, near);
            // The far rail is continuous across the join.
            let far_rail = format!(r#"<path d="M{} {far}H"#, geometry.wire_x.0);
            assert!(svg.contains(&far_rail), "far rail starts at the wire's left end: {svg}");
            // The near rail stops at the connector and resumes after it.
            let (cut_x0, cut_x1) = c.cut.unwrap();
            let before = format!(r#"<path d="M{} {near}H{}" stroke"#, geometry.wire_x.0, cut_x0);
            let after = format!(r#"<path d="M{} {near}H"#, cut_x1);
            assert!(svg.contains(&before), "near rail ends at the connector: {before} in {svg}");
            assert!(svg.contains(&after), "near rail resumes after the connector: {after} in {svg}");
        }
    }

    #[test]
    fn routed_measurement_arrow_is_centred_and_keeps_the_destination_rails_whole() {
        let _guard = lock_ids();
        for (measured, dest, below) in [(0usize, 2usize, true), (2, 0, false)] {
            let mut document = CircuitDocument::new(3, 2).unwrap();
            let id = document.place(GateType::Measurement, 0, vec![measured], "M").unwrap();
            assert!(document.set_wire_classical(dest, true));
            document.set_result_wire(id, Some(dest)).unwrap();
            // Arrow is the default style.
            let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();
            let geometry = crate::layout::layout(&document, &HashMap::new());
            let GateShape::Box(meter) = geometry.gates[0].shape else { panic!("measurement box expected") };
            let c = crate::layout::result_connector(
                meter.x + meter.width / 2.0, meter.y, meter.y + meter.height, geometry.wire_ys[measured], geometry.wire_ys[dest],
                geometry.render_settings.gate_size, geometry.render_settings.line_thickness, crate::utils::ResultStyle::Arrow,
            );
            let arrow = c.arrow.unwrap();
            assert_eq!(arrow.tip.x, c.x, "centred on the double wire");
            let head = format!(r#"<path d="M{} {}H{}L{} {}Z"/>"#, c.x - arrow.half_width, arrow.base_y, c.x + arrow.half_width, arrow.tip.x, arrow.tip.y);
            assert!(svg.contains(&head), "missing arrowhead {head} in {svg}");
            for x in [c.x - c.rail_offset, c.x + c.rail_offset] {
                let rail = format!(r#"<path d="M{x} {}V{}" stroke="black" stroke-width="{}"/>"#, c.y_start, arrow.base_y, c.rail_stroke);
                assert!(svg.contains(&rail), "rails stop at the arrowhead base: {rail} in {svg}");
            }
            // Neither destination rail is opened: each is one segment from the wire's left end.
            let y = geometry.wire_ys[dest];
            for rail_y in [y - c.rail_offset, y + c.rail_offset] {
                assert_eq!(svg.matches(&format!(r#"<path d="M{} {rail_y}H"#, geometry.wire_x.0)).count(), 1);
            }
            assert_eq!(below, arrow.tip.y < y);
        }
    }

    #[test]
    fn join_into_a_destination_made_classical_by_an_earlier_meter_cuts_only_the_near_rail() {
        let _guard = lock_ids();
        // Wire 2 turns classical after the column-0 meter on it, so the column-1
        // meter on wire 0 joins its double rails from that meter onwards.
        let mut document = CircuitDocument::new(3, 3).unwrap();
        let feeder = document.place(GateType::Measurement, 0, vec![2], "").unwrap();
        let id = document.place(GateType::Measurement, 1, vec![0], "M").unwrap();
        document.set_result_wire(id, Some(2)).unwrap();
        document.set_result_style(id, crate::utils::ResultStyle::Join);
        let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();

        let geometry = crate::layout::layout(&document, &HashMap::new());
        let GateShape::Box(meter) = geometry.gates.iter().find(|g| g.id == id).unwrap().shape else { panic!("measurement box expected") };
        let GateShape::Box(feeder_box) = geometry.gates.iter().find(|g| g.id == feeder).unwrap().shape else { panic!("measurement box expected") };
        let transition = feeder_box.x + feeder_box.width;
        let c = crate::layout::result_connector(
            meter.x + meter.width / 2.0, meter.y, meter.y + meter.height, geometry.wire_ys[0], geometry.wire_ys[2],
            geometry.render_settings.gate_size, geometry.render_settings.line_thickness, crate::utils::ResultStyle::Join,
        );
        let (cut_x0, cut_x1) = c.cut.unwrap();
        let y = geometry.wire_ys[2];
        let (near, far) = (c.near_rail_y, y + c.rail_offset);
        assert_eq!(svg.matches("<circle").count(), 0, "no join dot: {svg}");

        // Horizontal rail segments on the destination's two rails, as (start, end) per rail y.
        let segments = |rail_y: f32| -> Vec<(f32, f32)> {
            let y_text = format!("{rail_y}");
            svg.lines()
                .filter_map(|line| {
                    let d = line.split(r#"d="M"#).nth(1)?.split('"').next()?;
                    let (start, rest) = d.split_once(' ')?;
                    let (y_part, end) = rest.split_once('H')?;
                    if y_part != y_text {
                        return None;
                    }
                    Some((start.parse::<f32>().ok()?, end.parse::<f32>().ok()?))
                })
                .collect()
        };
        let near_rail = segments(near);
        let far_rail = segments(far);

        // The near rail stops at the connector and resumes after it, and nothing crosses the gap.
        assert!(near_rail.iter().any(|&(_, end)| end == cut_x0), "near rail ends at the connector: {near_rail:?}");
        assert!(near_rail.iter().any(|&(start, _)| start == cut_x1), "near rail resumes after the connector: {near_rail:?}");
        for &(start, end) in &near_rail {
            assert!(end <= cut_x0 || start >= cut_x1, "near rail segment {start}..{end} crosses the connector gap {cut_x0}..{cut_x1}");
            assert!(start >= transition, "near rail is double only from the earlier meter: {start}");
        }
        // The far rail is one unbroken double-rail segment across the join.
        assert!(far_rail.iter().any(|&(start, end)| start <= cut_x0 && end >= cut_x1), "far rail spans the join: {far_rail:?}");
        assert!(far_rail.iter().all(|&(start, _)| start >= transition), "far rail is double only from the earlier meter");
    }

    /// The horizontal wire strokes on row `row` as `(start, end)`, in drawing order.
    fn wire_strokes(svg: &str, y: f32) -> Vec<(f32, f32)> {
        let parsed = Document::parse(svg).unwrap();
        parsed.descendants().filter(|node| node.has_tag_name("path")).filter_map(|node| {
            let d = node.attribute("d")?;
            let rest = d.strip_prefix('M')?;
            let (start, rest) = rest.split_once(' ')?;
            let (line_y, end) = rest.split_once('H')?;
            (line_y.parse::<f32>().ok()? == y).then(|| (start.parse().unwrap(), end.parse().unwrap()))
        }).collect()
    }

    #[test]
    fn an_ended_wire_stops_at_the_meter_and_restarts_after_the_reset() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(2, 6).unwrap();
        document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let meter = document.place(GateType::Measurement, 1, vec![0], "").unwrap();
        document.set_meter_output(meter, crate::utils::MeterOutput::End);
        let reset = document.place(GateType::Reset, 3, vec![0], "").unwrap();
        document.place(GateType::SingleQubit, 5, vec![0], "X").unwrap();
        document.place(GateType::SingleQubit, 5, vec![1], "X").unwrap();
        let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();

        let geometry = layout(&document, &HashMap::new());
        let rect = |id| match geometry.gates.iter().find(|g| g.id == id).unwrap().shape {
            GateShape::Box(rect) | GateShape::Reset(rect) => rect,
            _ => panic!("a box is expected"),
        };
        let y = geometry.wire_ys[0];
        let strokes = wire_strokes(&svg, y);
        let (meter, reset) = (rect(meter), rect(reset));
        // The wire is drawn up to the meter's right edge, then again from the reset's right edge.
        let ended_at = meter.x + meter.width;
        let restarted_at = reset.x + reset.width;
        assert!(strokes.iter().any(|&(_, end)| end == ended_at), "{strokes:?}");
        assert!(strokes.iter().any(|&(start, _)| start == restarted_at), "{strokes:?}");
        // Nothing is drawn between them, and no rails either.
        assert!(strokes.iter().all(|&(start, end)| end <= ended_at || start >= restarted_at), "{strokes:?}");
        // The unaffected wire keeps one stroke across the whole circuit.
        assert!(wire_strokes(&svg, geometry.wire_ys[1]).len() <= 2);
        // The reset has no box, and an ended wire gets no tick.
        assert_eq!(svg.matches("<rect").count(), 4, "three gate boxes and the meter; the reset draws only its label");
    }

    #[test]
    fn a_reset_on_a_live_wire_leaves_a_gap_over_its_cell() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(1, 4).unwrap();
        document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let reset = document.place(GateType::Reset, 2, vec![0], "").unwrap();
        document.place(GateType::SingleQubit, 3, vec![0], "X").unwrap();
        let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();
        let geometry = layout(&document, &HashMap::new());
        let GateShape::Reset(rect) = geometry.gates.iter().find(|g| g.id == reset).unwrap().shape else { panic!() };
        let strokes = wire_strokes(&svg, geometry.wire_ys[0]);
        assert!(strokes.iter().any(|&(_, end)| end == rect.x), "{strokes:?}");
        assert!(strokes.iter().any(|&(start, _)| start == rect.x + rect.width), "{strokes:?}");
        assert!(strokes.iter().all(|&(start, end)| end <= rect.x || start >= rect.x + rect.width));
        // A small bar marks the end of the old wire, just before the cell.
        let tick = crate::layout::wire_end_ticks(&document, &geometry)[0];
        assert!(svg.contains(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}"/>"#, tick.x, tick.y, tick.width, tick.height)));
    }

    #[test]
    fn documents_without_wire_lifetimes_keep_their_classical_rails() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(1, 3).unwrap();
        document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let svg = write_svg_labeled(&document, &HashMap::new(), &HashMap::new()).unwrap();
        let geometry = layout(&document, &HashMap::new());
        let (offset, _) = crate::layout::classical_rail_geometry(&geometry.render_settings);
        let y = geometry.wire_ys[0];
        assert_eq!(wire_strokes(&svg, y - offset).len(), 1);
        assert_eq!(wire_strokes(&svg, y + offset).len(), 1);
        assert_eq!(wire_strokes(&svg, y).len(), 1, "one single-line stroke before the meter");
    }

    /// The reference circuits' SVG must not change when the geometry code is
    /// refactored. Set `UPDATE_GOLDEN=1` to rewrite the files after an
    /// intended change to the drawing.
    #[test]
    fn reference_circuits_match_the_golden_svg_files() {
        let _guard = lock_ids();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/svg");
        for (name, document) in crate::test_circuits::circuits() {
            let labels = crate::test_circuits::labels(&document);
            let svg = write_svg_with_connectors(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap();
            let path = dir.join(format!("{name}.svg"));
            if std::env::var_os("UPDATE_GOLDEN").is_some() {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&path, &svg).unwrap();
            }
            let golden = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("missing {}", path.display()));
            assert!(golden == svg, "SVG for the {name} reference circuit changed");
        }
    }

    #[test]
    fn forty_wire_circuit_exports_to_svg_and_scales_with_wires() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(40, 6).unwrap();
        for row in 0..40 {
            document.place(GateType::SingleQubit, row % 5, vec![row], "H").unwrap();
        }
        let svg = write_svg(&document, &HashMap::new()).unwrap();
        let parsed = roxmltree::Document::parse(&svg).unwrap();
        assert!(parsed.root_element().has_tag_name("svg"));
        let height: f32 = parsed.root_element().attribute("height").unwrap().trim_end_matches("pt").parse().unwrap();
        assert!(height > 40.0 * document.render_settings.gate_size, "{height}");
    }

    /// Every open ring in the figure has no other ink within its hole.
    #[test]
    fn open_rings_are_hollow_on_a_transparent_background() {
        let _guard = crate::models::test_support::lock_ids();
        for (gate_size, thickness) in [(10.0, 0.5), (10.0, 5.0), (40.0, 2.0), (40.0, 5.0), (100.0, 1.0)] {
            let mut document = crate::test_circuits::open_controls();
            document.render_settings.gate_size = gate_size;
            document.render_settings.line_thickness = thickness;
            let sources = crate::test_circuits::labels(&document);
            let svg = write_svg_with_connectors(&document, &sources.gates, &sources.wires, &sources.connectors).unwrap();
            let xml = roxmltree::Document::parse(&svg).unwrap();
            // Label fitting can enlarge the gates, so use the size drawn.
            let drawn = scene(&document, &sources.gates, &sources.wires, &sources.connectors).settings.gate_size;
            let number = |node: roxmltree::Node, name: &str| node.attribute(name).unwrap().parse::<f32>().unwrap();
            let rings: Vec<_> = xml.descendants()
                .filter(|node| node.has_tag_name("circle") && node.attribute("fill") == Some("none"))
                // CNOT targets are rings too, and much larger.
                .filter(|node| (number(*node, "r") - drawn * crate::layout::CNOT_TARGET_RADIUS_FRAC).abs() > 1e-3)
                .map(|node| (number(node, "cx"), number(node, "cy"), number(node, "r") - number(node, "stroke-width") / 2.0))
                .collect();
            // Six controls and one condition.
            assert_eq!(rings.len(), 7, "gs {gate_size} lt {thickness}: {svg}");
            let scale = if gate_size > 50.0 { 4.0 } else { 8.0 };
            // A margin equal to the SVG's own keeps the raster on its view box.
            let options = crate::figure_export::RasterOptions { scale, margin: EXPORT_MARGIN, ..Default::default() };
            let png = crate::figure_export::render_figure(&svg, crate::figure_export::FigureFormat::Png, &options).unwrap();
            let pixels = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
            let view: Vec<f32> = xml.root_element().attribute("viewBox").unwrap().split(' ').map(|v| v.parse().unwrap()).collect();
            for (cx, cy, hole) in rings {
                // A pixel in from the edge of the hole, past its anti-aliasing.
                let limit = hole * scale - 1.5;
                let (px, py) = ((cx - view[0]) * scale, (cy - view[1]) * scale);
                for y in (py - limit).floor() as u32..=(py + limit).ceil() as u32 {
                    for x in (px - limit).floor() as u32..=(px + limit).ceil() as u32 {
                        if (x as f32 + 0.5 - px).hypot(y as f32 + 0.5 - py) < limit {
                            assert_eq!(pixels.pixel(x, y).unwrap().alpha(), 0, "ink in ring at ({cx},{cy}), gs {gate_size} lt {thickness}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn braces_and_right_hand_labels_are_drawn_inside_the_figure_in_svg_and_tikz() {
        use crate::models::LabelSide::{Left, Right};
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(4, 3).unwrap();
        document.set_wire_classical(3, true);
        document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let bare = crate::test_circuits::labels(&document);
        let plain = scene(&document, &bare.gates, &bare.wires, &bare.connectors);
        let (left, right) = (plain.wire_strokes[0].start, plain.wire_strokes[0].end);
        document.set_end_label(Left, 0, 1, "register", false, None).unwrap();
        document.set_end_label(Right, 0, 0, "single", false, None).unwrap();
        document.set_end_label(Right, 1, 3, "braced & long output", false, None).unwrap();
        let labels = crate::test_circuits::labels(&document);
        let sc = scene(&document, &labels.gates, &labels.wires, &labels.connectors);
        // The wires are where they were; the figure grows to take the labels.
        assert_eq!((sc.wire_strokes[0].start, sc.wire_strokes[0].end), (left, right));
        for placed in &sc.span_labels {
            let extent = placed.extent(labels.wires[&placed.key].size());
            assert!(extent.x >= sc.view_x && extent.x + extent.width <= sc.view_right, "{extent:?}");
            assert!(extent.y >= sc.view_y && extent.y + extent.height <= sc.view_bottom, "{extent:?}");
            match placed.side {
                Left => assert!(extent.x + extent.width <= left),
                Right => assert!(extent.x >= right),
            }
        }
        let svg = write_svg_with_connectors(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap();
        let parsed = Document::parse(&svg).unwrap();
        let braces: Vec<_> = parsed.descendants().filter(|node| node.attribute("d").is_some_and(|d| d.contains('Q'))).collect();
        assert_eq!(braces.len(), 2);
        assert!(braces.iter().all(|node| node.attribute("stroke-width") == Some("2") && node.attribute("fill") == Some("none")));
        let anchors: Vec<_> = ["register", "single", "braced & long output"].iter()
            .map(|text| parsed.descendants().find(|node| node.text() == Some(text)).unwrap().attribute("text-anchor"))
            .collect();
        assert_eq!(anchors, [Some("end"), None, None]);
        let tikz = crate::tikz_export::write_tikz(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap();
        assert_eq!(tikz.matches(".. controls ").count(), 8);
        assert_eq!(tikz.matches("line join=bevel] ").count(), 2, "a mitred tip would spike into the label");
        assert_eq!(tikz.matches("qc wire label, anchor=east").count(), 1);
        assert_eq!(tikz.matches("qc wire label, anchor=west").count(), 2);
    }
}
