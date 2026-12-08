//! Corpus: every `#[tauri::command]` in `src/commands/*.rs` is `async` (ADR 0012 core 7):
//! a sync command runs on the main thread, where a native call that waits for it deadlocks.

use std::path::Path;

/// `(file, fn line)` of each command: the first `fn` line after its `#[tauri::command]`.
fn commands() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        let mut lines = src.lines();
        while let Some(line) = lines.next() {
            if line.trim_start().starts_with("#[tauri::command") {
                let f = lines
                    .by_ref()
                    .find(|l| l.contains("fn "))
                    .unwrap_or_else(|| panic!("{}: a command without fn", path.display()));
                out.push((path.display().to_string(), f.trim().to_string()));
            }
        }
    }
    out
}

/// Given the command modules, then every command they declare is `async`.
#[test]
fn every_command_is_async() {
    let all = commands();
    assert!(all.len() > 40, "{} commands found", all.len());
    let sync: Vec<_> = all
        .iter()
        .filter(|(_, f)| !f.contains("async fn "))
        .collect();
    assert!(sync.is_empty(), "sync commands: {sync:#?}");
}
