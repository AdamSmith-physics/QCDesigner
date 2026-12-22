use gpui_kit::*;
use gpui_kit::component::{ActiveTheme, Icon, Sizable};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder;
use crate::utils::constants::gate_button::{BUTTON_BG, BUTTON_FG};
use std::{cell::{Cell, RefCell}, rc::Rc, collections::HashMap};
use crate::layout;
use crate::layout_lines::{boundary_extra, dashes, line_y_range};
use crate::models::{Circuit, GridGeometry, PixelRect};
use crate::end_labels::{self, LabelKey};
use crate::models::LabelSide;
use crate::utils::{Coordinate, GateType, defaults::render_settings::WIRE_LABEL_FONT_SIZE, dimensions, pixel_snap};
use crate::components::{ CentreLayout, LatexLabel, ScrollCenter, MeasuredElement, add_gate_button, box_connection_button, cnot_button, controlled_phase_button, cz_button, gate_button, ring_cut, swap_button };

mod lines;

// --- end of imports ---


/// Size of the small Q/C chip at each wire end, and its text size.
const WIRE_END_CHIP_SIZE: f32 = 14.0;
const WIRE_END_CHIP_TEXT_SIZE: f32 = 9.0;

/// Editor zoom limits and the steps used by the buttons and keys.
pub const ZOOM_MIN: f32 = 0.25;
pub const ZOOM_MAX: f32 = 4.0;
const ZOOM_STEPS: [f32; 16] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0];

/// The zoom that makes content of size `content` (measured at `zoom`, excluding the canvas
/// padding) fit a viewport, never above 100% and within the zoom limits. `None` when
/// either size is not positive (no frame has been laid out yet, or a zero-size viewport).
pub fn fit_zoom(viewport: Size<Pixels>, content: Size<Pixels>, zoom: f32) -> Option<f32> {
    let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
    let (cw, ch) = (f32::from(content.width), f32::from(content.height));
    if vw <= 0.0 || vh <= 0.0 || cw <= 0.0 || ch <= 0.0 || zoom <= 0.0 {
        return None;
    }
    // Content scales with the zoom; the horizontal padding is fixed and the vertical
    // padding is 28 * (0.5 + 0.5 * z) per side, which is linear in z, so both axes solve
    // exactly: z * (content / zoom + k) <= viewport - c.
    let horizontal = (vw - 2.0 * f32::from(dimensions::PADDING)) * zoom / cw;
    let margin_slope = f32::from(dimensions::canvas_margin_y(1.0)) - f32::from(dimensions::canvas_margin_y(0.0));
    let margin_base = f32::from(dimensions::canvas_margin_y(0.0));
    let vertical = (vh - 2.0 * margin_base) / (ch / zoom + 2.0 * margin_slope);
    let fit = horizontal.min(vertical);
    // A little slack for device-pixel snapping of the cell sizes.
    let fit = if fit < 1.0 { fit * 0.98 } else { 1.0 };
    Some(fit.clamp(ZOOM_MIN, ZOOM_MAX.min(1.0)))
}

/// The zoom one step above `zoom`, or the maximum.
pub fn zoom_step_in(zoom: f32) -> f32 {
    ZOOM_STEPS.iter().copied().find(|step| *step > zoom * 1.001).unwrap_or(ZOOM_MAX)
}

/// The zoom one step below `zoom`, or the minimum.
pub fn zoom_step_out(zoom: f32) -> f32 {
    ZOOM_STEPS.iter().rev().copied().find(|step| *step < zoom / 1.001).unwrap_or(ZOOM_MIN)
}

/// Round the dimensions that size stacked cells to whole device pixels. GPUI rounds element
/// sizes and gaps to device pixels, so fractional values would drift away from the exactly
/// placed wires over many rows.
pub(crate) fn snap_to_device_pixels(mut settings: crate::models::RenderSettings, scale: f32) -> crate::models::RenderSettings {
    let snap = |value: f32| ((value * scale).round().max(1.0)) / scale;
    settings.gate_size = snap(settings.gate_size);
    settings.row_gap = snap(settings.row_gap);
    settings.column_gap = snap(settings.column_gap);
    settings
}

/// An in-progress drag that pans the canvas.
struct PanDrag {
    mouse_start: Point<Pixels>,
    offset_start: Point<Pixels>,
}

/// Drag distance, in pixels, before a press on the canvas becomes a marquee.
const MARQUEE_THRESHOLD: f32 = 4.0;

/// An in-progress marquee selection. `started` is set once the pointer has moved
/// past the threshold; until then it is an ordinary click.
struct MarqueeDrag {
    start: Point<Pixels>,
    current: Point<Pixels>,
    started: bool,
    /// Shift was held at the press: the marquee adds to the selection.
    additive: bool,
}

/// Renders the circuit grid with gate buttons and background wires.
pub struct CircuitView {
    // Models
    circuit: Entity<Circuit>,

    // Private fields
    scroll_handle: ScrollHandle,
    /// How the last frame placed the circuit (viewport, content size, centring margin),
    /// written by `ScrollCenter` during prepaint. Used to zoom about a point.
    centre_layout: Rc<Cell<Option<CentreLayout>>>,
    /// The circuit's `document_generation` last seen, to reset the view on a new document.
    document_generation: u64,
    label_style: TextStyle,
    /// Per wire: the LaTeX source, its math font family and the compiled label.
    wire_math_labels: HashMap<LabelKey, (String, String, Entity<LatexLabel>)>,
    wire_edit_request: Option<(LabelSide, usize)>,
    /// View scale of the editor canvas. Not saved, not undoable, never used by exports.
    zoom: f32,
    /// The hand tool: dragging the canvas pans it instead of editing.
    hand_tool: bool,
    /// Space is held, which pans like the hand tool.
    space_held: bool,
    pan: Option<PanDrag>,
    marquee: Option<MarqueeDrag>,
    /// A marquee just ended: the click that follows its release must not also edit.
    suppress_click: bool,
    /// Where the last frame drew the grid's cells in window pixels, for the marquee.
    grid_geometry: Rc<RefCell<GridGeometry>>,
    /// The circuit content's drawn bounds, one entry per frame, for tests.
    #[cfg(test)]
    content_bounds_log: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// The canvas wrapper's drawn bounds, for tests.
    #[cfg(test)]
    canvas_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl CircuitView {
    pub fn new(circuit: Entity<Circuit>, window: &mut Window, cx: &mut Context<Self>) -> Self {

        cx.observe(&circuit, |this, circuit, cx| {
            // A different document starts at 100% and the origin; edits, undo and redo keep the view.
            let generation = circuit.read(cx).document_generation();
            if generation != this.document_generation {
                this.document_generation = generation;
                this.reset_view();
            }
            cx.notify()
        }).detach();
        
        // A key-up delivered to another window would leave Space stuck on.
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && (this.space_held || this.pan.is_some() || this.marquee.is_some()) {
                this.space_held = false;
                this.pan = None;
                this.marquee = None;
                cx.notify();
            }
        }).detach();

        let document_generation = circuit.read(cx).document_generation();
        Self {
            circuit: circuit,
            scroll_handle: ScrollHandle::new(),
            centre_layout: Rc::default(),
            document_generation,
            label_style: TextStyle::default(),
            wire_math_labels: HashMap::new(),
            wire_edit_request: None,
            zoom: 1.0,
            hand_tool: false,
            space_held: false,
            pan: None,
            marquee: None,
            suppress_click: false,
            grid_geometry: Rc::default(),
            #[cfg(test)]
            content_bounds_log: Rc::default(),
            #[cfg(test)]
            canvas_bounds: Rc::default(),
        }
    }

    /// Zoom 100%, scrolled to the origin. Used when a different circuit is opened.
    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.scroll_handle.set_offset(point(px(0.0), px(0.0)));
        self.pan = None;
    }

    /// The zoom (not the hand tool), for tests.
    #[cfg(test)]
    pub(crate) fn zoom(&self) -> f32 {
        self.zoom
    }

    fn padding(zoom: f32) -> Size<Pixels> {
        size(dimensions::PADDING, dimensions::canvas_margin_y(zoom))
    }

    /// Set the zoom, keeping the content point under `anchor` (a window position;
    /// the viewport centre if `None`) where it is.
    pub fn set_zoom(&mut self, zoom: f32, anchor: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        if (zoom - self.zoom).abs() < 1e-4 {
            return;
        }
        let factor = zoom / self.zoom;
        let bounds = self.scroll_handle.bounds();
        let anchor = anchor.unwrap_or_else(|| bounds.center());
        // Content (at the old zoom) starts after the padding and any centring margin; the
        // scaled content starts after the new padding. Zoom about the former origin.
        let layout = self.centre_layout.get();
        let old_margin = layout.map_or(point(px(0.0), px(0.0)), |layout| layout.margin);
        let old_padding = Self::padding(self.zoom);
        let old_origin = point(old_padding.width + old_margin.x, old_padding.height + old_margin.y);
        let new_padding = Self::padding(zoom);
        let relative = anchor - bounds.origin;
        let offset = self.scroll_handle.offset();
        let mut new_offset = point(
            (relative.x - (relative.x - offset.x - old_origin.x) * factor - new_padding.width).min(px(0.0)),
            (relative.y - (relative.y - offset.y - old_origin.y) * factor - new_padding.height).min(px(0.0)),
        );
        // Content that will fit after the change is centred, not scrolled.
        if let Some(CentreLayout { viewport, content, .. }) = layout {
            if f32::from(content.width) * factor + 2.0 * f32::from(new_padding.width) <= f32::from(viewport.width) { new_offset.x = px(0.0); }
            if f32::from(content.height) * factor + 2.0 * f32::from(new_padding.height) <= f32::from(viewport.height) { new_offset.y = px(0.0); }
        }
        self.zoom = zoom;
        self.scroll_handle.set_offset(new_offset);
        cx.notify();
    }

    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(zoom_step_in(self.zoom), None, cx);
    }

    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(zoom_step_out(self.zoom), None, cx);
    }

    /// Zoom so the whole circuit fits the viewport (not past 100%), centred.
    pub fn fit_to_window(&mut self, cx: &mut Context<Self>) {
        let Some(CentreLayout { viewport, content, .. }) = self.centre_layout.get() else { return };
        if let Some(zoom) = fit_zoom(viewport, content, self.zoom) {
            self.set_zoom(zoom, None, cx);
        }
    }

    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(1.0, None, cx);
    }

    /// The current zoom as a whole percentage, for the toolbar label.
    pub fn zoom_percent(&self) -> i32 {
        (self.zoom * 100.0).round() as i32
    }

    pub fn hand_tool_active(&self) -> bool {
        self.hand_tool
    }

    pub fn toggle_hand_tool(&mut self, cx: &mut Context<Self>) {
        self.hand_tool = !self.hand_tool;
        cx.notify();
    }

    /// Drag the canvas while a pan is in progress; stops if the button is no longer down.
    fn pan_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pan) = &self.pan else { return };
        if event.pressed_button.is_none() {
            self.pan = None;
            cx.notify();
            return;
        }
        let moved = event.position - pan.mouse_start;
        let max = self.scroll_handle.max_offset();
        self.scroll_handle.set_offset(point(
            (pan.offset_start.x + moved.x).clamp(-max.x, px(0.0)),
            (pan.offset_start.y + moved.y).clamp(-max.y, px(0.0)),
        ));
        // Only the scroll offset changed: repaint without rebuilding the element tree.
        window.refresh();
    }

    fn end_pan(&mut self, cx: &mut Context<Self>) {
        if self.pan.take().is_some() {
            cx.notify();
        }
    }

    /// Track the pointer of a marquee drag; a press whose button is no longer down ends it.
    fn marquee_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(marquee) = &mut self.marquee else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.marquee = None;
            cx.notify();
            return;
        }
        marquee.current = event.position;
        if !marquee.started && (marquee.current - marquee.start).magnitude() > f64::from(MARQUEE_THRESHOLD) {
            marquee.started = true;
        }
        if marquee.started {
            cx.notify();
        }
    }

    /// End a marquee drag, selecting what it covers. Returns whether one was in progress.
    fn finish_marquee(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(marquee) = self.marquee.take() else { return false };
        if !marquee.started {
            return false;
        }
        let corner = |point: Point<Pixels>| (f32::from(point.x), f32::from(point.y));
        let rect = PixelRect::from_corners(corner(marquee.start), corner(marquee.current));
        let geometry = self.grid_geometry.borrow().clone();
        self.circuit.update(cx, |circuit, cx| {
            circuit.select_in_marquee(&geometry, rect, marquee.additive);
            cx.notify();
        });
        self.suppress_click = true;
        cx.notify();
        true
    }

    /// Whether this click is the tail of a marquee drag and so must do nothing.
    fn take_click_suppression(&mut self) -> bool {
        std::mem::take(&mut self.suppress_click)
    }

    fn panning_enabled(&self) -> bool {
        self.hand_tool || self.space_held
    }

    /// Handle zoom shortcuts and Space-to-pan. Returns whether the key was used.
    /// Keys typed into a text input are left alone.
    pub fn handle_key_down(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) -> bool {
        if crate::app::text_input_focused(window) {
            return false;
        }
        let keystroke = &event.keystroke;
        if keystroke.modifiers.secondary(cx) && !keystroke.modifiers.alt {
            match keystroke.key.as_str() {
                "=" | "+" => self.zoom_in(cx),
                "-" => self.zoom_out(cx),
                "0" => self.reset_zoom(cx),
                "9" => self.fit_to_window(cx),
                _ => return false,
            }
            return true;
        }
        if keystroke.key == "space" && !keystroke.modifiers.modified() {
            if !self.space_held {
                self.space_held = true;
                cx.notify();
            }
            return true;
        }
        false
    }

    pub fn handle_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "space" && self.space_held {
            self.space_held = false;
            cx.notify();
        }
    }

    pub(crate) fn take_wire_edit_request(&mut self) -> Option<(LabelSide, usize)> {
        self.wire_edit_request.take()
    }

    pub fn export_svg(&self, window: &Window, cx: &App) -> anyhow::Result<String> {
        crate::svg_export::circuit_svg(self.circuit.read(cx), &self.label_style, window, cx)
    }

    pub fn export_tikz(&self, window: &Window, cx: &App) -> anyhow::Result<String> {
        crate::tikz_export::circuit_tikz(self.circuit.read(cx), &self.label_style, window, cx)
    }

    /// Clear both the gate selection and the pending cell.
    pub fn deselect(&mut self, cx: &mut Context<Self>) {
        self.circuit.update(cx, |circ, cx| {
            circ.clear_selection();
            cx.notify();
        });
    }
}

