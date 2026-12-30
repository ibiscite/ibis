//! A settings profile's current picker app run, independent of its saved recents.
use super::draft::KeptItem;
use crate::{Engine, MAX_CITATION_ITEMS};
use ibis_core::contract::{Fingerprint, ItemRef, Snapshot};
use ibis_core::destination::AppId;
use ibis_os::sync::MutexExt;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct AppRuns(Mutex<Option<(String, Cited)>>);

const MAX_APPS: usize = 20;

#[derive(Clone, PartialEq, Eq)]
enum Scope {
    App(String),
    Writer(Fingerprint),
}

/// The references cited in each app or Writer document, in the order first cited there; memory only.
#[derive(Default)]
struct Cited {
    epoch: Arc<()>,
    apps: Vec<(Scope, Vec<KeptItem>)>,
}

impl Cited {
    fn note(&mut self, app: &Scope, items: &[KeptItem]) {
        let at = self.apps.iter().position(|(id, _)| id == app).unwrap_or_else(|| {
            if self.apps.len() >= MAX_APPS {
                self.apps.remove(0);
            }
            self.apps.push((app.clone(), Vec::new()));
            self.apps.len() - 1
        });
        let cited = &mut self.apps[at].1;
        for new in items {
            let known = |kept: &KeptItem| kept.item == new.item && kept.work.can_be(&new.work);
            if !cited.iter().any(known) && cited.len() < MAX_CITATION_ITEMS {
                cited.push(new.clone());
            }
        }
    }
}

impl AppRuns {
    pub(super) fn open(
        self: &Arc<Self>,
        run: &str,
        app: Option<&AppId>,
        writer_id: Option<&Fingerprint>,
    ) -> Option<AppReferenceList> {
        if run.len() != 32 || !run.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        let mut active = self.0.recover_lock();
        if active.as_ref().is_none_or(|(id, _)| id != run) {
            *active = Some((run.into(), Cited::default()));
        }
        let target = app?;
        let app = target.normalized();
        if app.is_empty() || app.len() > 512 || app.chars().any(char::is_control) {
            return None;
        }
        Some(AppReferenceList {
            runs: Arc::clone(self),
            run: run.into(),
            app: if cfg!(target_os = "linux") && super::delivery::is_writer(target) {
                Scope::Writer(writer_id?.clone())
            } else {
                Scope::App(app)
            },
        })
    }

    pub(super) fn forget(&self) {
        if let Some((_, list)) = self.0.recover_lock().as_mut() {
            *list = Cited::default();
        }
    }
}

#[derive(Clone)]
pub(crate) struct AppReferenceList {
    runs: Arc<AppRuns>,
    run: String,
    app: Scope,
}

pub(super) struct ResolvedList {
    pub snapshot: Arc<Snapshot>,
    pub items: Vec<ItemRef>,
    /// How many works cited here the library doesn't have any more.
    pub lost: usize,
    pub epoch: Arc<()>,
}

impl AppReferenceList {
    pub(super) fn record(&self, epoch: &Arc<()>, items: &[KeptItem]) {
        let mut active = self.runs.0.recover_lock();
        if let Some((run, list)) = active.as_mut()
            && run == &self.run
            && Arc::ptr_eq(epoch, &list.epoch)
        {
            list.note(&self.app, items);
        }
    }

    pub(super) fn epoch(&self) -> Option<Arc<()>> {
        self.runs
            .0
            .recover_lock()
            .as_ref()
            .filter(|(run, _)| run == &self.run)
            .map(|(_, list)| Arc::clone(&list.epoch))
    }

    pub(super) fn is_current(&self, epoch: &Arc<()>) -> bool {
        self.epoch().is_some_and(|current| Arc::ptr_eq(epoch, &current))
    }

    pub(super) fn in_library(&self, engine: &Engine) -> Option<ResolvedList> {
        let (epoch, cited) = {
            let active = self.runs.0.recover_lock();
            let (_, list) = active.as_ref().filter(|(run, _)| run == &self.run)?;
            let (_, cited) = list.apps.iter().find(|(app, _)| app == &self.app)?;
            (Arc::clone(&list.epoch), cited.clone())
        };
        let snapshot = engine.snapshot().ok()?;
        let mut items: Vec<_> = cited.iter().filter_map(|kept| kept.located(&snapshot)).collect();
        let lost = cited.len() - items.len();
        // Two that became one are listed once.
        let mut seen = BTreeSet::new();
        items.retain(|item| seen.insert(item.clone()));
        (!items.is_empty()).then_some(ResolvedList {
            snapshot,
            items,
            lost,
            epoch,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::destination::AppId;

    #[test]
    fn a_work_whose_key_another_got_is_left_out_and_counted() {
        let folder = tempfile::tempdir().unwrap();
        let path = ibis_sources::real_path(folder.path()).unwrap().join("refs.bib");
        let library = |text: &str| {
            std::fs::write(&path, text).unwrap();
            let engine = Engine::new().unwrap().without_file_watches();
            engine.open_file(&path, &crate::Cancellation::default()).unwrap();
            engine
        };
        let kept = |engine: &Engine| -> Vec<_> {
            let snapshot = engine.snapshot().unwrap();
            let records = snapshot.objects().iter().filter_map(|item| item.object.as_record());
            records
                .map(|record| KeptItem {
                    item: record.id.clone(),
                    work: crate::service::verification::ConfirmedWork::read(record),
                    details: Default::default(),
                    page_proposed: false,
                    origin: Default::default(),
                })
                .collect()
        };
        let runs = Arc::new(AppRuns::default());
        let app = AppId::named("invented.editor", ibis_core::destination::System::Macos);
        let list = runs.open(&"a".repeat(32), Some(&app), None).unwrap();
        let epoch = list.epoch().unwrap();
        let moon = "@book{moon,title={Invented moon},author={Vale, Mira},year={2020}}\n";
        list.record(
            &epoch,
            &kept(&library(&format!(
                "{moon}@book{{fen,title={{Paper bridges}},author={{Fen, Tavi}},year={{1998}}}}\n"
            ))),
        );
        let engine = library(&format!(
            "{moon}@book{{fen,title={{Tides of salt}},author={{Tern, Kai}},year={{2021}}}}\n"
        ));
        let found = list.in_library(&engine).unwrap();
        assert_eq!((found.items.len(), found.lost), (1, 1));
        assert!(found.items[0].key.ends_with("moon"));
        // Cited in its turn, the new work is listed too.
        list.record(&epoch, &kept(&engine));
        let found = list.in_library(&engine).unwrap();
        assert_eq!((found.items.len(), found.lost), (2, 1));
    }
}
