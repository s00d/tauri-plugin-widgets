#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_widgets::init());
    #[cfg(debug_assertions)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        debug_hooks::js_log,
        debug_hooks::take_debug_config
    ]);
    builder
        .setup(|_app| {
            // Desktop quick actions (jump-list task, Linux `.desktop` action) start the app
            // with `--tauri-widgets-action=<id>`: deliver it as `widget-action` from
            // `shortcut`. A running app gets the second launch's argv only through
            // tauri-plugin-single-instance (call `handle_args` from its callback too).
            #[cfg(desktop)]
            tauri_plugin_widgets::handle_args(_app.handle(), &std::env::args().collect::<Vec<_>>());
            // A shell failure (the jump list) must not stop the app: logged, startup goes on.
            #[cfg(windows)]
            if let Err(e) = tray(_app) {
                eprintln!("tray / quick actions: {e}");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Debug builds only: hooks for the real-device UI test (scripts/sh/iphone.sh).
#[cfg(debug_assertions)]
mod debug_hooks {
    use std::io::Write;
    use tauri::Manager;

    fn dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
        let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir)
    }

    /// The app's log lines, appended to `<app data>/js-log.txt`, which the test copies out
    /// as proof of what JavaScript received.
    #[tauri::command]
    pub fn js_log(app: tauri::AppHandle, line: String) -> Result<(), String> {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir(&app)?.join("js-log.txt"))
            .map_err(|e| e.to_string())?;
        writeln!(f, "{line}").map_err(|e| e.to_string())
    }

    /// `<app data>/debug-config.json` (copied in by the test), taken once: the page applies
    /// it as the widget config at start.
    #[tauri::command]
    pub fn take_debug_config(app: tauri::AppHandle) -> Result<Option<String>, String> {
        let path = dir(&app)?.join("debug-config.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok(None);
        };
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        Ok(Some(text))
    }
}

/// Windows: a tray icon whose menu is the app's "Quit", a separator, then the quick actions.
#[cfg(windows)]
fn tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::TrayIconBuilder;
    use tauri_plugin_widgets::quick_actions;

    let mut tray = TrayIconBuilder::with_id("main").on_menu_event(|app, e| {
        if !quick_actions::handle_menu_event(app, e.id().as_ref()) && e.id().as_ref() == "quit" {
            app.exit(0);
        }
    });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    quick_actions::attach_tray(app.handle(), "main", |app| {
        Menu::with_items(
            app,
            &[&MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?],
        )
    })?;
    Ok(())
}
