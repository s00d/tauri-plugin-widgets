//! Live activity as a system notification (feature `notify`): Linux notify-rust with a
//! replace-id, Windows toast with an in-place progress bar. Without the feature, or on
//! macOS, [`Notifier::show`] fails and the caller keeps the window surface.

use crate::models::ActivityContent;

#[derive(Default)]
pub(crate) struct Notifier {
    #[cfg(all(feature = "notify", target_os = "linux"))]
    shown: std::sync::Mutex<std::collections::HashMap<String, notify_rust::NotificationHandle>>,
    #[cfg(all(feature = "notify", target_os = "windows"))]
    toasts: Toasts,
}

/// `"Title"`, `"Body · 40%"` for the notification text.
#[cfg(any(
    test,
    all(feature = "notify", any(target_os = "linux", target_os = "windows"))
))]
pub(crate) fn notification_text(c: &ActivityContent) -> (String, String) {
    let pct = c
        .progress
        .map(|p| format!("{:.0}%", p.clamp(0.0, 1.0) * 100.0));
    let body = match (c.body.as_deref().filter(|b| !b.is_empty()), pct) {
        (Some(b), Some(p)) => format!("{b} · {p}"),
        (Some(b), None) => b.to_string(),
        (None, Some(p)) => p,
        (None, None) => String::new(),
    };
    (c.title.clone(), body)
}

impl Notifier {
    /// Whether this build can show activities as notifications at all.
    pub const AVAILABLE: bool = cfg!(all(
        feature = "notify",
        any(target_os = "linux", target_os = "windows")
    ));

    /// Show or replace the notification for `content.id`.
    #[allow(unused_variables)]
    pub fn show(&self, app_name: &str, content: &ActivityContent) -> crate::Result<()> {
        #[cfg(all(feature = "notify", target_os = "linux"))]
        {
            use notify_rust::{Hint, Notification};
            let (title, body) = notification_text(content);
            let mut shown = self.shown.lock().unwrap();
            let mut n = Notification::new();
            n.appname(app_name).summary(&title).body(&body);
            if let Some(p) = content.progress {
                // GNOME / KDE progress hint.
                n.hint(Hint::CustomInt(
                    "value".into(),
                    (p.clamp(0.0, 1.0) * 100.0) as i32,
                ));
            }
            if let Some(prev) = shown.get(&content.id) {
                n.id(prev.id());
            }
            let handle = n
                .show()
                .map_err(|e| crate::Error::new(format!("notification: {e}")))?;
            shown.insert(content.id.clone(), handle);
            Ok(())
        }
        #[cfg(all(feature = "notify", target_os = "windows"))]
        {
            // An unpackaged dev build has no registered AppUserModelID.
            let app_id = if cfg!(debug_assertions) {
                win::POWERSHELL_APP_ID
            } else {
                app_name
            };
            self.toasts.show(&win::WinToasts { app_id }, content)
        }
        #[cfg(not(all(feature = "notify", any(target_os = "linux", target_os = "windows"))))]
        Err(crate::Error::Unsupported(
            "activity notifications need the `notify` feature on Linux / Windows".into(),
        ))
    }

    /// Close (Linux) or forget (Windows toasts expire on their own) the notification.
    pub fn close(&self, id: &str) -> bool {
        #[cfg(all(feature = "notify", target_os = "linux"))]
        {
            let h = self.shown.lock().unwrap().remove(id);
            let found = h.is_some();
            if let Some(h) = h {
                h.close();
            }
            found
        }
        #[cfg(all(feature = "notify", target_os = "windows"))]
        return self.toasts.close(id);
        #[cfg(not(all(feature = "notify", any(target_os = "linux", target_os = "windows"))))]
        {
            let _ = id;
            false
        }
    }
}

/// The data-bound values of a toast with a bar: its two text lines and the bar, so an
/// in-place update changes the text as well as the bar.
#[cfg(any(test, all(feature = "notify", target_os = "windows")))]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToastProgress {
    /// Toast title (first line) and bar title.
    pub title: String,
    /// Toast body (second line), `"a.zip · 25%"`.
    pub body: String,
    pub status: String,
    pub value: f32,
    pub value_string: String,
}

