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
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
