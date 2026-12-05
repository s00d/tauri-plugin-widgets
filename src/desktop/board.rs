//! Widgets Board cards (Windows): built from the stored config, rebuilt on data changes.

use tauri::Runtime;

#[cfg(target_os = "windows")]
use super::windows_locale;
use super::Widget;
#[cfg(target_os = "windows")]
use crate::{error::Error, models::WidgetConfig, store};
#[cfg(target_os = "windows")]
use tauri::Manager;

/// A widget's Board card is written at most once per this long. The provider re-reads the
/// store file on every change, and a live preset pushing data every 100–200 ms rewrote the
/// card each tick. Each card update costs the Widgets Board itself about 1.3 s of CPU (a
/// 23 kB card with 30 inline images, Windows 11 ARM VM): at 1 s the Board still used more
/// than a core, at 5 s about a quarter of one. A glanceable Board card loses nothing at 5 s.
/// Writes in between wait in the widget's one `BoardCard` job, which writes the newest
/// config and data when the bound is up.
#[cfg(target_os = "windows")]
pub const BOARD_CARD_MIN_MS: u64 = 5_000;

impl<R: Runtime> Widget<R> {
    /// Widgets Board: one Adaptive Card with a body per size (`$when` on
    /// `$host.widgetSize`), resolved for now (entries, `{{…}}`, `setWidgetData`). While the
    /// app runs, the card is rebuilt at the next scheduled entry. Coalesced to one write per
    /// [`BOARD_CARD_MIN_MS`]; an unchanged card writes nothing (`set_items`).
    #[cfg(target_os = "windows")]
    pub(crate) fn write_board_card(
        &self,
        config: &WidgetConfig,
        group: &str,
        widget_id: &str,
    ) -> crate::Result<()> {
        let now = self.mono_ms();
        let wait = {
            let mut last = self.board_writes.lock().unwrap();
            let wait = last
                .get(widget_id)
                .map_or(0, |at| (at + BOARD_CARD_MIN_MS).saturating_sub(now));
            if wait == 0 {
                last.insert(widget_id.to_string(), now);
            }
            wait
        };
        if wait > 0 {
            self.board_card_at(config, group, widget_id, self.now_ms() + wait);
            return Ok(());
        }
        self.build_board_card(config, group, widget_id)
    }

    /// The widget's one `BoardCard` job: rebuild at wall time `at` from the config then.
    #[cfg(target_os = "windows")]
    fn board_card_at(&self, config: &WidgetConfig, group: &str, widget_id: &str, at: u64) {
        let (config, group, widget_id) = (config.clone(), group.to_string(), widget_id.to_string());
        self.sched.at_wall(
            crate::schedule::JobKey::BoardCard(widget_id.clone()),
            at,
            Box::new(move |app| {
                if let Some(w) = app.try_state::<Widget<R>>() {
                    let current = w.get_widget_config(&group, &widget_id).ok().flatten();
                    let cfg = current.unwrap_or(config);
                    let _ = w.write_board_card(&cfg, &group, &widget_id);
                }
            }),
        );
    }

    #[cfg(target_os = "windows")]
    fn build_board_card(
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
        let now = self.now_ms();
        let raw = serde_json::to_value(config).unwrap_or_default();
        // The Board cannot fetch: the host does (ADR 0008 §4), and rebuilds the card. A card
        // write never fetches: only a pinned placement does ([`Self::sync_board_sources`]),
        // on its `Fetch` job, and a finished fetch rebuilds the card.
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
        // One timer per widget (`JobKey::BoardCard`): a rebuild replaces it.
        // Next entry or a running timer's next minute (`card_change`). Never "`source` due":
        // a placement that is not fetched stayed due, and the card rebuilt in a loop.
        let wake = [crate::resolve::next_change_ms(&raw, now), card_change]
            .into_iter()
            .flatten()
            .min();
        match wake {
            Some(at) => self.board_card_at(&config, group, widget_id, at),
            None => self
                .sched
                .cancel(&crate::schedule::JobKey::BoardCard(widget_id.to_string())),
        }
        Ok(())
    }

    /// The Board shows what the provider lists (`board_widgets`): those placements fetch
    /// when due, the others stop. A Board instance draws the widget's config unless it has
    /// its own (`id#instance`), as its card does. The tap poll runs it.
    #[cfg(target_os = "windows")]
    pub(crate) fn sync_board_sources(&self) {
        let groups = self.store.known_groups.lock().unwrap().clone();
        for group in groups {
            let raw = self
                .get_items(store::BOARD_WIDGETS_KEY, &group)
                .ok()
                .flatten()
                .unwrap_or_default();
            let pinned = store::parse_board_widgets(&raw)
                .into_iter()
                .map(|b| {
                    let own = b.instance.filter(|i| {
                        let scoped = store::scoped_id(&b.widget_id, Some(i));
                        matches!(self.get_widget_config(&group, &scoped), Ok(Some(_)))
                    });
                    (b.widget_id, own)
                })
                .collect();
            self.board_shows(&group, &pinned);
        }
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