/// The system toast API (WinRT `ToastNotifier`); a fake records the calls in tests.
#[cfg(any(test, all(feature = "notify", target_os = "windows")))]
pub(crate) trait ToastHost {
    /// Show a toast tagged `tag` (replacing a shown one with that tag), with a bar when
    /// `progress` is given; its data carries sequence number `seq`.
    fn show(
        &self,
        tag: &str,
        title: &str,
        body: &str,
        progress: Option<&ToastProgress>,
        seq: u32,
    ) -> crate::Result<()>;
    /// Update the bar and text of the toast tagged `tag` (`UpdateWithTag`): `Ok(true)` only when the
    /// system applied it (`Succeeded`, not `NotificationNotFound` / `Failed`).
    fn update(&self, tag: &str, progress: &ToastProgress, seq: u32) -> crate::Result<bool>;
}

/// One toast per activity id, tagged with the id. A progress change updates the bar in
/// place with a growing sequence number (the system drops data whose number is not above
/// the shown one); when the update does not apply (toast dismissed, expired, never had a
/// bar) the toast is shown again.
#[cfg(any(test, all(feature = "notify", target_os = "windows")))]
#[derive(Default)]
pub(crate) struct Toasts {
    /// Activity id → sequence number of its last toast data.
    seq: std::sync::Mutex<std::collections::HashMap<String, u32>>,
}

#[cfg(any(test, all(feature = "notify", target_os = "windows")))]
impl Toasts {
    #[cfg(test)]
    pub fn has(&self, id: &str) -> bool {
        self.seq.lock().unwrap().contains_key(id)
    }

    pub fn show(&self, host: &impl ToastHost, content: &ActivityContent) -> crate::Result<()> {
        let (title, body) = notification_text(content);
        let progress = content.progress.map(|p| ToastProgress {
            title: title.clone(),
            body: body.clone(),
            status: content.body.clone().unwrap_or_default(),
            value: p.clamp(0.0, 1.0) as f32,
            value_string: format!("{:.0}%", p.clamp(0.0, 1.0) * 100.0),
        });
        let mut seq = self.seq.lock().unwrap();
        let shown = seq.get(&content.id).copied();
        let next = shown.map_or(1, |s| s.saturating_add(1));
        if let (Some(p), Some(_)) = (&progress, shown) {
            if matches!(host.update(&content.id, p, next), Ok(true)) {
                seq.insert(content.id.clone(), next);
                return Ok(());
            }
        }
        host.show(&content.id, &title, &body, progress.as_ref(), next)?;
        seq.insert(content.id.clone(), next);
        Ok(())
    }

    pub fn close(&self, id: &str) -> bool {
        self.seq.lock().unwrap().remove(id).is_some()
    }
}

#[cfg(all(feature = "notify", target_os = "windows"))]
mod win {
    use super::{ToastHost, ToastProgress};
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{
        NotificationData, NotificationUpdateResult, ToastNotification, ToastNotificationManager,
    };

    /// AppUserModelID of PowerShell: toasts of an unpackaged dev build show under it.
    pub const POWERSHELL_APP_ID: &str =
        "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe";

