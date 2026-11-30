use gpui_kit::*;
use gpui_kit::component::{
    Disableable, Sizable,
    button::*,
    tab::TabBar,
    h_flex, v_flex,
};
use crate::models::Circuit;
use crate::utils::{GateType, constants};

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

    fn palette_entry(
        &self,
        id: &'static str,
        label: &'static str,
        operation: GateType,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        Button::new(id)
            .small()
            .label(label)
            .disabled(!enabled)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.circuit.update(cx, |circuit, cx| {
                    circuit.place_at_pending(operation.clone(), cx);
                    cx.notify();
                });
                // Keep the click from reaching the background deselect handler.
                cx.stop_propagation();
            }))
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
                            .child(self.palette_entry("palette-h", "H", GateType::Hadamard, has_pending, cx))
                            .child(self.palette_entry("palette-custom", "Custom (U)", GateType::SingleQubit, has_pending, cx))
                    )
            )
    }
}
