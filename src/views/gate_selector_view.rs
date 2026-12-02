use gpui_kit::*;
use gpui_kit::component::{
    tab::TabBar,
    tooltip::Tooltip,
    h_flex, v_flex,
};
use crate::components::paint_cnot;
use crate::layout::{Circle, CnotGeometry, Point as LayoutPoint, Rect, Segment};
use crate::models::Circuit;
use crate::utils::GatePreset;
use crate::utils::gate_preset::{CNOT_PRESET, FIXED_PRESETS, ROTATION_PRESETS};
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

    /// A fixed-style palette box that places `preset` at the
    /// pending cell. `glyph` builds what the box shows in the given colour.
    fn palette_entry(
        &self,
        preset: &'static GatePreset,
        glyph: impl FnOnce(Hsla) -> AnyElement,
        tooltip: Option<&'static str>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fg = if enabled { gate_button::BUTTON_FG } else { gate_selector::DISABLED_FG };
        let tooltip = tooltip.unwrap_or(preset.tooltip);
        let entry = div()
            .id(preset.id)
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
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.circuit.update(cx, |circuit, cx| {
                        circuit.place_at_pending(preset, cx);
                        cx.notify();
                    });
                    // Keep the click from reaching the background deselect handler.
                    cx.stop_propagation();
                }))
                .into_any_element()
        } else {
            // A disabled entry ignores clicks; the stop keeps them from reaching ancestors.
            entry
                .on_click(|_, _, cx| cx.stop_propagation())
                .into_any_element()
        }
    }

    fn text_glyph(preset: &'static GatePreset) -> impl FnOnce(Hsla) -> AnyElement {
        move |_| match preset.rotation {
            // R with the axis as a subscript, like the drawn R_x.
            Some(_) => h_flex()
                .items_end()
                .child("R")
                .child(
                    div()
                        .text_size(px(gate_selector::SUBSCRIPT_FONT_SIZE))
                        .pb(px(2.0))
                        .child(preset.label.trim_start_matches('R').to_lowercase()),
                )
                .into_any_element(),
            None => preset.label.into_any_element(),
        }
    }

    fn group(
        &self,
        heading: &'static str,
        presets: &'static [GatePreset],
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entries: Vec<_> = presets
            .iter()
            .map(|preset| self.palette_entry(preset, Self::text_glyph(preset), None, enabled, cx))
            .collect();
        v_flex()
            .gap_1()
            .child(div().text_sm().child(heading))
            .child(h_flex().flex_wrap().gap_2().children(entries))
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
                    .child(self.group(gate_selector::FIXED_HEADING, &FIXED_PRESETS, has_pending, cx))
                    .child(self.group(gate_selector::ROTATION_HEADING, &ROTATION_PRESETS, has_pending, cx))
                    .child(
                        v_flex()
                            .gap_1()
                            .child(div().text_sm().child(gate_selector::TWO_QUBIT_HEADING))
                            .child(h_flex().flex_wrap().gap_2().child(self.palette_entry(
                                &CNOT_PRESET,
                                Self::cnot_glyph,
                                cnot_reason,
                                has_pending && cnot_reason.is_none(),
                                cx,
                            ))),
                    )
                    .children(cnot_reason.map(|reason| div().text_sm().text_color(red()).child(reason)))
            )
    }
}
