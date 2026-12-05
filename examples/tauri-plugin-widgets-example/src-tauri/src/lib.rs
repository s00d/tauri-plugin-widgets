#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_widgets::init())
        .setup(|_app| {
            // Desktop quick actions (jump-list task, Linux `.desktop` action) start the app
            // with `--tauri-widgets-action=<id>`: deliver it as `widget-action` from
            // `shortcut`. A running app gets the second launch's argv only through
            // tauri-plugin-single-instance (call `handle_args` from its callback too).
            #[cfg(desktop)]
            tauri_plugin_widgets::handle_args(
                _app.handle(),
                &std::env::args().collect::<Vec<_>>(),
            );
            #[cfg(windows)]
            tray(_app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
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
        Menu::with_items(app, &[&MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?])
    })?;
    Ok(())
}
