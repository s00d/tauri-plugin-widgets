//! Linux desktop-widget pinning: GDK/EWMH hints before the first map and optional
//! gtk-layer-shell on Wayland.

use tauri::{Runtime, WebviewWindow};

use crate::desktop::placement::WindowModes;
use crate::models::{WidgetWindowConfig, WindowLayer};

/// A native handle query of a window of runtime `R`; `Err` when it fails or `R` is the
/// test runtime.
pub(crate) fn native<R: Runtime, T, E: std::fmt::Display>(
    what: &str,
    f: impl FnOnce() -> Result<T, E>,
) -> Result<T, String> {
    // ponytail: MockRuntime's `gtk_window` / `default_vbox` are `unimplemented!()` (as its
    // monitor queries, see `window::monitor_query`): not called there.
    if crate::desktop::window::is_mock::<R>() {
        return Err(format!("{what}: not available"));
    }
    f().map_err(|e| format!("{what}: {e}"))
}

/// Keep a widget / island window at exactly `w`×`h` (logical px).
///
/// GTK 3 gives a non-resizable window (tao turns `resizable(false)` on at the first
/// configure) a fixed size of its size request, at least 200×200 when there is none: the
/// default size and `resize()` are ignored, so a 170 px widget or a 32 px island pill came
/// out 200×200. A gtk-layer-shell surface (Wayland) sized only by its default size gave
/// the webview no allocation and never drew. A size request equal to the frame on the
/// toplevel that holds the webview (the Tauri window, or the layer-shell window it moved
/// into) keeps it exact and lets it shrink; the layer window is resized too.
pub(crate) fn hold_size<R: Runtime>(win: &WebviewWindow<R>, w: f64, h: f64) {
    if crate::desktop::window::is_mock::<R>() {
        return;
    }
    let win2 = win.clone();
    let _ = win.run_on_main_thread(move || {
        use gtk::prelude::*;
        let top = win2
            .default_vbox()
            .ok()
            .and_then(|v| v.toplevel())
            .and_then(|t| t.downcast::<gtk::Window>().ok());
        match top {
            Some(gw) => {
                let (w, h) = (w.round() as i32, h.round() as i32);
                gw.set_size_request(w, h);
                if gw.is_resizable() {
                    gw.resize(w, h);
                }
            }
            None => log::warn!("linux: no gtk window for '{}'", win2.label()),
        }
    });
}

/// Pin a **not yet shown** widget window.
///
/// - **Wayland** (`feature = "layer-shell"`, layer other than `normal`, a compositor with
///   the layer-shell protocol: not GNOME, see `uses_layer_shell`): the webview moves
///   into a gtk-layer-shell surface (anchors / margins from the position, monitor,
///   namespace = label) which is shown here. Returns `true`.
/// - Otherwise sets GDK hints that land in the first map, so the window manager never
///   sees an ordinary window: `_NET_WM_WINDOW_TYPE_DESKTOP` for the `desktop` layer,
///   `SKIP_TASKBAR` / `SKIP_PAGER`, `STICKY`, `BELOW`. Returns `false`: the caller shows
///   the window and re-applies its position (WMs often ignore it for DESKTOP windows).
///
/// Failures are logged; the ordinary frameless window remains usable.
pub(crate) fn pin_widget_window<R: Runtime>(
    win: &WebviewWindow<R>,
    cfg: &WidgetWindowConfig,
    modes: &WindowModes,
    pos: Option<(f64, f64)>,
) -> bool {
    // Ask the GDK backend, not env vars or the window handle: X11 apps can still run when
    // WAYLAND_DISPLAY is set (XWayland), and the still unmapped window has no X11 handle
    // yet (a handle check sent X11 windows into a layer-shell window there: a decorated
    // ordinary window titled after the app).
    #[cfg(feature = "layer-shell")]
    if native::<R, _, _>("gdk display", || {
        Ok::<_, String>(crate::desktop::placement::uses_layer_shell(
            modes.layer,
            is_wayland(),
            gtk_layer_shell::is_supported(),
        ))
    })
    .unwrap_or(false)
    {
        match apply_layer_shell(win, cfg, modes, pos) {
            Ok(()) => {
                log::debug!("linux: gtk-layer-shell surface for '{}'", cfg.label);
                return true;
            }
            Err(e) => log::warn!("linux: layer-shell failed ({e}); keeping normal window"),
        }
    }
    #[cfg(not(feature = "layer-shell"))]
    let _ = pos;

    let island = cfg.label == crate::desktop::island::LABEL;
    if let Err(e) = apply_gtk_hints(win, modes, cfg.skip_taskbar, island) {
        log::warn!("linux: desktop hints failed: {e}");
    }
    false
}

