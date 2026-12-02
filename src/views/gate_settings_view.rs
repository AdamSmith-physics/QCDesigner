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
use crate::models::{Circuit, CnotRole};
use crate::utils::{GateId, GateType};

#[allow(dead_code)]
/// View for configuring properties of a selected gate.
pub struct GateSettingsView {
    // Models
    circuit: Entity<Circuit>,

    // Inpuyt Entities
    label_input: Entity<InputState>,

    // Private fields
    checked: Vec<bool>,
    /// The gate and label last pushed into `label_input`; unsaved typing differs from it.
    synced: Option<(GateId, String)>,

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

        let _subscriptions = vec![
            cx.subscribe_in(&label_input, window, Self::on_input_event),
            cx.observe_in(&circuit, window, |this, _circuit, window, cx| {
                this.update_strings(window, cx);
                cx.notify()
            }),
        ];

        Self {
            circuit: circuit,
            label_input: label_input,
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
                 }
             },
             InputEvent::Focus => {},
             InputEvent::Blur => {
                 if state == &self.label_input {
                     self.commit_label(window, cx);
                 }
             },
         }

     }

     /// Assign each wire a single role. Illegal choices explain their restriction on hover.
     fn render_cnot_operands(&self, notice: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement {
         let circuit = self.circuit.read(cx);
         let gate = circuit.selected_gate().unwrap();
         let show_swap = gate.operands().len() == 2;
         let available = circuit.cnot_role_choices().unwrap();
         let choices = [
             ("Unused", CnotRole::Unused),
             ("Control", CnotRole::Control),
             ("Target", CnotRole::Target),
         ];
         let rows = available.roles().iter().copied().enumerate().map(|(wire, selected)| {
             let buttons = choices.map(|(label, role)| {
                 let reason = available.disabled_reason(wire, role);
                 Button::new((label, wire))
                     .label(label)
                     .selected(role == selected)
                     .disabled(reason.is_some())
                     .when_some(reason, |button, reason| button.tooltip(reason))
             });
             (wire, buttons)
         });
         v_flex()
             .w_full()
             .gap_1()
             .children(rows.into_iter().map(|(wire, buttons)| {
                 h_flex()
                     .w_full()
                     .justify_between()
                     .gap_2()
                     .child(div().text_sm().child(format!("Wire {wire}")))
                     .child(
                         ButtonGroup::new(("wire-role", wire))
                             .small()
                             .compact()
                             .outline()
                             .children(buttons)
                             .on_click(cx.listener(move |this, selected: &Vec<usize>, _, cx| {
                                 let Some(&index) = selected.first() else { return };
                                 let (_, role) = choices[index];
                                 this.circuit.update(cx, |circuit, cx| {
                                     circuit.set_selected_cnot_role(wire, role);
                                     cx.notify();
                                 });
                             })),
                     )
             }))
             .children(notice.map(|text| {
                 div().w_full().text_sm().text_color(red()).child(text)
             }))
             .when(show_swap, |picker| picker.child(
                 Button::new("swap-operands")
                     .small()
                     .label("Swap control and target")
                     .on_click(cx.listener(|this, _, _, cx| {
                         this.circuit.update(cx, |circuit, cx| {
                             circuit.swap_selected_operands();
                             cx.notify();
                         });
                         cx.stop_propagation();
                     })),
             ))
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

        let properties = match operation {
            GateType::CNOT => self.render_cnot_operands(notice, cx).into_any_element(),
            _ => self.render_label_controls(render_latex, cx).into_any_element(),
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
