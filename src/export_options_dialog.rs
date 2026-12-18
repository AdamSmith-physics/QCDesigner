//! The PNG and JPEG export dialog: resolution, background, margin and JPEG quality.

use std::rc::Rc;

use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::component::{
    ActiveTheme, Sizable, WindowExt, h_flex, v_flex,
    button::*,
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputEvent, InputState},
};

use crate::figure_export::{
    BASE_DPI, FigureFormat, MAX_RASTER_DIMENSION, MAX_RASTER_PIXELS, RasterBackground,
    RasterOptions, raster_size_allowed,
};

const SCALE_PRESETS: &[f32] = &[1.0, 2.0, 3.0, 4.0, 8.0];
const DPI_PRESETS: &[f32] = &[72.0, 150.0, 300.0, 600.0];
const MARGIN_PRESETS: &[f32] = &[0.0, 5.0, 10.0, 20.0];
const MAX_MARGIN: f32 = 10_000.0;

actions!(export_options, [CancelExport]);

/// Key context of the dialog content; it is deeper than the dialog's own context.
const CONTEXT: &str = "ExportOptions";

/// Bind Escape inside the dialog content. A focused text field handles Escape itself
/// and then passes it on; this binding sits between the field and the dialog, so
/// Escape closes the dialog whichever field has focus.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CancelExport, Some(CONTEXT))]);
}

#[cfg(test)]
thread_local! {
    /// The most recently opened dialog content, so tests can reach its fields.
    static LAST_VIEW: std::cell::RefCell<Option<Entity<ExportOptionsView>>> = const { std::cell::RefCell::new(None) };
}

/// Called with the confirmed options.
pub type Confirm = Rc<dyn Fn(RasterOptions, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BackgroundChoice {
    Transparent,
    White,
    Custom,
}

/// Parse `#rgb`, `#rrggbb` or the same without `#`.
pub fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&digits[range], 16).ok();
    match digits.len() {
        3 => {
            let short = |index: usize| channel(index..index + 1).map(|value| value * 17);
            Some([short(0)?, short(1)?, short(2)?])
        }
        6 => Some([channel(0..2)?, channel(2..4)?, channel(4..6)?]),
        _ => None,
    }
}

/// Parse a margin in figure units: a finite, non-negative number within range.
pub fn parse_margin(text: &str) -> Option<f32> {
    let text = text.trim();
    if text.starts_with(['-', '+']) {
        return None;
    }
    let value = text.parse::<f32>().ok()?;
    (value.is_finite() && (0.0..=MAX_MARGIN).contains(&value)).then_some(value)
}

/// Parse a JPEG quality from 1 to 100.
pub fn parse_quality(text: &str) -> Option<u8> {
    let text = text.trim();
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse::<u8>().ok().filter(|quality| (1..=100).contains(quality))
}

/// Message for a raster of `width` by `height` pixels that exceeds the export limits.
pub fn oversize_message(width: u32, height: u32) -> String {
    format!(
        "{width} × {height} px is too large. The limit is {} megapixels and {MAX_RASTER_DIMENSION} px per side. Lower the resolution or margin.",
        MAX_RASTER_PIXELS / 1_000_000
    )
}

fn scale_label(scale: f32) -> String {
    format!("{}×", trim_number(scale))
}

fn trim_number(value: f32) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub struct ExportOptionsView {
    format: FigureFormat,
    /// Logical size of the figure, for the pixel read-out.
    figure_size: (f32, f32),
    scale: f32,
    background: BackgroundChoice,
    hex_input: Entity<InputState>,
    margin_input: Entity<InputState>,
    quality_input: Entity<InputState>,
    on_confirm: Confirm,
    _subscriptions: Vec<Subscription>,
}

