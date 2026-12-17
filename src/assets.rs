use anyhow::anyhow;
use gpui_kit::{AssetSource, Result, SharedString};
use gpui_kit::assets::Assets as ComponentAssets;
use rust_embed::RustEmbed;
use std::borrow::Cow;

// Embeds everything under src/bin/gpui-layout-design/ matching icons/**/*.svg.
// Each file is accessible at its path relative to that folder, e.g. "icons/share.svg".
#[derive(RustEmbed)]
#[folder = "src/"]
#[include = "assets/**/*.svg"]
struct LocalAssets;

// --- CompositeAssets ---
//
// Checks gpui-kit-assets (built-in icons) first, then falls back to
// LocalAssets (your custom SVGs). Pass this to Application::with_assets().

pub struct CompositeAssets {
    component: ComponentAssets,
}

impl CompositeAssets {
    /// Native builds embed the icons.
    #[cfg(not(target_family = "wasm"))]
    pub fn new() -> Self {
        Self { component: ComponentAssets }
    }

    /// On the web the icons are fetched from `<endpoint>/assets/icons/*.svg`.
    #[cfg(target_family = "wasm")]
    pub fn new(endpoint: &str) -> Self {
        Self { component: ComponentAssets::new(endpoint.to_string()) }
    }
}

impl AssetSource for CompositeAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Ok(Some(data)) = self.component.load(path) {
            return Ok(Some(data));
        }
        // The web icon source loads asynchronously and answers `None` until the
        // file has arrived, so a miss there is not an error.
        #[cfg(target_family = "wasm")]
        if path.starts_with("icons/") {
            return Ok(None);
        }
        LocalAssets::get(path)
            .map(|f| Some(f.data))
            .ok_or_else(|| anyhow!("asset not found: \"{path}\""))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut results = self.component.list(path)?;
        results.extend(
            LocalAssets::iter()
                .filter_map(|p| p.starts_with(path).then(|| p.into())),
        );
        Ok(results)
    }
}