impl Render for CircuitView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text_font = self.circuit.read(cx).document().text_font().to_string();
        self.label_style = crate::fonts::figure_text_style(&window.text_style(), &text_font, cx.text_system());
        self.label_style.color = BUTTON_FG;
        // Gate and wire labels take their family from this, so measuring and drawing agree.
        let figure_family: SharedString = self.label_style.font_family.clone();

        let wire_labels = self.circuit.read(cx).document().wire_labels().to_vec();
        let math_font = self.circuit.read(cx).document().math_font().to_string();
        let math_sources: HashMap<LabelKey, String> = wire_labels.iter().enumerate()
            .filter(|(_, label)| label.render_latex && !label.text.is_empty())
            .map(|(wire, label)| (LabelKey::Wire(wire), label.text.clone()))
            .chain(self.circuit.read(cx).document().span_labels().iter().enumerate()
                .filter(|(_, label)| label.render_latex)
                .map(|(index, label)| (LabelKey::Span(index), label.text.clone())))
            .collect();
        for (&wire, source) in &math_sources {
            if self.wire_math_labels.get(&wire).is_some_and(|(old, family, _)| old == source && family == &math_font) { continue; }
            let source = source.clone();
            if let Some((_, _, entity)) = self.wire_math_labels.get(&wire) {
                entity.update(cx, |math, cx| math.set_source(source.clone(), WIRE_LABEL_FONT_SIZE, math_font.clone(), cx));
                self.wire_math_labels.insert(wire, (source, math_font.clone(), entity.clone()));
            } else {
                let entity = cx.new(|_| LatexLabel::new(source.clone(), WIRE_LABEL_FONT_SIZE, math_font.clone(), crate::utils::constants::gate_button::BUTTON_FG));
                self.wire_math_labels.insert(wire, (source, math_font.clone(), entity));
            }
        }
        self.wire_math_labels.retain(|wire, _| math_sources.contains_key(wire));
        // The compiled labels are vector SVGs: scale their display size, don't recompile.
        let zoom = self.zoom;
        for label in self.circuit.read(cx).latex_labels() {
            label.update(cx, |label, cx| label.set_zoom(zoom, cx));
        }
        for (_, _, label) in self.wire_math_labels.values() {
            label.update(cx, |label, cx| label.set_zoom(zoom, cx));
        }
        let circuit = self.circuit.read(cx);
        let document = circuit.document();
        let font_size = px(document.render_settings.gate_label_font_size());
        let line_height = crate::components::label_line_height(&self.label_style, font_size, window);
        // Labels are fitted at 100% (measured at the document's own sizes), then every
        // dimension is scaled: the zoom is a view setting and the shared layout is untouched.
        let render_settings = layout::fit_gate_labels(document, |gate| {
            if gate.render_latex {
                return circuit.latex_label(gate.id()).read(cx).compiled_svg().map_or(0.0, |(_, _, height)| height);
            }
            // Like GPUI's unwrapped text layout, count blank and trailing lines.
            f32::from(line_height) * gate.label.split('\n').count() as f32
        });
        let render_settings = snap_to_device_pixels(render_settings.scaled(zoom), window.scale_factor());
        let connector_font_size = px(layout::CONNECTOR_LABEL_FONT_SIZE * zoom);
        let connector_height = crate::components::label_line_height(&self.label_style, connector_font_size, window);
        let connector_labels: HashMap<_, _> = document.gates()
            .filter(|gate| !gate.connector_label().is_empty())
            .filter_map(|gate| {
                let label = gate.connector_label();
                let shaped = window.text_system().shape_text(
                    label.to_string().into(), connector_font_size, &[self.label_style.to_run(label.len())], None, None,
                ).ok()?;
                let width = shaped.iter().map(|line| f32::from(line.unwrapped_layout.width)).fold(0.0, f32::max);
                Some((gate.id(), layout::LabelSize { width: width.ceil(), height: connector_height.into() }))
            })
            .collect();
        let num_rows = document.rows();
        let num_cols = document.columns();
        let initial_states: Vec<crate::utils::WireState> = (0..num_rows).map(|row| document.initial_wire_state(row)).collect();
        // Per wire: where a meter or Reset changes its state, measured from the laid-out elements.
        let wire_end_ticks = Rc::new(RefCell::new(Vec::<(usize, f32)>::new()));
        let wire_transitions = Rc::new(RefCell::new(vec![Vec::<(f32, crate::utils::WireState)>::new(); num_rows]));
        // Per destination wire: x extents where the rail nearest a routed meter is opened (upper rail?).
        let rail_cuts = Rc::new(RefCell::new(vec![Vec::<(f32, f32, bool)>::new(); num_rows]));
        let pending = circuit.pending_cell();
        let mut gap_rows = vec![false; num_rows];
        for gate in document.gates() {
            if gate.operation().has_connection_style() && gate.connection_style() == crate::utils::ConnectionStyle::WireBreaks {
                for row in gate.body_span() {
                    if !gate.operands().contains(&row) { gap_rows[row] = true; }
                }
            }
        }
        let gap_rows = Rc::new(gap_rows);
        let wire_gaps = Rc::new(RefCell::new(vec![Vec::<(f32, f32)>::new(); num_rows]));
        let occupied = Rc::new(RefCell::new(vec![Vec::<(f32, f32)>::new(); num_rows]));
        // Per wire: the centre x and outer radius of each open control or condition on it.
        let rings = Rc::new(RefCell::new(vec![Vec::<(f32, f32)>::new(); num_rows]));
        let cells = document.cell_map();
        // Barriers and slices lie in the gaps between columns, which widen for them.
        let line_extras = boundary_extra(document, &render_settings);
        let titles = self.slice_titles(circuit, &connector_labels, render_settings, window, cx);
        let mut col_divs: Vec<AnyElement> = Vec::new();
        let mut top_inset = 0.0_f32;
        // Each column reports where it was drawn, so a marquee can be mapped back to cells.
        let grid_geometry = self.grid_geometry.clone();
        *grid_geometry.borrow_mut() = GridGeometry {
            columns: vec![(0.0, 0.0); num_cols],
            top: 0.0,
            pitch: layout::row_pitch(&render_settings),
            cell: render_settings.gate_size,
        };
        for col in 0..num_cols {
            let mut col_elems: Vec<AnyElement> = Vec::new();
            for row in 0..num_rows {

                let coord = Coordinate {row: row, column: col};

                match cells.get(&(row, col)).copied() {
                    // A multi-row gate is one element at the top row of its
                    // span; the rows it covers get no element of their own.
                    Some(gate) if *document.gate_span(gate).start() != row => {}
                    Some(gate) => {
                        let gate_id = gate.id();
                        let on_click = cx.listener(move |this: &mut CircuitView, event: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if this.take_click_suppression() {
                                return;
                            }
                            // Shift-click adds the gate to the selection or removes it.
                            let toggle = event.modifiers().shift;
                            this.circuit.update(cx, move |circ, cx: &mut Context<Circuit>| {
                                if toggle { circ.toggle_gate(gate_id) } else { circ.select_gate(gate_id) }
                                cx.notify();
                            });
                            // Stopping propagation (above) keeps this from bubbling up to
                            // RootView's click-away handler, which would immediately
                            // deselect the gate we just selected.
                        });
                        let is_selected = circuit.is_selected(gate_id);
                        let connected = gate.operation().has_connection_style();
                        let operands = gate.operands().to_vec();
                        let span = document.gate_span(gate);
                        let style = gate.connection_style();
                        let is_measurement = *gate.operation() == GateType::Measurement;
                        let meter_output = if is_measurement { gate.meter_output() } else { crate::utils::MeterOutput::Quantum };
                        let is_reset = *gate.operation() == GateType::Reset;
                        let measurement_row = gate.operands()[0];
                        let result_wire = if is_measurement { gate.result_wire() } else { None };
                        let result_style = gate.result_style();
                        let condition_wire = document.condition_wire(gate);
                        let condition_open = gate.condition_open();
                        let hidden = layout::line_cuts(&render_settings, gate, condition_wire);
                        let gate_span = gate.body_span();
                        let mut open_rings: Vec<(usize, f32)> = gate.open_controls().iter()
                            .map(|&wire| (wire, layout::CNOT_CONTROL_RADIUS_FRAC * render_settings.gate_size))
                            .collect();
                        if let Some(wire) = condition_wire.filter(|_| condition_open) {
                            open_rings.push((wire, layout::condition_radius(&render_settings)));
                        }
                        let attached = !gate.added_controls().is_empty();
                        let on_connector_click = (result_wire.or(condition_wire).is_some() || attached).then(|| cx.listener(move |this: &mut CircuitView, event: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if this.take_click_suppression() {
                                return;
                            }
                            let toggle = event.modifiers().shift;
                            this.circuit.update(cx, move |circ, cx: &mut Context<Circuit>| {
                                if toggle { circ.toggle_gate(gate_id) } else { circ.select_gate(gate_id) }
                                cx.notify();
                            });
                        }));
                        let element = match gate.operation() {
                            GateType::CNOT => cnot_button(render_settings, gate, hidden, is_selected, on_click),
                            GateType::Swap => swap_button(render_settings, gate, hidden, is_selected, on_click),
                            GateType::CZ => cz_button(render_settings, gate, hidden, is_selected, on_click),
                            GateType::ControlledPhase => controlled_phase_button(
                                render_settings,
                                gate,
                                circuit.latex_label(gate_id),
                                hidden,
                                is_selected,
                                figure_family.clone(),
                                on_click,
                            ),
                            operation if operation.has_connection_style() => box_connection_button(
                                render_settings,
                                gate,
                                circuit.latex_label(gate_id),
                                is_selected,
                                figure_family.clone(),
                                on_click,
                            ),
                            _ => gate_button(
                                render_settings,
                                gate,
                                circuit.latex_label(gate_id),
                                is_selected,
                                figure_family.clone(),
                                on_click,
                            ),
                        };
                        let element = match (result_wire, condition_wire, on_connector_click) {
                            (Some(dest), _, Some(on_connector_click)) => {
                                result_connector_element(&render_settings, element, row * num_cols + col, measurement_row, dest, *span.start(), span.clone().count(), result_style, on_connector_click)
                            }
                            (None, condition, Some(on_connector_click)) => {
                                attachment_element(&render_settings, element, row * num_cols + col, gate, condition, span.clone(), Rc::new(on_connector_click))
                            }
                            _ => element,
                        };
                        let element = if let Some((endpoint, size)) = result_wire.or(condition_wire)
                            .zip(connector_labels.get(&gate_id).copied())
                        {
                            let endpoint = layout::Point {
                                x: 0.0,
                                y: (endpoint - span.start()) as f32 * layout::row_pitch(&render_settings) + render_settings.gate_size / 2.0,
                            };
                            let bounds = layout::connector_label_bounds(&render_settings, endpoint, size);
                            let grid_y = *span.start() as f32 * layout::row_pitch(&render_settings) + bounds.y;
                            top_inset = top_inset.max(-grid_y);
                            let width = layout::connector_label_column_width(&render_settings, size);
                            div().relative().min_w(px(width)).flex().justify_center()
                                .child(element)
                                .child(div().absolute().top(px(bounds.y)).left(px(0.0)).w_full().flex().justify_center()
                                    .child(div().relative().w(px(width)).h(px(bounds.height))
                                        .child(div().absolute().left(px(width / 2.0 + bounds.x)).top(px(0.0))
                                            .font_family(figure_family.clone()).text_size(connector_font_size)
                                            .line_height(px(bounds.height)).text_color(BUTTON_FG).whitespace_nowrap()
                                            .child(gate.connector_label().to_string()))))
                                .into_any_element()
                        } else {
                            element
                        };
                        if !is_measurement && !is_reset && open_rings.is_empty() && !span.clone().any(|row| gap_rows[row]) {
                            col_elems.push(element);
                            continue;
                        }
                        let gaps = wire_gaps.clone();
                        let occupied = occupied.clone();
                        let gap_rows = gap_rows.clone();
                        let wire_transitions = wire_transitions.clone();
                        let wire_end_ticks = wire_end_ticks.clone();
                        let ends_live_wire = layout::reset_ends_live_wire(document, gate_id);
                        let rail_cuts = rail_cuts.clone();
                        let rings = rings.clone();
                        col_elems.push(MeasuredElement::new(element).on_bounds(move |bounds| {
                            let x = f32::from(bounds.origin.x);
                            let right = x + f32::from(bounds.size.width);
                            let mut transitions = wire_transitions.borrow_mut();
                            if is_measurement && meter_output != crate::utils::MeterOutput::Quantum {
                                let meter_right = (x + right + layout::measurement_box_width(&render_settings)) / 2.0;
                                let state = if meter_output == crate::utils::MeterOutput::End { crate::utils::WireState::Inactive } else { crate::utils::WireState::Classical };
                                transitions[measurement_row].push((meter_right, state));
                            }
                            if is_reset {
                                // No wire runs through the cell; the quantum wire restarts at its right edge.
                                transitions[measurement_row].push((x, crate::utils::WireState::Inactive));
                                if ends_live_wire { wire_end_ticks.borrow_mut().push((measurement_row, x)); }
                                transitions[measurement_row].push((right, crate::utils::WireState::Quantum));
                            }
                            drop(transitions);
                            if let (Some(dest), crate::utils::ResultStyle::Join) = (result_wire, result_style) {
                                // Open the destination rail nearest the meter between the connector rails.
                                let (offset, stroke) = layout::classical_rail_geometry(&render_settings);
                                let centre = (x + right) / 2.0;
                                rail_cuts.borrow_mut()[dest].push((centre - offset - stroke / 2.0, centre + offset + stroke / 2.0, dest > measurement_row));
                            }
                            for &(wire, radius) in &open_rings {
                                rings.borrow_mut()[wire].push(((x + right) / 2.0, radius));
                            }
                            for row in span.clone() {
                                if gap_rows[row] { occupied.borrow_mut()[row].push((x, right)); }
                            }
                            if connected {
                                // Only the box's own wires: a condition's wire is not broken.
                                let geometry = layout::box_connection_geometry_of_width(&render_settings, &operands, gate_span.clone(), style, f32::from(bounds.size.width));
                                for pair in geometry.wire_breaks.chunks_exact(2) {
                                    let row = *gate_span.start() + ((pair[0].y + pair[0].height / 2.0 - render_settings.gate_size / 2.0) / layout::row_pitch(&render_settings)).round() as usize;
                                    gaps.borrow_mut()[row].push((x, right));
                                }
                            }
                        }).into_any_element());
                    }
                    None => {
                        col_elems.push(add_gate_button(
                            ("empty-cell", row * num_cols + col),
                            render_settings,
                            pending == Some(coord),
                            cx.listener(move |this: &mut CircuitView, _, _, cx| {
                                // See note above: keep this click from
                                // bubbling up to the click-away deselect
                                // handler.
                                cx.stop_propagation();
                                if this.take_click_suppression() {
                                    return;
                                }
                                this.circuit.update(cx, move |circ, cx: &mut Context<Circuit>| {
                                    circ.click_empty_cell(coord);
                                    cx.notify();
                                });
                            }),
                        ));
                    }
                }
            }
        
            // Each line hangs from the column after it; the last one's from the column before.
            for line in document.lines() {
                let after_last = col + 1 == num_cols && line.boundary() == num_cols;
                if line.boundary() != col && !after_last { continue; }
                let gap = render_settings.column_gap + line_extras[line.boundary()];
                let (y_start, y_end) = line_y_range(&render_settings, &line.wires(num_rows));
                let title = titles.by_line.get(&line.id());
                top_inset = top_inset.max(-y_start).max(title.map_or(0.0, |title| -(y_start + title.top * zoom)));
                let id = line.id();
                let selected = circuit.is_selected(id);
                // `cx` is borrowed by `circuit` here, so these reach the view weakly.
                let view = cx.weak_entity();
                let click = move || {
                    let view = view.clone();
                    move |event: &ClickEvent, _: &mut Window, cx: &mut App| {
                        cx.stop_propagation();
                        let toggle = event.modifiers().shift;
                        view.update(cx, |this: &mut CircuitView, cx| {
                            if this.take_click_suppression() {
                                return;
                            }
                            this.circuit.update(cx, |circ, cx: &mut Context<Circuit>| {
                                circ.click_line(id, toggle);
                                cx.notify();
                            });
                        }).ok();
                    }
                };
                let color = if selected { rgb(0x3b82f6) } else { rgb(0x000000) };
                let thickness = render_settings.line_thickness;
                let dashes = dashes(line.is_barrier(), 0.0, y_end - y_start, zoom).into_iter().map(move |(from, to)| {
                    div().absolute().left(px((gap - thickness) / 2.0)).top(px(from)).w(px(thickness)).h(px(to - from)).bg(color)
                });
                let title = title.map(|&lines::SliceTitle { top, size, error }| {
                    let (width, height) = (size.width * zoom, size.height * zoom);
                    // An error starts at its line, so its first words stay in view.
                    let left = if error { 0.0 } else { (gap - width) / 2.0 };
                    let content = if error {
                        div().w_full().font_family(figure_family.clone()).text_size(px(render_settings.gate_label_font_size()))
                            .child(circuit.latex_label(id).clone().into_any_element())
                    } else if line.latex() {
                        div().child(circuit.latex_label(id).clone().into_any_element())
                    } else {
                        div().font_family(figure_family.clone()).text_size(px(render_settings.gate_label_font_size()))
                            .line_height(px(height)).whitespace_nowrap().child(line.title().to_string())
                    };
                    div().id(id.element_id("slice-title")).absolute().left(px(left)).top(px(top * zoom))
                        .w(px(width)).h(px(height)).flex().items_center().justify_center()
                        .text_color(color).cursor_pointer().on_click(click()).child(content)
                });
                let strip = div().id(id.element_id("line")).absolute().top(px(y_start)).w(px(gap)).h(px(y_end - y_start))
                    .cursor_pointer().on_click(click())
                    .when(selected, |strip| strip.bg(rgba(0x3b82f633)))
                    .children(dashes)
                    .children(title);
                let strip = if after_last { strip.right(px(-gap)) } else { strip.left(px(-gap)) };
                col_elems.push(strip.into_any_element());
            }

            let geometry = grid_geometry.clone();
            col_divs.push(
                MeasuredElement::new(
                    div()
                        .relative()
                        .ml(px(line_extras[col]))
                        .when(col + 1 == num_cols, |column| column.mr(px(line_extras[num_cols])))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(render_settings.row_gap))
                        .children(col_elems),
                ).on_bounds(move |bounds| {
                    let mut geometry = geometry.borrow_mut();
                    if let Some(slot) = geometry.columns.get_mut(col) {
                        *slot = (f32::from(bounds.origin.x), f32::from(bounds.origin.x + bounds.size.width));
                        geometry.top = f32::from(bounds.origin.y);
                    }
                }).into_any_element(),
            );
        }


        // --- Background wire canvas ---
        let wire_canvas = canvas(
            |_bounds, _window, _cx| {},
            move |bounds, _state, window, _cx| {
                // Snapped with the same rule as the CNOT symbol, so CNOTs sit
                // exactly on their wires.
                let scale = window.scale_factor();
                for row in 0..num_rows {
                    let center = f32::from(bounds.origin.y)
                        + row as f32 * layout::row_pitch(&render_settings) + render_settings.gate_size / 2.0;
                    let (top, bottom) = pixel_snap::line_span(center, render_settings.line_thickness, scale);
                    let left = f32::from(bounds.origin.x);
                    let right = left + f32::from(bounds.size.width);
                    let gaps = wire_gaps.borrow();
                    let obstacles = occupied.borrow();
                    let mut transitions = wire_transitions.borrow()[row].clone();
                    transitions.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let runs = layout::wire_runs(left, right, initial_states[row], &transitions);
                    // Device-pixel x spans an open ring hides from a line `offset` from the wire.
                    let rings = rings.borrow();
                    let ring_cuts = |offset: f32, width: f32| -> Vec<(f32, f32)> {
                        rings[row].iter().map(|&(x, radius)| {
                            let (from, to) = pixel_snap::line_span(x, render_settings.line_thickness, scale);
                            let reach = layout::ring_reach(radius, render_settings.line_thickness, offset, width);
                            ring_cut((from + to) / (2.0 * scale), reach, scale)
                        }).collect()
                    };
                    for segment in layout::wire_segments(left, right, layout::box_connection_padding(&render_settings), &gaps[row], &obstacles[row]) {
                        for run in layout::clip_runs(segment, &runs) {
                            let (start, end) = (run.start, run.end);
                            match run.state {
                                // An ended wire is not drawn.
                                crate::utils::WireState::Inactive => {}
                                crate::utils::WireState::Quantum => {
                                    let cuts = ring_cuts(0.0, render_settings.line_thickness);
                                    let span = (pixel_snap::edge(start, scale), pixel_snap::edge(end, scale));
                                    for (from, to) in layout::subtract_ranges(span.0, span.1, &cuts) {
                                        window.paint_quad(fill(Bounds { origin: point(px(from / scale), px(top / scale)), size: size(px((to - from) / scale), px((bottom - top) / scale)) }, black()));
                                    }
                                }
                                crate::utils::WireState::Classical => {
                                    let (offset, rail_stroke) = layout::classical_rail_geometry(&render_settings);
                                    for (is_upper, rail_y) in [(true, center - offset), (false, center + offset)] {
                                        let (rail_top, rail_bottom) = pixel_snap::line_span(rail_y, rail_stroke, scale);
                                        // The rail nearest a routed meter is opened between the connector rails.
                                        let cuts: Vec<(f32, f32)> = rail_cuts.borrow()[row].iter().filter(|cut| cut.2 == is_upper).map(|cut| (cut.0, cut.1)).collect();
                                        for (a, b) in layout::subtract_ranges(start, end, &cuts) {
                                            let span = (pixel_snap::edge(a, scale), pixel_snap::edge(b, scale));
                                            for (from, to) in layout::subtract_ranges(span.0, span.1, &ring_cuts(rail_y - center, rail_stroke)) {
                                                window.paint_quad(fill(Bounds { origin: point(px(from / scale), px(rail_top / scale)), size: size(px((to - from) / scale), px((rail_bottom - rail_top) / scale)) }, black()));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // A small bar ends each live quantum wire that runs into a Reset.
                for &(row, cell_left) in wire_end_ticks.borrow().iter() {
                    let center = f32::from(bounds.origin.y) + row as f32 * layout::row_pitch(&render_settings) + render_settings.gate_size / 2.0;
                    let tick = layout::wire_end_tick(&render_settings, cell_left, center);
                    let x0 = pixel_snap::edge(tick.x, scale) / scale;
                    let x1 = pixel_snap::edge(tick.x + tick.width, scale) / scale;
                    let (top, bottom) = pixel_snap::line_span(center, tick.height, scale);
                    window.paint_quad(fill(Bounds { origin: point(px(x0), px(top / scale)), size: size(px((x1 - x0).max(0.0)), px((bottom - top) / scale)) }, black()));
                }
            },
        )
        .absolute().top(px(0.0)).bottom(px(0.0)).left(px(0.0)).right(px(0.0));
        

        let wire_label_font_size = WIRE_LABEL_FONT_SIZE * zoom;
        let wire_labels = document.wire_labels();
        let mut label_width: f32 = 0.0;
        for (wire, label) in wire_labels.iter().enumerate().filter(|(_, label)| !label.text.is_empty()) {
            let width = if label.render_latex {
                self.wire_math_labels.get(&LabelKey::Wire(wire)).and_then(|(_, _, entity)| entity.read(cx).compiled_svg().ok()).map(|(_, width, _)| width * zoom)
            } else {
                let shaped = window.text_system().shape_text(label.text.clone().into(), px(wire_label_font_size), &[self.label_style.to_run(label.text.len())], None, None).ok();
                shaped.and_then(|lines| lines.iter().map(|line| f32::from(line.unwrapped_layout.width)).reduce(f32::max))
            }.unwrap_or(0.0);
            label_width = label_width.max(width);
        }
        // Right-hand labels and braces, with the measured width of each label.
        let span_widths: Vec<(&crate::models::SpanLabel, f32)> = document.span_labels().iter().enumerate().map(|(index, label)| {
            let width = if label.render_latex {
                self.wire_math_labels.get(&LabelKey::Span(index)).and_then(|(_, _, entity)| entity.read(cx).compiled_svg().ok()).map(|(_, width, _)| width * zoom)
            } else {
                let shaped = window.text_system().shape_text(label.text.clone().into(), px(wire_label_font_size), &[self.label_style.to_run(label.text.len())], None, None).ok();
                shaped.and_then(|lines| lines.iter().map(|line| f32::from(line.unwrapped_layout.width)).reduce(f32::max))
            }.unwrap_or(0.0).ceil();
            (label, width)
        }).collect();
        // The room a side's braces and labels take beyond the wires.
        let span_room = |side: LabelSide| span_widths.iter().filter(|(label, _)| label.side == side).map(|(label, width)| {
            width + if label.is_braced() { end_labels::brace_label_offset(&render_settings) } else { end_labels::LABEL_GAP * zoom }
        }).reduce(f32::max);
        let left_room = span_room(LabelSide::Left);
        let right_room = span_room(LabelSide::Right);
        let gutter_gap = if label_width > 0.0 || left_room.is_some() { 8.0 * zoom } else { 0.0 };
        let gutter_content_width = label_width.max(18.0 * zoom).max(left_room.map_or(0.0, |room| room - gutter_gap));
        let gutter_width = gutter_content_width + gutter_gap;
        let span_elements = |side: LabelSide, gutter_width: f32, cx: &Context<Self>| -> Vec<AnyElement> {
            span_widths.iter().enumerate().filter(|(_, (label, _))| label.side == side).map(|(index, &(label, width))| {
                let pitch = layout::row_pitch(&render_settings);
                let first_y = label.first as f32 * pitch + render_settings.gate_size / 2.0;
                let last_y = label.last as f32 * pitch + render_settings.gate_size / 2.0;
                // The wires' ends are at the gutter's near edge; on the right the
                // end toggles stand between them and the gutter.
                let wire_x = match side { LabelSide::Left => gutter_width, LabelSide::Right => 0.0 };
                let brace = label.is_braced().then(|| end_labels::brace(&render_settings, side, wire_x, first_y, last_y));
                let offset = if brace.is_some() { end_labels::brace_label_offset(&render_settings) } else { end_labels::LABEL_GAP * zoom };
                let centre = (first_y + last_y) / 2.0;
                let (mut top, mut bottom) = (first_y - render_settings.gate_size / 2.0, last_y + render_settings.gate_size / 2.0);
                if let Some(brace) = &brace {
                    top = top.min(brace.bounds.y);
                    bottom = bottom.max(brace.bounds.y + brace.bounds.height);
                }
                let left = match side { LabelSide::Left => wire_x - offset - width, LabelSide::Right => wire_x };
                let hit_width = width + offset;
                // Centred on the range; a plain label's row and a brace are both
                // symmetric about it.
                let text = if label.render_latex {
                    self.wire_math_labels.get(&LabelKey::Span(index)).map(|(_, _, math)| math.clone().into_any_element())
                } else {
                    Some(div().whitespace_nowrap().text_size(px(wire_label_font_size)).font_family(figure_family.clone())
                        .child(label.text.clone()).into_any_element())
                };
                let text_left = match side { LabelSide::Left => 0.0, LabelSide::Right => offset };
                let text_box = div().absolute().left(px(text_left)).top(px(centre - top - render_settings.gate_size / 2.0))
                    .w(px(width)).h(px(render_settings.gate_size)).flex().items_center()
                    .map(|text_box| match side { LabelSide::Left => text_box.justify_end(), LabelSide::Right => text_box.justify_start() })
                    .children(text);
                let stroke = render_settings.line_thickness;
                let brace = brace.map(|brace| {
                    canvas(|_, _, _| {}, move |bounds, _, window, _| {
                        let at = |p: layout::Point| point(bounds.origin.x + px(p.x - left), bounds.origin.y + px(p.y - top));
                        let mut path = PathBuilder::stroke(px(stroke));
                        path.move_to(at(brace.start));
                        for segment in brace.segments {
                            match segment {
                                end_labels::BraceSegment::Line(to) => path.line_to(at(to)),
                                end_labels::BraceSegment::Curve { control, to } => path.curve_to(at(to), at(control)),
                            }
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, black());
                        }
                    }).absolute().left(px(0.0)).top(px(0.0)).w(px(hit_width)).h(px(bottom - top))
                });
                let wire = label.first;
                let on_edit = cx.listener(move |this: &mut CircuitView, _, _, cx| {
                    cx.stop_propagation();
                    if this.take_click_suppression() {
                        return;
                    }
                    this.wire_edit_request = Some((side, wire));
                    cx.notify();
                });
                div().id(("span-label", index)).absolute().left(px(left)).top(px(top))
                    .w(px(hit_width)).h(px(bottom - top)).cursor_pointer().on_click(on_edit)
                    .children(brace).child(text_box).into_any_element()
            }).collect()
        };
        let left_spans = span_elements(LabelSide::Left, gutter_width, cx);
        // Only when there is something to show: past the end toggles.
        let right_gutter = right_room.map(|room| {
            div().relative().flex_none().w(px(room))
                .h(px(layout::span_height(&render_settings, num_rows)))
                .children(span_elements(LabelSide::Right, room, cx))
        });
        let wire_label_rows = wire_labels.iter().enumerate().map(|(wire, label)| {
            let on_edit = cx.listener(move |this, _, _, cx| {
                if this.take_click_suppression() {
                    cx.stop_propagation();
                    return;
                }
                this.wire_edit_request = Some((LabelSide::Left, wire));
                cx.notify();
                cx.stop_propagation();
            });
            let label_content = if label.text.is_empty() {
                div().w_full().h(px(render_settings.gate_size))
            } else if label.render_latex {
                if let Some((_, _, math)) = self.wire_math_labels.get(&LabelKey::Wire(wire)) {
                    div().w_full().h(px(render_settings.gate_size)).flex().items_center().justify_end().child(math.clone().into_any_element())
                } else {
                    div().w_full().h(px(render_settings.gate_size))
                }
            } else {
                div().w_full().h(px(render_settings.gate_size)).flex().items_center().justify_end()
                    .text_size(px(wire_label_font_size)).font_family(figure_family.clone()).text_right().child(label.text.clone())
            };
            // A plain div: no button background or border, so nothing is drawn
            // over the wires. Its click stops propagation so the background
            // deselect handler does not also fire.
            let empty = label.text.trim().is_empty() && document.span_label_at(LabelSide::Left, wire).is_none();
            let mut row = div().id(("wire-label-row", wire)).group("wire-label-row").relative()
                .w(px(gutter_content_width)).h(px(render_settings.gate_size)).flex().items_center().justify_end()
                .cursor_pointer().on_click(on_edit).child(label_content);
            if empty {
                row = row.child(div().absolute().top(px(0.0)).bottom(px(0.0)).left(px(0.0)).right(px(0.0))
                    .flex().items_center().justify_center().text_size(px(12.0 * zoom)).text_color(rgb(0x777777)).opacity(0.0)
                    .group_hover("wire-label-row", |style| style.opacity(0.65)).child("+"));
            }
            row
        });
        let wire_label_gutter = div().relative().flex().flex_col().gap(px(render_settings.row_gap))
            .w(px(gutter_width)).pr(px(gutter_gap)).children(wire_label_rows).children(left_spans);
        // One toggle just past the right end of each wire. It is a sibling of the grid, not a
        // grid column, so the wires still end where they did and the exports are unaffected.
        let end_toggles = (0..num_rows).map(|wire| {
            let end_state = circuit.wire_end_state(wire);
            let label_classical = document.is_classical_wire(wire);
            let reason = circuit.wire_end_disabled_reason(wire);
            let text = match end_state {
                crate::utils::WireState::Classical => "C",
                crate::utils::WireState::Quantum => "Q",
                crate::utils::WireState::Inactive => "End",
            };
            let tooltip: SharedString = reason.clone().unwrap_or_else(|| if label_classical { "Switch to quantum".into() } else { "Switch to classical".into() });
            let on_toggle = cx.listener(move |this: &mut CircuitView, _, _, cx| {
                if this.take_click_suppression() {
                    cx.stop_propagation();
                    return;
                }
                this.circuit.update(cx, move |circ, cx: &mut Context<Circuit>| {
                    circ.set_wire_classical(wire, !label_classical);
                    cx.notify();
                });
                cx.stop_propagation();
            });
            // A full-row hover zone at the wire end. The small chip inside stays transparent
            // until the zone is hovered, like the plus that reveals a wire label's edit area.
            // A plain div rather than a Button: the canvas is white in both modes, and a themed
            // Button's colours and padding hid the letter here.
            let disabled = reason.is_some();
            let chip_colour = if disabled { rgb(0xaaaaaa) } else { rgb(0x555555) };
            let chip = div().id(("wire-end-toggle", wire))
                .w(px(WIRE_END_CHIP_SIZE.max(18.0) * zoom)).h(px(WIRE_END_CHIP_SIZE * zoom))
                .flex().items_center().justify_center()
                .rounded(px(3.0 * zoom)).border(px(zoom)).border_color(chip_colour)
                .text_size(px(WIRE_END_CHIP_TEXT_SIZE * zoom)).text_color(chip_colour)
                .line_height(px((WIRE_END_CHIP_SIZE - 2.0) * zoom)).whitespace_nowrap()
                .child(text)
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                .when(!disabled, |chip| chip.cursor_pointer()
                    .hover(|style| style.bg(rgb(0xeeeeee)))
                    .on_click(on_toggle));
            div().id(("wire-end-zone", wire)).group("wire-end-zone").relative()
                .w(px(render_settings.gate_size)).h(px(render_settings.gate_size))
                .child(div().absolute().top(px(0.0)).bottom(px(0.0)).left(px(0.0)).right(px(0.0))
                    .flex().items_center().justify_center()
                    .opacity(0.0)
                    .group_hover("wire-end-zone", |style| style.opacity(0.8))
                    .child(chip))
                .into_any_element()
        }).collect::<Vec<_>>();
        let end_toggle_column = div().flex_none().flex().flex_col().items_center().gap(px(render_settings.row_gap)).children(end_toggles);
        let circuit_grid = div().relative().flex().flex_row().items_start().px(px(render_settings.column_gap)).gap(px(render_settings.column_gap)).child(wire_canvas).children(col_divs);
        // Reserve scrollable space above the whole diagram for labels over the first wire.
        // The wire gutter and grid must move together.
        // Slice titles may also reach past the gutter, or the wire-end toggles and labels. A
        // side gets room only for what reaches further than it already does.
        let side_inset = |reach: f32, taken: f32| if reach > taken { (reach - taken).ceil() + 1.0 } else { 0.0 };
        let left_inset = side_inset(titles.reach.0, gutter_width);
        let right_inset = side_inset(titles.reach.1, render_settings.gate_size + right_room.unwrap_or(0.0));
        let content = div()
            .pt(px(top_inset.ceil()))
            .pl(px(left_inset))
            .pr(px(right_inset))
            .flex()
            .flex_row()
            .items_start()
            .text_color(BUTTON_FG)
            .child(wire_label_gutter)
            .child(circuit_grid)
            .child(end_toggle_column)
            .children(right_gutter);
    
        #[cfg(test)]
        let content = {
            let log = self.content_bounds_log.clone();
            MeasuredElement::new(content).on_bounds(move |bounds| log.borrow_mut().push(bounds))
        };
    
        // --- Root element ---
        let weak = cx.weak_entity();
        let line_height = window.line_height();
        let scroll_zoom = move |event: &ScrollEvent, _window: &mut Window, cx: &mut App| -> bool {
            // Platform modifier + scroll zooms about the pointer; plain scroll pans as before.
            if !(event.modifiers.secondary(cx) || event.modifiers.control) { return false; }
            let delta = f32::from(event.delta.pixel_delta(line_height).y);
            let position = event.position;
            weak.update(cx, |this: &mut CircuitView, cx| {
                this.set_zoom(this.zoom * (1.0 + delta * 0.005).clamp(0.5, 2.0), Some(position), cx);
            }).ok();
            true
        };
        let panning = self.pan.is_some();
        let can_pan = self.panning_enabled();
        // The marquee's rectangle in canvas coordinates, once the drag is under way.
        let marquee_rect = self.marquee.as_ref().filter(|marquee| marquee.started).map(|marquee| {
            let origin = self.scroll_handle.bounds().origin;
            let (a, b) = (marquee.start - origin, marquee.current - origin);
            let (left, top) = (f32::from(a.x.min(b.x)), f32::from(a.y.min(b.y)));
            (left, top, f32::from((a.x - b.x).abs()), f32::from((a.y - b.y).abs()))
        });
        // While panning is on (hand tool or Space), a transparent layer over the canvas
        // blocks hover and clicks on the cells beneath, so only dragging does anything.
        // It still passes scroll events through and carries the pan's move and release.
        let pan_layer = div().id("pan-layer").absolute().top_0().left_0().size_full()
            .block_mouse_except_scroll()
            .when(panning, |layer| layer.cursor_grabbing())
            .when(!panning, |layer| layer.cursor_grab())
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| this.pan_move(event, window, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_pan(cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|this, _, _, cx| this.end_pan(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_pan(cx)))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(|this, _, _, cx| this.end_pan(cx)));

        let padding = Self::padding(self.zoom);
        let canvas = div().id("circuit-canvas").flex_1().min_h(px(0.0)).relative().flex().flex_col()
            .bg(BUTTON_BG)
            .when(panning, |canvas| canvas.cursor_grabbing())
            .when(!panning && can_pan, |canvas| canvas.cursor_grab())
            // Left-drag with the hand tool or Space, and any middle-drag, pans. Captured so
            // the gates underneath never see the press.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.suppress_click = false;
                let pans = event.button == MouseButton::Middle || (event.button == MouseButton::Left && this.panning_enabled());
                if pans {
                    this.marquee = None;
                    this.pan = Some(PanDrag { mouse_start: event.position, offset_start: this.scroll_handle.offset() });
                    cx.notify();
                    cx.stop_propagation();
                } else if event.button == MouseButton::Left {
                    // A press that then drags becomes a marquee; the press itself still
                    // reaches whatever is underneath, so plain clicks are unchanged.
                    this.marquee = Some(MarqueeDrag {
                        start: event.position,
                        current: event.position,
                        started: false,
                        additive: event.modifiers.shift,
                    });
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.pan_move(event, window, cx);
                this.marquee_move(event, cx);
            }))
            // Captured, so the marquee's selection and click suppression are in place
            // before any click handler runs on the same release.
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, cx| {
                if event.button == MouseButton::Left && !this.finish_marquee(cx) {
                    this.marquee = None;
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_pan(cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|this, _, _, cx| this.end_pan(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.end_pan(cx);
                this.finish_marquee(cx);
            }))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(|this, _, _, cx| this.end_pan(cx)))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                this.set_zoom(this.zoom * (1.0 + event.delta).clamp(0.5, 2.0), Some(event.position), cx);
            }))
            // Clicking anywhere in the circuit view that isn't already
            // handled (gate cells call cx.stop_propagation() on their own
            // click handlers above) deselects the current gate.
            .on_click(cx.listener(|this, _, _, cx| {
                if this.take_click_suppression() {
                    return;
                }
                this.deselect(cx);
            }))
            .child(
                ScrollCenter::new(self.scroll_handle.clone(), content)
                    .padding_xy(padding.width, padding.height)
                    .report_layout(self.centre_layout.clone())
                    .on_scroll_hook(scroll_zoom),
            )
            .when(can_pan, |canvas| canvas.child(pan_layer))
            .children(marquee_rect.map(|(left, top, width, height)| {
                // Not interactive, so presses and drags pass through to the canvas.
                div().absolute().left(px(left)).top(px(top)).w(px(width)).h(px(height))
                    .border_1().border_color(rgb(0x3b82f6)).bg(rgba(0x3b82f633))
            }));

        #[cfg(test)]
        let canvas = {
            let bounds = self.canvas_bounds.clone();
            MeasuredElement::new(canvas).on_bounds(move |measured| bounds.set(Some(measured)))
        };

        div().id("circuit-view").flex_1().min_w(px(0.0)).min_h(px(0.0)).flex().flex_col()
            .child(canvas)
    }
}


