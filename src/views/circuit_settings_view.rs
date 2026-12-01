use gpui_kit::*;
use gpui_kit::component::{
    Sizable, separator::Separator, h_flex, input::{InputEvent, InputState, NumberInput, NumberInputEvent, StepAction}, v_flex,
};
use crate::{models::Circuit};
use crate::utils::dimensions;

// --- end of imports ---

/// View for editing global circuit properties (row count, etc.).
pub struct CircuitSettingsView {
    // Models
    circuit: Entity<Circuit>,

    // Input Entities
    num_qubits_input: Entity<InputState>,
    gate_size_input: Entity<InputState>,
    line_thickness_input: Entity<InputState>,
    corner_radius_input: Entity<InputState>,
    row_gap_input: Entity<InputState>,
    column_gap_input: Entity<InputState>,

     // Subscriptions
     _subscriptions: Vec<Subscription>,
}

impl CircuitSettingsView {
    pub fn new(circuit: Entity<Circuit>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&circuit, |_,_entity, cx| {
            cx.notify()
        }).detach();

        let render_settings = circuit.read(cx).document().render_settings;

        let num_qubits_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("Integer")
                .default_value(circuit.read(cx).document().rows().to_string());
            state.set_step(None, window, cx);
            state
        });

        let gate_size_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("Float")
                .default_value(render_settings.gate_size.to_string());
            state.set_step(None, window, cx);
            state
        });

        let line_thickness_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("Float")
                .default_value(render_settings.line_thickness.to_string());
            state.set_step(None, window, cx);
            state
        });

        let corner_radius_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("Float")
                .default_value(render_settings.corner_radius.to_string());
            state.set_step(None, window, cx);
            state
        });

        let row_gap_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("Float")
                .default_value(render_settings.row_gap.to_string());
            state.set_step(None, window, cx);
            state
        });

        let column_gap_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("Float")
                .default_value(render_settings.column_gap.to_string());
            state.set_step(None, window, cx);
            state
        });

        let _subscriptions = vec![
            cx.subscribe_in(&num_qubits_input, window, Self::on_input_event),
            cx.subscribe_in(&num_qubits_input, window, Self::on_number_input_event),
            cx.subscribe_in(&gate_size_input, window, Self::on_input_event),
            cx.subscribe_in(&gate_size_input, window, Self::on_number_input_event),
            cx.subscribe_in(&line_thickness_input, window, Self::on_input_event),
            cx.subscribe_in(&line_thickness_input, window, Self::on_number_input_event),
            cx.subscribe_in(&corner_radius_input, window, Self::on_input_event),
            cx.subscribe_in(&corner_radius_input, window, Self::on_number_input_event),
            cx.subscribe_in(&row_gap_input, window, Self::on_input_event),
            cx.subscribe_in(&row_gap_input, window, Self::on_number_input_event),
            cx.subscribe_in(&column_gap_input, window, Self::on_input_event),
            cx.subscribe_in(&column_gap_input, window, Self::on_number_input_event),
        ];
        
        Self {
            circuit: circuit,
            num_qubits_input: num_qubits_input,
            gate_size_input: gate_size_input,
            line_thickness_input: line_thickness_input,
            corner_radius_input: corner_radius_input,
            row_gap_input: row_gap_input,
            column_gap_input: column_gap_input,
            _subscriptions: _subscriptions,
        }
    }

    pub(crate) fn refresh_values(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            self.num_qubits_input.clone(),
            self.gate_size_input.clone(),
            self.line_thickness_input.clone(),
            self.corner_radius_input.clone(),
            self.row_gap_input.clone(),
            self.column_gap_input.clone(),
        ] {
            self.update_strings(&input, window, cx);
        }
    }

    // --- Input handlers ---
    // 
    fn update_strings(&mut self, state: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>){
        state.update(cx, |input, cx| {
            if state == &self.num_qubits_input {
                input.set_value(self.circuit.read(cx).document().rows().to_string(), window, cx);
            } else if state == &self.gate_size_input {
                input.set_value(self.circuit.read(cx).document().render_settings.gate_size.to_string(), window, cx);
            } else if state == &self.line_thickness_input {
                input.set_value(self.circuit.read(cx).document().render_settings.line_thickness.to_string(), window, cx);
            } else if state == &self.corner_radius_input {
                input.set_value(self.circuit.read(cx).document().render_settings.corner_radius.to_string(), window, cx);
            } else if state == &self.row_gap_input {
                input.set_value(self.circuit.read(cx).document().render_settings.row_gap.to_string(), window, cx);
            } else if state == &self.column_gap_input {
                input.set_value(self.circuit.read(cx).document().render_settings.column_gap.to_string(), window, cx);
            }
        });
    }

    /// Reacts to text changes and Enter key in the row-count input.
    fn on_input_event(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let text = state.read(cx).value();
                println!("Change: {}", text);
            }
            InputEvent::PressEnter { secondary, .. } => {
                let text = state.read(cx).value();
                if let Ok(value_float) = text.parse::<f32>() {
                    let value_int = value_float as i64;
                    if state == &self.num_qubits_input {
                        self.circuit.update(cx, |circuit, cx| {
                            circuit.set_rows(value_int);
                            cx.notify();
                        });
                    } else if state == &self.gate_size_input {
                        self.circuit.update(cx, |circuit, cx| {
                            println!("Gate Size: {value_float}");
                            circuit.render_settings_mut().set_gate_size(value_float);
                            cx.notify();
                        });
                    } else if state == &self.line_thickness_input {
                        self.circuit.update(cx, |circuit, cx| {
                            circuit.render_settings_mut().set_line_thickness(value_float);
                            cx.notify();
                        });
                    } else if state == &self.corner_radius_input {
                        self.circuit.update(cx, |circuit, cx| {
                            circuit.render_settings_mut().set_corner_radius(value_float);
                            cx.notify();
                        });
                    } else if state == &self.row_gap_input {
                        self.circuit.update(cx, |circuit, cx| {
                            circuit.render_settings_mut().set_row_gap(value_float);
                            cx.notify();
                        });
                    } else if state == &self.column_gap_input {
                        self.circuit.update(cx, |circuit, cx| {
                            circuit.render_settings_mut().set_column_gap(value_float);
                            cx.notify();
                        });
                    }
                    
                }
                self.update_strings(state, window, cx);
                println!("PressEnter secondary: {}", secondary)
            }
            InputEvent::Focus => println!("Focus"),
            InputEvent::Blur => println!("Blur"),
        }
    }

    /// Handles increment/decrement from the NumberInput step buttons.
    fn on_number_input_event(
        &mut self,
        state: &Entity<InputState>,
        event: &NumberInputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NumberInputEvent::Step(step_action) => {
                self.circuit.update(cx, |circuit, cx| {
                    match step_action {
                        StepAction::Decrement => {
                            if state == &self.num_qubits_input {
                                circuit.decrease_rows();
                            } else if state == &self.gate_size_input {
                                circuit.render_settings_mut().decrease_gate_size();
                            } else if state == &self.line_thickness_input {
                                circuit.render_settings_mut().decrease_line_thickness();
                            } else if state == &self.corner_radius_input {
                                circuit.render_settings_mut().decrease_corner_radius();
                            } else if state == &self.row_gap_input {
                                circuit.render_settings_mut().decrease_row_gap();
                            } else if state == &self.column_gap_input {
                                circuit.render_settings_mut().decrease_column_gap();
                            }
                        }
                        StepAction::Increment => {
                            if state == &self.num_qubits_input {
                                circuit.increase_rows();
                            } else if state == &self.gate_size_input {
                                circuit.render_settings_mut().increase_gate_size();
                            } else if state == &self.line_thickness_input {
                                circuit.render_settings_mut().increase_line_thickness();
                            } else if state == &self.corner_radius_input {
                                circuit.render_settings_mut().increase_corner_radius();
                            } else if state == &self.row_gap_input {
                                circuit.render_settings_mut().increase_row_gap();
                            } else if state == &self.column_gap_input {
                                circuit.render_settings_mut().increase_column_gap();
                            }
                        },
                    }
                    cx.notify();
                });
                self.update_strings(state, window, cx);
            }
        }
    }  
}

