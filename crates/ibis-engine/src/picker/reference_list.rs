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

#[derive(Clone)]
pub(crate) struct AppReferenceList {
    runs: Arc<AppRuns>,
    run: String,
    app: String,
}

pub(super) struct ResolvedList {
    pub snapshot: Arc<Snapshot>,
    pub items: Vec<ItemRef>,
    pub epoch: Arc<()>,
}

impl AppReferenceList {
    pub(super) fn record(&self, epoch: &Arc<()>, items: &[ItemRef]) {
        let mut active = self.runs.0.recover_lock();
        if let Some((run, list)) = active.as_mut()
            && run == &self.run
            && Arc::ptr_eq(epoch, &list.epoch())
        {
            list.note_here(&self.app, items);
        }
    }

    pub(super) fn epoch(&self) -> Option<Arc<()>> {
        self.runs
            .0
            .recover_lock()
            .as_ref()
            .filter(|(run, _)| run == &self.run)
            .map(|(_, list)| list.epoch())
    }

    pub(super) fn is_current(&self, epoch: &Arc<()>) -> bool {
        self.epoch().is_some_and(|current| Arc::ptr_eq(epoch, &current))
    }

    pub(super) fn in_library(&self, engine: &Engine) -> Option<ResolvedList> {
        let (epoch, mut items) = self
            .runs
            .0
            .recover_lock()
            .as_ref()
            .filter(|(run, _)| run == &self.run)
            .map(|(_, list)| (list.epoch(), list.app_items(&self.app).to_vec()))?;
        if items.is_empty() {
            return None;
        }
        let snapshot = engine.snapshot().ok()?;
        items.retain(|id| {
            snapshot
                .get(id)
                .is_some_and(|item| matches!(item.object, LibraryObject::Record(_)))
        });
        (!items.is_empty()).then_some(ResolvedList { snapshot, items, epoch })
    }
}
