mod app_settings;
mod circuit;
mod circuit_document;
mod clipboard;
mod editor_state;
mod history;
mod line;
mod selection;
mod span_labels;
#[cfg(test)]
pub(crate) mod test_support;
mod render_settings;
mod gate;

pub use app_settings::AppSettings;
pub use circuit::{Circuit, ClipboardOutcome};
pub use line::{Line, LineId, LineKind, MAX_TITLE_CHARS, clean_title};
pub use circuit_document::{CircuitDocument, PlacementError, MAX_NAME_CHARS, LifetimeEvent, WireLabel};

pub use render_settings::RenderSettings;
pub use span_labels::{LabelSide, SpanLabel};
pub use gate::{CnotRole, Gate};
pub use clipboard::{Clipboard, PasteError, Pasted};
pub use selection::{GridGeometry, PixelRect, marquee_selection};
