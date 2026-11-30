use gpui_kit::*;
use crate::models::Circuit;
use crate::utils::{Coordinate, dimensions, constants::pending_cell};
use gpui_kit::prelude::FluentBuilder;
use crate::components::{ ScrollCenter, MeasuredElement, add_gate_button, gate_button };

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
        }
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {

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
        
        let mut col_divs: Vec<AnyElement> = Vec::new();
        for col in 0..num_cols {
            let mut col_elems: Vec<AnyElement> = Vec::new();
            for row in 0..num_rows {

                let coord = Coordinate {row: row, column: col};

                match document.gate_at(coord) {
                    Some(gate) => {
                        let gate_id = gate.id();
                        col_elems.push(gate_button(
                            render_settings,
                            gate,
                            circuit.latex_label(gate_id),
                            circuit.is_selected(gate_id),
                            cx.listener(move |this: &mut CircuitView, _, _, cx| {
                                this.circuit.update(cx, move |circ, cx: &mut Context<Circuit>| {
                                    circ.select_gate(gate_id);
                                    cx.notify();
                                });
                                // Prevent this from bubbling up to RootView's
                                // click-away handler, which would immediately
                                // deselect the gate we just selected.
                                cx.stop_propagation();
                            }),
                        ));
                    }
                    None => {
                        col_elems.push(add_gate_button(
                            render_settings,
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
                    .when(pending.is_some_and(|cell| cell.column == col), |this| {
                        this.bg(pending_cell::HIGHLIGHT)
                    })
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
                for row in 0..num_rows {
                    let y = bounds.origin.y
                        + px(row as f32 * (render_settings.gate_size + render_settings.row_gap) + render_settings.gate_size / 2.0);
                    if pending.is_some_and(|cell| cell.row == row) {
                        window.paint_quad(fill(
                            Bounds {
                                origin: point(bounds.origin.x, y - px(render_settings.gate_size / 2.0)),
                                size:   size(bounds.size.width, px(render_settings.gate_size)),
                            },
                            pending_cell::HIGHLIGHT,
                        ));
                    }
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(bounds.origin.x, y - px(render_settings.line_thickness / 2.0)),
                            size:   size(bounds.size.width, px(render_settings.line_thickness)),
                        },
                        black(),
                    ));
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
        div().flex_1().min_w(px(0.0)).flex().flex_col()
            // Clicking anywhere in the circuit view that isn't already
            // handled (gate cells call cx.stop_propagation() on their own
            // click handlers above) deselects the current gate.
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.deselect(cx);
            }))
            .child( 
                ScrollCenter::new(self.scroll_handle.clone(), measured_content)
                    .p(dimensions::PADDING)
                    .min_content_width(self.content_width),
            )
    }
}