impl ExportOptionsView {
    fn new(
        format: FigureFormat,
        figure_size: (f32, f32),
        initial: RasterOptions,
        on_confirm: Confirm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (background, hex) = match initial.background {
            RasterBackground::Transparent if matches!(format, FigureFormat::Png) => {
                (BackgroundChoice::Transparent, "#ffffff".to_string())
            }
            RasterBackground::Transparent => (BackgroundChoice::White, "#ffffff".to_string()),
            RasterBackground::Solid([255, 255, 255]) => (BackgroundChoice::White, "#ffffff".to_string()),
            RasterBackground::Solid([r, g, b]) => (BackgroundChoice::Custom, format!("#{r:02x}{g:02x}{b:02x}")),
        };
        let hex_input = cx.new(|cx| InputState::new(window, cx).placeholder("#rrggbb").default_value(hex));
        let margin_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("10").default_value(trim_number(initial.margin))
        });
        let quality_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("1-100").default_value(initial.jpeg_quality.to_string())
        });
        let subscriptions = [&hex_input, &margin_input, &quality_input]
            .into_iter()
            .map(|input| cx.subscribe_in(input, window, Self::on_input_event))
            .collect();
        Self {
            format,
            figure_size,
            scale: initial.scale,
            background,
            hex_input,
            margin_input,
            quality_input,
            on_confirm,
            _subscriptions: subscriptions,
        }
    }

    fn on_input_event(&mut self, _: &Entity<InputState>, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    /// The options the fields currently describe, or what is wrong with them.
    fn options(&self, cx: &App) -> Result<RasterOptions, String> {
        let background = match self.background {
            BackgroundChoice::Transparent => RasterBackground::Transparent,
            BackgroundChoice::White => RasterBackground::WHITE,
            BackgroundChoice::Custom => RasterBackground::Solid(
                parse_hex_color(&self.hex_input.read(cx).value())
                    .ok_or("Enter the background colour as #rrggbb.")?,
            ),
        };
        let margin = parse_margin(&self.margin_input.read(cx).value())
            .ok_or_else(|| format!("The margin must be a number from 0 to {MAX_MARGIN}."))?;
        let jpeg_quality = if matches!(self.format, FigureFormat::Jpeg) {
            parse_quality(&self.quality_input.read(cx).value())
                .ok_or("The JPEG quality must be a whole number from 1 to 100.")?
        } else {
            RasterOptions::default().jpeg_quality
        };
        let options = RasterOptions { scale: self.scale, background, margin, jpeg_quality };
        let (width, height) = options.pixel_size(self.figure_size.0, self.figure_size.1);
        if raster_size_allowed(width, height) {
            Ok(options)
        } else {
            Err(oversize_message(width, height))
        }
    }

    /// Run the confirm callback if the fields are valid. Returns whether the dialog may close.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Ok(options) = self.options(cx) else {
            cx.notify();
            return false;
        };
        (self.on_confirm)(options, window, cx);
        true
    }

    fn set_text(input: &Entity<InputState>, text: String, window: &mut Window, cx: &mut Context<Self>) {
        input.update(cx, |input, cx| input.set_value(text, window, cx));
    }
}

