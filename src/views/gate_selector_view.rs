use gpui_kit::*;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    tab::TabBar,
    tooltip::Tooltip,
    h_flex, v_flex,
};
use crate::components::{paint_cnot, paint_swap, measurement_meter};
use crate::layout::{Circle, CnotGeometry, ControlDot, Cross, Point as LayoutPoint, Rect, Segment, Spline, SwapGeometry};
use crate::utils::{GateType, SwapStyle, WireState};
use crate::models::Circuit;
use crate::views::CircuitView;
use gpui_kit::prelude::FluentBuilder;
use crate::utils::GatePreset;
use crate::utils::gate_preset::{palette_groups, BLOCK_PRESET, CNOT_PRESET, CONTROLLED_PHASE_PRESET, CZ_PRESET, INTERACTION_PRESETS, SWAP_PRESET, MEASUREMENT_PRESET, RESET_PRESET};
use crate::utils::constants::{self, gate_selector};

mod lines;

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

    /// Small CNOT glyph for the palette box: control dot above, target below.
    fn cnot_glyph(color: Hsla) -> AnyElement {
        let size = gate_selector::BOX_SIZE;
        let x = size / 2.0;
        let geometry = CnotGeometry {
            bounds: Rect { x: 0.0, y: 0.0, width: size, height: size },
            controls: vec![ControlDot {
                open: false,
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
            hidden: Vec::new(),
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
            hidden: Vec::new(),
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
        let dot = |y| ControlDot {
            open: false,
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
        let dot = ControlDot {
            open: false,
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
    fn dots_glyph(color: Hsla, controls: Vec<ControlDot>, connector_end: f32, over: Option<AnyElement>) -> AnyElement {
        let size = gate_selector::BOX_SIZE;
        let x = size / 2.0;
        let geometry = CnotGeometry {
            bounds: Rect { x: 0.0, y: 0.0, width: size, height: size },
            connector: Segment { x, y_start: controls[0].center.y, y_end: connector_end },
            controls,
            targets: Vec::new(),
            stroke: gate_selector::BOX_BORDER_WIDTH,
            hidden: Vec::new(),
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

/// Width of a row of `n` palette boxes.
fn buttons_width(n: usize) -> f32 {
    n as f32 * gate_selector::BOX_SIZE + n.saturating_sub(1) as f32 * GROUP_BUTTON_GAP
}
const GROUP_BUTTON_GAP: f32 = 4.0;
/// Buttons a group keeps in one row at the narrowest.
const GROUP_MIN_BUTTONS: usize = 2;

/// Lays the groups out side by side. A group's buttons wrap first as the panel
/// narrows (each column's basis is its minimum width and it grows towards its one-row
/// width in proportion to its extra buttons); only when every column is at its
/// minimum do whole groups wrap onto a new row.
fn group_columns(heading_color: Hsla, groups: Vec<(&'static str, Vec<AnyElement>)>) -> Div {
    h_flex().flex_wrap().items_start().gap_x_4().gap_y_2().children(groups.into_iter().enumerate().map(|(_, (title, buttons))| {
        let count = buttons.len();
        let min = buttons_width(count.min(GROUP_MIN_BUTTONS));
        let natural = buttons_width(count);
        v_flex()
            .gap_1()
            .flex_basis(px(min))
            .flex_grow(count.saturating_sub(GROUP_MIN_BUTTONS) as f32)
            .flex_shrink_0()
            .min_w(px(min))
            .max_w(px(natural))
            .child(div().text_size(px(11.0)).text_color(heading_color).whitespace_nowrap().child(title))
            .child(h_flex().flex_wrap().gap(px(GROUP_BUTTON_GAP)).children(buttons))
    }))
}

impl Render for GateSelectorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let circuit = self.circuit.read(cx);
        let wire_state = circuit.pending_wire_state();
        let on_classical = wire_state == Some(WireState::Classical);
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
        let heading_color = cx.theme().muted_foreground;
        let line_group = self.line_group(cx);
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
                    .child(group_columns(heading_color, palette_groups().into_iter().map(|group| {
                        let buttons = group.presets.into_iter().map(|preset| {
                                match preset.id {
                                    id if id == MEASUREMENT_PRESET.id => self.palette_entry(preset, Self::measurement_glyph, None, has_pending, cx),
                                    id if id == RESET_PRESET.id => self.palette_entry(preset, |_| "|0⟩".into_any_element(), reset_tooltip, reset_enabled, cx),
                                    id if id == CNOT_PRESET.id => self.palette_entry(preset, Self::cnot_glyph, cnot_reason, has_pending && cnot_reason.is_none(), cx),
                                    id if id == SWAP_PRESET.id => self.palette_entry(preset, Self::swap_glyph, swap_reason, has_pending && swap_reason.is_none(), cx),
                                    id if id == CZ_PRESET.id => self.palette_entry(preset, Self::cz_glyph, cz_reason, has_pending && cz_reason.is_none(), cx),
                                    id if id == CONTROLLED_PHASE_PRESET.id => self.palette_entry(preset, Self::controlled_phase_glyph, phase_reason, has_pending && phase_reason.is_none(), cx),
                                    id if id == BLOCK_PRESET.id => self.palette_entry(preset, Self::block_glyph, block_reason, has_pending && block_reason.is_none(), cx),
                                    id if INTERACTION_PRESETS.iter().any(|p| p.id == id) => self.palette_entry(
                                        preset, Self::text_glyph(preset), interaction_reason,
                                        has_pending && interaction_reason.is_none(), cx,
                                    ),
                                    _ => self.palette_entry(preset, Self::text_glyph(preset), None, has_pending, cx),
                                }
                            }).collect();
                        (group.title, buttons)
                    }).chain([line_group]).collect()))
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use std::{cell::RefCell, collections::HashMap, rc::Rc};

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    type Seen = Rc<RefCell<HashMap<String, ::gpui::Bounds<Pixels>>>>;

    fn probe(width: f32, seen: Seen) -> Div {
        let counts = [10usize, 3, 8, 2];
        let groups = counts.iter().enumerate().map(|(g, &n)| {
            let buttons = (0..n).map(|b| {
                let seen = seen.clone();
                let name = format!("{g}-{}", if b == 0 { "first" } else if b == n - 1 { "last" } else { "mid" });
                div().relative().w(px(gate_selector::BOX_SIZE)).h(px(gate_selector::BOX_SIZE))
                    .child(canvas(move |bounds, _, _| { seen.borrow_mut().insert(name.clone(), bounds); }, |_, _, _, _| {})
                        .absolute().size_full())
                    .into_any_element()
            }).collect();
            ("Group", buttons)
        }).collect();
        div().w(px(width)).child(group_columns(Hsla::default(), groups))
    }

    /// Y of each named button after laying the probe out `width` wide.
    fn ys(width: f32, cx: &mut ::gpui::TestAppContext, names: &[&str]) -> Vec<f32> {
        let window = cx.add_window(|_, _| Host);
        let mut cx = ::gpui::VisualTestContext::from_window(window.into(), cx);
        let seen: Seen = Default::default();
        let sink = seen.clone();
        cx.draw(::gpui::point(px(0.0), px(0.0)), ::gpui::size(px(2000.0), px(2000.0)), move |_, _| probe(width, sink));
        let seen = seen.borrow();
        names.iter().map(|n| f32::from(seen.get(*n).unwrap_or_else(|| panic!("missing {n}")).origin.y)).collect()
    }

    #[::gpui::test]
    fn wide_panel_shows_every_group_in_one_row(cx: &mut ::gpui::TestAppContext) {
        let y = ys(1400.0, cx, &["0-first", "0-last", "1-first", "2-first", "3-first"]);
        assert!(y.iter().all(|v| *v == y[0]), "{y:?}");
    }

    #[::gpui::test]
    fn medium_panel_wraps_buttons_before_groups(cx: &mut ::gpui::TestAppContext) {
        let y = ys(600.0, cx, &["0-first", "0-last", "1-first", "2-first", "3-first"]);
        assert!(y[1] > y[0], "first group's buttons span more than one row: {y:?}");
        assert!(y[2] == y[0] && y[3] == y[0] && y[4] == y[0], "groups still share one row: {y:?}");
    }

    #[::gpui::test]
    fn very_narrow_panel_stacks_groups(cx: &mut ::gpui::TestAppContext) {
        let y = ys(150.0, cx, &["0-first", "3-first"]);
        assert!(y[1] > y[0], "{y:?}");
    }
}
