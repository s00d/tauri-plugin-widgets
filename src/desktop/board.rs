//! Widgets Board cards (Windows): built from the stored config, rebuilt on data changes.

use tauri::Runtime;

#[cfg(target_os = "windows")]
use super::windows_locale;
use super::Widget;
#[cfg(target_os = "windows")]
use crate::{models::WidgetConfig, store};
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
    ///
    /// Never built here: the caller is a command (`setWidgetConfig`, `setWidgetData`) or a
    /// fetch, and a build (card plus rasterized canvases and icons) took it tens to hundreds
    /// of ms. The widget's `BoardCard` job builds it on the scheduler thread, now or when
    /// the bound is up.
    #[cfg(target_os = "windows")]
    pub(crate) fn write_board_card(
        &self,
        config: &WidgetConfig,
        group: &str,
        widget_id: &str,
    ) -> crate::Result<()> {
        let wait = self.board_card_wait(widget_id, false);
        self.board_card_at(config, group, widget_id, self.now_ms() + wait);
        Ok(())
    }

    /// Time left before the widget's card may be written again; `take`: when it may be
    /// written now, count this as the write.
    #[cfg(target_os = "windows")]
    fn board_card_wait(&self, widget_id: &str, take: bool) -> u64 {
        let now = self.mono_ms();
        let mut last = self.board_writes.lock().unwrap();
        let wait = last
            .get(widget_id)
            .map_or(0, |at| (at + BOARD_CARD_MIN_MS).saturating_sub(now));
        if take && wait == 0 {
            last.insert(widget_id.to_string(), now);
        }
        wait
    }

    /// The `BoardCard` job: build the card now, or wait for the bound.
    #[cfg(target_os = "windows")]
    fn board_card_due(
        &self,
        config: &WidgetConfig,
        group: &str,
        widget_id: &str,
    ) -> crate::Result<()> {
        match self.board_card_wait(widget_id, true) {
            0 => self.build_board_card(config, group, widget_id),
            wait => {
                self.board_card_at(config, group, widget_id, self.now_ms() + wait);
                Ok(())
            }
        }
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
                    if let Err(e) = w.board_card_due(&cfg, &group, &widget_id) {
                        log::warn!("widgets: board card of {widget_id}: {e}");
                    }
                }
            }),
        );
    }

    /// The card from the store as it is now ([`crate::board::card_for`], the core the
    /// provider's helper runs with the app closed), written when it changed.
    #[cfg(target_os = "windows")]
    fn build_board_card(
        &self,
        config: &WidgetConfig,
        group: &str,
        widget_id: &str,
    ) -> crate::Result<()> {
        let images = self.image_store(group)?;
        let (now, locale) = (self.now_ms(), windows_locale());
        // Drawn under the store lock from the map just read: a provider tap in between is
        // never drawn over with the state before it.
        let mut built: Option<Option<u64>> = None;
        self.update_items(group, |map| {
            let Some(delta) =
                crate::board::card_for(map, widget_id, config, group, now, &locale, Some(&images))
            else {
                return Vec::new();
            };
            let next_key = crate::board::ac_next_key(widget_id);
            built = Some(
                delta
                    .iter()
                    .find(|(k, _)| *k == next_key)
                    .and_then(|(_, v)| v.as_ref()?.readable()?.parse::<u64>().ok()),
            );
            delta
                .into_iter()
                .filter(|(k, v)| map.get(k) != v.as_ref())
                .collect()
        })?;
        let Some(next) = built else {
            return Ok(());
        };
        // One timer per widget (`JobKey::BoardCard`): a rebuild replaces it.
        // Next entry or a running timer's next tick (`ac:next:`). Never "`source` due":
        // a placement that is not fetched stayed due, and the card rebuilt in a loop.
        match next {
            Some(at) => self.board_card_at(config, group, widget_id, at),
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