impl Render for ExportOptionsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let options = self.options(cx);
        let jpeg = matches!(self.format, FigureFormat::Jpeg);
        let muted = cx.theme().muted_foreground;
        let label = |text: &'static str| div().w(px(92.0)).flex_none().text_sm().text_color(muted).child(text);

        let scale_buttons = SCALE_PRESETS.iter().map(|&scale| {
            let selected = (self.scale - scale).abs() < 1e-3;
            let this = this.clone();
            Button::new(SharedString::from(format!("scale-{scale}")))
                .label(scale_label(scale))
                .small()
                .when(selected, |button| button.primary())
                .when(!selected, |button| button.outline())
                .on_click(move |_, _, cx| this.update(cx, |view, cx| { view.scale = scale; cx.notify(); }))
        });
        let dpi_buttons = DPI_PRESETS.iter().map(|&dpi| {
            let scale = dpi / BASE_DPI;
            let selected = (self.scale - scale).abs() < 1e-3;
            let this = this.clone();
            Button::new(SharedString::from(format!("dpi-{dpi}")))
                .label(format!("{dpi} dpi"))
                .small()
                .when(selected, |button| button.primary())
                .when(!selected, |button| button.outline())
                .on_click(move |_, _, cx| this.update(cx, |view, cx| { view.scale = scale; cx.notify(); }))
        });

        let choices: &[(&str, BackgroundChoice)] = if jpeg {
            &[("White", BackgroundChoice::White), ("Custom", BackgroundChoice::Custom)]
        } else {
            &[
                ("Transparent", BackgroundChoice::Transparent),
                ("White", BackgroundChoice::White),
                ("Custom", BackgroundChoice::Custom),
            ]
        };
        let background_buttons = choices.iter().map(|&(name, choice)| {
            let selected = self.background == choice;
            let this = this.clone();
            Button::new(SharedString::from(format!("background-{name}")))
                .label(name)
                .small()
                .when(selected, |button| button.primary())
                .when(!selected, |button| button.outline())
                .on_click(move |_, _, cx| this.update(cx, |view, cx| { view.background = choice; cx.notify(); }))
        });
        let swatch = match &options {
            Ok(RasterOptions { background: RasterBackground::Solid([r, g, b]), .. }) => {
                Some(rgb((u32::from(*r) << 16) | (u32::from(*g) << 8) | u32::from(*b)))
            }
            _ => parse_hex_color(&self.hex_input.read(cx).value())
                .map(|[r, g, b]| rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))),
        };

        let margin_buttons = MARGIN_PRESETS.iter().map(|&margin| {
            let this = this.clone();
            Button::new(SharedString::from(format!("margin-{margin}")))
                .label(trim_number(margin))
                .small()
                .outline()
                .on_click(move |_, window, cx| {
                    this.update(cx, |view, cx| {
                        let input = view.margin_input.clone();
                        Self::set_text(&input, trim_number(margin), window, cx);
                    })
                })
        });

        let readout = match &options {
            Ok(options) => {
                let (width, height) = options.pixel_size(self.figure_size.0, self.figure_size.1);
                format!("{width} × {height} px at {} ({} dpi)", scale_label(options.scale), trim_number(options.dpi()))
            }
            Err(_) => {
                let scale = self.scale;
                format!("{} ({} dpi)", scale_label(scale), trim_number(scale * BASE_DPI))
            }
        };

        v_flex()
            .key_context(CONTEXT)
            .on_action(|_: &CancelExport, window, cx| window.close_dialog(cx))
            // Fallback if Escape arrives as a plain key press rather than a bound action.
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "escape" {
                    window.close_dialog(cx);
                    cx.stop_propagation();
                }
            })
            .gap_3()
            .child(
                h_flex().gap_2().items_center().child(label("Scale")).children(scale_buttons),
            )
            .child(
                h_flex().gap_2().items_center().child(label("Resolution")).children(dpi_buttons),
            )
            .child(
                h_flex().gap_2().items_center().child(label("Output size")).child(
                    div().text_sm().font_weight(FontWeight::SEMIBOLD).child(readout),
                ),
            )
            .child(
                h_flex().gap_2().items_center().child(label("Background")).children(background_buttons),
            )
            .when(self.background == BackgroundChoice::Custom, |column| {
                column.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(label("Colour"))
                        .child(div().w(px(120.0)).child(Input::new(&self.hex_input).small()))
                        .when_some(swatch, |row, color| {
                            row.child(
                                div().size_6().rounded_md().border_1().border_color(cx.theme().border).bg(color),
                            )
                        }),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(label("Margin"))
                    .child(div().w(px(80.0)).child(Input::new(&self.margin_input).small()))
                    .children(margin_buttons),
            )
            .when(jpeg, |column| {
                column.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(label("Quality"))
                        .child(div().w(px(80.0)).child(Input::new(&self.quality_input).small()))
                        .child(div().text_sm().text_color(muted).child("1-100, higher is larger")),
                )
            })
            .when_some(options.err(), |column, message| {
                column.child(div().text_sm().text_color(cx.theme().danger).child(message))
            })
    }
}

