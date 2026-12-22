use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::component::{
    ActiveTheme, Sizable,
    input::{InputState, InputEvent, Input},
    Disableable, Selectable,
    separator::Separator,
    scroll::ScrollableElement,
    switch::Switch,
    button::*,
    v_flex, h_flex,
};
use crate::models::{Circuit, CnotRole};
use crate::utils::{ConnectionStyle, GateId, GateType, MeterOutput, ResultStyle, SwapStyle};

mod lines;

#[allow(dead_code)]
/// View for configuring properties of a selected gate.
pub struct GateSettingsView {
    // Models
    circuit: Entity<Circuit>,

    // Inpuyt Entities
    label_input: Entity<InputState>,
    connector_label_input: Entity<InputState>,
    synced_connector: Option<(GateId, String)>,
    title_input: Entity<InputState>,
    /// The slice and title last pushed into `title_input`.
    synced_title: Option<(GateId, String)>,

    // Private fields
    /// Transient inspector options, ordered Control then Target.
    cnot_multiple: [bool; 2],
    controls_multiple: bool,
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

        let synced_connector = Self::connector_label(&circuit, cx);
        let connector_label_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional")
                .default_value(synced_connector.as_ref().map(|(_, label)| label.clone()).unwrap_or_default())
        });
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Optional"));
        let _subscriptions = vec![
            cx.subscribe_in(&title_input, window, Self::on_input_event),
            cx.subscribe_in(&connector_label_input, window, Self::on_input_event),
            cx.subscribe_in(&label_input, window, Self::on_input_event),
            cx.observe_in(&circuit, window, |this, _circuit, window, cx| {
                this.update_strings(window, cx);
                this.update_title(window, cx);
                cx.notify()
            }),
        ];

        let mut view = Self {
            title_input,
            synced_title: None,
            circuit: circuit,
            label_input,
            connector_label_input,
            synced_connector,
            cnot_multiple: [false; 2],
            controls_multiple: false,
            synced,
            _subsciptions: _subscriptions,
         };
        view.update_title(window, cx);
        view
     }

    fn connector_label(circuit: &Entity<Circuit>, cx: &App) -> Option<(GateId, String)> {
        circuit.read(cx).selected_gate().filter(|gate| gate.has_connector())
            .map(|gate| (gate.id(), gate.connector_label().to_string()))
    }

     /// Reset the label field when the selected gate or its stored label changed.
     /// Other `Circuit` notifications leave unsaved typing alone.
     fn update_strings(&mut self, window: &mut Window, cx: &mut Context<Self>){
        let current = self.circuit.read(cx)
            .selected_gate()
            .map(|gate| (gate.id(), gate.label.clone()));
        let current_connector = Self::connector_label(&self.circuit, cx);
        if current_connector != self.synced_connector {
            let label = current_connector.as_ref().map(|(_, label)| label.clone()).unwrap_or_default();
            self.synced_connector = current_connector;
            self.connector_label_input.update(cx, |input, cx| {
                input.set_value(label, window, cx);
            });
        }
        if current == self.synced {
            return;
        }
        if current.as_ref().map(|(id, _)| id) != self.synced.as_ref().map(|(id, _)| id) {
            self.cnot_multiple = [false; 2];
            self.controls_multiple = false;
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

     fn commit_connector_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
         let text = self.connector_label_input.read(cx).value();
         if self.synced_connector.is_some() && Self::connector_label(&self.circuit, cx) == self.synced_connector {
             self.circuit.update(cx, |circuit, cx| {
                 circuit.set_selected_connector_label(text.as_ref());
                 cx.notify();
             });
         }
         self.update_strings(window, cx);
         let label = self.synced_connector.as_ref().map(|(_, label)| label.as_str()).unwrap_or_default();
         if self.connector_label_input.read(cx).value().as_ref() != label {
             let label = label.to_string();
             self.connector_label_input.update(cx, |input, cx| input.set_value(label, window, cx));
         }
     }

     /// Commit text fields on Enter or blur.
     fn on_input_event(
         &mut self,
         state: &Entity<InputState>,
         event: &InputEvent,
         window: &mut Window,
         cx: &mut Context<Self>,
     ) {
         match event {
             InputEvent::Change => {},
             InputEvent::Focus => {},
             InputEvent::PressEnter { .. } | InputEvent::Blur => {
                 if state == &self.label_input {
                     self.commit_label(window, cx);
                 } else if state == &self.title_input {
                     self.commit_title(window, cx);
                 } else if state == &self.connector_label_input {
                     self.commit_connector_label(window, cx);
                 }
             },
         }

     }

     /// A numbered picker for each role, with independent multiple selection.
     fn render_cnot_operands(&mut self, notice: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement {
         let circuit = self.circuit.read(cx);
         let gate = circuit.selected_gate().unwrap();
         let gate_id = gate.id();
         let (controls, targets) = gate.cnot_wires();
         let counts = [controls.len(), targets.len()];
         let show_swap = counts == [1, 1];
         let available = circuit.cnot_role_choices().unwrap();

         // Loading, reselecting or restoring a multi-wire gate must expose all
         // its operands immediately. Turning the switch off never drops wires.
         for (enabled, count) in self.cnot_multiple.iter_mut().zip(counts) {
             *enabled |= count > 1;
         }
         let modes = self.cnot_multiple;
         let groups = [("Control", CnotRole::Control), ("Target", CnotRole::Target)]
             .into_iter()
             .enumerate()
             .map(|(index, (name, role))| {
                 let multiple = modes[index];
                 let locked = counts[index] > 1;
                 let buttons = available.roles().iter().copied().enumerate().map(|(wire, selected)| {
                     let reason = available.disabled_reason(wire, role, multiple);
                     let required = available.is_required(wire, role, multiple);
                     Button::new((name, wire))
                         .label(wire.to_string())
                         .selected(selected == Some(role))
                         .disabled(reason.is_some())
                         .when_some(reason, |button, reason| button.tooltip(reason))
                         .when(required, |button| button.tooltip(format!("At least one {} wire is required.", name.to_lowercase())))
                         .on_click(cx.listener(move |this, _, _, cx| {
                             if required {
                                 cx.stop_propagation();
                                 return;
                             }
                             this.circuit.update(cx, |circuit, cx| {
                                 if circuit.is_selected(gate_id) && this.cnot_multiple[index] == multiple {
                                     circuit.pick_selected_cnot_wire(wire, role, multiple);
                                     cx.notify();
                                 }
                             });
                             cx.stop_propagation();
                         }))
                 }).collect::<Vec<_>>();

                 v_flex()
                     .w_full()
                     .gap_1()
                     .child(
                         h_flex()
                             .justify_between()
                             .gap_2()
                             .child(name)
                             .child(
                                 Switch::new(("cnot-multiple", index))
                                     .small()
                                     .label("Allow multiple")
                                     .accessibility_label(format!("Allow multiple {} wires", name.to_lowercase()))
                                     .checked(multiple)
                                     .disabled(locked)
                                     .when(locked, |switch| switch.tooltip("Deselect extras to return to single selection."))
                                     .on_click(cx.listener(move |this, enabled: &bool, _, cx| {
                                         if this.circuit.read(cx).is_selected(gate_id) {
                                             this.cnot_multiple[index] = *enabled;
                                             cx.notify();
                                         }
                                     })),
                             ),
                     )
                     .child(
                         div()
                             .id(("cnot-wires-scroll", index))
                             .w_full()
                             .min_w_0()
                             .flex()
                             .child(
                                 ButtonGroup::new(("cnot-wires", index))
                                     .small()
                                     .compact()
                                     .outline()
                                     .flex_none()
                                     .children(buttons),
                             )
                             .overflow_x_scrollbar(),
                     )
             });
         v_flex()
             .w_full()
             .gap_2()
             .children(groups)
             .children(notice.map(|text| {
                 div().w_full().text_sm().text_color(cx.theme().red).child(text)
             }))
             .when(show_swap, |picker| picker.child(
                 Button::new("swap-operands")
                     .small()
                     .label("Swap control and target")
                     .on_click(cx.listener(move |this, _, _, cx| {
                         this.circuit.update(cx, |circuit, cx| {
                             if circuit.is_selected(gate_id) {
                                 circuit.swap_selected_operands();
                                 cx.notify();
                             }
                         });
                         cx.stop_propagation();
                     })),
             ))
     }

     /// A numbered picker for each end of a SWAP, CZ or controlled phase.
     /// Choosing the other end's wire exchanges them. A SWAP also picks its style
     /// and a controlled phase's ends are Control and Target.
     fn render_pair_operands(&mut self, notice: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement {
         let circuit = self.circuit.read(cx);
         let gate = circuit.selected_gate().unwrap();
         let gate_id = gate.id();
         let wires = gate.pair_wires();
         let is_swap = *gate.operation() == GateType::Swap;
         let is_interaction = gate.operation().is_interaction_rotation();
         let rows = circuit.document().rows();
         let style = gate.swap_style();
         // Only a SWAP has a style.
         let style_picker = is_swap.then(|| v_flex()
             .w_full()
             .gap_1()
             .child("Style")
             .child(
                 ButtonGroup::new("swap-style")
                     .small()
                     .compact()
                     .outline()
                     .children([("Cross", SwapStyle::Cross), ("Crossing wires", SwapStyle::Crossing)].map(|(name, option)| {
                         let reason = circuit.swap_style_disabled_reason(option);
                         Button::new(name)
                             .label(name)
                             .selected(style == option)
                             .disabled(reason.is_some())
                             .when_some(reason, |button, reason| button.tooltip(reason))
                             .on_click(cx.listener(move |this, _, _, cx| {
                                 this.circuit.update(cx, |circuit, cx| {
                                     if circuit.is_selected(gate_id) {
                                         circuit.set_selected_swap_style(option);
                                         cx.notify();
                                     }
                                 });
                                 cx.stop_propagation();
                             }))
                     })),
             ));
         let connection_style_picker = is_interaction.then(|| v_flex()
             .w_full()
             .gap_1()
             .child("Style")
             .child(
                 ButtonGroup::new("connection-style")
                     .small()
                     .compact()
                     .outline()
                     .children([("Wire breaks", ConnectionStyle::WireBreaks), ("Connection markers", ConnectionStyle::ConnectionMarkers)].map(|(name, option)| {
                         Button::new(name)
                             .label(name)
                             .selected(gate.connection_style() == option)
                             .on_click(cx.listener(move |this, _, _, cx| {
                                 this.circuit.update(cx, |circuit, cx| {
                                     if circuit.is_selected(gate_id) {
                                         circuit.set_selected_connection_style(option);
                                         cx.notify();
                                     }
                                 });
                                 cx.stop_propagation();
                             }))
                     })),
             ));
         // A controlled phase's wires have roles: the first is the control.
         let names = if *gate.operation() == GateType::ControlledPhase { ["Control", "Target"] } else { ["First wire", "Second wire"] };
         let groups = names.into_iter().enumerate().map(|(end, name)| {
             let buttons = (0..rows).map(|wire| {
                 let reason = circuit.pair_pick_disabled_reason(end, wire);
                 Button::new((name, wire))
                     .label(wire.to_string())
                     .selected(wires[end] == wire)
                     .disabled(reason.is_some())
                     .when_some(reason, |button, reason| button.tooltip(reason))
                     .on_click(cx.listener(move |this, _, _, cx| {
                         this.circuit.update(cx, |circuit, cx| {
                             if circuit.is_selected(gate_id) {
                                 circuit.pick_selected_pair_wire(end, wire);
                                 cx.notify();
                             }
                         });
                         cx.stop_propagation();
                     }))
             }).collect::<Vec<_>>();
             v_flex()
                 .w_full()
                 .gap_1()
                 .child(name)
                 .child(
                     div()
                         .id(("swap-wires-scroll", end))
                         .w_full()
                         .min_w_0()
                         .flex()
                         .child(
                             ButtonGroup::new(("swap-wires", end))
                                 .small()
                                 .compact()
                                 .outline()
                                 .flex_none()
                                 .children(buttons),
                         )
                         .overflow_x_scrollbar(),
                 )
         }).collect::<Vec<_>>();
         v_flex()
             .w_full()
             .gap_2()
             .children(style_picker)
             .children(connection_style_picker)
             .children(groups)
             .children(notice.map(|text| {
                 div().w_full().text_sm().text_color(cx.theme().red).child(text)
             }))
     }

     fn render_block_operands(&mut self, notice: Option<SharedString>, cx: &mut Context<Self>) -> impl IntoElement {
         let circuit = self.circuit.read(cx);
         let gate = circuit.selected_gate().unwrap();
         let gate_id = gate.id();
         let mut selected = vec![false; circuit.document().rows()];
         for &wire in gate.operands() { selected[wire] = true; }
         let available = circuit.block_wire_choices().unwrap();
         let selected_count = selected.iter().filter(|&&x| x).count();
         let style = gate.connection_style();
         let buttons = selected.iter().enumerate().map(|(wire, &is_selected)| {
             let condition_reason = circuit.block_wire_condition_reason(wire);
             let reason = if is_selected && selected_count <= 2 {
                 Some(SharedString::from("A block must connect at least two wires."))
             } else if !is_selected && !available[wire] {
                 Some(SharedString::from("That would cross another gate in this column. Move or delete it first."))
             } else { condition_reason };
             Button::new(("block-wire", wire)).label(wire.to_string()).selected(is_selected)
                 .disabled(reason.is_some()).when_some(reason, |button, reason| button.tooltip(reason))
                 .on_click(cx.listener(move |this, _, _, cx| {
                     this.circuit.update(cx, |circuit, cx| { if circuit.is_selected(gate_id) { circuit.pick_selected_block_wire(wire); cx.notify(); } });
                     cx.stop_propagation();
                 }))
         }).collect::<Vec<_>>();
         v_flex().w_full().gap_2()
             .child("Connected wires")
             .child(div().w_full().min_w_0().flex().child(ButtonGroup::new("block-wires").small().compact().outline().flex_none().children(buttons)).overflow_x_scrollbar())
             .child("Style")
             .child(ButtonGroup::new("block-style").small().compact().outline().children([("Wire breaks", ConnectionStyle::WireBreaks), ("Connection markers", ConnectionStyle::ConnectionMarkers)].map(|(name, option)| Button::new(name).label(name).selected(style == option).on_click(cx.listener(move |this, _, _, cx| {
                 this.circuit.update(cx, |circuit, cx| { if circuit.is_selected(gate_id) { circuit.set_selected_connection_style(option); cx.notify(); } }); cx.stop_propagation();
             })))))
             .child(self.render_label_controls(gate.render_latex, cx))
             .children(notice.map(|text| div().w_full().text_sm().text_color(cx.theme().red).child(text)))
     }

    /// Where the selected measurement sends its result: nowhere, or another wire.
    fn render_result_wire(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let circuit = self.circuit.read(cx);
        let gate = circuit.selected_gate().expect("a gate is selected");
        let (gate_id, measured, current) = (gate.id(), gate.operands()[0], gate.result_wire());
        let options: Vec<(usize, Option<SharedString>)> = (0..circuit.document().rows())
            .filter(|&wire| wire != measured)
            .map(|wire| (wire, circuit.result_wire_disabled_reason(wire)))
            .collect();
        let none = Button::new("result-wire-none").label("None").selected(current.is_none()).on_click(cx.listener(move |this, _, _, cx| {
            this.route_result(gate_id, None, cx);
            cx.stop_propagation();
        }));
        let wires = options.into_iter().map(|(wire, reason)| {
            Button::new(("result-wire", wire))
                .label(wire.to_string())
                .selected(current == Some(wire))
                .disabled(reason.is_some() && current != Some(wire))
                .when_some(reason, |button, reason| button.tooltip(reason))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.route_result(gate_id, Some(wire), cx);
                    cx.stop_propagation();
                }))
        }).collect::<Vec<_>>();
        v_flex().w_full().gap_1()
            .child("Result wire")
            .child(div().id("result-wire-scroll").w_full().min_w_0().flex()
                .child(ButtonGroup::new("result-wires").small().compact().outline().flex_none().child(none).children(wires))
                .overflow_x_scrollbar())
    }

    /// How a routed measurement's connector ends on its destination wire.
    fn render_result_style(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let gate = self.circuit.read(cx).selected_gate().expect("a gate is selected");
        let (gate_id, style) = (gate.id(), gate.result_style());
        v_flex().w_full().gap_1()
            .child("Connector end")
            .child(ButtonGroup::new("result-style").small().compact().outline()
                .children([("Arrow", "result-style-arrow", ResultStyle::Arrow), ("Join", "result-style-join", ResultStyle::Join)].map(|(name, id, option)| {
                    Button::new(id)
                        .label(name)
                        .selected(style == option)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.circuit.update(cx, |circuit, cx| {
                                if circuit.is_selected(gate_id) {
                                    circuit.set_selected_result_style(option);
                                    cx.notify();
                                }
                            });
                            cx.stop_propagation();
                        }))
                })))
    }

    /// What the wire does after the meter: stay quantum, turn classical, or end.
    fn render_meter_output(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let circuit = self.circuit.read(cx);
        let gate = circuit.selected_gate().expect("a gate is selected");
        let (gate_id, current) = (gate.id(), gate.meter_output());
        let options = [
            ("Quantum", "meter-output-quantum", MeterOutput::Quantum),
            ("Classical", "meter-output-classical", MeterOutput::Classical),
            ("End wire", "meter-output-end", MeterOutput::End),
        ];
        let reasons: Vec<_> = options.iter().map(|&(_, _, option)| (option != current).then(|| circuit.meter_output_disabled_reason(option)).flatten()).collect();
        let shown = reasons.iter().flatten().next().cloned();
        let buttons = options.into_iter().zip(reasons).map(|((name, id, option), reason)| {
            Button::new(id)
                .label(name)
                .selected(current == option)
                .disabled(reason.is_some())
                .when_some(reason, |button, reason| button.tooltip(reason))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.circuit.update(cx, |circuit, cx| {
                        if circuit.is_selected(gate_id) {
                            circuit.set_selected_meter_output(option);
                            cx.notify();
                        }
                    });
                    cx.stop_propagation();
                }))
        });
        v_flex().w_full().gap_1()
            .child("Wire after the meter")
            .child(ButtonGroup::new("meter-output").small().compact().outline().children(buttons))
            .children(shown.map(|reason| div().w_full().text_sm().text_color(cx.theme().muted_foreground).child(reason)))
    }

    fn render_condition(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let circuit = self.circuit.read(cx);
        let gate = circuit.selected_gate().expect("a gate is selected");
        let gate_id = gate.id();
        let current = gate.condition_source();
        let none = Button::new("condition-none")
            .label("Unconditional")
            .selected(current.is_none())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_condition(gate_id, None, cx);
                cx.stop_propagation();
            }));
        let candidates = circuit.condition_source_candidates();
        let choices = candidates.iter().copied().enumerate()
            .map(|(index, (source, result_wire, measured_wire, column))| {
                let duplicate = candidates.iter().any(|&(other, wire, _, _)| wire == result_wire && other != source);
                let label = if duplicate {
                    format!("Classical wire {result_wire} (measurement wire {measured_wire}, column {column})")
                } else {
                    format!("Classical wire {result_wire}")
                };
                Button::new(("condition-source", index))
                    .label(label)
                    .tooltip(format!("Measurement on wire {measured_wire}, column {column}"))
                    .selected(current == Some(source))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_condition(gate_id, Some(source), cx);
                        cx.stop_propagation();
                    }))
            }).collect::<Vec<_>>();
        let open = gate.condition_open();
        let obstructed = circuit.obstructed_condition_wires();
        let caption = if open { "Condition (runs when result is 0)" } else { "Condition (runs when result is 1)" };
        v_flex().w_full().gap_1()
            .child(caption)
            .child(div().id("condition-scroll").w_full().min_w_0().flex()
                .child(ButtonGroup::new("condition").small().compact().outline().flex_none()
                    .child(none).children(choices))
                .overflow_x_scrollbar())
            .children(obstructed.into_iter().map(|(wire, reason)| {
                div().w_full().text_sm().text_color(cx.theme().muted_foreground)
                    .child(format!("Classical wire {wire} is not available. {reason}"))
            }))
            .children(current.is_some().then(|| {
                Switch::new("condition-open")
                    .small()
                    .label("Open (acts on 0)")
                    .checked(open)
                    .on_click(cx.listener(move |this, open: &bool, _, cx| {
                        this.circuit.update(cx, |circuit, cx| {
                            if circuit.is_selected(gate_id) {
                                circuit.set_selected_condition_open(*open);
                                cx.notify();
                            }
                        });
                    }))
            }))
    }

    /// A numbered picker for the controls added to the selected gate, in the
    /// manner of a CNOT's, for every gate that takes them.
    fn render_controls(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let circuit = self.circuit.read(cx);
        let gate = circuit.selected_gate().filter(|gate| gate.operation().can_take_controls())?;
        let gate_id = gate.id();
        let held = gate.added_controls().to_vec();
        // These gates already have a wire called the control.
        let title = if matches!(gate.operation(), GateType::CZ | GateType::ControlledPhase) { "Added controls" } else { "Controls" };
        let locked = held.len() > 1;
        self.controls_multiple |= locked;
        let multiple = self.controls_multiple;
        let none = Button::new("control-none").label("None").selected(held.is_empty()).on_click(cx.listener(move |this, _, _, cx| {
            this.pick_control(gate_id, None, multiple, cx);
            cx.stop_propagation();
        }));
        let wires = (0..circuit.document().rows()).map(|wire| {
            let reason = circuit.control_pick_disabled_reason(wire, multiple);
            (wire, reason)
        }).collect::<Vec<_>>();
        let wires = wires.into_iter().map(|(wire, reason)| {
            Button::new(("control-wire", wire))
                .label(wire.to_string())
                .selected(held.contains(&wire))
                .disabled(reason.is_some())
                .when_some(reason, |button, reason| button.tooltip(reason))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.pick_control(gate_id, Some(wire), multiple, cx);
                    cx.stop_propagation();
                }))
        }).collect::<Vec<_>>();
        Some(v_flex().w_full().gap_1()
            .child(h_flex().justify_between().gap_2()
                .child(title)
                .child(Switch::new("controls-multiple")
                    .small()
                    .label("Allow multiple")
                    .accessibility_label("Allow multiple controls")
                    .checked(multiple)
                    .disabled(locked)
                    .when(locked, |switch| switch.tooltip("Deselect extras to return to single selection."))
                    .on_click(cx.listener(move |this, enabled: &bool, _, cx| {
                        if this.circuit.read(cx).is_selected(gate_id) {
                            this.controls_multiple = *enabled;
                            cx.notify();
                        }
                    }))))
            .child(div().id("control-wires-scroll").w_full().min_w_0().flex()
                .child(ButtonGroup::new("control-wires").small().compact().outline().flex_none().child(none).children(wires))
                .overflow_x_scrollbar()))
    }

    fn pick_control(&mut self, gate_id: crate::utils::GateId, wire: Option<usize>, multiple: bool, cx: &mut Context<Self>) {
        self.circuit.update(cx, |circuit, cx| {
            if circuit.is_selected(gate_id) {
                circuit.pick_selected_control(wire, multiple);
                cx.notify();
            }
        });
    }

    /// A filled/open switch for each control dot of the selected gate, by wire.
    fn render_control_states(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let gate = self.circuit.read(cx).selected_gate()?;
        let gate_id = gate.id();
        let mut controls: Vec<(usize, bool)> = gate.control_wires().iter().map(|&wire| (wire, gate.is_open(wire))).collect();
        if controls.is_empty() {
            return None;
        }
        controls.sort_unstable();
        let switches = controls.into_iter().map(|(wire, open)| {
            Switch::new(("control-open", wire))
                .small()
                .label(format!("Wire {wire}"))
                .accessibility_label(format!("Open control on wire {wire}"))
                .checked(open)
                .on_click(cx.listener(move |this, open: &bool, _, cx| {
                    this.circuit.update(cx, |circuit, cx| {
                        if circuit.is_selected(gate_id) {
                            circuit.set_selected_control_open(wire, *open);
                            cx.notify();
                        }
                    });
                }))
        }).collect::<Vec<_>>();
        Some(v_flex().w_full().gap_1()
            .child("Open controls (act on 0)")
            .child(h_flex().w_full().flex_wrap().gap_3().children(switches)))
    }

    fn set_condition(&mut self, gate_id: crate::utils::GateId, source: Option<crate::utils::GateId>, cx: &mut Context<Self>) {
        self.circuit.update(cx, |circuit, cx| {
            if circuit.is_selected(gate_id) {
                circuit.set_selected_condition_source(source);
                cx.notify();
            }
        });
    }

    fn route_result(&mut self, gate_id: crate::utils::GateId, wire: Option<usize>, cx: &mut Context<Self>) {
        self.circuit.update(cx, |circuit, cx| {
            if circuit.is_selected(gate_id) {
                circuit.set_selected_result_wire(wire);
                cx.notify();
            }
        });
    }

    fn render_connector_label(&self, caption: &'static str) -> impl IntoElement {
        v_flex().w_full().gap_1()
            .child(caption)
            .child(Input::new(&self.connector_label_input).cleanable(true))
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
                                     circuit.set_selected_render_latex(checked, cx);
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
        match self.render_line(cx) {
            Some(panel) => panel,
            None => self.render_gate(cx).into_any_element(),
        }
    }
}

