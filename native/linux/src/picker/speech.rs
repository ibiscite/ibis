//! What a screen reader says as the results change.

use super::*;

impl Picker {
    pub(super) fn cancel_speech(&self) -> Option<(String, PickerResultAnnouncement)> {
        let pending = self.pending_speech.take()?;
        pending.timer.remove();
        Some((pending.query, pending.results))
    }

    pub(super) fn announce_change(self: &Rc<Self>, typed: u64, change: &PickerAnnouncement, order: Option<String>) {
        let query = self.search.text();
        let pending = self
            .cancel_speech()
            .filter(|(old, _)| old == query.as_str())
            .map(|(_, results)| results);
        let results = match (
            change.results.as_ref().map(|r| PickerResultAnnouncement {
                count: r.count.clone(),
                selection: r.selection.clone(),
                keep_count: r.keep_count,
                delay_ms: r.delay_ms,
            }),
            pending,
        ) {
            (Some(mut next), Some(old)) if next.keep_count && old.count.is_some() => {
                next.count = old.count;
                next.delay_ms = old.delay_ms;
                Some(next)
            }
            (next, old) => next.or(old),
        };
        let mut parts = change.citation.clone();
        parts.extend(order);
        parts.extend(change.notice.clone());
        parts.extend(change.hint.clone());
        let results = results.filter(|r| typed == self.typed.get() && (r.count.is_some() || r.selection.is_some()));
        if !parts.is_empty() {
            self.speak(parts, results);
        } else if let Some(results) = results {
            let picker = Rc::downgrade(self);
            let timer = glib::timeout_add_local_once(Duration::from_millis(results.delay_ms.into()), move || {
                if let Some(picker) = picker.upgrade()
                    && let Some(pending) = picker.pending_speech.take()
                    && pending.query == picker.search.text()
                {
                    picker.speak(Vec::new(), Some(pending.results));
                }
            });
            self.pending_speech.replace(Some(PendingSpeech {
                query: query.into(),
                results,
                timer,
            }));
        }
    }

    pub(crate) fn speak(&self, mut parts: Vec<String>, results: Option<PickerResultAnnouncement>) {
        if let Some(results) = results {
            parts.extend(results.count);
            parts.extend(results.selection);
        }
        // GTK 4.22 falls back to its test backend when there is no
        // accessibility bus. Its realized context has no announce callback.
        if self.search.is_mapped()
            && glib::Type::from_name("GtkTestATContext").is_none()
            && !self.row_menu_open.get()
            && self
                .search
                .root()
                .and_downcast::<adw::ApplicationWindow>()
                .is_some_and(|window| window.is_active() && window.visible_dialog().is_none())
        {
            self.search
                .announce(&parts.join("\n"), gtk::AccessibleAnnouncementPriority::Medium);
        }
    }
}