// --- Focusable ---

impl Focusable for CircuitSettingsView {
    fn focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        self.num_qubits_input.focus_handle(cx)
    }
}

// --- Render ---

impl Render for CircuitSettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notice = self.circuit.read(cx).resize_notice().cloned();

        v_flex()
            .p_2()
            .gap_2()
            .size_full()
            .items_center()
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .child("Number of qubits")
            )
            .child(
                h_flex()
                    .justify_center()
                    .min_w(dimensions::NUMBER_INPUT_WIDTH)
                    .child(NumberInput::new(&self.num_qubits_input).small())
            )
            .children(notice.map(|text| {
                div().w_full().text_sm().text_color(red()).child(text)
            }))
            .child(Separator::horizontal().w_full().pt_2())
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .child("Gate Size")
            )
            .child(
                h_flex()
                    .justify_center()
                    .min_w(dimensions::NUMBER_INPUT_WIDTH)
                    .child(NumberInput::new(&self.gate_size_input).small())
            )
            .child(Separator::horizontal().w_full().pt_2())
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .child("Line thickness")
            )
            .child(
                h_flex()
                    .justify_center()
                    .min_w(dimensions::NUMBER_INPUT_WIDTH)
                    .child(NumberInput::new(&self.line_thickness_input).small())
            )
            .child(Separator::horizontal().w_full().pt_2())
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .child("Corner radius")
            )
            .child(
                h_flex()
                    .justify_center()
                    .min_w(dimensions::NUMBER_INPUT_WIDTH)
                    .child(NumberInput::new(&self.corner_radius_input).small())
            )
            .child(Separator::horizontal().w_full().pt_2())
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .child("Row gap")
            )
            .child(
                h_flex()
                    .justify_center()
                    .min_w(dimensions::NUMBER_INPUT_WIDTH)
                    .child(NumberInput::new(&self.row_gap_input).small())
            )
            .child(Separator::horizontal().w_full().pt_2())
            .child(
                h_flex()
                    .w_full()
                    .justify_start()
                    .child("Column gap")
            )
            .child(
                h_flex()
                    .justify_center()
                    .min_w(dimensions::NUMBER_INPUT_WIDTH)
                    .child(NumberInput::new(&self.column_gap_input).small())
            )
    }
}
