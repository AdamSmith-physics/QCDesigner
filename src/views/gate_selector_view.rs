use gpui_kit::*;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    tab::TabBar,
    tooltip::Tooltip,
    h_flex, v_flex,
};
use crate::components::{paint_cnot, paint_swap, measurement_meter};
use crate::layout::{Circle, CnotGeometry, Cross, Point as LayoutPoint, Rect, Segment, Spline, SwapGeometry};
use crate::utils::{GateType, SwapStyle, WireState};
use crate::models::Circuit;
use crate::views::CircuitView;
use gpui_kit::prelude::FluentBuilder;
use crate::utils::GatePreset;
use crate::utils::gate_preset::{BLOCK_PRESET, CNOT_PRESET, CONTROLLED_PHASE_PRESET, CZ_PRESET, FIXED_PRESETS, INTERACTION_PRESETS, ROTATION_PRESETS, SWAP_PRESET, MEASUREMENT_PRESET, RESET_PRESET};
use crate::utils::constants::{self, gate_selector};

/// Gate palette: places a gate at the pending cell.
pub struct GateSelectorView {
    // Models
    circuit: Entity<Circuit>,
    /// The canvas whose zoom and hand tool the tab-strip controls drive.
    circuit_view: Entity<CircuitView>,
}

impl GateSelectorView {
    fn measurement_glyph(color: Hsla) -> AnyElement {
        measurement_meter(gate_selector::BOX_SIZE * 0.62, gate_selector::BOX_BORDER_WIDTH, color)
    }
    pub fn new(circuit: Entity<Circuit>, circuit_view: Entity<CircuitView>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&circuit, |_,_entity, cx| {
            cx.notify()
        }).detach();
        // Keeps the zoom percentage and hand-tool highlight current.
        cx.observe(&circuit_view, |_, _, cx| cx.notify()).detach();

