//! Emit Swift / Kotlin wire catalogs from the Rust IR SoT.

use std::env;
use std::fs;
use std::path::PathBuf;
use tauri_plugin_widgets::codegen::{
    emit_widget_element_swift, emit_wire_catalog_swift, emit_wire_fields_kotlin,
    limits::{emit_limits_kotlin, emit_limits_swift},
};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());

    let swift_out = root.join("swift/Sources/TauriWidgets/Generated/WireCatalog.swift");
    fs::create_dir_all(swift_out.parent().unwrap()).unwrap();
    fs::write(&swift_out, emit_wire_catalog_swift()).expect("write WireCatalog.swift");
    eprintln!("wrote {}", swift_out.display());

    let el_out = root.join("swift/Sources/TauriWidgets/Generated/WidgetElement.swift");
    fs::write(&el_out, emit_widget_element_swift()).expect("write WidgetElement.swift");
    eprintln!("wrote {}", el_out.display());

    let surfaces_out = root.join("swift/Sources/TauriWidgets/Generated/Surfaces.swift");
    fs::write(
        &surfaces_out,
        tauri_plugin_widgets::codegen::surfaces::emit_surfaces_swift(),
    )
    .expect("write Surfaces.swift");
    eprintln!("wrote {}", surfaces_out.display());

    let fields_out = root.join("android/core/src/main/java/render/WireFields.kt");
    fs::write(&fields_out, emit_wire_fields_kotlin()).expect("write WireFields.kt");
    eprintln!("wrote {}", fields_out.display());

    let surfaces_out = root.join("android/core/src/main/java/render/Surfaces.kt");
    fs::write(
        &surfaces_out,
        tauri_plugin_widgets::codegen::surfaces::emit_surfaces_kotlin(),
    )
    .expect("write Surfaces.kt");
    eprintln!("wrote {}", surfaces_out.display());

    // The iOS plugin package cannot import TauriWidgets: it gets its own copy.
    for rel in [
        "swift/Sources/TauriWidgets/Generated/Limits.swift",
        "ios/Sources/Generated/Limits.swift",
    ] {
        let limits_out = root.join(rel);
        fs::create_dir_all(limits_out.parent().unwrap()).expect("mkdir Generated");
        fs::write(&limits_out, emit_limits_swift()).expect("write Limits.swift");
        eprintln!("wrote {}", limits_out.display());
    }

    let limits_out = root.join("android/core/src/main/java/render/WireLimits.kt");
    fs::write(&limits_out, emit_limits_kotlin()).expect("write WireLimits.kt");
    eprintln!("wrote {}", limits_out.display());
}
