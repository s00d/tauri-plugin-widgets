//! Emit `guest-js/generated/widget-types.ts` and the JSX element files
//! (`guest-js/jsx/elements/*.ts`), the limits and wire kinds from the Rust SoT.

use std::env;
use std::fs;
use std::path::PathBuf;
use tauri_plugin_widgets::codegen::limits::{emit_kinds_ts, emit_limits_ts};
use tauri_plugin_widgets::codegen::{emit_widget_types_ts, jsx::emit_jsx_elements};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = root.join("guest-js/generated/widget-types.ts");
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    fs::write(&out, emit_widget_types_ts()).expect("write widget-types.ts");
    eprintln!("wrote {}", out.display());

    let surfaces = root.join("guest-js/generated/surface-types.ts");
    fs::write(
        &surfaces,
        tauri_plugin_widgets::codegen::surfaces::emit_surface_types_ts(),
    )
    .expect("write surface-types.ts");
    eprintln!("wrote {}", surfaces.display());

    // widget-src and src-cli compile under their own `rootDir`: each gets its copy of the limits.
    for (file, body) in [
        ("guest-js/generated/limits.ts", emit_limits_ts()),
        ("widget-src/generated/limits.ts", emit_limits_ts()),
        ("src-cli/lib/generated/limits.ts", emit_limits_ts()),
        ("guest-js/generated/kinds.ts", emit_kinds_ts()),
        (
            "widget-src/generated/material-symbols.ts",
            tauri_plugin_widgets::icons::emit_material_ts(),
        ),
    ] {
        let out = root.join(file);
        fs::create_dir_all(out.parent().unwrap()).unwrap();
        fs::write(&out, body).expect("write generated TS");
        eprintln!("wrote {}", out.display());
    }

    let dir = root.join("guest-js/jsx/elements");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (name, body) in emit_jsx_elements() {
        fs::write(dir.join(&name), body).expect("write element file");
    }
    eprintln!("wrote {}", dir.display());
}
