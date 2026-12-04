//! macOS Dock menu from the quick-action list (ADR 0010 C, "Implementation notes C4").
//!
//! tao's app delegate has no `applicationDockMenu:` and Tauri has no Dock-menu API, so
//! [`install`] adds the method to the delegate's class (`class_addMethod`, only when the
//! class does not answer it already; logged either way). The menu is built on every open
//! from [`DOCK`], the one place the shown list lives; [`DockMenu::show`] only replaces it.
//! A click reaches [`crate::surfaces::deliver`] through one target object whose items carry
//! their quick-action id as `representedObject`.

use std::ffi::{c_char, c_void, CStr};
use std::sync::{Arc, Mutex, OnceLock};

use tauri::{AppHandle, Runtime};

use crate::surfaces::{QuickActionShell, ShownQuickAction};

type Id = *mut c_void;
type Sel = *const c_void;
type Imp = *const c_void;

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn object_getClass(obj: Id) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn class_respondsToSelector(cls: Id, sel: Sel) -> bool;
    fn class_addMethod(cls: Id, sel: Sel, imp: Imp, types: *const c_char) -> bool;
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(cls: Id);
    fn objc_msgSend();
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSApp: Id;
}

type Tap = Arc<dyn Fn(&str) + Send + Sync>;

/// The shown list (`(id, title)`) and where a click goes.
struct Dock {
    items: Vec<(String, String)>,
    on_tap: Option<Tap>,
}

static DOCK: Mutex<Dock> = Mutex::new(Dock {
    items: Vec::new(),
    on_tap: None,
});

fn dock() -> std::sync::MutexGuard<'static, Dock> {
    DOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The Dock menu as a [`QuickActionShell`]: keeps the list for the next open.
pub struct DockMenu;

impl QuickActionShell for DockMenu {
    fn show(&mut self, items: &[ShownQuickAction]) -> crate::Result<()> {
        dock().items = items
            .iter()
            .map(|q| (q.id.clone(), q.title.clone()))
            .collect();
        Ok(())
    }
}

/// Route Dock clicks to `app` and add `applicationDockMenu:` to the app delegate's class.
/// Call on the main thread before the event loop runs (plugin `setup`). Without an AppKit
/// app (`NSApp` nil, e.g. `MockRuntime` tests) only the routing is set.
pub fn install<R: Runtime>(app: &AppHandle<R>) -> DockMenu {
    let app = app.clone();
    dock().on_tap = Some(Arc::new(move |id: &str| {
        crate::surfaces::deliver(&app, id);
    }));
    // SAFETY: `NSApp` is AppKit's global (nil until `sharedApplication`); the objc calls
    // below run on the main thread during setup, each `objc_msgSend` cast to its selector's
    // signature.
    unsafe {
        let ns_app = NSApp;
        if ns_app.is_null() {
            log::debug!("dock menu: no NSApplication, not installed");
            return DockMenu;
        }
        let get: unsafe extern "C" fn(Id, Sel) -> Id = std::mem::transmute(msg());
        let set: unsafe extern "C" fn(Id, Sel, Id) = std::mem::transmute(msg());
        let delegate = get(ns_app, sel(c"delegate"));
        if delegate.is_null() {
            log::warn!("dock menu: NSApp has no delegate, not installed");
            return DockMenu;
        }
        let cls = object_getClass(delegate);
        match add_once(cls, sel(c"applicationDockMenu:"), dock_menu as Imp, c"@@:@") {
            Added::Yes => {
                // AppKit reads what a delegate implements when it is set: set it again.
                set(ns_app, sel(c"setDelegate:"), std::ptr::null_mut());
                set(ns_app, sel(c"setDelegate:"), delegate);
                log::debug!("dock menu: applicationDockMenu: added to the app delegate");
            }
            Added::AlreadyThere => log::warn!(
                "dock menu: the app delegate already implements applicationDockMenu:; \
                 quick actions are not added to the Dock menu"
            ),
        }
    }
    DockMenu
}

#[derive(Debug, PartialEq, Eq)]
enum Added {
    Yes,
    AlreadyThere,
}

/// Add `imp` for `sel` to `cls` unless instances already answer `sel` (own or inherited
/// method): an existing implementation is never replaced.
///
/// # Safety
/// `cls` is a live class, `types` the method's type encoding.
unsafe fn add_once(cls: Id, sel: Sel, imp: Imp, types: &CStr) -> Added {
    if class_respondsToSelector(cls, sel) || !class_addMethod(cls, sel, imp, types.as_ptr()) {
        Added::AlreadyThere
    } else {
        Added::Yes
    }
}

fn msg() -> unsafe extern "C" fn() {
    objc_msgSend as unsafe extern "C" fn()
}

fn sel(name: &CStr) -> Sel {
    // SAFETY: a NUL-terminated selector name.
    unsafe { sel_registerName(name.as_ptr()) }
}

/// An autoreleased `NSString` with `s` (any UTF-8, NULs included).
unsafe fn ns_string(s: &str) -> Id {
    let alloc: unsafe extern "C" fn(Id, Sel) -> Id = std::mem::transmute(msg());
    let init: unsafe extern "C" fn(Id, Sel, *const c_void, usize, usize) -> Id =
        std::mem::transmute(msg());
    const UTF8: usize = 4; // NSUTF8StringEncoding
    let obj = alloc(objc_getClass(c"NSString".as_ptr()), sel(c"alloc"));
    let obj = init(
        obj,
        sel(c"initWithBytes:length:encoding:"),
        s.as_ptr().cast(),
        s.len(),
        UTF8,
    );
    alloc(obj, sel(c"autorelease"))
}

