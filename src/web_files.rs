//! Browser file handling: downloads through a temporary link and a file picker
//! through a temporary `<input type=file>`. Browsers have no file system paths.

use futures_channel::oneshot;
use wasm_bindgen::{JsValue, closure::Closure};

pub(crate) const PROJECT_MIME: &str = "application/json";
pub(crate) const TEXT_MIME: &str = "text/plain;charset=utf-8";

#[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
export function download_bytes(name, mime, bytes) {
    const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    const link = document.createElement('a');
    link.href = url;
    link.download = name;
    link.style.display = 'none';
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
}

// callback(picked, name, bytes); picked is false when the dialog was cancelled or the file unreadable.
export function pick_file(accept, callback) {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = accept;
    input.style.display = 'none';
    document.body.appendChild(input);
    let done = false;
    const finish = (picked, name, bytes) => {
        if (done) return;
        done = true;
        input.remove();
        callback(picked, name, bytes);
    };
    input.addEventListener('cancel', () => finish(false, '', new Uint8Array()));
    input.addEventListener('change', async () => {
        const file = input.files && input.files[0];
        if (!file) { finish(false, '', new Uint8Array()); return; }
        try {
            finish(true, file.name, new Uint8Array(await file.arrayBuffer()));
        } catch (error) {
            console.error(error);
            finish(false, '', new Uint8Array());
        }
    });
    input.click();
}
"#)]
extern "C" {
    fn download_bytes(name: &str, mime: &str, bytes: &[u8]);
    fn pick_file(accept: &str, callback: JsValue);
}

/// Start a browser download of `bytes` named `name`.
pub(crate) fn download(name: &str, mime: &str, bytes: &[u8]) {
    download_bytes(name, mime, bytes);
}

/// Open the browser's file picker. Call it directly from a click handler: browsers
/// only allow the dialog inside a user gesture. Resolves to `None` when cancelled.
pub(crate) fn choose_file(accept: &str) -> oneshot::Receiver<Option<(String, Vec<u8>)>> {
    let (sender, receiver) = oneshot::channel();
    let callback = Closure::once_into_js(move |picked: bool, name: String, bytes: Vec<u8>| {
        let _ = sender.send(picked.then_some((name, bytes)));
    });
    pick_file(accept, callback);
    receiver
}
