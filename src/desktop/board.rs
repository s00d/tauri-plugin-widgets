//! Widgets Board cards (Windows): built from the stored config, rebuilt on data changes.

use tauri::Runtime;

use super::Widget;
#[cfg(target_os = "windows")]
use super::{fetch, windows_locale};
#[cfg(target_os = "windows")]
use crate::{error::Error, models::WidgetConfig, store};
#[cfg(target_os = "windows")]
use tauri::Manager;

impl<R: Runtime> Widget<R> {
    /// Widgets Board: one Adaptive Card with a body per size (`$when` on
    /// `$host.widgetSize`), resolved for now (entries, `{{…}}`, `setWidgetData`). While the
    /// app runs, the card is rebuilt at the next scheduled entry.
    #[cfg(target_os = "windows")]
    pub(crate) fn write_board_card(
        &self,
        config: &WidgetConfig,
        group: &str,
        widget_id: &str,
    ) -> crate::Result<()> {
        let (id, instance) = match widget_id.split_once(store::INSTANCE_SEPARATOR) {
            Some((id, inst)) => (id, Some(inst)),
            None => (widget_id, None),
        };
        let read_json = |prefix: &str| {
            store::lookup_keys(prefix, id, instance)
                .into_iter()
                .find_map(|k| self.get_items(&k, group).ok().flatten())
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        };
        let host_data = read_json(store::DATA_KEY_PREFIX);
        let fetched = read_json(store::FETCHED_KEY_PREFIX);
        let data = crate::resolve::merge_data([host_data.as_ref(), fetched.as_ref()]);
        let locale = windows_locale();
        let now = store::now_ms();
        let raw = serde_json::to_value(config).unwrap_or_default();
        // The Board cannot fetch: the host does (ADR 0008 §4), and rebuilds the card.
        let key = (
            group.to_string(),
            id.to_string(),
            instance.map(String::from),
        );
        self.source_shown(fetch::BOARD_LABEL, group, id, instance);
        let last_fetch = self.source_attempt(&key);
        // The provider reads only the card: store images go in as `data:` URIs.
        let mut config = config.clone();
        crate::images::inline_store_images(&mut config, &self.image_store(group)?);
        let Some((result, card_change)) =
            crate::adaptive_card::board_card(&config, data.as_ref(), now, &locale, instance)
        else {
            return Ok(());
        };
        let template = serde_json::to_string(&result.card)
            .map_err(|e| Error::new(format!("serialize adaptive card: {e}")))?;
        self.set_items(
            &crate::adaptive_card::ac_template_key(widget_id),
            &template,
            group,
        )?;
        self.set_items(&crate::adaptive_card::ac_data_key(widget_id), "{}", group)?;
        self.set_items(&crate::adaptive_card::ac_group_key(widget_id), group, group)?;
        // One timer per widget: every rebuild bumps the generation, an older sleeper exits.
        let gen = {
            let mut timers = self.board_timers.lock().unwrap();
            let g = timers.entry(widget_id.to_string()).or_insert(0);
            *g += 1;
            *g
        };
        // Next entry, `source` due, or a running timer's next minute (`card_change`).
        let wake = [
            crate::resolve::next_wake_ms(&raw, now, last_fetch),
            card_change,
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(at) = wake {
            let app = self.app.clone();
            let (config, group, widget_id) =
                (config.clone(), group.to_string(), widget_id.to_string());
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(
                    at.saturating_sub(store::now_ms()) + 50,
                ));
                if let Some(w) = app.try_state::<Widget<R>>() {
                    if w.board_timers.lock().unwrap().get(&widget_id) != Some(&gen) {
                        return;
                    }
                    let current = w.get_widget_config(&group, &widget_id).ok().flatten();
                    let cfg = current.unwrap_or(config);
                    let _ = w.write_board_card(&cfg, &group, &widget_id);
                }
            });
        }
        Ok(())
    }

    /// `setWidgetData` changed `{{data.…}}`: rebuild what the host renders itself.
    pub fn data_changed(&self, group: &str, widget_id: &str, instance: Option<&str>) {
        #[cfg(target_os = "windows")]
        {
            let id = store::scoped_id(widget_id, instance);
            let cfg = self
                .get_widget_config(group, &id)
                .ok()
                .flatten()
                .or_else(|| self.get_widget_config(group, widget_id).ok().flatten());
            if let Some(cfg) = cfg {
                let _ = self.write_board_card(&cfg, group, &id);
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = (group, widget_id, instance);
    }
}
