use gpui_kit::*;
use gpui_kit::component::{
    Icon, Sizable, TitleBar, Theme, WindowExt,
    notification::Notification,
    h_flex, v_flex, 
    button::*, 
    tab::*,
    separator::Separator,
    label::Label,
    resizable::{
        h_resizable, resizable_panel, v_resizable
    }
};
use crate::views::{ CircuitSettingsView, GateSelectorView, GateSettingsView, CircuitView };
use crate::utils::{ constants, dimensions };
use crate::models::{ AppSettings, Circuit };

// --- end of imports ---

/// Top-level view: titlebar, main circuit canvas, gate selector, and settings panels.
pub struct RootView {
    // Views
    circuit_view: Entity<CircuitView>,
    gate_selector_view: Entity<GateSelectorView>,
    circuit_settings_view: Entity<CircuitSettingsView>,
    gate_settings_view: Entity<GateSettingsView>,

    // Private fields
    active_tab_ix: usize,
}

impl RootView {
    
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let circuit = cx.new(|_| Circuit::default());
        
        let circuit_view = cx.new(|cx| {
            CircuitView::new(circuit.clone(), window, cx)
        });
        let gate_selector_view = cx.new(|cx| {
            GateSelectorView::new(circuit.clone(), window, cx)
        });
        let circuit_settings_view = cx.new(|cx| {
            CircuitSettingsView::new(circuit.clone(), window, cx)
        });
        let gate_settings_view = cx.new(|cx| {
            GateSettingsView::new(circuit.clone(), window, cx)
        });

        // Show the Gate settings tab whenever a gate is selected (placement or
        // clicking a gate, including the one already selected).
        let mut last_epoch = circuit.read(cx).selection_epoch();
        cx.observe(&circuit, move |this, circuit, cx| {
            let epoch = circuit.read(cx).selection_epoch();
            if epoch != last_epoch {
                last_epoch = epoch;
                this.active_tab_ix = 0;
                cx.notify();
            }
        }).detach();

        Self { 
            circuit_view: circuit_view,
            gate_selector_view: gate_selector_view,
            circuit_settings_view: circuit_settings_view,
            gate_settings_view: gate_settings_view,
            active_tab_ix: 0
        }
    }
    
    /// Switch the bottom panel between gate and circuit settings.
    fn set_active_tab(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.active_tab_ix = ix;
        cx.notify();
    }

     // --- Titlebar ---

    fn export_svg(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let svg = match self.circuit_view.read(cx).export_svg(window, cx) {
            Ok(svg) => svg,
            Err(error) => {
                window.push_notification(
                    Notification::new().message(format!("Could not export SVG: {error:#}")),
                    cx,
                );
                return;
            }
        };
        let directory = std::env::current_dir().unwrap_or_default();
        let selection = cx.prompt_for_new_path(&directory, Some("circuit.svg"));
        let executor = cx.background_executor().clone();
        window.spawn(cx, async move |cx| {
            let error = match selection.await {
                Ok(Ok(Some(path))) => executor.spawn(async move { crate::svg_export::save_svg(&path, &svg) })
                    .await.err().map(|error| error.to_string()),
                Ok(Ok(None)) => None,
                Ok(Err(error)) => Some(error.to_string()),
                Err(_) => Some("The save dialog closed unexpectedly.".into()),
            };
            if let Some(error) = error {
                let _ = cx.update(|window, cx| {
                    window.push_notification(
                        Notification::new().message(format!("Could not save SVG: {error}")),
                        cx,
                    );
                });
            }
        }).detach();
    }

    fn render_titlebar(cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new()
            .child(
                Label::new(constants::titlebar::TITLE_PLACEHOLDER)
                .px(dimensions::PADDING)
            )
            .child(
                h_flex()
                    .id("titlebar-actions")
                    .px(dimensions::PADDING)
                    .size_full()
                    .justify_end()
                    .child(
                        Button::new("theme toggle")
                            .small()
                            .label("toggle")
                            .with_variant(ButtonVariant::Ghost)
                            .on_click(|_, _, cx| {
                                  // Prevent titlebar double-click maximization behind button
                                 cx.stop_propagation();
                                 let app_settings = cx.global_mut::<AppSettings>();
                                app_settings.toggle_theme();
                                Theme::change(app_settings.theme, None, cx);
                            })
                    )
                    .child(
                        Button::new("export") 
                            .small()
                            .icon(Icon::default().path("assets/share.svg"))
                            .label(constants::titlebar::EXPORT_LABEL)
                            .with_variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.export_svg(window, cx);
                            }))
                      )
              )
     }

     // --- Render ---
}

impl Render for RootView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let titlebar = Self::render_titlebar(cx);

        let circuit_view = self.circuit_view.clone();
        let gate_selector_view = self.gate_selector_view.clone();
        let circuit_settings_view = self.circuit_settings_view.clone();
        let gate_settings_view = self.gate_settings_view.clone();

        let right_panel = match self.active_tab_ix {
            0 => div().w_full().child(gate_settings_view),
            _ => div().w_full().child(circuit_settings_view),
        };

        div()
            .size_full()
            .child(
                v_flex()
                    .size_full()
                    .child(titlebar)
                    .child(Separator::horizontal())
                    .child(
                        h_resizable("main")
                            .child(resizable_panel().child(
                                v_resizable("vertical resize")
                                    .child(resizable_panel()
                                        .child(circuit_view)
                                    )
                                    .child(resizable_panel()
                                        .size(dimensions::root_view::RIGHT_PANEL_SIZE)
                                        .size_range(dimensions::root_view::RIGHT_PANEL_MIN..dimensions::root_view::RIGHT_PANEL_MAX)
                                        .child(gate_selector_view)
                                    )
                            ))
                            .child(resizable_panel()
                                .size(dimensions::root_view::BOTTOM_PANEL_SIZE)
                                .size_range(dimensions::root_view::BOTTOM_PANEL_MIN..dimensions::root_view::BOTTOM_PANEL_MAX)
                                .child(
                                    v_flex()
                                        .size_full()
                                        .items_center()
                                        .child(
                                            TabBar::new("settings selector")
                                                .w_full()
                                                .menu(false)
                                                .selected_index(self.active_tab_ix)
                                                .on_click(cx.listener(|this, ix: &usize, window, cx| {
                                                    this.set_active_tab(*ix, window, cx);
                                                }))
                                                .child(constants::root_view::GATE_SETTINGS)
                                                .child(constants::root_view::CIRCUIT_SETTINGS)
                                        )
                                        .child(right_panel)
                                    )
                            )
                    )
            )
    }
}