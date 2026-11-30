use gpui_kit::*;
use gpui_kit::component::{
    Sizable,
    input::{InputState, InputEvent, Input, NumberInput, NumberInputEvent, StepAction},
    separator::Separator,
    switch::Switch,
    button::*,
    v_flex, h_flex,
};
use crate::models::Circuit;
use crate::utils::{GateType, dimensions};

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
    /// Wire fields for CNOT operands, indexed by `CONTROL` and `TARGET`.
    operand_inputs: [Entity<InputState>; 2],

    // Private fields
    checked: Vec<bool>,

    // Subscriptions
    _subsciptions: Vec<Subscription>,
}

impl GateSettingsView {
    pub fn new(circuit: Entity<Circuit>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let gate_label = circuit.read(cx).selected_gate().map(|gate| gate.label.clone());

        let label_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Gate Label")
                .default_value(gate_label.unwrap_or_default())
        });

        let operand_inputs = [CONTROL, TARGET].map(|index| {
            let wire = circuit.read(cx).selected_gate()
                .and_then(|gate| gate.operands().get(index).copied());
            cx.new(|cx| {
                let mut state = InputState::new(window, cx)
                    .placeholder("Wire")
                    .default_value(wire.map(|wire| wire.to_string()).unwrap_or_default());
                state.set_step(None, window, cx);
                state
            })
        });

        let mut _subscriptions = vec![
            cx.subscribe_in(&label_input, window, Self::on_input_event),
            cx.observe_in(&circuit, window, |this, _circuit, window, cx| {
                this.update_strings(window, cx);
                cx.notify()
            }),
        ];
        for input in &operand_inputs {
            _subscriptions.push(cx.subscribe_in(input, window, Self::on_input_event));
            _subscriptions.push(cx.subscribe_in(input, window, Self::on_number_input_event));
        }

        Self {
            circuit: circuit,
            label_input: label_input,
            operand_inputs,
            checked: vec![false; 10],
            _subsciptions: _subscriptions,
         }
     }

     /// Reset every field to the selected gate's current values.
     fn update_strings(&mut self, window: &mut Window, cx: &mut Context<Self>){
        let (label, operands) = self.circuit.read(cx)
            .selected_gate()
            .map(|gate| (gate.label.clone(), gate.operands().to_vec()))
            .unwrap_or_default();

        self.label_input.update(cx, |input, cx| {
            input.set_value(label, window, cx);
        });
        for (index, input) in self.operand_inputs.iter().enumerate() {
            let wire = operands.get(index).map(|wire| wire.to_string()).unwrap_or_default();
            input.update(cx, |input, cx| input.set_value(wire, window, cx));
        }
     }

     fn operand_index(&self, state: &Entity<InputState>) -> Option<usize> {
         self.operand_inputs.iter().position(|input| input == state)
     }

     /// Reacts to the Enter key in the label and operand inputs.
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
                 let text = state.read(cx).value();
                 if state == &self.label_input {
                     self.circuit.update(cx, |circuit, cx| {
                         circuit.set_selected_label(text, cx);
                         cx.notify();
                     })
                 } else if let Some(index) = self.operand_index(state) {
                     self.circuit.update(cx, |circuit, cx| {
                         circuit.set_selected_operand_text(index, &text);
                         cx.notify();
                     })
                 }
                 self.update_strings(window, cx);
             },
             InputEvent::Focus => {},
             InputEvent::Blur => {},
         }

     }

     /// Moves an operand one wire up or down from the NumberInput step buttons.
     fn on_number_input_event(
         &mut self,
         state: &Entity<InputState>,
         event: &NumberInputEvent,
         window: &mut Window,
         cx: &mut Context<Self>,
     ) {
         let NumberInputEvent::Step(step_action) = event;
         let Some(index) = self.operand_index(state) else { return };
         let delta = match step_action {
             StepAction::Decrement => -1,
             StepAction::Increment => 1,
         };
         self.circuit.update(cx, |circuit, cx| {
             if let Some(&wire) = circuit.selected_gate().and_then(|gate| gate.operands().get(index)) {
                 circuit.set_selected_operand(index, wire as i64 + delta);
                 cx.notify();
             }
         });
         self.update_strings(window, cx);
     }

     /// Named Control and Target wire fields, a swap button and any rejection notice.
     fn render_cnot_operands(&self, notice: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement {
         let field = |name: &'static str, input: &Entity<InputState>| {
             h_flex()
                 .w_full()
                 .justify_between()
                 .items_center()
                 .child(name)
                 .child(
                     div()
                         .w(dimensions::NUMBER_INPUT_WIDTH)
                         .child(NumberInput::new(input).small())
                 )
         };

         v_flex()
             .w_full()
             .gap_2()
             .child(field("Control", &self.operand_inputs[CONTROL]))
             .child(field("Target", &self.operand_inputs[TARGET]))
             .child(div().w_full().text_sm().opacity(0.7).child("Wires are numbered from 0 at the top."))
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