impl GateSettingsView {
    fn render_gate(&mut self, cx: &mut Context<Self>) -> Div {

        let circuit = self.circuit.read(cx);
        let Some(selected_gate) = circuit.selected_gate() else {
            let count = circuit.selection_count();
            // Shown if no gate is selected, or several are (they are edited together
            // by copying, cutting, duplicating or deleting, not here).
            return v_flex()
                 .p_2()
                 .gap_2()
                 .size_full()
                 .items_center()
                 .child(if count > 1 {
                     let noun = if circuit.selection_has_line() { "items" } else { "gates" };
                     format!("{count} {noun} selected")
                 } else {
                     "Please select a gate!".to_string()
                 })
                 .children((count > 1).then(|| div().text_sm().child("Copy, cut, duplicate or delete them together.")));
        };
        let render_latex = selected_gate.render_latex;
        let has_result_wire = selected_gate.result_wire().is_some();
        let operation = selected_gate.operation().clone();
        let selected_id = selected_gate.id();
        let notice = circuit.operand_notice().cloned();

        let has_condition = selected_gate.condition_source().is_some();
        let properties = match operation {
            GateType::Measurement => {
                v_flex().w_full().gap_2()
                .child(self.render_result_wire(cx))
                .children(has_result_wire.then(|| self.render_result_style(cx)))
                .children(has_result_wire.then(|| self.render_connector_label("Result label")))
                .child(self.render_meter_output(cx))
                .children(notice.map(|text| div().w_full().text_sm().text_color(cx.theme().red).child(text)))
                .into_any_element()
            }
            GateType::CNOT => self.render_cnot_operands(notice, cx).into_any_element(),
            GateType::Swap | GateType::CZ => self.render_pair_operands(notice, cx).into_any_element(),
            GateType::ControlledPhase | GateType::RXX | GateType::RYY | GateType::RZZ => v_flex()
                .w_full()
                .gap_2()
                .child(self.render_pair_operands(notice, cx))
                .child(self.render_label_controls(render_latex, cx))
                .into_any_element(),
            GateType::MultiQubit => self.render_block_operands(notice, cx).into_any_element(),
            GateType::SingleQubit => v_flex().w_full().gap_2()
                .child(self.render_condition(cx))
                .children(has_condition.then(|| self.render_connector_label("Condition label")))
                .child(self.render_label_controls(render_latex, cx))
                .children(notice.map(|text| div().w_full().text_sm().text_color(cx.theme().red).child(text)))
                .into_any_element(),
            GateType::Reset => v_flex().w_full().gap_2()
                .child(self.render_label_controls(render_latex, cx))
                .children(notice.map(|text| div().w_full().text_sm().text_color(cx.theme().red).child(text)))
                .into_any_element(),
            _ => self.render_label_controls(render_latex, cx).into_any_element(),
        };

        // A plain box has nothing else about wires, so its controls come first.
        let controls = v_flex().w_full().gap_2()
            .children(self.render_controls(cx))
            .children(self.render_control_states(cx));
        let (above, below) = if operation == GateType::SingleQubit { (Some(controls), None) } else { (None, Some(controls)) };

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
            .children(above)
            .child(properties)
            .children(below)
            .children((operation != GateType::SingleQubit && operation.can_be_conditioned()).then(|| {
                v_flex().w_full().gap_2()
                    .child(self.render_condition(cx))
                    .children(has_condition.then(|| self.render_connector_label("Condition label")))
            }))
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
