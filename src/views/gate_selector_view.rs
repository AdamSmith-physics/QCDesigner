use gpui_kit::*;
use gpui_kit::component::{
    tab::TabBar,
    tooltip::Tooltip,
    h_flex, v_flex,
};
use crate::components::paint_cnot;
use crate::layout::{Circle, CnotGeometry, Point as LayoutPoint, Rect, Segment};
use crate::models::Circuit;
use crate::utils::GateType;
use crate::utils::constants::{self, gate_button, gate_selector};

/// Gate palette: places a gate at the pending cell.
pub struct GateSelectorView {
    // Models
    circuit: Entity<Circuit>,
}

impl GateSelectorView {
    pub fn new(circuit: Entity<Circuit>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&circuit, |_,_entity, cx| {
            cx.notify()
        }).detach();

        Self {
            circuit: circuit,
        }
    }

    /// A fixed-style palette box that places `operation` with `label` at the
    /// pending cell. `glyph` builds what the box shows in the given colour.
    fn palette_entry(
        &self,
        id: &'static str,
        operation: GateType,
        label: &'static str,
        glyph: impl FnOnce(Hsla) -> AnyElement,
        tooltip: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let fg = if enabled { gate_button::BUTTON_FG } else { gate_selector::DISABLED_FG };
        let entry = div()
            .id(id)
            .relative()
            .flex()
            .justify_center()
            .items_center()
            .w(px(gate_selector::BOX_SIZE))
            .h(px(gate_selector::BOX_SIZE))
            .rounded(px(gate_selector::BOX_CORNER_RADIUS))
            .border(px(gate_selector::BOX_BORDER_WIDTH))
            .border_color(fg)
            .bg(gate_button::BUTTON_BG)
            .text_color(fg)
            .child(glyph(fg))
            .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx));

        if enabled {
            entry
                .cursor_pointer()
                .hover(|style| style.shadow(vec![gate_button::BOX_SHADOW]))
                .on_mouse_up(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    let operation = operation.clone();
                    this.circuit.update(cx, |circuit, cx| {
                        circuit.place_at_pending(operation, label, cx);
                        cx.notify();
                    });
                    // Keep the click from reaching the background deselect handler.
                    cx.stop_propagation();
                }))
        } else {
            // A disabled entry ignores clicks; the stop keeps them from reaching ancestors.
            entry
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        }
    }

    /// Small CNOT glyph for the palette box: control dot above, target below.
    fn cnot_glyph(color: Hsla) -> AnyElement {
        let size = gate_selector::BOX_SIZE;
        let x = size / 2.0;
        let geometry = CnotGeometry {
            bounds: Rect { x: 0.0, y: 0.0, width: size, height: size },
            control: Circle {
                center: LayoutPoint { x, y: gate_selector::CNOT_GLYPH_CONTROL_Y },
                radius: gate_selector::CNOT_GLYPH_CONTROL_RADIUS,
            },
            target: Circle {
                center: LayoutPoint { x, y: gate_selector::CNOT_GLYPH_TARGET_Y },
                radius: gate_selector::CNOT_GLYPH_TARGET_RADIUS,
            },
            connector: Segment {
                x,
                y_start: gate_selector::CNOT_GLYPH_CONTROL_Y,
                y_end: gate_selector::CNOT_GLYPH_TARGET_Y,
            },
            stroke: gate_selector::BOX_BORDER_WIDTH,
        };
        canvas(
            |_bounds, _window, _cx| {},
            move |bounds, _state, window, _cx| {
                paint_cnot(window, bounds.origin, &geometry, color)
            },
        )
        // Cover the whole box (border included) so the glyph is centred in it.
        .absolute()
        .top(px(-gate_selector::BOX_BORDER_WIDTH))
        .left(px(-gate_selector::BOX_BORDER_WIDTH))
        .size(px(size))
        .into_any_element()
    }
}

impl Render for GateSelectorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let circuit = self.circuit.read(cx);
        let has_pending = circuit.pending_cell().is_some();
        let cnot_reason = circuit.cnot_unavailable_reason();
        let hint = if has_pending {
            constants::gate_selector::PENDING_HINT
        } else {
            constants::gate_selector::NO_PENDING_HINT
        };

        v_flex()
            .size_full()
            .child(
                TabBar::new("underline")
                    .w_full()
                    .selected_index(0)
                    .child(constants::gate_selector::PANEL_TITLE)
            )
            .child(
                v_flex()
                    .p_2()
                    .gap_2()
                    .child(hint)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(self.palette_entry("palette-h", GateType::SingleQubit, gate_selector::H_LABEL, |_| gate_selector::H_LABEL.into_any_element(), gate_selector::H_TOOLTIP, has_pending, cx))
                            .child(self.palette_entry("palette-custom", GateType::SingleQubit, gate_selector::CUSTOM_LABEL, |_| gate_selector::CUSTOM_LABEL.into_any_element(), gate_selector::CUSTOM_TOOLTIP, has_pending, cx))
                            .child(self.palette_entry(
                                "palette-cnot",
                                GateType::CNOT,
                                "",
                                Self::cnot_glyph,
                                cnot_reason.unwrap_or(gate_selector::CNOT_TOOLTIP),
                                has_pending && cnot_reason.is_none(),
                                cx,
                            ))
                    )
                    .children(cnot_reason.map(|reason| div().text_sm().text_color(red()).child(reason)))
            )
    }
}