        Self {
            circuit: circuit,
            circuit_view,
        }
    }

    /// Hand tool, zoom out, percentage (reset) and zoom in, shown at the right of the tab strip.
    fn zoom_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (percent, hand_on) = {
            let view = self.circuit_view.read(cx);
            (view.zoom_percent(), view.hand_tool_active())
        };
        let theme = cx.theme();
        let (fg, hover_bg, active_bg) = (theme.foreground, theme.secondary_hover, theme.secondary_active);
        let button = |id: &'static str| div().id(id)
            .w(px(26.0)).h(px(24.0)).flex().items_center().justify_center().rounded(px(4.0))
            .text_size(px(14.0)).text_color(fg).cursor_pointer()
            .hover(move |style| style.bg(hover_bg));
        let canvas = self.circuit_view.clone();
        let (c1, c2, c3, c4, c5) = (canvas.clone(), canvas.clone(), canvas.clone(), canvas.clone(), canvas);
        h_flex().items_center().gap(px(2.0)).px(px(8.0))
            .child(button("zoom-hand")
                .when(hand_on, |b| b.bg(active_bg))
                .tooltip(|window, cx| Tooltip::new("Hand tool: drag to pan (or hold Space, or use the middle mouse button)").build(window, cx))
                .child(Icon::default().path("assets/hand.svg").small())
                .on_click(move |_, _, cx| { c1.update(cx, |view, cx| view.toggle_hand_tool(cx)); cx.stop_propagation(); }))
            .child(button("zoom-out")
                .tooltip(|window, cx| Tooltip::new("Zoom out").build(window, cx))
                .child("\u{2212}")
                .on_click(move |_, _, cx| { c2.update(cx, |view, cx| view.zoom_out(cx)); cx.stop_propagation(); }))
            .child(button("zoom-reset").w(px(52.0)).text_size(px(12.0))
                .tooltip(|window, cx| Tooltip::new("Reset zoom to 100%").build(window, cx))
                .child(format!("{percent}%"))
                .on_click(move |_, _, cx| { c3.update(cx, |view, cx| view.reset_zoom(cx)); cx.stop_propagation(); }))
            .child(button("zoom-fit")
                .tooltip(|window, cx| Tooltip::new("Fit circuit to window").build(window, cx))
                .child("\u{2922}")
                .on_click(move |_, _, cx| { c5.update(cx, |view, cx| view.fit_to_window(cx)); cx.stop_propagation(); }))
            .child(button("zoom-in")
                .tooltip(|window, cx| Tooltip::new("Zoom in").build(window, cx))
                .child("+")
                .on_click(move |_, _, cx| { c4.update(cx, |view, cx| view.zoom_in(cx)); cx.stop_propagation(); }))
    }

    /// A themed palette box that places `preset` at the
    /// pending cell. `glyph` builds what the box shows in the given colour.
    fn palette_entry(
        &self,
        preset: &'static GatePreset,
        glyph: impl FnOnce(Hsla) -> AnyElement,
        tooltip: Option<&'static str>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (fg, bg, border) = if enabled {
            (theme.foreground, theme.background, theme.foreground)
        } else {
            (theme.muted_foreground, theme.muted, theme.border)
        };
        let hover_bg = theme.secondary_hover;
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
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .child(glyph(fg))
            .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx));

        if enabled {
            entry
                .cursor_pointer()
                .hover(move |style| style.bg(hover_bg))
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
        move |_| match preset.subscript {
            // Compact palette notation, like R_x or R_XX.
            Some(axis) => h_flex()
                .items_end()
                .child("R")
                .child(
                    div()
                        .text_size(px(gate_selector::SUBSCRIPT_FONT_SIZE))
                        .pb(px(2.0))
                        .child(axis),
                )
                .into_any_element(),
            None => preset.label.into_any_element(),
        }
    }

    fn entries(
        &self,
        presets: &'static [GatePreset],
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        presets
            .iter()
            .map(|preset| self.palette_entry(preset, Self::text_glyph(preset), None, enabled, cx))
            .collect()
    }

    /// Small CNOT glyph for the palette box: control dot above, target below.
    fn cnot_glyph(color: Hsla) -> AnyElement {
        let size = gate_selector::BOX_SIZE;
        let x = size / 2.0;
        let geometry = CnotGeometry {
            bounds: Rect { x: 0.0, y: 0.0, width: size, height: size },
            controls: vec![Circle {
                center: LayoutPoint { x, y: gate_selector::CNOT_GLYPH_CONTROL_Y },
                radius: gate_selector::CNOT_GLYPH_CONTROL_RADIUS,
            }],
            targets: vec![Circle {
                center: LayoutPoint { x, y: gate_selector::CNOT_GLYPH_TARGET_Y },
                radius: gate_selector::CNOT_GLYPH_TARGET_RADIUS,
            }],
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

    /// Small SWAP glyph for the palette box: two crosses joined by a line.
    fn swap_glyph(color: Hsla) -> AnyElement {
        let size = gate_selector::BOX_SIZE;
        let x = size / 2.0;
        let cross = |y| Cross {
            center: LayoutPoint { x, y },
            half_extent: gate_selector::SWAP_GLYPH_HALF_EXTENT,
        };
        let geometry = SwapGeometry {
            bounds: Rect { x: 0.0, y: 0.0, width: size, height: size },
            style: SwapStyle::Cross,
            strands: [Spline { start: LayoutPoint::default(), control_a: LayoutPoint::default(), control_b: LayoutPoint::default(), end: LayoutPoint::default() }; 2],
            break_width: 0.0,
            crosses: [cross(gate_selector::SWAP_GLYPH_TOP_Y), cross(gate_selector::SWAP_GLYPH_BOTTOM_Y)],
            connector: Segment {
                x,
                y_start: gate_selector::SWAP_GLYPH_TOP_Y,
                y_end: gate_selector::SWAP_GLYPH_BOTTOM_Y,
            },
            stroke: gate_selector::BOX_BORDER_WIDTH,
        };
        canvas(
            |_bounds, _window, _cx| {},
            move |bounds, _state, window, _cx| {
                paint_swap(window, bounds.origin, &geometry, color, 0.0)
            },
        )
        .absolute()
        .top(px(-gate_selector::BOX_BORDER_WIDTH))
        .left(px(-gate_selector::BOX_BORDER_WIDTH))
        .size(px(size))
        .into_any_element()
    }

    /// Small CZ glyph for the palette box: a dot on each wire joined by a line.
    fn cz_glyph(color: Hsla) -> AnyElement {
        let dot = |y| Circle {
            center: LayoutPoint { x: gate_selector::BOX_SIZE / 2.0, y },
            radius: gate_selector::CZ_GLYPH_DOT_RADIUS,
        };
        Self::dots_glyph(
            color,
            vec![dot(gate_selector::CZ_GLYPH_TOP_Y), dot(gate_selector::CZ_GLYPH_BOTTOM_Y)],
            gate_selector::CZ_GLYPH_BOTTOM_Y,
            None,
        )
    }

    /// Small controlled-phase glyph: a dot joined to a small box holding a `φ`.
    fn controlled_phase_glyph(color: Hsla) -> AnyElement {
        let dot = Circle {
            center: LayoutPoint { x: gate_selector::BOX_SIZE / 2.0, y: gate_selector::CPHASE_GLYPH_DOT_Y },
            radius: gate_selector::CZ_GLYPH_DOT_RADIUS,
        };
        let box_top = gate_selector::CPHASE_GLYPH_BOX_TOP;
        let small_box = div()
            .absolute()
            .left(px(gate_selector::CPHASE_GLYPH_BOX_LEFT))
            .top(px(box_top))
            .w(px(gate_selector::CPHASE_GLYPH_BOX_WIDTH))
            .h(px(gate_selector::CPHASE_GLYPH_BOX_HEIGHT))
            .rounded(px(2.0))
            .border(px(gate_selector::BOX_BORDER_WIDTH))
            .border_color(color)
            .flex()
            .justify_center()
            .items_center()
            .text_size(px(gate_selector::SUBSCRIPT_FONT_SIZE))
            .child("φ");
        Self::dots_glyph(color, vec![dot], box_top + gate_selector::BOX_BORDER_WIDTH / 2.0, Some(small_box.into_any_element()))
    }

    /// A compact spanning-box icon, visually distinct from the single-wire U preset.
    fn block_glyph(color: Hsla) -> AnyElement {
        let size = gate_selector::BOX_SIZE - 2.0 * gate_selector::BOX_BORDER_WIDTH;
        let center = size / 2.0;
        let wire = |left, top| div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(4.0))
            .h(px(gate_selector::BOX_BORDER_WIDTH))
            .bg(color);
        div()
            .relative()
            .w(px(size))
            .h(px(size))
            .child(wire(center - 14.0, center - 8.0))
            .child(wire(center + 10.0, center - 8.0))
            .child(wire(center - 14.0, center + 8.0))
            .child(wire(center + 10.0, center + 8.0))
            .child(
                div()
                    .absolute()
                    .left(px(center - 10.0))
                    .top(px(center - 15.0))
                    .w(px(20.0))
                    .h(px(30.0))
                    .rounded(px(2.0))
                    .border(px(gate_selector::BOX_BORDER_WIDTH))
                    .border_color(color)
                    .flex()
                    .justify_center()
                    .items_center()
                    .text_size(px(11.0))
                    .child("U"),
            )
            .into_any_element()
    }

    /// Dots on the box's centre line joined by a connector down to `connector_end`,
    /// with an optional element (such as a small box) drawn over it.
    fn dots_glyph(color: Hsla, controls: Vec<Circle>, connector_end: f32, over: Option<AnyElement>) -> AnyElement {
        let size = gate_selector::BOX_SIZE;
        let x = size / 2.0;
        let geometry = CnotGeometry {
            bounds: Rect { x: 0.0, y: 0.0, width: size, height: size },
            connector: Segment { x, y_start: controls[0].center.y, y_end: connector_end },
            controls,
            targets: Vec::new(),
            stroke: gate_selector::BOX_BORDER_WIDTH,
        };
        let symbol = canvas(
            |_bounds, _window, _cx| {},
            move |bounds, _state, window, _cx| {
                paint_cnot(window, bounds.origin, &geometry, color)
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size(px(size));
        // Cover the whole box (border included) so the glyph is centred in it.
        div()
            .absolute()
            .top(px(-gate_selector::BOX_BORDER_WIDTH))
            .left(px(-gate_selector::BOX_BORDER_WIDTH))
            .size(px(size))
            .child(symbol)
            .children(over)
            .into_any_element()
    }
}

impl Render for GateSelectorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let circuit = self.circuit.read(cx);
        let wire_state = circuit.pending_wire_state();
        let on_classical = wire_state == Some(WireState::Classical);
        let ended = wire_state == Some(WireState::Inactive);
        let has_pending = wire_state == Some(WireState::Quantum);
        // A Reset restarts an ended wire and resets a live one; only a classical wire refuses it.
        let reset_enabled = wire_state.is_some() && !on_classical;
        let reset_tooltip = on_classical.then_some(constants::gate_selector::RESET_ON_CLASSICAL);
        let cnot_reason = circuit.cnot_unavailable_reason();
        let swap_reason = circuit.swap_unavailable_reason();
        let cz_reason = circuit.pair_unavailable_reason(&GateType::CZ);
        let phase_reason = circuit.pair_unavailable_reason(&GateType::ControlledPhase);
        let interaction_reason = circuit.pair_unavailable_reason(&GateType::RXX);
        let block_reason = circuit.block_unavailable_reason();
        let hint = if on_classical {
            constants::gate_selector::CLASSICAL_WIRE_HINT
        } else if ended {
            constants::gate_selector::ENDED_WIRE_HINT
        } else if has_pending {
            constants::gate_selector::PENDING_HINT
        } else {
            constants::gate_selector::NO_PENDING_HINT
        };

        let zoom_controls = self.zoom_controls(cx);
        v_flex()
            .size_full()
            .child(
                TabBar::new("underline")
                    .w_full()
                    .selected_index(0)
                    .suffix(zoom_controls)
                    .child(constants::gate_selector::PANEL_TITLE)
            )
            .child(
                // Scrolls when the panel is shorter than its content.
                v_flex()
                    .id("palette-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .gap_1()
                    .child(hint)
                    .child(h_flex().flex_wrap().gap_1().children(self.entries(&FIXED_PRESETS, has_pending, cx)))
                    .child(h_flex().flex_wrap().gap_1()
                        .child(self.palette_entry(&MEASUREMENT_PRESET, Self::measurement_glyph, None, has_pending, cx))
                        .child(self.palette_entry(&RESET_PRESET, |_| "|0⟩".into_any_element(), reset_tooltip, reset_enabled, cx)))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_1()
                            .children(self.entries(&ROTATION_PRESETS, has_pending, cx))
                            .children(INTERACTION_PRESETS.iter().map(|preset| self.palette_entry(
                                preset,
                                Self::text_glyph(preset),
                                interaction_reason,
                                has_pending && interaction_reason.is_none(),
                                cx,
                            )))
                            .child(self.palette_entry(
                                &CNOT_PRESET,
                                Self::cnot_glyph,
                                cnot_reason,
                                has_pending && cnot_reason.is_none(),
                                cx,
                            ))
                            .child(self.palette_entry(
                                &SWAP_PRESET,
                                Self::swap_glyph,
                                swap_reason,
                                has_pending && swap_reason.is_none(),
                                cx,
                            ))
                            .child(self.palette_entry(
                                &CZ_PRESET,
                                Self::cz_glyph,
                                cz_reason,
                                has_pending && cz_reason.is_none(),
                                cx,
                            ))
                            .child(self.palette_entry(
                                &CONTROLLED_PHASE_PRESET,
                                Self::controlled_phase_glyph,
                                phase_reason,
                                has_pending && phase_reason.is_none(),
                                cx,
                            ))
                            .child(self.palette_entry(
                                &BLOCK_PRESET, Self::block_glyph, block_reason,
                                has_pending && block_reason.is_none(), cx,
                            )),
                    )
            )
    }
}
