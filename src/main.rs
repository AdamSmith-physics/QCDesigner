// Release builds on Windows use the GUI subsystem so no console window opens.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// --- Crate modules ---
mod views;
mod assets;
mod models;
mod app;
mod utils;
mod components;
// The flex canvas shares primitive geometry with the SVG layout pass.
#[cfg_attr(not(test), allow(dead_code))]
mod layout;
mod svg_export;
mod tikz_export;
#[cfg(test)]
mod test_circuits;
mod figure_export;
mod export_dialog;
mod quantikz_export;
mod qasm_export;
mod project_file;
#[cfg(not(target_family = "wasm"))]
mod file_io;
mod fonts;
mod theme;

// --- Imports ---
use gpui_kit::*;
use gpui_kit::component::{
    Root, Theme, ThemeMode, TitleBar,
};

use views::RootView;
use assets::CompositeAssets;
use models::AppSettings;

// --- End of imports ---


fn main() {
    gpui_kit::application()
        .with_assets(CompositeAssets)
        .run(move |cx| {
            // This must be called before using any GPUI Kit / Component features.
            gpui_kit::init(cx);
            if let Err(error) = fonts::register_bundled(cx.text_system()) {
                eprintln!("Could not register the bundled text font: {error}");
            }
            theme::install(cx);
            Theme::change(ThemeMode::Light, None, cx);

            cx.activate(true);
            app::init(cx);

            AppSettings::set_global(cx, AppSettings::default());

            cx.on_window_closed(|cx, _window_id| cx.quit()).detach();  // close app when closing the window.

            cx.spawn(async move |cx| {
                let mut window_options = TitleBar::window_options();
                // Below this height the resizable panels are squeezed under their own
                // minimum sizes and their content is clipped.
                window_options.window_min_size = Some(gpui::size(
                    gpui::px(720.),
                    gpui::px(520.),
                ));

                let window = cx
                    .open_window(window_options, |_window, _cx| {
                        let view = _cx.new(|cx| RootView::new(_window, cx));
                        // This first level on the window, should be a Root.
                        _cx.new(|cx| Root::new(view, _window, cx))
                    })
                    .await?;

                window.update(cx, |_, window, _| {
                    window.activate_window();
                })?;

                Ok::<_, anyhow::Error>(())
            })
            .detach();
        });
}