/// The GDK backend in use is Wayland (main thread).
#[cfg(feature = "layer-shell")]
fn is_wayland() -> bool {
    use gtk::glib::prelude::ObjectExt;
    gtk::gdk::Display::default().is_some_and(|d| d.type_().name() == "GdkWaylandDisplay")
}

fn apply_gtk_hints<R: Runtime>(
    win: &WebviewWindow<R>,
    modes: &WindowModes,
    skip_taskbar: bool,
    island: bool,
) -> Result<(), String> {
    use gtk::prelude::*;
    let gw = native::<R, _, _>("gtk_window", || win.gtk_window())?;
    if modes.layer == WindowLayer::Desktop {
        gw.set_type_hint(gtk::gdk::WindowTypeHint::Desktop);
    }
    // Activity island: a DOCK stays above normal windows on every desktop, unfocused.
    if island {
        gw.set_type_hint(gtk::gdk::WindowTypeHint::Dock);
    }
    if skip_taskbar {
        gw.set_skip_taskbar_hint(true);
        gw.set_skip_pager_hint(true);
    }
    if modes.all_workspaces {
        gw.stick();
    }
    gw.set_keep_below(modes.on_bottom());
    gw.set_keep_above(modes.on_top());
    Ok(())
}

#[cfg(feature = "layer-shell")]
fn apply_layer_shell<R: Runtime>(
    win: &WebviewWindow<R>,
    cfg: &WidgetWindowConfig,
    modes: &WindowModes,
    pos: Option<(f64, f64)>,
) -> Result<(), String> {
    use crate::desktop::placement::{layer_anchor, Rect};
    use gtk::prelude::*;
    use gtk_layer_shell::{Edge, Layer, LayerShell};

    let island = cfg.label == crate::desktop::island::LABEL;
    let layer = match modes.layer {
        _ if island => Layer::Overlay,
        WindowLayer::Desktop => Layer::Background,
        WindowLayer::Bottom => Layer::Bottom,
        WindowLayer::Top => Layer::Top,
        WindowLayer::Normal => return Err("normal layer".into()),
    };

    // The Tauri window is still unmapped: init_layer_shell needs that.
    let old = native::<R, _, _>("gtk_window", || win.gtk_window())?;
    let app = old
        .application()
        .ok_or_else(|| "gtk window has no application".to_string())?;
    let vbox = native::<R, _, _>("default_vbox", || win.default_vbox())?;
    old.remove(&vbox);

    let layer_win = gtk::ApplicationWindow::new(&app);
    layer_win.set_app_paintable(true);
    if let Some(v) = WidgetExt::screen(&layer_win).and_then(|s| s.rgba_visual()) {
        layer_win.set_visual(Some(&v));
    }
    layer_win.add(&vbox);

    layer_win.init_layer_shell();
    layer_win.set_layer(layer);
    layer_win.set_namespace(&cfg.label);

    let monitor = gtk::gdk::Display::default().and_then(|d| match pos {
        Some((x, y)) => d.monitor_at_point(x as i32, y as i32),
        None => d.primary_monitor(),
    });
    let geom = monitor.as_ref().map_or(Rect::default(), |m| {
        let g = m.geometry();
        Rect {
            x: g.x() as f64,
            y: g.y() as f64,
            w: g.width() as f64,
            h: g.height() as f64,
        }
    });
    if let Some(m) = &monitor {
        layer_win.set_monitor(m);
    }
    let mut a = layer_anchor(cfg.placement.as_ref(), pos, geom);
    // Activity island: top edge only, so the compositor keeps it centred as it resizes.
    if island {
        a.left = None;
        a.right = None;
    }
    for (edge, margin) in [
        (Edge::Top, a.top),
        (Edge::Bottom, a.bottom),
        (Edge::Left, a.left),
        (Edge::Right, a.right),
    ] {
        layer_win.set_anchor(edge, margin.is_some());
        layer_win.set_layer_shell_margin(edge, margin.unwrap_or(0));
    }
    #[allow(deprecated)]
    layer_win.set_keyboard_interactivity(modes.focusable);
    if modes.click_through {
        layer_win.input_shape_combine_region(Some(&gtk::cairo::Region::create()));
    }

    // A size request, not only a default size: without it the webview got no allocation
    // and the surface never drew (see `hold_size`).
    let (w, h) = (cfg.width.round() as i32, cfg.height.round() as i32);
    layer_win.set_default_size(w, h);
    layer_win.set_size_request(w, h);
    layer_win.show_all();

    // The webview now lives in `layer_win`; close it together with the (hidden) Tauri
    // window, otherwise close_widget_window leaves it on screen.
    let layer = layer_win.clone();
    old.connect_destroy(move |_| layer.close());

    Ok(())
}