/// The one target of every Dock item (an `NSObject` subclass with the click action).
fn target() -> Id {
    static TARGET: OnceLock<usize> = OnceLock::new();
    *TARGET.get_or_init(|| unsafe {
        // SAFETY: class creation and `[[cls alloc] init]` on the objc runtime; the object
        // lives for the process.
        let name = c"TauriWidgetsDockTarget";
        let mut cls = objc_getClass(name.as_ptr());
        if cls.is_null() {
            cls = objc_allocateClassPair(objc_getClass(c"NSObject".as_ptr()), name.as_ptr(), 0);
            class_addMethod(
                cls,
                sel(c"tauriWidgetsQuickAction:"),
                on_item as Imp,
                c"v@:@".as_ptr(),
            );
            objc_registerClassPair(cls);
        }
        let new: unsafe extern "C" fn(Id, Sel) -> Id = std::mem::transmute(msg());
        new(cls, sel(c"new")) as usize
    }) as Id
}

/// `applicationDockMenu:` — a fresh menu of the shown list.
extern "C" fn dock_menu(_this: Id, _cmd: Sel, _sender: Id) -> Id {
    let items = dock().items.clone();
    if items.is_empty() {
        return std::ptr::null_mut();
    }
    // SAFETY: AppKit calls this on the main thread inside its autorelease pool; each
    // `objc_msgSend` is cast to its selector's signature.
    unsafe {
        let obj: unsafe extern "C" fn(Id, Sel) -> Id = std::mem::transmute(msg());
        let with: unsafe extern "C" fn(Id, Sel, Id) -> Id = std::mem::transmute(msg());
        let set: unsafe extern "C" fn(Id, Sel, Id) = std::mem::transmute(msg());
        let init_item: unsafe extern "C" fn(Id, Sel, Id, Sel, Id) -> Id =
            std::mem::transmute(msg());
        let menu = obj(objc_getClass(c"NSMenu".as_ptr()), sel(c"alloc"));
        let menu = with(menu, sel(c"initWithTitle:"), ns_string(""));
        for (id, title) in items {
            let item = obj(objc_getClass(c"NSMenuItem".as_ptr()), sel(c"alloc"));
            let item = init_item(
                item,
                sel(c"initWithTitle:action:keyEquivalent:"),
                ns_string(&title),
                sel(c"tauriWidgetsQuickAction:"),
                ns_string(""),
            );
            set(item, sel(c"setTarget:"), target());
            set(item, sel(c"setRepresentedObject:"), ns_string(&id));
            set(menu, sel(c"addItem:"), item);
            obj(item, sel(c"release"));
        }
        obj(menu, sel(c"autorelease"))
    }
}

/// `tauriWidgetsQuickAction:` — the clicked item's id to the app.
extern "C" fn on_item(_this: Id, _cmd: Sel, sender: Id) {
    // SAFETY: `sender` is the clicked NSMenuItem; its represented object is the NSString
    // set in `dock_menu`.
    let id = unsafe {
        let obj: unsafe extern "C" fn(Id, Sel) -> Id = std::mem::transmute(msg());
        let utf8: unsafe extern "C" fn(Id, Sel) -> *const c_char = std::mem::transmute(msg());
        let rep = obj(sender, sel(c"representedObject"));
        if rep.is_null() {
            return;
        }
        let p = utf8(rep, sel(c"UTF8String"));
        if p.is_null() {
            return;
        }
        CStr::from_ptr(p).to_string_lossy().into_owned()
    };
    let tap = dock().on_tap.clone();
    if let Some(tap) = tap {
        tap(&id);
    }
}

#[cfg(test)]
mod tests {
    // Stays in src: the add-once rule works on private objc helpers.
    use super::*;

    extern "C" fn own(_: Id, _: Sel, _: Id) -> Id {
        std::ptr::null_mut()
    }

    extern "C" {
        fn class_getMethodImplementation(cls: Id, sel: Sel) -> Imp;
    }

    fn fresh_class(name: &CStr) -> Id {
        unsafe {
            let cls = objc_allocateClassPair(objc_getClass(c"NSObject".as_ptr()), name.as_ptr(), 0);
            assert!(!cls.is_null(), "class {name:?} exists already");
            cls
        }
    }

    #[test]
    fn the_dock_method_is_added_once_and_never_replaces() {
        let s = sel(c"applicationDockMenu:");
        unsafe {
            let plain = fresh_class(c"TauriWidgetsTestPlainDelegate");
            objc_registerClassPair(plain);
            assert_eq!(add_once(plain, s, dock_menu as Imp, c"@@:@"), Added::Yes);
            assert!(class_respondsToSelector(plain, s));
            assert_eq!(
                add_once(plain, s, own as Imp, c"@@:@"),
                Added::AlreadyThere
            );
            assert_eq!(class_getMethodImplementation(plain, s), dock_menu as Imp);

            let taken = fresh_class(c"TauriWidgetsTestOwnDockDelegate");
            assert!(class_addMethod(taken, s, own as Imp, c"@@:@".as_ptr()));
            objc_registerClassPair(taken);
            assert_eq!(
                add_once(taken, s, dock_menu as Imp, c"@@:@"),
                Added::AlreadyThere
            );
            assert_eq!(class_getMethodImplementation(taken, s), own as Imp);
        }
    }
}
