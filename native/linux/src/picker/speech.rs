//! What a screen reader says as the results change.

use super::*;

impl Picker {
    pub(super) fn cancel_speech(&self) -> Option<(String, PickerResultAnnouncement)> {
        let pending = self.pending_speech.take()?;
        pending.timer.remove();
        Some((pending.query, pending.results))
    }

    pub(super) fn announce_change(self: &Rc<Self>, query: &str, change: PickerAnnouncement) {
        let pending = self
            .cancel_speech()
            .filter(|(old, _)| old == query)
            .map(|(_, results)| results);
        let results = match (change.results, pending) {
            (Some(mut next), Some(old)) if next.keep_count && old.count.is_some() => {
                next.count = old.count;
                next.delay_ms = old.delay_ms;
                Some(next)
            }
            (next, old) => next.or(old),
        };
        let mut parts = change.citation;
        parts.extend(change.notice);
        parts.extend(change.hint);
        let results =
            results.filter(|r| (r.count.is_some() || r.selection.is_some()) && self.format.reference_query() == query);
        if !parts.is_empty() {
            self.speak(parts, results);
        } else if let Some(results) = results {
            let picker = Rc::downgrade(self);
            let timer = glib::timeout_add_local_once(Duration::from_millis(results.delay_ms.into()), move || {
                if let Some(picker) = picker.upgrade()
                    && let Some(pending) = picker.pending_speech.take()
                    && pending.query == picker.format.reference_query()
                {
                    picker.speak(Vec::new(), Some(pending.results));
                }
            });
            self.pending_speech.replace(Some(PendingSpeech {
                query: query.to_owned(),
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
        if self.search.is_mapped()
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

    /// The app takes the citation itself and is slow to: say what the picker waits for.
    pub(super) fn say_waiting(self: &Rc<Self>, words: String) {
        let picker = Rc::downgrade(self);
        let (presentation, input) = (self.presentation.get(), self.input_revision.get());
        glib::timeout_add_local_once(Duration::from_millis(500), move || {
            if let Some(picker) = picker.upgrade()
                && picker
                    .stream
                    .take()
                    .map(|stream| picker.stream.set(Some(stream)))
                    .is_none()
                && picker.presentation.get() == presentation
                && picker.input_revision.get() == input
            {
                picker.set_status(&words);
                picker
                    .search
                    .announce(&words, gtk::AccessibleAnnouncementPriority::Medium);
            }
        });
    }
}
