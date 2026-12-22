//! The properties of a selected barrier or slice.

use gpui_kit::*;
use gpui_kit::component::{
    ActiveTheme, Disableable, Selectable, Sizable,
    button::*,
    input::Input,
    scroll::ScrollableElement,
    separator::Separator,
    switch::Switch,
    h_flex, v_flex,
};

use super::GateSettingsView;
use crate::models::{LineId, LineKind};

impl GateSettingsView {
    /// Reset the title field when the selected slice or its title changed.
    pub(super) fn update_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.current_title(cx);
        if current != self.synced_title {
            let title = current.as_ref().map(|(_, title)| title.clone()).unwrap_or_default();
            self.synced_title = current;
            self.title_input.update(cx, |input, cx| input.set_value(title, window, cx));
        }
    }

    fn current_title(&self, cx: &App) -> Option<(LineId, String)> {
        let line = self.circuit.read(cx).selected_line()?;
        (!line.is_barrier()).then(|| (line.id(), line.title().to_string()))
    }

    /// Commit the typed title to the slice it was synced from.
    pub(super) fn commit_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.title_input.read(cx).value();
        if self.synced_title.is_some() && self.current_title(cx) == self.synced_title {
            self.circuit.update(cx, |circuit, cx| {
                circuit.set_slice_title(text.as_ref(), cx);
                cx.notify();
            });
        }
        self.update_title(window, cx);
        // Show the title as stored, which may be trimmed or shortened.
        let title = self.synced_title.as_ref().map(|(_, title)| title.clone()).unwrap_or_default();
        if self.title_input.read(cx).value().as_ref() != title {
            self.title_input.update(cx, |input, cx| input.set_value(title, window, cx));
        }
    }

    /// The panel for the selected line, or `None` when no line is selected.
    pub(super) fn render_line(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let circuit = self.circuit.read(cx);
        let line = circuit.selected_line()?;
        let (id, boundary, kind) = (line.id(), line.boundary(), line.kind().clone());
        let rows = circuit.document().rows();
        let notice = circuit.operand_notice().cloned();
        let red = cx.theme().red;

        let kinds = ButtonGroup::new("line-kind").small().compact().outline().children(
            [("Barrier", "line-kind-barrier", true), ("Slice", "line-kind-slice", false)].map(|(name, button, barrier)| {
                Button::new(button).label(name).selected(matches!(kind, LineKind::Barrier { .. }) == barrier)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.circuit.update(cx, |circuit, cx| {
                            if circuit.is_selected(id) {
                                circuit.set_line_barrier(barrier, cx);
                                cx.notify();
                            }
                        });
                        cx.stop_propagation();
                    }))
            }),
        );

        let properties = match kind {
            LineKind::Barrier { first, last } => {
                let ends = [("First wire", true, first), ("Last wire", false, last)].map(|(name, is_first, current)| {
                    let buttons = (0..rows).map(|wire| {
                        Button::new((name, wire)).label(wire.to_string()).selected(current == wire)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.circuit.update(cx, |circuit, cx| {
                                    if circuit.is_selected(id) {
                                        circuit.set_barrier_end(wire, is_first, cx);
                                        cx.notify();
                                    }
                                });
                                cx.stop_propagation();
                            }))
                    }).collect::<Vec<_>>();
                    v_flex().w_full().gap_1().child(name).child(
                        div().id(("barrier-end-scroll", usize::from(is_first))).w_full().min_w_0().flex()
                            .child(ButtonGroup::new(("barrier-end", usize::from(is_first))).small().compact().outline().flex_none().children(buttons))
                            .overflow_x_scrollbar(),
                    )
                });
                v_flex().w_full().gap_2().children(ends).into_any_element()
            }
            LineKind::Slice { latex, .. } => v_flex().w_full().gap_2()
                .child("Title")
                .child(Input::new(&self.title_input).small().w_full())
                .child(Switch::new("slice-latex").small().label("LaTeX").checked(latex)
                    .on_click(cx.listener(move |this, latex: &bool, window, cx| {
                        // Keep what has been typed but not yet committed.
                        this.commit_title(window, cx);
                        let latex = *latex;
                        this.circuit.update(cx, |circuit, cx| {
                            if circuit.is_selected(id) {
                                circuit.set_slice_latex(latex, cx);
                                cx.notify();
                            }
                        });
                    })))
                .into_any_element(),
        };

        let columns = circuit_columns(&self.circuit, cx);
        let moves = h_flex().w_full().gap_2().children(
            [("Move left", "line-left", false, boundary == 0), ("Move right", "line-right", true, boundary >= columns)].map(|(name, button, right, at_end)| {
                Button::new(button).small().label(name).disabled(at_end)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.circuit.update(cx, |circuit, cx| {
                            if circuit.is_selected(id) {
                                circuit.move_line(right, cx);
                                cx.notify();
                            }
                        });
                        cx.stop_propagation();
                    }))
            }),
        );

        Some(v_flex().p_2().gap_2().size_full().items_center()
            .child(h_flex().w_full().justify_start().child("Line"))
            .child(h_flex().w_full().child(kinds))
            .child(properties)
            .child(moves)
            .children(notice.map(|text| div().w_full().text_sm().text_color(red).child(text)))
            .child(Separator::horizontal().w_full().pt_2())
            .child(Button::new("delete-line").small().label("Delete line").with_variant(ButtonVariant::Danger)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.circuit.update(cx, |circuit, cx| {
                        circuit.remove_gate(id);
                        cx.notify();
                    });
                    cx.stop_propagation();
                })))
            .into_any_element())
    }
}

fn circuit_columns(circuit: &Entity<crate::models::Circuit>, cx: &App) -> usize {
    circuit.read(cx).document().columns()
}