type ClickHandler = dyn Fn(&ClickEvent, &mut Window, &mut App);

/// A gate with what reaches beyond its own shape: added controls and the
/// classical condition. Keep the gate in flow so its label determines the
/// column width.
fn attachment_element(
    settings: &crate::models::RenderSettings,
    gate: AnyElement,
    id: usize,
    gate_model: &crate::models::Gate,
    condition_wire: Option<usize>,
    span: std::ops::RangeInclusive<usize>,
    on_click: Rc<ClickHandler>,
) -> AnyElement {
    let pitch = layout::row_pitch(settings);
    let size = settings.gate_size;
    let gate_top = (gate_model.body_span().start() - span.start()) as f32 * pitch;
    let condition = condition_wire.map(|wire| {
        let connector = layout::condition_connector(settings, gate_model, size / 2.0, *span.start(), wire);
        let hit = connector.hit_bounds;
        let rail = |rail: layout::Rect| div().absolute()
            .left(px(rail.x - hit.x)).top(px(rail.y - hit.y))
            .w(px(rail.width)).h(px(rail.height)).bg(BUTTON_FG);
        let on_click = on_click.clone();
        div().absolute().top(px(hit.y)).left(px(0.0)).w_full().flex().justify_center()
            .child(div().id(("measurement-condition", id)).relative()
                .w(px(hit.width)).h(px(hit.height)).cursor_pointer()
                .on_click(move |event, window, cx| on_click(event, window, cx))
                .children(connector.rails.into_iter().flatten().map(rail))
                .child(div().absolute()
                    .left(px(connector.control.x - connector.radius - hit.x))
                    .top(px(connector.control.y - connector.radius - hit.y))
                    .size(px(2.0 * connector.radius)).rounded_full()
                    .map(|dot| match connector.ring {
                        None => dot.bg(BUTTON_FG),
                        // Only a border, so nothing is painted inside the ring.
                        Some(stroke) => dot.border(px(stroke)).border_color(BUTTON_FG),
                    })))
    });
    // Painted like a CNOT's controls, so they snap to the wires in the same way.
    let controls: Vec<AnyElement> = layout::control_geometries(settings, gate_model, size / 2.0, *span.start(), condition_wire)
        .into_iter()
        .enumerate()
        .map(|(part, geometry)| {
            let bounds = geometry.bounds;
            let width = (2.0 * layout::CNOT_CONTROL_RADIUS_FRAC * size).max(settings.line_thickness).max(6.0);
            let on_click = on_click.clone();
            let symbol = canvas(
                |_bounds, _window, _cx| {},
                move |area, _state, window, _cx| {
                    let centre = area.origin.x + area.size.width / 2.0;
                    let origin = point(centre - px(size / 2.0), area.origin.y - px(bounds.y));
                    crate::components::paint_cnot(window, origin, &geometry, BUTTON_FG);
                },
            ).absolute().top_0().left_0().right_0().bottom_0();
            div().absolute().top(px(bounds.y)).left(px(0.0)).w_full().flex().justify_center()
                .child(div().id(("added-control", id * 3 + part)).relative()
                    .w(px(width)).h(px(bounds.height)).cursor_pointer()
                    .on_click(move |event, window, cx| on_click(event, window, cx))
                    .child(symbol))
                .into_any_element()
        })
        .collect();
    // A box covers the end of its control line; a symbol's line is drawn over
    // it, so a crossing SWAP's blanking does not cut it.
    let (under, over) = if gate_model.operation().is_symbol() { (Vec::new(), controls) } else { (controls, Vec::new()) };

    div().relative().flex_none().flex().flex_col()
        .h(px(layout::span_height(settings, span.count())))
        .pt(px(gate_top))
        .children(under)
        .child(gate)
        .children(over)
        .children(condition)
        .into_any_element()
}

