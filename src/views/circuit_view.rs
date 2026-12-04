use gpui_kit::*;
use std::{cell::RefCell, rc::Rc};
use crate::layout;
use crate::models::Circuit;
use crate::utils::{Coordinate, GateType, dimensions, pixel_snap};
use crate::components::{ ScrollCenter, MeasuredElement, add_gate_button, box_connection_button, cnot_button, controlled_phase_button, cz_button, gate_button, swap_button };

// --- end of imports ---


/// Renders the circuit grid with gate buttons and background wires.
pub struct CircuitView {
    // Models
    circuit: Entity<Circuit>,

    // Private fields
    scroll_handle: ScrollHandle,
    /// Taffy-resolved content width from the previous frame; fed back into
    /// ScrollCenter so content doesn't collapse when the viewport is narrower.
    content_width: Option<Pixels>,
    label_style: TextStyle,
}

impl CircuitView {
    pub fn new(circuit: Entity<Circuit>, _: &mut Window, cx: &mut Context<Self>) -> Self {

        cx.observe(&circuit, |_,_entity, cx| {
            cx.notify()
        }).detach();
        
        Self {
            circuit: circuit,
            scroll_handle: ScrollHandle::new(),
            content_width: None,
            label_style: TextStyle::default(),
        }
    }

    pub fn export_svg(&self, window: &Window, cx: &App) -> anyhow::Result<String> {
        crate::svg_export::circuit_svg(self.circuit.read(cx), &self.label_style, window, cx)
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
        self.label_style = window.text_style();

// --- Content measurement callback ---
         //
         // MeasuredElement reports the full resolved Size<Pixels>.  We only
         // need the width today (to feed ScrollCenter's min_content_width),
         // so the height is ignored for now — the signature keeps it
         // available when a consumer needs it later.
        let weak = cx.weak_entity();
        let on_measure_cb = move |size: Size<Pixels>, window: &mut Window, cx: &mut App| {
            window.defer(cx, move |_window, cx| {
                let width = size.width;
                if let Some(entity) = weak.upgrade() {
                    entity.update(cx, |this: &mut CircuitView, cx| {
                        if this.content_width != Some(width) {
                            this.content_width = Some(width);
                            cx.notify();
                        }
                    });
                }
            });
        };
       
        
        let circuit = self.circuit.read(cx);
        let document = circuit.document();
        let render_settings = document.render_settings;
        let num_rows = document.rows();
        let num_cols = document.columns();
        let pending = circuit.pending_cell();
        
        let mut gap_rows = vec![false; num_rows];
        for gate in document.gates() {
            if gate.operation().has_connection_style() && gate.connection_style() == crate::utils::ConnectionStyle::WireBreaks {
                for row in gate.span() {
                    if !gate.operands().contains(&row) { gap_rows[row] = true; }
                }
            }
        }
        let gap_rows = Rc::new(gap_rows);
        let wire_gaps = Rc::new(RefCell::new(vec![Vec::<(f32, f32)>::new(); num_rows]));
        let occupied = Rc::new(RefCell::new(vec![Vec::<(f32, f32)>::new(); num_rows]));
        let mut col_divs: Vec<AnyElement> = Vec::new();
        for col in 0..num_cols {
            let mut col_elems: Vec<AnyElement> = Vec::new();
            for row in 0..num_rows {

                let coord = Coordinate {row: row, column: col};

                match document.gate_at(coord) {
                    // A multi-row gate is one element at the top row of its
                    // span; the rows it covers get no element of their own.
                    Some(gate) if *gate.span().start() != row => {}
                    Some(gate) => {
                        let gate_id = gate.id();
                        let on_click = cx.listener(move |this: &mut CircuitView, _, _, cx| {
                            this.circuit.update(cx, move |circ, cx: &mut Context<Circuit>| {
                                circ.select_gate(gate_id);
                                cx.notify();
                            });
                            // Prevent this from bubbling up to RootView's
                            // click-away handler, which would immediately
                            // deselect the gate we just selected.
                            cx.stop_propagation();
                        });
                        let is_selected = circuit.is_selected(gate_id);
                        let connected = gate.operation().has_connection_style();
                        let operands = gate.operands().to_vec();
                        let span = gate.span();
                        let style = gate.connection_style();
                        let element = match gate.operation() {
                            GateType::CNOT => cnot_button(render_settings, gate, is_selected, on_click),
                            GateType::Swap => swap_button(render_settings, gate, is_selected, on_click),
                            GateType::CZ => cz_button(render_settings, gate, is_selected, on_click),
                            GateType::ControlledPhase => controlled_phase_button(
                                render_settings,
                                gate,
                                circuit.latex_label(gate_id),
                                is_selected,
                                on_click,
                            ),
                            operation if operation.has_connection_style() => box_connection_button(
                                render_settings,
                                gate,
                                circuit.latex_label(gate_id),
                                is_selected,
                                on_click,
                            ),
                            _ => gate_button(
                                render_settings,
                                gate,
                                circuit.latex_label(gate_id),
                                is_selected,
                                on_click,
                            ),
                        };
                        if !span.clone().any(|row| gap_rows[row]) {
                            col_elems.push(element);
                            continue;
                        }
                        let gaps = wire_gaps.clone();
                        let occupied = occupied.clone();
                        let gap_rows = gap_rows.clone();
                        col_elems.push(MeasuredElement::new(element).on_bounds(move |bounds| {
                            let x = f32::from(bounds.origin.x);
                            let right = x + f32::from(bounds.size.width);
                            for row in span.clone() {
                                if gap_rows[row] { occupied.borrow_mut()[row].push((x, right)); }
                            }
                            if connected {
                                let geometry = layout::box_connection_geometry_of_width(&render_settings, &operands, span.clone(), style, f32::from(bounds.size.width));
                                for pair in geometry.wire_breaks.chunks_exact(2) {
                                    let row = *span.start() + ((pair[0].y + pair[0].height / 2.0 - render_settings.gate_size / 2.0) / layout::row_pitch(&render_settings)).round() as usize;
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
                                this.circuit.update(cx, move |circ, cx: &mut Context<Circuit>| {
                                    circ.click_empty_cell(coord);
                                    cx.notify();
                                });
                                // See note above: keep this click from
                                // bubbling up to the click-away deselect
                                // handler.
                                cx.stop_propagation();
                            }),
                        ));
                    }
                }
            }
        
            col_divs.push(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(render_settings.row_gap))
                    .children(col_elems).into_any_element(),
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
                    for (start, end) in layout::wire_segments(left, right, layout::box_connection_padding(&render_settings), &gaps[row], &obstacles[row]) {
                        let x0 = pixel_snap::edge(start, scale) / scale;
                        let x1 = pixel_snap::edge(end, scale) / scale;
                        window.paint_quad(fill(Bounds { origin: point(px(x0), px(top / scale)), size: size(px((x1 - x0).max(0.0)), px((bottom - top) / scale)) }, black()));
                    }
                }
            },
        )
        .absolute().top(px(0.0)).bottom(px(0.0)).left(px(0.0)).right(px(0.0));
        

        let content = div()
            .flex().flex_row().items_start()
            .px(px(render_settings.column_gap)) // Controls how much the wires stick out!
            .child(wire_canvas)
            .gap(px(render_settings.column_gap))
            .children(col_divs);
    
        let measured_content = MeasuredElement::new(content).on_measure(on_measure_cb);
    
        // --- Root element ---
        div().id("circuit-canvas").flex_1().min_w(px(0.0)).flex().flex_col()
            // Clicking anywhere in the circuit view that isn't already
            // handled (gate cells call cx.stop_propagation() on their own
            // click handlers above) deselects the current gate.
            .on_click(cx.listener(|this, _, _, cx| {
                this.deselect(cx);
            }))
            .child( 
                ScrollCenter::new(self.scroll_handle.clone(), measured_content)
                    .p(dimensions::PADDING)
                    .min_content_width(self.content_width),
            )
    }
}
