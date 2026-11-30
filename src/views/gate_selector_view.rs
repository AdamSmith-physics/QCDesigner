use gpui_kit::*;
use gpui_kit::component::{
    tab::TabBar,
    tooltip::Tooltip,
    h_flex, v_flex,
};
use crate::models::Circuit;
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

    /// A fixed-style single-qubit gate box that places a gate with `label`.
    fn palette_entry(
        &self,
        id: &'static str,
        label: &'static str,
        tooltip: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entry = div()
            .id(id)
            .flex()
            .justify_center()
            .items_center()
            .w(px(gate_selector::BOX_SIZE))
            .h(px(gate_selector::BOX_SIZE))
            .rounded(px(gate_selector::BOX_CORNER_RADIUS))
            .border(px(gate_selector::BOX_BORDER_WIDTH))
            .border_color(gate_button::BUTTON_FG)
            .bg(gate_button::BUTTON_BG)
            .text_color(gate_button::BUTTON_FG)
            .child(label)
            .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx));

        if enabled {
            entry
                .cursor_pointer()
                .hover(|style| style.shadow(vec![gate_button::BOX_SHADOW]))
                .on_mouse_up(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    this.circuit.update(cx, |circuit, cx| {
                        circuit.place_at_pending(label, cx);
                        cx.notify();
                    });
                    // Keep the click from reaching the background deselect handler.
                    cx.stop_propagation();
                }))
        } else {
            // A disabled entry ignores clicks; the stop keeps them from reaching ancestors.
            entry
                .opacity(gate_selector::BOX_DISABLED_OPACITY)
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        }
    }
}

impl Render for GateSelectorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_pending = self.circuit.read(cx).pending_cell().is_some();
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
                            .child(self.palette_entry("palette-h", gate_selector::H_LABEL, gate_selector::H_TOOLTIP, has_pending, cx))
                            .child(self.palette_entry("palette-custom", gate_selector::CUSTOM_LABEL, gate_selector::CUSTOM_TOOLTIP, has_pending, cx))
                    )
            )
    }
}
