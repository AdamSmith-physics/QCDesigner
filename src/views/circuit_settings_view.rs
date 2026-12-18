use gpui_kit::*;
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, IndexPath, Sizable, separator::Separator, h_flex, input::{InputEvent, InputState, NumberInput, NumberInputEvent, StepAction, Input}, switch::Switch, button::*, scroll::ScrollableElement, v_flex,
};
use gpui_kit::component::{Disableable, Selectable};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::searchable_list::{SearchableGroup, SearchableListDelegate, SearchableListItem, SearchableVec};
use gpui_kit::prelude::FluentBuilder;
use crate::{fonts, models::Circuit};
use crate::utils::dimensions;

// --- end of imports ---

/// One family in the text font chooser. The value is the family name that is
/// saved in the document; the label is what the menu shows.
#[derive(Clone)]
struct FontChoice {
    family: String,
    label: SharedString,
}

impl SearchableListItem for FontChoice {
    type Value = String;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &String {
        &self.family
    }
}

/// The text font chooser's list. Search, selection and group-aware indexing are
/// those of the inner `SearchableVec`; this wrapper only changes how the list is
/// drawn: section headings get a rule and muted small semibold type, and rows are
/// indented under their heading with their own check mark.
struct FontSections(SearchableVec<SearchableGroup<FontChoice>>);

impl FontSections {
    fn new(groups: Vec<SearchableGroup<FontChoice>>) -> Self {
        Self(SearchableVec::new(groups))
    }
}

impl SearchableListDelegate for FontSections {
    type Item = FontChoice;

    fn sections_count(&self, cx: &App) -> usize {
        self.0.sections_count(cx)
    }

    fn items_count(&self, section: usize) -> usize {
        self.0.items_count(section)
    }

    fn item(&self, ix: IndexPath) -> Option<&FontChoice> {
        self.0.item(ix)
    }

    fn position<V>(&self, value: &V) -> Option<IndexPath>
    where
        Self::Item: SearchableListItem<Value = V>,
        V: PartialEq,
    {
        self.0.position(value)
    }

    fn perform_search(&mut self, query: &str, window: &mut Window, cx: &mut App) -> Task<()> {
        self.0.perform_search(query, window, cx)
    }

    fn render_section_header(&self, section: usize, _window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        // The inner delegate supplies the title element; it is the only heading source.
        #[allow(deprecated)]
        let title = self.0.section(section)?;
        Some(
            div()
                .w_full()
                // The list measures section 0's header once and gives every header
                // that height, so all headings must be laid out identically; margin
                // or padding that differs per section is clipped or shifts the text.
                .px_2()
                .pt_3()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().muted_foreground)
                .child(title)
                .into_any_element(),
        )
    }

    fn render_item(&self, _ix: IndexPath, item: &FontChoice, checked: bool, _window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
        Some(
            h_flex()
                .w_full()
                .min_w_0()
                .justify_between()
                .gap_x_1()
                .pl_4()
                .child(div().min_w_0().truncate().child(item.title()))
                .when(checked, |row| row.child(Icon::new(IconName::Check).small()))
                .into_any_element(),
        )
    }
}

/// The text font chooser's sections, each a titled group of items, and the
/// family to select for the saved name. See `fonts::chooser_sections`.
fn font_groups(families: &fonts::ChooserFamilies, saved: &str) -> (Vec<SearchableGroup<FontChoice>>, String) {
    let (sections, selected) = fonts::chooser_sections(families, saved);
    let groups = sections
        .into_iter()
        .map(|(title, entries)| {
            SearchableGroup::new(title)
                .items(entries.into_iter().map(|(family, label)| FontChoice { family, label: label.into() }))
        })
        .collect();
    (groups, selected)
}

/// The math font chooser's items, one per bundled math font, and the value to
/// select: the saved name when it is bundled, otherwise the default. An unknown
/// name stays in the document and is explained by a notice under the control.
fn math_font_choices(saved: &str) -> (Vec<FontChoice>, String) {
    let choices = fonts::math_fonts()
        .iter()
        .map(|font| FontChoice { family: font.family.to_string(), label: font.label.into() })
        .collect();
    (choices, fonts::math_font(saved).family.to_string())
}