    pub struct WinToasts<'a> {
        pub app_id: &'a str,
    }

    fn err(e: windows::core::Error) -> crate::Error {
        crate::Error::new(format!("toast: {e}"))
    }

    fn escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    fn data(p: &ToastProgress, seq: u32) -> windows::core::Result<NotificationData> {
        let d = NotificationData::new()?;
        let values = d.Values()?;
        for (k, v) in [
            ("progressTitle", p.title.clone()),
            ("toastBody", p.body.clone()),
            ("progressStatus", p.status.clone()),
            ("progressValue", p.value.to_string()),
            ("progressValueString", p.value_string.clone()),
        ] {
            values.Insert(&HSTRING::from(k), &HSTRING::from(v))?;
        }
        d.SetSequenceNumber(seq)?;
        Ok(d)
    }

    impl WinToasts<'_> {
        fn notifier(&self) -> windows::core::Result<windows::UI::Notifications::ToastNotifier> {
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(self.app_id))
        }
    }

    impl ToastHost for WinToasts<'_> {
        fn show(
            &self,
            tag: &str,
            title: &str,
            body: &str,
            progress: Option<&ToastProgress>,
            seq: u32,
        ) -> crate::Result<()> {
            let bar = if progress.is_some() {
                r#"<progress title="{progressTitle}" value="{progressValue}" valueStringOverride="{progressValueString}" status="{progressStatus}"/>"#
            } else {
                ""
            };
            // With a bar the text lines are bound too, so `update` changes them as well.
            let (title, body) = if progress.is_some() {
                ("{progressTitle}".to_string(), "{toastBody}".to_string())
            } else {
                (escape(title), escape(body))
            };
            let xml = format!(
                r#"<toast><visual><binding template="ToastGeneric"><text id="1">{title}</text><text id="2">{body}</text>{bar}</binding></visual><audio silent="true"/></toast>"#
            );
            let show = || -> windows::core::Result<()> {
                let doc = XmlDocument::new()?;
                doc.LoadXml(&HSTRING::from(xml))?;
                let toast = ToastNotification::CreateToastNotification(&doc)?;
                toast.SetTag(&HSTRING::from(tag))?;
                if let Some(p) = progress {
                    toast.SetData(&data(p, seq)?)?;
                }
                self.notifier()?.Show(&toast)
            };
            show().map_err(err)
        }

        fn update(&self, tag: &str, progress: &ToastProgress, seq: u32) -> crate::Result<bool> {
            let r = self
                .notifier()
                .and_then(|n| n.UpdateWithTag(&data(progress, seq)?, &HSTRING::from(tag)))
                .map_err(err)?;
            Ok(r == NotificationUpdateResult::Succeeded)
        }
    }
}

#[cfg(test)]
mod tests {
    // Stays in src: `pub(crate)` notification text and toast logic; no notification backend
    // under MockRuntime.
    use super::*;
    use std::cell::RefCell;

    /// Notification text as an activity fills in (title only → progress → body → progress
    /// clamped to 100 %), then showing it: without a backend `show` fails (so the caller
    /// keeps the window) and nothing is tracked or closable.
    #[test]
    fn activity_text_then_show_without_backend() {
        let mut c = ActivityContent {
            id: "dl".into(),
            title: "Download".into(),
            ..Default::default()
        };
        assert_eq!(notification_text(&c).1, "");
        c.progress = Some(0.4);
        assert_eq!(notification_text(&c).1, "40%");
        c.body = Some("file.zip".into());
        assert_eq!(
            notification_text(&c),
            ("Download".into(), "file.zip · 40%".into())
        );
        c.progress = Some(7.0);
        assert_eq!(notification_text(&c).1, "file.zip · 100%");

        let n = Notifier::default();
        if !Notifier::AVAILABLE {
            assert!(n.show("app", &c).is_err());
            assert!(!n.close(&c.id));
        }
    }

    #[derive(Debug, PartialEq)]
    enum Call {
        /// tag, bar value, seq
        Show(String, Option<f32>, u32),
        Update(String, f32, u32),
    }

    /// Records calls; `update` applies only to a tag shown with a bar and not dismissed.
    #[derive(Default)]
    struct FakeToasts {
        calls: RefCell<Vec<Call>>,
        /// Tags whose shown toast has a bar.
        bars: RefCell<Vec<String>>,
        /// Tag → (title, body) the user sees.
        texts: RefCell<std::collections::HashMap<String, (String, String)>>,
    }

    impl FakeToasts {
        fn dismiss(&self, tag: &str) {
            self.bars.borrow_mut().retain(|t| t != tag);
        }
        fn take(&self) -> Vec<Call> {
            self.calls.take()
        }
    }

