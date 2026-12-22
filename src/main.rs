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
mod end_labels;
mod layout_lines;
mod svg_export;
mod tikz_export;
#[cfg(test)]
mod test_circuits;
#[cfg(test)]
mod controls_tests;
#[cfg(test)]
mod controls_lines_tests;
#[cfg(test)]
mod combined_tests;
mod figure_export;
mod code_export_dialog;
mod export_options_dialog;
mod import_dialog;
mod file_names;
#[cfg(not(target_family = "wasm"))]
mod export_dialog;
mod quantikz_export;
mod qasm_export;
mod qiskit_export;
mod project_file;
mod import;
#[cfg(not(target_family = "wasm"))]
mod file_io;
#[cfg(target_family = "wasm")]
mod web_files;
mod fonts;
mod theme;
mod quit_guard;
#[cfg(not(target_family = "wasm"))]
mod app_data;
#[cfg(not(target_family = "wasm"))]
mod recents;
#[cfg(not(target_family = "wasm"))]
mod recovery;

// --- Imports ---
use gpui_kit::*;
use gpui_kit::component::{
    Root, Theme, ThemeMode, TitleBar,
};

use views::RootView;
use assets::CompositeAssets;
use models::AppSettings;

// --- End of imports ---


#[cfg(not(target_family = "wasm"))]
fn main() {
    gpui_kit::application()
        .with_assets(CompositeAssets::new())
        .run(launch);
}

/// The browser starts from `web_start`, so the binary has no `main` work to do.
#[cfg(target_family = "wasm")]
fn main() {}

/// Absolute URL of the page's directory; the icon loader cannot use relative URLs.
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "export function base_url() { return new URL('.', document.baseURI).href; }")]
extern "C" {
    fn base_url() -> String;
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn web_start() {
    use gpui_kit::web::{CanvasFontFallback, WebBackendPreference, WebPlatform};
    use std::rc::Rc;
    use std::sync::Arc;

    console_error_panic_hook::set_once();
    gpui_kit::platform::web_init();
    let platform = Rc::new(WebPlatform::new_with_backend_and_font_fallback(
        false,
        WebBackendPreference::Auto,
        CanvasFontFallback::EmojiAndCjk,
    ));
    let http_client = Arc::new(platform.fetch_http_client());
    let app = Application::with_platform(platform)
        .with_http_client(http_client)
        .with_assets(CompositeAssets::new(base_url().trim_end_matches('/')));
    std::mem::forget(app.run_embedded(launch));
}

fn launch(cx: &mut App) {
    // This must be called before using any GPUI Kit / Component features.
    gpui_kit::init(cx);
    // The web platform resolves GPUI's `.SystemUIFont` alias to IBM Plex Sans and ships no
    // fonts, so a window cannot be measured until that family exists.
    #[cfg(target_family = "wasm")]
    cx.text_system()
        .add_fonts(vec![std::borrow::Cow::Borrowed(
            include_bytes!("../web/fonts/IBMPlexSans-Regular.ttf").as_slice(),
        )])
        .expect("Failed to load the web system font");
    if let Err(error) = fonts::register_bundled(cx.text_system()) {
        eprintln!("Could not register the bundled text font: {error}");
    }
    theme::install(cx);
    Theme::change(ThemeMode::Light, None, cx);

    cx.activate(true);
    app::init(cx);
    quit_guard::install(cx);

    AppSettings::set_global(cx, AppSettings::default());

    cx.on_window_closed(|cx, _window_id| app::quit_now(cx)).detach();  // close app when closing the window.

    cx.spawn(async move |cx| {
        #[allow(unused_mut)]
        let mut window_options = TitleBar::window_options();
        // Below this height the resizable panels are squeezed under their own
        // minimum sizes and their content is clipped.
        #[cfg(not(target_family = "wasm"))]
        {
            window_options.window_min_size = Some(gpui::size(
                gpui::px(760.),
                gpui::px(520.),
            ));
        }
        // GPUI sets the window icon only on X11 (Wayland and the desktop
        // environments use the app id and the installed .desktop file, Windows
        // uses the icon embedded by build.rs, macOS uses the bundle's .icns).
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        {
            window_options.app_id = Some("QCDesigner".to_string());
            window_options.icon = image::load_from_memory(include_bytes!(
                "../assets/icon/linux/hicolor/256x256/apps/QCDesigner.png"
            ))
            .ok()
            .map(|icon| std::sync::Arc::new(icon.into_rgba8()));
        }

        let window = cx
            .open_window(window_options, |_window, _cx| {
                let view = _cx.new(|cx| RootView::new(_window, cx));
                // This first level on the window, should be a Root.
                _cx.new(|cx| Root::new(view, _window, cx))
            })
            .await?;

        window.update(cx, |root, window, cx| {
            window.activate_window();
            // Offer to restore work an earlier run left behind (desktop only).
            #[cfg(not(target_family = "wasm"))]
            if let Ok(view) = root.view().clone().downcast::<RootView>() {
                view.update(cx, |view, cx| view.offer_recovery(window, cx));
            }
            #[cfg(target_family = "wasm")]
            let _ = (root, cx);
        })?;

        Ok::<_, anyhow::Error>(())
    })
    .detach();
}
