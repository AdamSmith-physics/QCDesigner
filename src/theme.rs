use std::rc::Rc;

use gpui_kit::{App, component::Theme};

/// Adapt the Atom One Dark palette to the editor's dark chrome.
/// GPUI applies this configuration when the user switches to dark mode.
pub fn install(cx: &mut App) {
    Theme::update(cx, |theme| {
        let colors = &mut Rc::make_mut(&mut theme.dark_theme).colors;
        colors.background = Some("#282c34".into());
        colors.foreground = Some("#abb2bf".into());

        colors.title_bar = Some("#21252b".into());
        colors.title_bar_border = Some("#3e4451".into());
        colors.border = colors.title_bar_border.clone();
        colors.tab_bar = colors.title_bar.clone();
        colors.tab_active = Some("#343c49".into());
        colors.tab_active_foreground = Some("#ced6e2".into());
        colors.tab_foreground = Some("#a7afbd".into());

        colors.muted = Some("#2c323c".into());
        colors.muted_foreground = colors.tab_foreground.clone();
        colors.secondary = colors.muted.clone();
        colors.secondary_foreground = Some("#bbc2d0".into());
        colors.secondary_hover = Some("#37404d".into());
        colors.secondary_active = Some("#414d5d".into());
        colors.popover = colors.muted.clone();
        colors.popover_foreground = colors.secondary_foreground.clone();
        colors.list = colors.popover.clone();

        colors.accent = Some("#354358".into());
        colors.accent_foreground = Some("#c4d5e9".into());
        colors.list_hover = colors.accent.clone();
        colors.primary = Some("#61afef".into());
        colors.primary_foreground = colors.title_bar.clone();
        colors.primary_hover = Some("#78b9ed".into());
        colors.primary_active = Some("#5198cc".into());
        colors.ring = colors.primary.clone();
        colors.caret = colors.ring.clone();
        // GPUI keeps the existing text colour over the translucent selection.
        colors.selection = Some("#132f64".into());
        colors.input = Some("#6a778b".into());
    });
}
