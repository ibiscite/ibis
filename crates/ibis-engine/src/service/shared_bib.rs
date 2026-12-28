//! A group's `.bib` at a web address, read only.
//!
//! The person chooses the address. Ibis fetches it then, and again only when
//! they ask to reload; every other opening reads the copy kept on this
//! computer. Nothing but the address is sent, and nothing is ever written to it.
use super::{Engine, error, sources};
use crate::Cancellation;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, LibraryId, LibraryKind};
use ibis_os::atomic_file::AtomicFile;
use ibis_os::sync::MutexExt;
use ibis_sources::LoadedLibrary;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const FOLDER: &str = "shared-bib";

/// The public `https` address of a shared bibliography.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(with = "String")]
pub struct SharedBib(String);

impl std::str::FromStr for SharedBib {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        const WRONG: &str = "expected a public https address without a user name or password";
        let url = crate::online::http::link(text).map_err(|_| WRONG)?;
        if url.scheme() != "https" || ibis_core::citable::PublicUrl::new(url.as_str()).is_none() {
            return Err(WRONG);
        }
        Ok(Self(url.into()))
    }
}

impl TryFrom<String> for SharedBib {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<SharedBib> for String {
    fn from(bib: SharedBib) -> Self {
        bib.0
    }
}

impl std::fmt::Display for SharedBib {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl SharedBib {
    /// A name to show: the site, after the file's name when it says `.bib`.
    /// The rest of an address can hold a private token, so it is left out.
    pub fn name(&self) -> String {
        let Ok(url) = url::Url::parse(&self.0) else {
            return String::new();
        };
        let host = url.host_str().unwrap_or_default();
        let file = url
            .path_segments()
            .and_then(|mut parts| parts.next_back())
            .filter(|name| {
                Path::new(name)
                    .extension()
                    .is_some_and(|end| end.eq_ignore_ascii_case("bib"))
            })
            .filter(|name| name.len() <= 80 && !name.contains('%'));
        file.map_or_else(|| host.to_owned(), |file| format!("{file} ({host})"))
    }

    /// Stands for the address where the address itself should not be kept.
    pub(crate) fn digest(&self) -> Fingerprint {
        Fingerprint::of_bytes(self.0.as_bytes())
    }

    /// Where the copy on this computer is kept.
    pub fn kept_file(&self) -> Option<PathBuf> {
        Some(self.file_in(&crate::identity::cache_dir()?))
    }

    fn file_in(&self, cache: &Path) -> PathBuf {
        cache.join(FOLDER).join(format!("{}.bib", self.digest().as_str()))
    }
}

fn unread() -> EngineError {
    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::SharedBibUnread)
}

fn unkept() -> EngineError {
    error(ErrorCode::SourceUnavailable)
}

impl Engine {
    fn shared_bib_file(&self, bib: &SharedBib) -> Result<PathBuf, EngineError> {
        // A test's copy stays beside its settings, never in the person's own cache.
        #[cfg(test)]
        if let Some(folder) = self.settings_path().and_then(Path::parent) {
            return Ok(bib.file_in(folder));
        }
        bib.kept_file().ok_or_else(unkept)
    }

    /// Fetch `bib`, keep a copy on this computer and open it. Answers how
    /// many references it holds. After any failure the kept copy, the open
    /// library and the saved choice are as they were.
    pub fn fetch_shared_bib(&self, bib: &SharedBib, cancel: &Cancellation) -> Result<usize, EngineError> {
        let text = crate::online::shared_bib::text(&self.online_http(cancel)?, &bib.0, cancel)?;
        let loaded = ibis_sources::load_shared_bib(&bib.0, &text).map_err(sources::source_error)?;
        cancel.check()?;
        let file = self.shared_bib_file(bib)?;
        file.parent()
            .ok_or(std::io::ErrorKind::InvalidInput.into())
            .and_then(ibis_os::paths::private_folder)
            .and_then(|()| AtomicFile::new(&file, text.as_bytes())?.replace())
            .map_err(|_| unkept())?;
        self.publish_shared_bib(bib, loaded, SystemTime::now(), None)
    }

    /// Open `bib` from the copy kept on this computer. Only `reload`, which
    /// the person asks for, goes online; when that fails the copy stays open
    /// and says so.
    pub(crate) fn open_shared_bib(
        &self,
        bib: &SharedBib,
        reload: bool,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        let failure = match reload.then(|| self.fetch_shared_bib(bib, cancel)) {
            None => None,
            Some(Ok(_)) => return Ok(()),
            Some(Err(failure)) if failure.code == ErrorCode::Cancelled => return Err(failure),
            Some(Err(failure)) => Some(failure),
        };
        let (loaded, kept_at) = self.kept_shared_bib(bib).map_err(|error| failure.unwrap_or(error))?;
        cancel.check()?;
        self.publish_shared_bib(bib, loaded, kept_at, failure).map(|_| ())
    }

    fn kept_shared_bib(&self, bib: &SharedBib) -> Result<(LoadedLibrary, SystemTime), EngineError> {
        let file = std::fs::File::open(self.shared_bib_file(bib)?).map_err(|_| unread())?;
        let kept_at = file
            .metadata()
            .and_then(|about| about.modified())
            .map_err(|_| unread())?;
        let mut text = String::new();
        file.take(ibis_sources::MAX_LIBRARY_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|_| unread())?;
        // Ibis checked the copy before keeping it: one that no longer reads was damaged.
        let loaded = ibis_sources::load_shared_bib(&bib.0, &text).map_err(|_| unread())?;
        Ok((loaded, kept_at))
    }

    fn publish_shared_bib(
        &self,
        bib: &SharedBib,
        mut loaded: LoadedLibrary,
        kept_at: SystemTime,
        failure: Option<EngineError>,
    ) -> Result<usize, EngineError> {
        loaded.snapshot.reuse_unchanged(self.snapshot()?.as_ref());
        let mut info = sources::info(&loaded);
        info.updated_at_ms = kept_at
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()
            .and_then(|time| u64::try_from(time.as_millis()).ok())
            .unwrap_or(info.updated_at_ms);
        info.refresh_error = failure.map(|failure| failure.code);
        info.refresh_reason = failure.and_then(|failure| failure.reason);
        let references = info.objects;
        let mut open = self.resources.shared_bib.recover_lock();
        self.shared.publish(
            vec![(info, &loaded.snapshot)],
            |old| old.kind == LibraryKind::SharedBib,
            None,
        )?;
        *open = Some(bib.clone());
        Ok(references)
    }

    /// The person asked to read their libraries again, or only `library`.
    /// [`Engine::reload_libraries`] also runs by itself, such as after a
    /// write, so it never fetches a shared bibliography. An AI app's reload
    /// reads the kept copy.
    pub(crate) fn reload_requested(
        &self,
        library: Option<&LibraryId>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        let bib = self.resources.shared_bib.recover_lock().clone();
        let open = self
            .state()?
            .libraries
            .values()
            .find(|info| info.kind == LibraryKind::SharedBib)
            .map(|info| info.id.clone());
        if let (Some(bib), Some(open)) = (bib, open)
            && library.is_none_or(|library| *library == open)
        {
            self.open_shared_bib(&bib, !self.for_ai_app, cancel)?;
            if library.is_some() {
                return Ok(());
            }
        }
        self.reload_libraries(library, cancel)
    }
}
