//! Embeds the application icon into the Windows executable. Does nothing for
//! every other target (macOS, Linux, wasm), where this file adds no dependency.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon/QCDesigner.ico");
    println!("cargo:rerun-if-changed=assets/icon/windows.rc");
    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            embed_resource::compile("assets/icon/windows.rc", embed_resource::NONE)
                .manifest_optional()
                .unwrap();
        }
    }
}