/// Open the export options dialog for `format`, starting from `initial`.
/// `on_confirm` runs with the chosen options when the user exports; cancelling does nothing.
pub fn open(
    format: FigureFormat,
    figure_size: (f32, f32),
    initial: RasterOptions,
    on_confirm: Confirm,
    window: &mut Window,
    cx: &mut App,
) {
    if window.has_active_dialog(cx) {
        return;
    }
    let view = cx.new(|cx| ExportOptionsView::new(format, figure_size, initial, on_confirm, window, cx));
    #[cfg(test)]
    LAST_VIEW.with(|last| *last.borrow_mut() = Some(view.clone()));
    // Focus the first field once, so Escape and Enter reach the dialog.
    let first_focus = std::cell::Cell::new(true);
    let focus_target = view.read(cx).margin_input.clone();
    let title = format!("Export {}", format.label());
    window.open_dialog(cx, move |dialog, window, cx| {
        if first_focus.replace(false) {
            use gpui_kit::Focusable as _;
            focus_target.focus_handle(cx).focus(window, cx);
        }
        let for_ok = view.clone();
        dialog
            .title(title.clone())
            .w(px(520.0))
            .child(view.clone())
            .footer(
                DialogFooter::new()
                    .child(DialogClose::new().trigger(|button| button.label("Cancel")))
                    .child(DialogAction::new().child(Button::new("export").primary().label("Export"))),
            )
            .on_ok(move |_, window, cx| {
                for_ok.update(cx, |view, cx| view.confirm(window, cx))
            })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` also exports a `test` attribute macro; use the standard one.
    use core::prelude::v1::test;

    #[test]
    fn hex_colours_parse_in_short_and_long_form() {
        assert_eq!(parse_hex_color("#ff8000"), Some([255, 128, 0]));
        assert_eq!(parse_hex_color(" 123456 "), Some([0x12, 0x34, 0x56]));
        assert_eq!(parse_hex_color("#f80"), Some([255, 136, 0]));
        for bad in ["", "#", "#12", "#12345", "#gggggg", "#1234567", "#ééé", "##fff", "+12345", "#+fff", "#-12345"] {
            assert_eq!(parse_hex_color(bad), None, "{bad}");
        }
    }

    #[test]
    fn margin_and_quality_reject_out_of_range_values() {
        assert_eq!(parse_margin("12.5"), Some(12.5));
        assert_eq!(parse_margin("0"), Some(0.0));
        for bad in ["", "-1", "-0", "+5", "abc", "inf", "NaN", "20000"] {
            assert_eq!(parse_margin(bad), None, "{bad}");
        }
        assert_eq!(parse_quality("90"), Some(90));
        assert_eq!(parse_quality("1"), Some(1));
        for bad in ["0", "101", "-3", "+90", "9.5", ""] {
            assert_eq!(parse_quality(bad), None, "{bad}");
        }
    }

    #[test]
    fn number_labels_are_trimmed() {
        assert_eq!(scale_label(2.0), "2×");
        assert_eq!(trim_number(150.0 / BASE_DPI * BASE_DPI), "150");
        assert_eq!(trim_number(2.0833), "2.08");
        assert!(oversize_message(5000, 5000).contains("5000 × 5000"));
    }

    struct Host;

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[::gpui::test]
    fn dialog_validates_fields_and_blocks_oversized_confirm(cx: &mut ::gpui::TestAppContext) {
        let window = cx.add_window(|_, _| Host);
        let confirmed = Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = confirmed.clone();
        cx.update_window(window.into(), |_, window, cx| {
            gpui_kit::component::init(cx);
            let on_confirm: Confirm = Rc::new(move |options, _, _| seen.borrow_mut().push(options));
            let view = cx.new(|cx| {
                ExportOptionsView::new(FigureFormat::Png, (996.0, 996.0), RasterOptions::default(), on_confirm, window, cx)
            });
            view.update(cx, |view, cx| {
                assert_eq!(view.options(cx).unwrap(), RasterOptions::default());
                assert!(view.confirm(window, cx));
                // 980 x 980 ink plus margin at 8x is 64 megapixels.
                view.scale = 8.0;
                assert!(view.options(cx).unwrap_err().contains("too large"));
                assert!(!view.confirm(window, cx));
                view.scale = 4.0;
                view.background = BackgroundChoice::Custom;
                view.hex_input.update(cx, |input, cx| input.set_value("zzz", window, cx));
                assert!(view.options(cx).unwrap_err().contains("#rrggbb"));
                view.hex_input.update(cx, |input, cx| input.set_value("#102030", window, cx));
                let options = view.options(cx).unwrap();
                assert_eq!(options.background, RasterBackground::Solid([0x10, 0x20, 0x30]));
                assert!(view.confirm(window, cx));
            });
        }).unwrap();
        assert_eq!(confirmed.borrow().len(), 2);
    }

    /// Open the dialog in a window with a dialog layer. Returns how many times the
    /// confirm callback ran.
    fn open_in_test(cx: &mut ::gpui::TestAppContext, scale: f32) -> (&mut ::gpui::VisualTestContext, Rc<std::cell::Cell<usize>>) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_reduce_motion(true);
            crate::app::bind_keys(cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let host = cx.new(|_| Host);
            gpui_kit::component::Root::new(host, window, cx)
        });
        cx.simulate_resize(size(px(1000.0), px(800.0)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let count = Rc::new(std::cell::Cell::new(0));
        let counter = count.clone();
        cx.update(|window, cx| {
            let on_confirm: Confirm = Rc::new(move |_, _, _| counter.set(counter.get() + 1));
            let initial = RasterOptions { scale, ..Default::default() };
            open(FigureFormat::Png, (1000.0, 1000.0), initial, on_confirm, window, cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (cx, count)
    }

    #[::gpui::test]
    fn enter_in_a_field_confirms_exactly_once_and_closes(cx: &mut ::gpui::TestAppContext) {
        let (cx, count) = open_in_test(cx, 2.0);
        cx.update(|window, cx| assert!(window.has_active_dialog(cx)));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(count.get(), 1);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    #[::gpui::test]
    fn enter_with_invalid_options_does_nothing_and_keeps_the_dialog(cx: &mut ::gpui::TestAppContext) {
        // 1000 x 1000 at 8x exceeds the pixel limit.
        let (cx, count) = open_in_test(cx, 8.0);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(count.get(), 0);
        cx.update(|window, cx| assert!(window.has_active_dialog(cx)));
    }

    /// Open the dialog for `format` with its first field focused, then focus `field`
    /// (by clicking it when `click`) and press Escape. Returns the confirm count and
    /// whether the dialog is still open.
    fn escape_from(
        cx: &mut ::gpui::TestAppContext,
        format: FigureFormat,
        custom_background: bool,
        field: fn(&ExportOptionsView) -> Entity<InputState>,
        type_text: bool,
    ) -> (usize, bool) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_reduce_motion(true);
            crate::app::bind_keys(cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let host = cx.new(|_| Host);
            gpui_kit::component::Root::new(host, window, cx)
        });
        cx.simulate_resize(size(px(1000.0), px(800.0)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let count = Rc::new(std::cell::Cell::new(0));
        let counter = count.clone();
        cx.update(|window, cx| {
            let on_confirm: Confirm = Rc::new(move |_, _, _| counter.set(counter.get() + 1));
            let background = if custom_background {
                RasterBackground::Solid([1, 2, 3])
            } else {
                RasterBackground::Transparent
            };
            let initial = RasterOptions { background, ..Default::default() };
            open(format, (1000.0, 1000.0), initial, on_confirm, window, cx);
        });
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let fields = LAST_VIEW.with(|view| view.borrow().clone()).expect("dialog view");
        let input = cx.update(|_, cx| field(fields.read(cx)));
        cx.update(|window, cx| {
            use gpui_kit::Focusable as _;
            input.focus_handle(cx).focus(window, cx);
        });
        if type_text {
            cx.simulate_input("7");
        }
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let open = cx.update(|window, cx| window.has_active_dialog(cx));
        (count.get(), open)
    }

    #[::gpui::test]
    fn escape_closes_the_dialog_from_every_text_field(cx: &mut ::gpui::TestAppContext) {
        let cases: [(&str, FigureFormat, bool, fn(&ExportOptionsView) -> Entity<InputState>); 3] = [
            ("margin", FigureFormat::Png, false, |view| view.margin_input.clone()),
            ("hex", FigureFormat::Png, true, |view| view.hex_input.clone()),
            ("quality", FigureFormat::Jpeg, false, |view| view.quality_input.clone()),
        ];
        for (name, format, custom, field) in cases {
            for type_text in [false, true] {
                let (confirmed, still_open) = escape_from(cx, format, custom, field, type_text);
                assert_eq!(confirmed, 0, "{name} typed={type_text}");
                assert!(!still_open, "Escape in the {name} field (typed={type_text}) should close the dialog");
            }
        }
    }

    #[::gpui::test]
    fn escape_cancels_without_confirming(cx: &mut ::gpui::TestAppContext) {
        let (cx, count) = open_in_test(cx, 2.0);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(count.get(), 0);
        cx.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }
}
