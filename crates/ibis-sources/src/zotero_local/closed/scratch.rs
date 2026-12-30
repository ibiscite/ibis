//! SQLite creates siblings beside the copy. No other file belongs here.
use super::source::{DATABASE, JOURNAL, LOG};
use ibis_os::scratch::Area;
pub(super) use ibis_os::scratch::Scratch;
#[cfg(test)]
pub(super) use ibis_os::scratch::{create_directory, directory, private};
use std::path::Path;

const FILES: [&str; 4] = [DATABASE, LOG, JOURNAL, "zotero.sqlite-shm"];
pub(super) const COPIES: Area = {
    let area = Area::files("ibis-zotero-", |name| FILES.iter().any(|file| name == *file));
    #[cfg(test)]
    let area = area.on_step(stop);
    area
};

/// Run even when Zotero is now live, absent or the last read is still current.
pub(crate) fn recover() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| remove_left_behind(&std::env::temp_dir()));
}

pub(super) fn remove_left_behind(root: &Path) {
    COPIES.recover(root);
}

#[cfg(test)]
pub(super) fn stop(stage: &str) {
    if std::env::var("IBIS_TEST_ZOTERO_STOP").as_deref() == Ok(stage) {
        std::process::exit(77);
    }
}
