//! A settings profile's current picker app run, independent of its saved recents.
use crate::{Engine, recents::List};
use ibis_core::contract::{ItemRef, LibraryObject, Snapshot};
use ibis_core::destination::AppId;
use ibis_os::sync::MutexExt;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct AppRuns(Mutex<Option<(String, List)>>);

impl AppRuns {
    pub(super) fn open(self: &Arc<Self>, run: &str, app: Option<&AppId>) -> Option<AppReferenceList> {
        if run.len() != 32 || !run.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        let mut active = self.0.recover_lock();
        if active.as_ref().is_none_or(|(id, _)| id != run) {
            *active = Some((run.into(), List::default()));
        }
        let app = app?.normalized();
        if app.is_empty() || app.len() > 512 || app.chars().any(char::is_control) {
            return None;
        }
        Some(AppReferenceList {
            runs: Arc::clone(self),
            run: run.into(),
            app,
        })
    }

    pub(super) fn forget(&self) {
        if let Some((_, list)) = self.0.recover_lock().as_mut() {
            *list = List::default();
        }
    }
}

pub(crate) struct AppReferenceList {
    runs: Arc<AppRuns>,
    run: String,
    app: String,
}

impl AppReferenceList {
    pub(super) fn record(&self, items: &[ItemRef]) {
        let mut active = self.runs.0.recover_lock();
        if let Some((run, list)) = active.as_mut()
            && run == &self.run
        {
            list.note_here(&self.app, items);
        }
    }

    pub(super) fn in_library(&self, engine: &Engine) -> Option<(Arc<Snapshot>, Vec<ItemRef>)> {
        let mut items = self
            .runs
            .0
            .recover_lock()
            .as_ref()
            .filter(|(run, _)| run == &self.run)
            .map_or_else(Vec::new, |(_, list)| list.app_items(&self.app).to_vec());
        if items.is_empty() {
            return None;
        }
        let snapshot = engine.snapshot().ok()?;
        items.retain(|id| {
            snapshot
                .get(id)
                .is_some_and(|item| matches!(item.object, LibraryObject::Record(_)))
        });
        (!items.is_empty()).then_some((snapshot, items))
    }
}
