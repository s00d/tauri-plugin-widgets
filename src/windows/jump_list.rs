//! Windows taskbar jump list from the quick-action list (ADR 0010 C4): one "Tasks" link
//! per item, each starting this exe with `--tauri-widgets-action=<id>`; the launched
//! process (or `tauri-plugin-single-instance`'s callback) hands its argv to `handle_args`.

#![cfg(target_os = "windows")]

use crate::surfaces::{QuickActionShell, ShownQuickAction};

/// The jump list as a [`QuickActionShell`].
pub struct JumpList;

impl QuickActionShell for JumpList {
    #[cfg(feature = "taskbar")]
    fn show(&mut self, items: &[ShownQuickAction]) -> crate::Result<()> {
        imp::show(items).map_err(|e| crate::Error::new(format!("jump list: {e}")))
    }

    #[cfg(not(feature = "taskbar"))]
    fn show(&mut self, _: &[ShownQuickAction]) -> crate::Result<()> {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| log::info!("jump list: feature `taskbar` is off, not shown"));
        Ok(())
    }
}

#[cfg(feature = "taskbar")]
mod imp {
    use super::ShownQuickAction;
    use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
    };

    pub fn show(items: &[ShownQuickAction]) -> windows::core::Result<()> {
        // SAFETY: COM on this thread for the calls below; uninitialised only when this call
        // initialised it (S_OK / S_FALSE). A thread already in another apartment
        // (RPC_E_CHANGED_MODE) can still use these in-process objects.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let result = unsafe { publish(items) };
        if init.is_ok() {
            unsafe { CoUninitialize() };
        }
        result
    }

    unsafe fn publish(items: &[ShownQuickAction]) -> windows::core::Result<()> {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        if items.is_empty() {
            return list.DeleteList(PCWSTR::null());
        }
        let exe = std::env::current_exe().map_err(|e| {
            windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
        })?;
        let exe = HSTRING::from(exe.as_os_str());
        let mut slots = 0u32;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        let tasks: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for item in items {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&exe)?;
            link.SetArguments(&HSTRING::from(item.arguments.as_str()))?;
            link.SetDescription(&HSTRING::from(
                item.subtitle.as_deref().unwrap_or(&item.title),
            ))?;
            let store: IPropertyStore = link.cast()?;
            let mut title = lpwstr(&item.title)?;
            let set = store
                .SetValue(&PKEY_Title, &title)
                .and_then(|_| store.Commit());
            let _ = PropVariantClear(&mut title);
            set?;
            tasks.AddObject(&link)?;
        }
        list.AddUserTasks(&tasks.cast::<IObjectArray>()?)?;
        list.CommitList()
    }

    /// A `VT_LPWSTR` PROPVARIANT owning a CoTaskMem copy of `s` (freed by `PropVariantClear`).
    unsafe fn lpwstr(s: &str) -> windows::core::Result<PROPVARIANT> {
        let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        let buf = CoTaskMemAlloc(wide.len() * 2) as *mut u16;
        if buf.is_null() {
            return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), buf, wide.len());
        let mut pv = PROPVARIANT::default();
        let inner = &mut *pv.Anonymous.Anonymous;
        inner.vt = VT_LPWSTR;
        inner.Anonymous.pwszVal = PWSTR(buf);
        Ok(pv)
    }
}
