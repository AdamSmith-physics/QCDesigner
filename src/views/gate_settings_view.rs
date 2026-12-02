use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::component::{
    Sizable,
    input::{InputState, InputEvent, Input},
    Disableable, Selectable,
    separator::Separator,
    switch::Switch,
    button::*,
    v_flex, h_flex,
};
use crate::models::Circuit;
use crate::utils::{GateId, GateType};

/// Operand positions for CNOT, matching the document's `[control, target]` order.
const CONTROL: usize = 0;
const TARGET: usize = 1;

#[allow(dead_code)]
/// View for configuring properties of a selected gate.
pub struct GateSettingsView {
    // Models
    circuit: Entity<Circuit>,

    // Inpuyt Entities
    label_input: Entity<InputState>,
    angle_input: Entity<InputState>,

    // Private fields
    checked: Vec<bool>,
    /// The gate and label last pushed into `label_input`; unsaved typing differs from it.
    synced: Option<(GateId, String)>,
    /// The gate and angle last pushed into `angle_input`.
    synced_angle: Option<(GateId, String)>,

    // Subscriptions
    _subsciptions: Vec<Subscription>,
}

impl GateSettingsView {
    pub fn new(circuit: Entity<Circuit>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let synced = circuit.read(cx).selected_gate().map(|gate| (gate.id(), gate.label.clone()));
        let gate_label = synced.as_ref().map(|(_, label)| label.clone());

        let label_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Gate Label")
                .default_value(gate_label.unwrap_or_default())
        });

        let synced_angle = Self::angle_of(circuit.read(cx));
        let angle_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Angle")
                .default_value(synced_angle.as_ref().map(|(_, angle)| angle.clone()).unwrap_or_default())
        });

        let _subscriptions = vec![
            cx.subscribe_in(&label_input, window, Self::on_input_event),
            cx.subscribe_in(&angle_input, window, Self::on_input_event),
            cx.observe_in(&circuit, window, |this, _circuit, window, cx| {
                this.update_strings(window, cx);
                this.update_angle(window, cx);
                cx.notify()
            }),
        ];

        Self {
            circuit: circuit,
            label_input: label_input,
            angle_input,
            synced_angle,
            checked: vec![false; 10],
            synced,
            _subsciptions: _subscriptions,
         }
     }

     /// Reset the label field when the selected gate or its stored label changed.
     /// Other `Circuit` notifications leave unsaved typing alone.
     fn update_strings(&mut self, window: &mut Window, cx: &mut Context<Self>){
        let current = self.circuit.read(cx)
            .selected_gate()
            .map(|gate| (gate.id(), gate.label.clone()));
        if current == self.synced {
            return;
        }
        let label = current.as_ref().map(|(_, label)| label.clone()).unwrap_or_default();
        self.synced = current;

        self.label_input.update(cx, |input, cx| {
            input.set_value(label, window, cx);
        });
     }

     /// The selected gate and its stored angle, if it is a rotation.
     fn angle_of(circuit: &Circuit) -> Option<(GateId, String)> {
        let gate = circuit.selected_gate()?;
        Some((gate.id(), gate.rotation()?.angle.clone()))
     }

     /// Reset the angle field when the selected gate or its stored angle changed.
     fn update_angle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = Self::angle_of(self.circuit.read(cx));
        if current == self.synced_angle {
            return;
        }
        let angle = current.as_ref().map(|(_, angle)| angle.clone()).unwrap_or_default();
        self.synced_angle = current;
        self.angle_input.update(cx, |input, cx| {
            input.set_value(angle, window, cx);
        });
     }

     /// Commit the typed angle to the gate it was synced from, as one undo
     /// step. An empty angle is rejected and the field returns to the stored one.
     fn commit_angle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
         let text = self.angle_input.read(cx).value();
         let selected = self.circuit.read(cx).selected_gate().map(|gate| gate.id());
         if selected.is_some() && selected == self.synced_angle.as_ref().map(|(id, _)| *id) {
             self.circuit.update(cx, |circuit, cx| {
                 circuit.set_selected_angle(&text, cx);
                 circuit.commit_edit();
                 cx.notify();
             });
             // Restore the stored value after a rejected edit.
             let stored = Self::angle_of(self.circuit.read(cx));
             if let Some((_, angle)) = &stored {
                 if self.angle_input.read(cx).value().as_ref() != angle.as_str()
                     && stored == self.synced_angle
                 {
                     let angle = angle.clone();
                     self.angle_input.update(cx, |input, cx| input.set_value(angle, window, cx));
                 }
             }
         }
         self.update_angle(window, cx);
     }

     /// Commit the typed label to the gate it was synced from, as one undo step.
     fn commit_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
         let text = self.label_input.read(cx).value();
         let selected = self.circuit.read(cx).selected_gate().map(|gate| gate.id());
         if selected.is_some() && selected == self.synced.as_ref().map(|(id, _)| *id) {
             self.circuit.update(cx, |circuit, cx| {
                 circuit.set_selected_label(text, cx);
                 circuit.commit_edit();
                 cx.notify();
             });
         }
         self.update_strings(window, cx);
     }

     /// Reacts to the Enter key in the label input.
     fn on_input_event(
         &mut self,
         state: &Entity<InputState>,
         event: &InputEvent,
         window: &mut Window,
         cx: &mut Context<Self>,
     ) {
         match event {
             InputEvent::Change => {},
             InputEvent::PressEnter { secondary: _, .. } => {
                 if state == &self.label_input {
                     self.commit_label(window, cx);
                 } else if state == &self.angle_input {
                     self.commit_angle(window, cx);
                 }
             },
             InputEvent::Focus => {},
             InputEvent::Blur => {
                 if state == &self.label_input {
                     self.commit_label(window, cx);
                 } else if state == &self.angle_input {
                     self.commit_angle(window, cx);
                 }
             },
         }

     }

     /// One row of connected toggle buttons, one per wire, for operand `index`.
     /// The current wire is pressed; wires that would make the span cross
     /// another gate are disabled with the reason as a tooltip.
     fn operand_picker(&self, index: usize, name: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
         let circuit = self.circuit.read(cx);
         let current = circuit.selected_gate().and_then(|gate| gate.operands().get(index).copied());
         let buttons: Vec<Button> = (0..circuit.document().rows())
             .map(|wire| {
                 let choice = circuit.operand_choice(index, wire);
                 Button::new((name, wire))
                     .label(wire.to_string())
                     .selected(current == Some(wire))
                     .disabled(choice.is_err())
                     .when_some(choice.err(), |button, reason| button.tooltip(reason))
             })
             .collect();

         h_flex()
             .w_full()
             .justify_between()
             .items_center()
             .gap_2()
             .child(name)
             .child(
                 ButtonGroup::new(name)
                     .small()
                     .outline()
                     .children(buttons)
                     .on_click(cx.listener(move |this, selected: &Vec<usize>, _, cx| {
                         let Some(&wire) = selected.first() else { return };
                         this.circuit.update(cx, |circuit, cx| {
                             // Re-pressing the current wire changes nothing.
                             let current = circuit.selected_gate()
                                 .and_then(|gate| gate.operands().get(index).copied());
                             if current != Some(wire) {
                                 circuit.choose_selected_operand(index, wire);
                                 cx.notify();
                             }
                         });
                     }))
             )
     }

     /// Control and Target pickers, a swap button and any rejection notice.
     fn render_cnot_operands(&self, notice: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement {
         v_flex()
             .w_full()
             .gap_2()
             .child(self.operand_picker(CONTROL, "Control", cx))
             .child(self.operand_picker(TARGET, "Target", cx))
             .children(notice.map(|text| {
                 div().w_full().text_sm().text_color(red()).child(text)
             }))
             .child(
                 Button::new("swap-operands")
                     .small()
                     .label("Swap control and target")
                     .on_click(cx.listener(|this, _, _, cx| {
                         this.circuit.update(cx, |circuit, cx| {
                             circuit.swap_selected_operands();
                             cx.notify();
                         });
                         cx.stop_propagation();
                     }))
             )
     }

     /// Angle text field for rotation gates.
     fn render_angle_controls(&self) -> impl IntoElement {
         v_flex()
             .w_full()
             .gap_2()
             .child(h_flex().w_full().justify_start().child("Angle"))
             .child(
                 h_flex()
                     .justify_center()
                     .w_full()
                     .child(Input::new(&self.angle_input))
             )
     }

     /// Label text field and LaTeX switch for gates drawn as labelled boxes.
     fn render_label_controls(&self, render_latex: bool, cx: &mut Context<Self>) -> impl IntoElement {
         v_flex()
             .w_full()
             .gap_2()
             .child(
                 h_flex()
                     .w_full()
                     .justify_start()
                     .child("Gate Label")
             )
             .child(
                 h_flex()
                     .justify_center()
                     .w_full()
                     .child(Input::new(&self.label_input).cleanable(true))
             )
             .child(
                 h_flex()
                     .w_full()
                     .justify_between()
                     .items_center()
                     .child("Render as LaTeX")
                     .child(
                         Switch::new("render-latex-switch")
                             .small()
                             .checked(render_latex)
                             .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                                 let checked = *checked;
                                 this.circuit.update(cx, |circuit, cx| {
                                     circuit.set_selected_render_latex(checked);
                                     cx.notify();
                                 });
                             }))
                     )
             )
     }
}