    impl ToastHost for FakeToasts {
        fn show(
            &self,
            tag: &str,
            title: &str,
            body: &str,
            p: Option<&ToastProgress>,
            seq: u32,
        ) -> crate::Result<()> {
            self.dismiss(tag);
            self.texts
                .borrow_mut()
                .insert(tag.into(), (title.into(), body.into()));
            if p.is_some() {
                self.bars.borrow_mut().push(tag.into());
            }
            self.calls
                .borrow_mut()
                .push(Call::Show(tag.into(), p.map(|p| p.value), seq));
            Ok(())
        }
        fn update(&self, tag: &str, p: &ToastProgress, seq: u32) -> crate::Result<bool> {
            self.calls
                .borrow_mut()
                .push(Call::Update(tag.into(), p.value, seq));
            let applies = self.bars.borrow().iter().any(|t| t == tag);
            if applies {
                // The text lines of a toast with a bar are bound to its data.
                self.texts
                    .borrow_mut()
                    .insert(tag.into(), (p.title.clone(), p.body.clone()));
            }
            Ok(applies)
        }
    }

    /// Given a download activity shown as a toast,
    /// when it starts without progress, then reports 25 % and 50 %, the user dismisses the
    /// toast, it reports 75 %, and the activity ends,
    /// then every toast is tagged with the id; the first progress (the shown toast has no
    /// bar) shows a toast with a bar again, later ones update it in place with a growing
    /// sequence number; after the dismissal the update does not apply and the toast is
    /// shown again; the end forgets the id.
    #[test]
    fn toast_progress_updates_in_place_and_reshows_when_gone() {
        let host = FakeToasts::default();
        let toasts = Toasts::default();
        let mut c = ActivityContent {
            id: "dl".into(),
            title: "Download".into(),
            ..Default::default()
        };
        let tag = || "dl".to_string();

        toasts.show(&host, &c).unwrap();
        assert_eq!(host.take(), [Call::Show(tag(), None, 1)]);
        assert!(toasts.has("dl"));

        c.progress = Some(0.25);
        toasts.show(&host, &c).unwrap();
        assert_eq!(
            host.take(),
            [
                Call::Update(tag(), 0.25, 2),
                Call::Show(tag(), Some(0.25), 2)
            ]
        );

        c.progress = Some(0.5);
        toasts.show(&host, &c).unwrap();
        assert_eq!(host.take(), [Call::Update(tag(), 0.5, 3)]);

        host.dismiss("dl");
        c.progress = Some(0.75);
        toasts.show(&host, &c).unwrap();
        assert_eq!(
            host.take(),
            [
                Call::Update(tag(), 0.75, 4),
                Call::Show(tag(), Some(0.75), 4)
            ]
        );

        assert!(toasts.close("dl"));
        assert!(!toasts.has("dl") && !toasts.close("dl"));
        c.progress = Some(1.0);
        toasts.show(&host, &c).unwrap();
        assert_eq!(host.take(), [Call::Show(tag(), Some(1.0), 1)]);
    }

    /// Given a toast with a bar showing "Download" / "a.zip · 25%",
    /// when the activity moves on to "Unpack" / "b.zip" at 50 %,
    /// then the in-place update carries the new title and body too: the user sees
    /// "Unpack" / "b.zip · 50%", not the first file's text with a new bar.
    #[test]
    fn toast_update_in_place_changes_title_and_body() {
        let host = FakeToasts::default();
        let toasts = Toasts::default();
        let mut c = ActivityContent {
            id: "dl".into(),
            title: "Download".into(),
            body: Some("a.zip".into()),
            progress: Some(0.25),
            ..Default::default()
        };
        toasts.show(&host, &c).unwrap();
        c.title = "Unpack".into();
        c.body = Some("b.zip".into());
        c.progress = Some(0.5);
        toasts.show(&host, &c).unwrap();
        assert_eq!(
            host.take(),
            [
                Call::Show("dl".into(), Some(0.25), 1),
                Call::Update("dl".into(), 0.5, 2)
            ]
        );
        assert_eq!(
            host.texts.borrow()["dl"],
            ("Unpack".to_string(), "b.zip · 50%".to_string())
        );
    }
}