/// View for editing global circuit properties (row count, etc.).
pub struct CircuitSettingsView {
    // Models
    circuit: Entity<Circuit>,

    // Input Entities
    num_qubits_input: Entity<InputState>,
    gate_size_input: Entity<InputState>,
    gate_label_font_size_input: Entity<InputState>,
    line_thickness_input: Entity<InputState>,
    corner_radius_input: Entity<InputState>,
    row_gap_input: Entity<InputState>,
    column_gap_input: Entity<InputState>,
    wire_label_input: Entity<InputState>,
    text_font_select: Entity<SelectState<FontSections>>,
    math_font_select: Entity<SelectState<SearchableVec<FontChoice>>>,
    /// Families for the text font chooser, read once when the view is built.
    font_families: fonts::ChooserFamilies,
    selected_wire: usize,
    wire_latex: bool,
    wire_synced: Option<(usize, String, bool)>,
    /// Set by a wire-label click; consumed by the next render of this view,
    /// which only runs once the view is mounted in the visible tab.
    pending_wire_focus: bool,

     // Subscriptions
     _subscriptions: Vec<Subscription>,
}

impl CircuitSettingsView {
    pub fn new(circuit: Entity<Circuit>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&circuit, window, |this, _entity, window, cx| {
            this.update_wire_label(window, cx);
            cx.notify()
        }).detach();

        let render_settings = circuit.read(cx).document().render_settings;
        let initial_wire_label = circuit.read(cx).document().wire_label(0).cloned().unwrap_or_default();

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

        let gate_label_font_size_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("Float")
                .default_value(render_settings.gate_label_font_size().to_string());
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

        let wire_label_input = cx.new(|cx| InputState::new(window, cx).placeholder("Wire label").default_value(initial_wire_label.text.clone()));

        let font_families = fonts::chooser_families(&cx.text_system());
        let saved_font = render_settings_font(circuit.read(cx));
        let text_font_select = cx.new(|cx| {
            let (groups, selected) = font_groups(&font_families, &saved_font);
            let mut state = SelectState::new(FontSections::new(groups), None, window, cx);
            state.set_selected_value(&selected, window, cx);
            state
        });
        let saved_math_font = circuit.read(cx).document().math_font().to_string();
        let math_font_select = cx.new(|cx| {
            let (choices, selected) = math_font_choices(&saved_math_font);
            let mut state = SelectState::new(SearchableVec::new(choices), None, window, cx);
            state.set_selected_value(&selected, window, cx);
            state
        });