// --- Render ---

impl Render for GateSettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {

        let circuit = self.circuit.read(cx);
        let Some(selected_gate) = circuit.selected_gate() else {
            // Shown if no gate is selected
            return v_flex()
                 .p_2()
                 .gap_2()
                 .size_full()
                 .items_center()
                 .child("Please select a gate!");
        };
        let render_latex = selected_gate.render_latex;
        let operation = selected_gate.operation().clone();
        let selected_id = selected_gate.id();
        let notice = circuit.operand_notice().cloned();

        let is_rotation = selected_gate.rotation().is_some();
        let properties = match operation {
            GateType::CNOT => self.render_cnot_operands(notice, cx).into_any_element(),
            _ => v_flex()
                .w_full()
                .gap_2()
                .child(self.render_label_controls(render_latex, cx))
                .when(is_rotation, |this| this.child(self.render_angle_controls()))
                .into_any_element(),
        };

        v_flex()
            .p_2()
            .gap_2()
            .size_full()
            .items_center()
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .child(format!("Type: {}", operation.display_name()))
            )
            .child(properties)
            .child(Separator::horizontal().w_full().pt_2())
            .child(
                Button::new("delete-gate")
                    .small()
                    .label("Delete gate")
                    .with_variant(ButtonVariant::Danger)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.circuit.update(cx, |circuit, cx| {
                            circuit.remove_gate(selected_id);
                            cx.notify();
                        });
                        cx.stop_propagation();
                    }))
            )
     }
}