/// A routed measurement is one element spanning every row from the measured
/// wire to its result wire: the meter sits on its own row and a double-rail
/// connector runs to the destination wire. Clicking the connector selects the
/// measurement, like the meter.
fn result_connector_element(
    settings: &crate::models::RenderSettings,
    meter: AnyElement,
    id: usize,
    measured_row: usize,
    destination_row: usize,
    top_row: usize,
    rows: usize,
    style: crate::utils::ResultStyle,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let pitch = layout::row_pitch(settings);
    let gate_size = settings.gate_size;
    let width = layout::measurement_box_width(settings);
    let meter_top = (measured_row - top_row) as f32 * pitch;
    let destination_y = (destination_row - top_row) as f32 * pitch + gate_size / 2.0;
    let (rail_offset, rail_stroke) = layout::classical_rail_geometry_for(gate_size, settings.line_thickness);
    // Same geometry as the SVG export: the rails end at the arrowhead's base, or run into the
    // destination and end at the outer edge of its far rail (Join).
    let below = destination_row > measured_row;
    let meter_bottom = meter_top + gate_size;
    let connector = layout::result_connector(
        width / 2.0,
        meter_top,
        meter_bottom,
        meter_top + gate_size / 2.0,
        destination_y,
        gate_size,
        settings.line_thickness,
        style,
    );
    let (y_start, y_end) = if below { (connector.y_start, connector.y_end) } else { (connector.y_end, connector.y_start) };
    let hit_width = (2.0 * rail_offset + rail_stroke).max(6.0)
        .max(connector.arrow.map_or(0.0, |arrow| 2.0 * arrow.half_width));
    let hit_top = y_start.min(destination_y);
    let hit_bottom = y_end.max(destination_y);
    let rail = |x: f32| div().absolute().left(px(x)).top(px(y_start)).w(px(rail_stroke)).h(px(y_end - y_start)).bg(black());
    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(layout::span_height(settings, rows)))
        .child(div().absolute().left(px(0.0)).top(px(meter_top)).child(meter))
        .child(rail(width / 2.0 - rail_offset - rail_stroke / 2.0))
        .child(rail(width / 2.0 + rail_offset - rail_stroke / 2.0))
        .children(connector.arrow.map(|arrow| {
            let (left, top, right, bottom) = (connector.x - arrow.half_width, arrow.tip.y.min(arrow.base_y), connector.x + arrow.half_width, arrow.tip.y.max(arrow.base_y));
            let (tip, base_y) = (arrow.tip, arrow.base_y);
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let origin = bounds.origin;
                    let at = |x: f32, y: f32| point(origin.x + px(x - left), origin.y + px(y - top));
                    let mut path = PathBuilder::fill();
                    path.move_to(at(tip.x - (right - left) / 2.0, base_y));
                    path.line_to(at(tip.x + (right - left) / 2.0, base_y));
                    path.line_to(at(tip.x, tip.y));
                    path.line_to(at(tip.x - (right - left) / 2.0, base_y));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, black());
                    }
                },
            )
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(right - left))
            .h(px(bottom - top))
        }))
        .child(
            div()
                .absolute()
                .left(px((width - hit_width) / 2.0))
                .top(px(hit_top))
                .w(px(hit_width))
                .h(px(hit_bottom - hit_top))
                .id(("result-connector", id))
                .cursor_pointer()
                .on_click(on_click),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{ZOOM_MAX, ZOOM_MIN, zoom_step_in, zoom_step_out};

    #[test]
    fn zoom_steps_walk_the_table_and_stop_at_the_limits() {
        assert_eq!(zoom_step_in(1.0), 1.1);
        assert_eq!(zoom_step_out(1.0), 0.9);
        assert_eq!(zoom_step_in(0.95), 1.0);
        assert_eq!(zoom_step_out(ZOOM_MIN), ZOOM_MIN);
        assert_eq!(zoom_step_in(ZOOM_MAX), ZOOM_MAX);
        let mut zoom = ZOOM_MIN;
        for _ in 0..40 { zoom = zoom_step_in(zoom); }
        assert_eq!(zoom, ZOOM_MAX);
    }

    #[test]
    fn stacked_rows_stay_on_whole_device_pixels_at_fractional_zoom() {
        use crate::layout::row_pitch;
        use crate::models::RenderSettings;
        let base = RenderSettings::default();
        for scale in [1.0_f32, 2.0] {
            for zoom in [0.25_f32, 0.33, 0.67, 1.1, 1.75] {
                let settings = super::snap_to_device_pixels(base.scaled(zoom), scale);
                let device = |value: f32| value * scale;
                for value in [settings.gate_size, settings.row_gap, settings.column_gap, row_pitch(&settings)] {
                    assert!((device(value) - device(value).round()).abs() < 1e-3, "{zoom} {scale} {value}");
                }
                // Row 40's offset is exactly 40 pitches, as the wires are placed.
                let drift = device(40.0 * row_pitch(&settings)) - device(40.0 * row_pitch(&settings)).round();
                assert!(drift.abs() < 1e-2, "{zoom} {scale}");
                // Snapping moves a dimension by less than a device pixel.
                assert!((settings.gate_size - base.gate_size * zoom).abs() <= 1.0 / scale);
            }
        }
    }

    /// Rough cost of one editor frame for a large circuit. Run with
    /// `cargo test --release --locked perf_ -- --ignored --nocapture`.
    fn view_with_circuit(cx: &mut gpui::TestAppContext) -> (gpui::Entity<crate::models::Circuit>, gpui::Entity<super::CircuitView>, &mut gpui::VisualTestContext) {
        use gpui::AppContext as _;
        cx.update(|cx| gpui_kit::component::init(cx));
        let circuit = cx.new(|_| crate::models::Circuit::default());
        let (view, cx) = cx.add_window_view(|window, cx| super::CircuitView::new(circuit.clone(), window, cx));
        (circuit, view, cx)
    }

    /// Braces and right-hand labels are drawn on the canvas, count towards the
    /// content that is centred and fitted, and open the panel when clicked.
    /// Pixels are not inspected.
    #[gpui::test]
    fn braces_widen_the_canvas_content_and_can_be_clicked(cx: &mut gpui::TestAppContext) {
        use crate::models::LabelSide::{Left, Right};
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx) = view_with_circuit(cx);
        circuit.update(cx, |circuit, cx| { circuit.set_rows(3); cx.notify(); });
        let bare = settle(&view, cx);
        circuit.update(cx, |circuit, cx| {
            circuit.set_end_label(Right, 0, 2, "the output", false, None).unwrap();
            cx.notify();
        });
        let right = settle(&view, cx);
        assert!(right.size.width > bare.size.width, "{right:?} {bare:?}");
        assert_eq!(right.size.height, bare.size.height);
        circuit.update(cx, |circuit, cx| {
            circuit.set_end_label(Left, 0, 1, r"|\psi\rangle", true, None).unwrap();
            circuit.set_end_label(Right, 0, 2, "", false, Some(0)).unwrap();
            circuit.set_end_label(Right, 1, 1, "x", false, None).unwrap();
            cx.notify();
        });
        let both = settle(&view, cx);
        assert!(both.size.width > bare.size.width, "{both:?} {bare:?}");
        let canvas = view.read_with(cx, |view, _| view.scroll_handle.bounds());
        let (left_margin, right_margin) = (both.left() - canvas.left(), canvas.right() - both.right());
        assert!((left_margin - right_margin).abs() <= gpui::px(2.0), "centred: {left_margin:?} {right_margin:?}");
        // The right-hand label is at the far end of the content, the brace at the near one.
        for (x, y, side, wire) in [(both.right() - gpui::px(3.0), 1.5, Right, 1), (both.left() + gpui::px(3.0), 1.0, Left, 0)] {
            let pitch = circuit.read_with(cx, |circuit, _| crate::layout::row_pitch(&circuit.document().render_settings));
            let size = circuit.read_with(cx, |circuit, _| circuit.document().render_settings.gate_size);
            let y = both.top() + gpui::px(if side == Right { pitch + size / 2.0 } else { pitch * (y - 0.5) + size / 2.0 });
            cx.simulate_click(gpui::point(x, y), gpui::Modifiers::default());
            assert_eq!(view.update(cx, |view, _| view.take_wire_edit_request()), Some((side, wire)));
        }
        for zoom in [0.5_f32, 2.0] {
            view.update(cx, |view, cx| view.set_zoom(zoom, None, cx));
            settle(&view, cx);
        }
    }

    /// The canvas and the settings panel draw every kind of open control, with
    /// each gate selected in turn. A smoke test: pixels are not inspected.
    #[gpui::test]
    fn open_controls_draw_on_the_canvas_and_in_the_settings_panel(cx: &mut gpui::TestAppContext) {
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx) = view_with_circuit(cx);
        let ids: Vec<_> = circuit.update(cx, |circuit, cx| {
            circuit.replace_document(crate::test_circuits::open_controls(), cx);
            cx.notify();
            circuit.document().gates().map(|gate| gate.id()).collect()
        });
        settle(&view, cx);
        let model = circuit.clone();
        let (_settings, cx) = cx.add_window_view(|window, cx| crate::views::GateSettingsView::new(model, window, cx));
        for id in ids {
            circuit.update(cx, |circuit, cx| { circuit.select_gate(id); cx.notify(); });
            cx.run_until_parked();
            cx.update(|window, cx| { window.draw(cx).clear(cx); });
        }
        for zoom in [0.25, 2.0] {
            view.update(cx, |view, cx| view.set_zoom(zoom, None, cx));
            cx.run_until_parked();
        }
    }

    /// The canvas and the settings panel draw a condition on every kind of
    /// gate. A smoke test: pixels are not inspected.
    #[gpui::test]
    fn conditioned_gates_draw_on_the_canvas_and_in_the_settings_panel(cx: &mut gpui::TestAppContext) {
        use crate::models::CircuitDocument;
        use crate::utils::{GateType, SwapStyle};
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx) = view_with_circuit(cx);
        let ids: Vec<_> = circuit.update(cx, |circuit, cx| {
            let mut document = CircuitDocument::new(7, 16).unwrap();
            for wire in [0, 3, 6] {
                document.set_wire_classical(wire, true);
            }
            let meters = [(1, 0), (4, 3), (5, 6)].map(|(measured, wire)| {
                let meter = document.place(GateType::Measurement, wire / 3, vec![measured], "").unwrap();
                document.set_meter_output(meter, crate::utils::MeterOutput::Quantum);
                document.set_result_wire(meter, Some(wire)).unwrap();
                meter
            });
            let kinds = [
                GateType::SingleQubit, GateType::MultiQubit, GateType::Toffoli, GateType::CNOT,
                GateType::CZ, GateType::Swap, GateType::Swap, GateType::ControlledPhase,
                GateType::RXX, GateType::RYY, GateType::RZZ,
            ];
            let mut ids = Vec::new();
            let mut column = 3;
            for (index, kind) in kinds.into_iter().enumerate() {
                let wires = match kind {
                    GateType::SingleQubit => vec![2],
                    GateType::Toffoli => vec![2, 4, 5],
                    _ => vec![2, 4],
                };
                for meter in meters {
                    let id = document.place(kind.clone(), column, wires.clone(), "U").unwrap();
                    if index == 6 {
                        document.set_swap_style(id, SwapStyle::Crossing);
                    }
                    if document.set_condition_source(id, Some(meter)).is_ok() {
                        document.set_condition_open(id, column % 2 == 0);
                        ids.push(id);
                        column += 1;
                        document.grow_columns(column + 4);
                    } else {
                        document.remove(id);
                    }
                }
            }
            circuit.replace_document(document, cx);
            cx.notify();
            ids
        });
        settle(&view, cx);
        let model = circuit.clone();
        let (_settings, cx) = cx.add_window_view(|window, cx| crate::views::GateSettingsView::new(model, window, cx));
        for id in ids {
            circuit.update(cx, |circuit, cx| { circuit.select_gate(id); cx.notify(); });
            cx.run_until_parked();
            cx.update(|window, cx| { window.draw(cx).clear(cx); });
        }
        for zoom in [0.25, 2.0] {
            view.update(cx, |view, cx| view.set_zoom(zoom, None, cx));
            cx.run_until_parked();
        }
    }

    /// The canvas and the settings panel draw added controls on every kind of
    /// gate. A smoke test: pixels are not inspected.
    #[gpui::test]
    fn controlled_gates_draw_on_the_canvas_and_in_the_settings_panel(cx: &mut gpui::TestAppContext) {
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx) = view_with_circuit(cx);
        for (_, document) in crate::controls_tests::galleries() {
            circuit.update(cx, |circuit, cx| {
                circuit.replace_document(document, cx);
                cx.notify();
            });
            settle(&view, cx);
        }
        let model = circuit.clone();
        let (_settings, cx) = cx.add_window_view(|window, cx| crate::views::GateSettingsView::new(model, window, cx));
        for (_, document) in crate::controls_tests::galleries() {
            let ids: Vec<_> = document.gates().map(|gate| gate.id()).collect();
            circuit.update(cx, |circuit, cx| {
                circuit.replace_document(document, cx);
                cx.notify();
            });
            for id in ids {
                circuit.update(cx, |circuit, cx| {
                    circuit.select_gate(id);
                    cx.notify();
                });
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        }
    }

    #[gpui::test]
    fn opening_a_document_resets_zoom_but_undo_and_redo_do_not(cx: &mut gpui::TestAppContext) {
        use crate::models::CircuitDocument;
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx) = view_with_circuit(cx);
        view.update(cx, |view, cx| view.set_zoom(2.0, None, cx));
        assert_eq!(view.read_with(cx, |view, _| view.zoom()), 2.0);

        // An edit followed by undo and redo keeps the zoom.
        circuit.update(cx, |circuit, cx| {
            circuit.set_text_font("Arial", cx);
            circuit.undo(cx);
            circuit.redo(cx);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |view, _| view.zoom()), 2.0);

        // Opening a document resets it, and later zooming works again.
        circuit.update(cx, |circuit, cx| {
            circuit.replace_document(CircuitDocument::default(), cx);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |view, _| view.zoom()), 1.0);
        view.update(cx, |view, cx| view.set_zoom(0.5, None, cx));
        assert_eq!(view.read_with(cx, |view, _| view.zoom()), 0.5);
    }

    /// Draws one frame and returns the circuit content's bounds in it.
    fn draw_frame(view: &gpui::Entity<super::CircuitView>, cx: &mut gpui::VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
        view.update(cx, |view, cx| { view.content_bounds_log.borrow_mut().clear(); cx.notify(); });
        cx.update(|window, cx| { window.draw(cx).clear(cx); });
        let log = view.read_with(cx, |view, _| view.content_bounds_log.borrow().clone());
        *log.last().expect("the content was drawn")
    }

    /// Draws frames until nothing changes, then returns the content's bounds.
    fn settle(view: &gpui::Entity<super::CircuitView>, cx: &mut gpui::VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
        cx.run_until_parked();
        let mut bounds = draw_frame(view, cx);
        for _ in 0..5 {
            cx.run_until_parked();
            let next = draw_frame(view, cx);
            if next == bounds { break; }
            bounds = next;
        }
        bounds
    }

    /// A zoom change must scale and recentre the circuit in the same frame: the first
    /// frame after it already shows the content where it settles, with no visible jump.
    #[gpui::test]
    fn zoom_recentres_in_the_same_frame(cx: &mut gpui::TestAppContext) {
        let _guard = crate::models::test_support::lock_ids();
        let (_circuit, view, cx) = view_with_circuit(cx);
        let start = settle(&view, cx);
        let viewport = cx.update(|window, _| window.viewport_size());
        assert!(start.size.width < viewport.width / 2.0 && start.size.height < viewport.height / 2.0, "{start:?} in {viewport:?}");
        for zoom in [2.0_f32, 0.5, 1.1, 1.0, 0.25] {
            view.update(cx, |view, cx| { view.content_bounds_log.borrow_mut().clear(); view.set_zoom(zoom, None, cx); });
            cx.update(|window, cx| { window.draw(cx).clear(cx); });
            // The first frame drawn after the change, however the test context schedules it.
            let first = view.read_with(cx, |view, _| view.content_bounds_log.borrow()[0]);
            let settled = settle(&view, cx);
            assert_eq!(first, settled, "zoom {zoom}: the first frame differs from the settled one");
            // And it is centred (to a whole pixel) in the canvas.
            let canvas = view.read_with(cx, |view, _| view.scroll_handle.bounds());
            let (left, right) = (settled.left() - canvas.left(), canvas.right() - settled.right());
            let (top, bottom) = (settled.top() - canvas.top(), canvas.bottom() - settled.bottom());
            assert!((left - right).abs() <= gpui::px(2.0), "zoom {zoom}: {left:?} vs {right:?}");
            assert!((top - bottom).abs() <= gpui::px(2.0), "zoom {zoom}: {top:?} vs {bottom:?}");
        }
    }

    /// The margin the first frame after a zoom used is the one for the new content
    /// size, not one left over from the previous frame.
    #[gpui::test]
    fn the_margin_after_a_zoom_is_computed_for_the_new_content(cx: &mut gpui::TestAppContext) {
        let _guard = crate::models::test_support::lock_ids();
        let (_circuit, view, cx) = view_with_circuit(cx);
        settle(&view, cx);
        for zoom in [3.0_f32, 0.5] {
            view.update(cx, |view, cx| { view.content_bounds_log.borrow_mut().clear(); view.set_zoom(zoom, None, cx); });
            cx.update(|window, cx| { window.draw(cx).clear(cx); });
            let first = view.read_with(cx, |view, _| view.content_bounds_log.borrow()[0]);
            let layout = view.read_with(cx, |view, _| view.centre_layout.get()).expect("a frame was laid out");
            let padding = super::CircuitView::padding(zoom);
            assert_eq!(layout.content, first.size, "zoom {zoom}");
            assert_eq!(layout.margin, crate::components::centre_margin_for_tests(layout.viewport, first.size, padding), "zoom {zoom}");
        }
    }

    /// Adding a wire or resizing the window also recentres in the frame that shows it.
    #[gpui::test]
    fn growth_and_resize_recentre_in_the_same_frame(cx: &mut gpui::TestAppContext) {
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx) = view_with_circuit(cx);
        settle(&view, cx);
        view.update(cx, |view, _| view.content_bounds_log.borrow_mut().clear());
        circuit.update(cx, |circuit, cx| { circuit.increase_rows(); cx.notify(); });
        cx.update(|window, cx| { window.draw(cx).clear(cx); });
        let first = view.read_with(cx, |view, _| view.content_bounds_log.borrow()[0]);
        assert_eq!(first, settle(&view, cx), "adding a wire");

        view.update(cx, |view, _| view.content_bounds_log.borrow_mut().clear());
        cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(700.0)));
        cx.update(|window, cx| { window.draw(cx).clear(cx); });
        let first = view.read_with(cx, |view, _| view.content_bounds_log.borrow()[0]);
        assert_eq!(first, settle(&view, cx), "resizing the window");
    }

    /// A circuit larger than the viewport is anchored and scrolls: zooming about the
    /// viewport centre keeps the point there fixed from the first frame, and the scroll
    /// offset is not clamped by a stale scroll extent.
    #[gpui::test]
    fn zooming_a_large_circuit_keeps_the_centre_point_from_the_first_frame(cx: &mut gpui::TestAppContext) {
        use crate::models::CircuitDocument;
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx) = view_with_circuit(cx);
        cx.simulate_resize(gpui::size(gpui::px(800.0), gpui::px(600.0)));
        let mut document = CircuitDocument::new(30, 60).unwrap();
        for column in 0..57 {
            document.place(crate::utils::GateType::SingleQubit, column, vec![column % 30], "H").unwrap();
        }
        circuit.update(cx, |circuit, cx| { circuit.replace_document(document, cx); cx.notify(); });
        let before = settle(&view, cx);
        let canvas = view.read_with(cx, |view, _| view.scroll_handle.bounds());
        assert!(before.size.width > canvas.size.width && before.size.height > canvas.size.height, "{before:?} in {canvas:?}");
        view.update(cx, |view, _| view.scroll_handle.set_offset(gpui::point(gpui::px(-300.0), gpui::px(-200.0))));
        let mut before = settle(&view, cx);
        for zoom in [1.5_f32, 0.9, 1.0] {
            let old_zoom = view.read_with(cx, |view, _| view.zoom());
            view.update(cx, |view, cx| { view.content_bounds_log.borrow_mut().clear(); view.set_zoom(zoom, None, cx); });
            cx.update(|window, cx| { window.draw(cx).clear(cx); });
            let first = view.read_with(cx, |view, _| view.content_bounds_log.borrow()[0]);
            let settled = settle(&view, cx);
            assert_eq!(first, settled, "zoom {zoom}");
            // The content point at the canvas centre stays there (up to device-pixel snapping
            // of the cell sizes, which keeps the scale from being exactly the zoom ratio).
            let centre = canvas.center();
            let factor = zoom / old_zoom;
            let expected = centre.x - (centre.x - before.origin.x) * factor;
            let error = f32::from(settled.origin.x - expected).abs();
            assert!(error <= 2.0 + 0.02 * f32::from(centre.x - before.origin.x).abs(), "zoom {zoom}: x {:?} expected {expected:?}", settled.origin.x);
            let expected = centre.y - (centre.y - before.origin.y) * factor;
            let error = f32::from(settled.origin.y - expected).abs();
            assert!(error <= 2.0 + 0.02 * f32::from(centre.y - before.origin.y).abs(), "zoom {zoom}: y {:?} expected {expected:?}", settled.origin.y);
            before = settled;
        }
    }

    #[test]
    fn fit_zoom_is_clamped_and_rejects_empty_sizes() {
        use gpui::{px, size};
        let big = size(px(10000.0), px(8000.0));
        assert_eq!(super::fit_zoom(size(px(800.0), px(600.0)), big, 1.0), Some(ZOOM_MIN));
        // Small content stays at 100%, even when it was measured zoomed in.
        assert_eq!(super::fit_zoom(size(px(800.0), px(600.0)), size(px(100.0), px(100.0)), 1.0), Some(1.0));
        assert_eq!(super::fit_zoom(size(px(800.0), px(600.0)), size(px(300.0), px(300.0)), 2.0), Some(1.0));
        assert_eq!(super::fit_zoom(size(px(0.0), px(600.0)), big, 1.0), None);
        assert_eq!(super::fit_zoom(size(px(800.0), px(0.0)), big, 1.0), None);
        assert_eq!(super::fit_zoom(size(px(800.0), px(600.0)), size(px(0.0), px(0.0)), 1.0), None);
        let fit = super::fit_zoom(size(px(800.0), px(600.0)), size(px(1600.0), px(400.0)), 1.0).unwrap();
        assert!(fit < 0.5 && fit > 0.4, "{fit}");
    }

    /// A 30 x 60 circuit fits the viewport after Fit, centred from the first frame; a small
    /// one stays at 100%.
    #[gpui::test]
    fn fit_to_window_shows_the_whole_circuit_in_the_same_frame(cx: &mut gpui::TestAppContext) {
        use crate::models::CircuitDocument;
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx) = view_with_circuit(cx);
        cx.simulate_resize(gpui::size(gpui::px(800.0), gpui::px(600.0)));
        settle(&view, cx);
        view.update(cx, |view, cx| view.fit_to_window(cx));
        assert_eq!(view.read_with(cx, |view, _| view.zoom()), 1.0, "a small circuit stays at 100%");

        let mut document = CircuitDocument::new(30, 60).unwrap();
        for column in 0..57 {
            document.place(crate::utils::GateType::SingleQubit, column, vec![column % 30], "H").unwrap();
        }
        circuit.update(cx, |circuit, cx| { circuit.replace_document(document, cx); cx.notify(); });
        settle(&view, cx);
        view.update(cx, |view, cx| { view.content_bounds_log.borrow_mut().clear(); view.fit_to_window(cx); });
        let zoom = view.read_with(cx, |view, _| view.zoom());
        assert!(zoom < 1.0 && zoom >= ZOOM_MIN, "{zoom}");
        cx.update(|window, cx| { window.draw(cx).clear(cx); });
        let first = view.read_with(cx, |view, _| view.content_bounds_log.borrow()[0]);
        let settled = settle(&view, cx);
        assert_eq!(first, settled, "centred in the same frame");
        let canvas = view.read_with(cx, |view, _| view.scroll_handle.bounds());
        assert!(settled.origin.x >= canvas.origin.x && settled.origin.y >= canvas.origin.y, "{settled:?} in {canvas:?}");
        assert!(settled.right() <= canvas.right() && settled.bottom() <= canvas.bottom(), "{settled:?} in {canvas:?}");
        assert_eq!(view.read_with(cx, |view, _| view.scroll_handle.max_offset()), gpui::point(gpui::px(0.0), gpui::px(0.0)));
    }

    #[gpui::test]
    fn hand_tool_or_space_enables_panning(cx: &mut gpui::TestAppContext) {
        let _guard = crate::models::test_support::lock_ids();
        let (_circuit, view, cx) = view_with_circuit(cx);
        assert!(!view.read_with(cx, |view, _| view.panning_enabled()));
        view.update(cx, |view, _| view.hand_tool = true);
        assert!(view.read_with(cx, |view, _| view.panning_enabled()));
        view.update(cx, |view, _| { view.hand_tool = false; view.space_held = true; });
        assert!(view.read_with(cx, |view, _| view.panning_enabled()));
        view.update(cx, |view, _| view.space_held = false);
        assert!(!view.read_with(cx, |view, _| view.panning_enabled()));
    }

    /// The centre of cell (`row`, `column`) as the last frame drew it.
    fn cell_centre(view: &gpui::Entity<super::CircuitView>, cx: &mut gpui::VisualTestContext, row: usize, column: usize) -> gpui::Point<gpui::Pixels> {
        let geometry = view.read_with(cx, |view, _| view.grid_geometry.borrow().clone());
        let (left, right) = geometry.columns[column];
        let top = geometry.top + row as f32 * geometry.pitch;
        gpui::point(gpui::px((left + right) / 2.0), gpui::px(top + geometry.cell / 2.0))
    }

    /// Gates in a 4-wire circuit: H (0,0), a CNOT on wires 1-2 in column 1, U (3,2), and a free column 3.
    fn marquee_fixture(cx: &mut gpui::TestAppContext) -> (gpui::Entity<crate::models::Circuit>, gpui::Entity<super::CircuitView>, &mut gpui::VisualTestContext, [crate::utils::GateId; 3]) {
        use crate::models::CircuitDocument;
        use crate::utils::GateType;
        let (circuit, view, cx) = view_with_circuit(cx);
        let mut document = CircuitDocument::new(4, 4).unwrap();
        let h = document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let cnot = document.place(GateType::CNOT, 1, vec![1, 2], "").unwrap();
        let u = document.place(GateType::SingleQubit, 2, vec![3], "U").unwrap();
        circuit.update(cx, |circuit, cx| { circuit.replace_document(document, cx); cx.notify(); });
        settle(&view, cx);
        (circuit, view, cx, [h, cnot, u])
    }

    #[gpui::test]
    fn dragging_a_marquee_selects_the_gates_inside_and_the_release_is_not_a_click(cx: &mut gpui::TestAppContext) {
        use gpui::{MouseButton, Modifiers};
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx, [h, cnot, u]) = marquee_fixture(cx);
        let selection = |circuit: &gpui::Entity<crate::models::Circuit>, cx: &mut gpui::VisualTestContext| {
            circuit.read_with(cx, |circuit, _| circuit.document().gates().filter(|gate| circuit.is_selected(gate.id())).map(|gate| gate.id()).collect::<Vec<_>>())
        };
        // From the empty cell (3,3) up and left over H, the CNOT and part of nothing else.
        let start = cell_centre(&view, cx, 3, 3);
        let end = cell_centre(&view, cx, 0, 0) - gpui::point(gpui::px(10.0), gpui::px(10.0));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        let middle = cell_centre(&view, cx, 2, 2);
        cx.simulate_mouse_move(middle, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
        settle(&view, cx);
        assert!(view.read_with(cx, |view, _| view.marquee.as_ref().is_some_and(|m| m.started)));
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        settle(&view, cx);
        let mut chosen = selection(&circuit, cx);
        chosen.sort_by_key(|id| format!("{id:?}"));
        let mut expected = vec![h, cnot, u];
        expected.sort_by_key(|id| format!("{id:?}"));
        assert_eq!(chosen, expected);
        assert_eq!(circuit.read_with(cx, |circuit, _| circuit.pending_cell()), None, "the empty cell the drag began on was not clicked");
        assert!(view.read_with(cx, |view, _| view.marquee.is_none()));

        // A smaller marquee around the CNOT alone replaces the selection.
        let from = cell_centre(&view, cx, 1, 1) - gpui::point(gpui::px(15.0), gpui::px(15.0));
        let to = cell_centre(&view, cx, 2, 1) + gpui::point(gpui::px(15.0), gpui::px(15.0));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        assert_eq!(selection(&circuit, cx), vec![cnot]);
        assert_eq!(circuit.read_with(cx, |circuit, _| circuit.selected_gate().map(|gate| gate.id())), Some(cnot));
    }

    #[gpui::test]
    fn clicks_still_select_one_gate_shift_click_toggles_and_a_tiny_drag_is_a_click(cx: &mut gpui::TestAppContext) {
        use gpui::{MouseButton, Modifiers};
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx, [h, _, u]) = marquee_fixture(cx);
        let selected = |circuit: &gpui::Entity<crate::models::Circuit>, cx: &mut gpui::VisualTestContext| circuit.read_with(cx, |circuit, _| circuit.selection_count());
        let h_cell = cell_centre(&view, cx, 0, 0);
        let u_cell = cell_centre(&view, cx, 3, 2);
        cx.simulate_click(h_cell, Modifiers::default());
        assert_eq!(circuit.read_with(cx, |circuit, _| circuit.selected_gate().map(|gate| gate.id())), Some(h));
        cx.simulate_click(u_cell, Modifiers { shift: true, ..Modifiers::default() });
        assert_eq!(selected(&circuit, cx), 2);
        assert!(circuit.read_with(cx, |circuit, _| circuit.is_selected(h) && circuit.is_selected(u)));
        cx.simulate_click(h_cell, Modifiers { shift: true, ..Modifiers::default() });
        assert_eq!(circuit.read_with(cx, |circuit, _| circuit.selected_gate().map(|gate| gate.id())), Some(u));
        // A plain click on an empty cell marks it pending; so does a drag under the threshold.
        let empty = cell_centre(&view, cx, 0, 3);
        cx.simulate_mouse_down(empty, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(empty + gpui::point(gpui::px(2.0), gpui::px(0.0)), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(empty + gpui::point(gpui::px(2.0), gpui::px(0.0)), MouseButton::Left, Modifiers::default());
        assert_eq!(selected(&circuit, cx), 0);
        assert_eq!(circuit.read_with(cx, |circuit, _| circuit.pending_cell()), Some(crate::utils::Coordinate { row: 0, column: 3 }));
        // Clicking the background clears everything, as before.
        let h_again = cell_centre(&view, cx, 0, 0);
        cx.simulate_click(h_again, Modifiers::default());
        assert_eq!(selected(&circuit, cx), 1);
    }

    /// The marquee rectangle is placed against the scroll viewport's origin but drawn inside the
    /// canvas wrapper, so the two must share an origin.
    #[gpui::test]
    fn marquee_coordinates_share_the_canvas_wrappers_origin(cx: &mut gpui::TestAppContext) {
        let _guard = crate::models::test_support::lock_ids();
        let (_circuit, view, cx, _) = marquee_fixture(cx);
        let wrapper = view.read_with(cx, |view, _| view.canvas_bounds.get()).expect("canvas wrapper drawn");
        let viewport = view.read_with(cx, |view, _| view.scroll_handle.bounds());
        assert_eq!(wrapper.origin, viewport.origin);
        view.update(cx, |view, cx| view.set_zoom(2.0, None, cx));
        settle(&view, cx);
        let wrapper = view.read_with(cx, |view, _| view.canvas_bounds.get()).unwrap();
        assert_eq!(wrapper.origin, view.read_with(cx, |view, _| view.scroll_handle.bounds().origin));
    }

    #[gpui::test]
    fn no_marquee_while_panning(cx: &mut gpui::TestAppContext) {
        use gpui::{MouseButton, Modifiers};
        let _guard = crate::models::test_support::lock_ids();
        let (circuit, view, cx, _) = marquee_fixture(cx);
        view.update(cx, |view, cx| view.toggle_hand_tool(cx));
        settle(&view, cx);
        let start = cell_centre(&view, cx, 3, 3);
        let end = cell_centre(&view, cx, 0, 0);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        assert!(view.read_with(cx, |view, _| view.marquee.is_none()), "a press under the pan layer never starts a marquee");
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        assert_eq!(circuit.read_with(cx, |circuit, _| circuit.selection_count()), 0);
        assert!(view.read_with(cx, |view, _| view.marquee.is_none()));
    }

    /// The test platform has no real fonts or GPU, so it measures element-tree
    /// construction, layout and paint-command generation, not rasterisation.
    #[gpui::test]
    #[ignore]
    fn perf_large_circuit_frame_time(cx: &mut gpui::TestAppContext) {
        use crate::models::{Circuit, CircuitDocument};
        use crate::utils::GateType;
        use gpui::AppContext as _;
        let _guard = crate::models::test_support::lock_ids();
        cx.update(|cx| gpui_kit::component::init(cx));
        let mut document = CircuitDocument::new(50, 60).unwrap();
        for column in 0..57 {
            for row in (column % 3..50).step_by(3) {
                document.place(GateType::SingleQubit, column, vec![row], "H").ok();
            }
        }
        let circuit = cx.new(|cx| {
            let mut circuit = Circuit::default();
            circuit.replace_document(document, cx);
            circuit
        });
        let (view, cx) = cx.add_window_view(|window, cx| super::CircuitView::new(circuit.clone(), window, cx));
        for zoom in [1.0_f32, 0.5, 2.0] {
            view.update(cx, |view, cx| view.set_zoom(zoom, None, cx));
            cx.run_until_parked();
            let started = std::time::Instant::now();
            let frames = 5;
            for _ in 0..frames {
                view.update(cx, |_, cx| cx.notify());
                cx.update(|window, cx| { window.draw(cx).clear(cx); });
            }
            println!("zoom {zoom}: {:?} per frame", started.elapsed() / frames);
        }
    }
}