        let _subscriptions = vec![
            cx.subscribe_in(&wire_label_input, window, Self::on_wire_label_event),
            cx.subscribe_in(&text_font_select, window, Self::on_text_font_event),
            cx.subscribe_in(&math_font_select, window, Self::on_math_font_event),
            cx.subscribe_in(&num_qubits_input, window, Self::on_input_event),
            cx.subscribe_in(&num_qubits_input, window, Self::on_number_input_event),
            cx.subscribe_in(&gate_size_input, window, Self::on_input_event),
            cx.subscribe_in(&gate_size_input, window, Self::on_number_input_event),
            cx.subscribe_in(&gate_label_font_size_input, window, Self::on_input_event),
            cx.subscribe_in(&gate_label_font_size_input, window, Self::on_number_input_event),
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
            gate_label_font_size_input,
            line_thickness_input: line_thickness_input,
            corner_radius_input: corner_radius_input,
            row_gap_input: row_gap_input,
            column_gap_input: column_gap_input,
            wire_label_input,
            text_font_select,
            math_font_select,
            font_families,
            selected_wire: 0,
            wire_latex: initial_wire_label.render_latex,
            wire_synced: Some((0, initial_wire_label.text, initial_wire_label.render_latex)),
            pending_wire_focus: false,
            _subscriptions: _subscriptions,
        }
    }

    pub(crate) fn refresh_values(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            self.num_qubits_input.clone(),
            self.gate_size_input.clone(),
            self.gate_label_font_size_input.clone(),
            self.line_thickness_input.clone(),
            self.corner_radius_input.clone(),
            self.row_gap_input.clone(),
            self.column_gap_input.clone(),
        ] {
            self.update_strings(&input, window, cx);
        }
        self.sync_text_font(window, cx);
        self.sync_math_font(window, cx);
    }

    /// Shows the document's math font, which undo, redo and opening a project can change.
    fn sync_math_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self.circuit.read(cx).document().math_font().to_string();
        let (choices, selected) = math_font_choices(&saved);
        if self.math_font_select.read(cx).selected_value().is_some_and(|value| *value == selected) {
            return;
        }
        self.math_font_select.update(cx, |select, cx| {
            select.set_items(SearchableVec::new(choices), window, cx);
            select.set_selected_value(&selected, window, cx);
        });
    }

    fn on_math_font_event(
        &mut self,
        _state: &Entity<SelectState<SearchableVec<FontChoice>>>,
        event: &SelectEvent<SearchableVec<FontChoice>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SelectEvent::Confirm(Some(family)) = event else { return };
        self.circuit.update(cx, |circuit, cx| {
            circuit.set_math_font(family, cx);
            cx.notify();
        });
    }

    /// Shows the document's text font, which undo, redo and opening a project can change.
    fn sync_text_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = render_settings_font(self.circuit.read(cx));
        let (groups, selected) = font_groups(&self.font_families, &saved);
        if self.text_font_select.read(cx).selected_value().is_some_and(|value| *value == selected) {
            return;
        }
        self.text_font_select.update(cx, |select, cx| {
            select.set_items(FontSections::new(groups), window, cx);
            select.set_selected_value(&selected, window, cx);
        });
    }

    fn on_text_font_event(
        &mut self,
        _state: &Entity<SelectState<FontSections>>,
        event: &SelectEvent<FontSections>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SelectEvent::Confirm(Some(family)) = event else { return };
        self.circuit.update(cx, |circuit, cx| {
            circuit.set_text_font(family, cx);
            cx.notify();
        });
    }

    // --- Input handlers ---
    // 
    fn update_strings(&mut self, state: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>){
        state.update(cx, |input, cx| {
            if state == &self.num_qubits_input {
                input.set_value(self.circuit.read(cx).document().rows().to_string(), window, cx);
            } else if state == &self.gate_size_input {
                input.set_value(self.circuit.read(cx).document().render_settings.gate_size.to_string(), window, cx);
            } else if state == &self.gate_label_font_size_input {
                input.set_value(self.circuit.read(cx).document().render_settings.gate_label_font_size().to_string(), window, cx);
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

    pub(crate) fn select_wire_for_edit(&mut self, wire: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_wire_label(window, cx);
        self.selected_wire = wire;
        self.update_wire_label(window, cx);
        cx.notify();
    }

    pub(crate) fn request_wire_label_focus(&mut self, cx: &mut Context<Self>) {
        self.pending_wire_focus = true;
        cx.notify();
    }

    pub(crate) fn commit_wire_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((wire, baseline_text, baseline_latex)) = self.wire_synced.clone() else { return };
        let text = self.wire_label_input.read(cx).value().to_string();
        let render_latex = self.wire_latex;
        if text == baseline_text && render_latex == baseline_latex { return; }
        let model_label = self.circuit.read(cx).document().wire_label(wire).cloned();
        if model_label.as_ref().is_none_or(|label| label.text != baseline_text || label.render_latex != baseline_latex) {
            self.update_wire_label(window, cx);
            return;
        }
        self.circuit.update(cx, |circuit, cx| {
            circuit.set_wire_label(wire, text.clone(), render_latex);
            circuit.commit_edit();
            cx.notify();
        });
        self.wire_synced = Some((wire, text, render_latex));
    }

    fn on_wire_label_event(&mut self, state: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) { return; }
        if state == &self.wire_label_input {
            self.commit_wire_label(window, cx);
            self.update_wire_label(window, cx);
        }
    }

    fn update_wire_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.circuit.read(cx).document().rows();
        if rows == 0 { return; }
        self.selected_wire = self.selected_wire.min(rows - 1);
        let label = self.circuit.read(cx).document().wire_label(self.selected_wire).cloned().unwrap_or_default();
        let next = (self.selected_wire, label.text, label.render_latex);
        if self.wire_synced.as_ref() == Some(&next) { return; }
        self.wire_synced = Some(next.clone());
        self.wire_latex = next.2;
        self.wire_label_input.update(cx, |input, cx| input.set_value(next.1, window, cx));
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
                    } else if state == &self.gate_label_font_size_input {
                        self.circuit.update(cx, |circuit, cx| {
                            circuit.set_gate_label_font_size(value_float, cx);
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
                    if state == &self.gate_label_font_size_input {
                        let step = dimensions::render_settings::GATE_LABEL_FONT_SIZE_INCREMENT;
                        let current = circuit.document().render_settings.gate_label_font_size();
                        let size = match step_action {
                            StepAction::Decrement => current - step,
                            StepAction::Increment => current + step,
                        };
                        let size = size.clamp(
                            dimensions::render_settings::GATE_LABEL_FONT_SIZE_MIN,
                            dimensions::render_settings::GATE_LABEL_FONT_SIZE_MAX,
                        );
                        circuit.set_gate_label_font_size(size, cx);
                        cx.notify();
                        return;
                    }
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

fn render_settings_font(circuit: &Circuit) -> String {
    circuit.document().text_font().to_string()
}

// --- Focusable ---

impl Focusable for CircuitSettingsView {
    fn focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        self.num_qubits_input.focus_handle(cx)
    }
}

// --- Render ---

impl Render for CircuitSettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.pending_wire_focus) {
            // Rendering means this view is mounted; focus once its elements
            // are in the dispatch tree, then never again until re-requested.
            let input = self.wire_label_input.clone();
            window.on_next_frame(move |window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
        }
        let notice = self.circuit.read(cx).resize_notice().cloned();
        let classical = self.circuit.read(cx).document().wire_label(self.selected_wire).is_some_and(|label| label.classical);
        let classical_blocker = self.circuit.read(cx).wire_classical_disabled_reason(self.selected_wire, !classical);
        let text_font = render_settings_font(self.circuit.read(cx));
        let font_notice = fonts::fallback_notice(&text_font, fonts::available(&text_font, &cx.text_system()));
        let math_font = self.circuit.read(cx).document().math_font().to_string();
        let math_notice = fonts::math_fallback_notice(&math_font);

        v_flex()
            .p_2()
            .pb_6()
            .gap_2()
            .w_full()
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
                div().w_full().text_sm().text_color(cx.theme().red).child(text)
            }))
            .child(Separator::horizontal().w_full().pt_2())
            .child(h_flex().w_full().child("Wire labels"))
            .child(div().id("wire-label-scroll").w_full().min_w_0().flex()
                .child(ButtonGroup::new("wire-labels").small().compact().outline().flex_none().children((0..self.circuit.read(cx).document().rows()).map(|wire| {
                    Button::new(("wire-label", wire)).label(wire.to_string()).selected(wire == self.selected_wire).on_click(cx.listener(move |this, _, window, cx| { this.commit_wire_label(window, cx); this.selected_wire = wire; this.update_wire_label(window, cx); cx.notify(); }))
                })))
                .overflow_x_scrollbar())
            .child(h_flex().w_full().child(Input::new(&self.wire_label_input).cleanable(true)))
            .child(h_flex().w_full().justify_between().items_center().child("Render as LaTeX").child(Switch::new("wire-render-latex").small().checked(self.wire_latex).on_click(cx.listener(|this, checked: &bool, window, cx| { this.wire_latex = *checked; this.commit_wire_label(window, cx); this.update_wire_label(window, cx); cx.notify(); }))))
            .child(h_flex().w_full().justify_between().items_center().child("Classical wire").child(Switch::new("wire-classical").small().checked(classical).disabled(classical_blocker.is_some()).when_some(classical_blocker.clone(), |switch, reason| switch.tooltip(reason)).on_click(cx.listener(|this, checked: &bool, _, cx| { let wire = this.selected_wire; let enabled = *checked; this.circuit.update(cx, |c, cx| { c.set_wire_classical(wire, enabled); cx.notify(); }); }))))
            .children(classical_blocker.map(|reason| div().w_full().text_sm().text_color(cx.theme().muted_foreground).child(reason)))
            .child(Separator::horizontal().w_full().pt_2())
            .child(h_flex().w_full().justify_start().child("Text font"))
            .child(h_flex().w_full().child(Select::new(&self.text_font_select).small()))
            .children(font_notice.map(|text| div().w_full().text_sm().text_color(cx.theme().muted_foreground).child(text)))
            .child(div().w_full().text_sm().text_color(cx.theme().muted_foreground).child("Bundled fonts are listed first and are always available. System fonts such as Helvetica appear under System only when installed. Fonts installed while the app is running appear after it restarts. Check the font's licence before embedding it in a published PDF."))
            .child(h_flex().w_full().justify_start().child("Math font"))
            .child(h_flex().w_full().child(Select::new(&self.math_font_select).small()))
            .children(math_notice.map(|text| div().w_full().text_sm().text_color(cx.theme().muted_foreground).child(text)))
            .child(div().w_full().text_sm().text_color(cx.theme().muted_foreground).child("Used for LaTeX labels such as \\theta or U_1."))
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
            .child(h_flex().w_full().justify_start().child("Gate label font size"))
            .child(
                h_flex()
                    .justify_center()
                    .min_w(dimensions::NUMBER_INPUT_WIDTH)
                    .child(NumberInput::new(&self.gate_label_font_size_input).small())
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

#[cfg(test)]
mod tests {
    use super::{FontSections, font_groups, math_font_choices};
    use crate::fonts;
    use gpui_kit::component::{IndexPath, searchable_list::SearchableListDelegate};

    #[gpui::test]
    fn font_sections_keep_group_indexing_and_search(cx: &mut gpui::TestAppContext) {
        let cx = cx.add_empty_window();
        cx.update(|window, cx| {
            let families = fonts::ChooserFamilies {
                bundled: vec!["Alpha Serif".to_string()],
                system: vec!["Arial".to_string(), "Helvetica".to_string()],
            };
            let (groups, selected) = font_groups(&families, "Helvetica");
            assert_eq!(selected, "Helvetica");
            let mut sections = FontSections::new(groups);
            assert_eq!(sections.sections_count(cx), 2);
            assert_eq!(sections.items_count(1), 2);
            assert_eq!(sections.position(&"Helvetica".to_string()), Some(IndexPath::new(1).section(1)));

            _ = sections.perform_search("helv", window, cx);
            assert_eq!(sections.sections_count(cx), 1, "the Bundled heading is hidden when none of its rows match");
            assert_eq!(sections.item(IndexPath::new(0).section(0)).map(|item| item.family.clone()), Some("Helvetica".to_string()));
            assert_eq!(sections.position(&"Arial".to_string()), None);
        });
    }

    #[test]
    fn math_font_choices_list_only_bundled_math_fonts_and_select_the_saved_one() {
        let (choices, selected) = math_font_choices("STIX Two Math");
        assert_eq!(selected, "STIX Two Math");
        let families: Vec<&str> = choices.iter().map(|choice| choice.family.as_str()).collect();
        assert_eq!(families, ["NewComputerModernMath", "TeX Gyre Termes Math", "STIX Two Math"]);
        assert_eq!(choices[1].label.as_ref(), "TeX Gyre Termes Math (Times-style)");
    }

    #[test]
    fn an_unknown_saved_math_font_selects_the_default_and_keeps_the_saved_name_in_the_document() {
        let (choices, selected) = math_font_choices("Cambria Math");
        assert_eq!(selected, fonts::DEFAULT_MATH_FAMILY);
        assert_eq!(choices.len(), fonts::math_fonts().len(), "no extra not-installed item");
    }
}
