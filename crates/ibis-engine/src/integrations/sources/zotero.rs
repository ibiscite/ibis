// The app, private copies and zotero.org share one integration. The engine
// owns selection, deadlines, web credentials and acceptance of publications.
use super::*;
use crate::{
    LibraryInfo, ZoteroGroup,
    health::{InspectionPolicy, bounded},
    service::sources::info,
};
use ibis_core::contract::{EngineError, ErrorCode, ErrorDetail, diagnostics::ZoteroRead, settings::ZoteroPresence};
use ibis_core::zotero::WebLibrary;
use ibis_sources::zotero_local::api::{self, Presence, TransportError};
use ibis_sources::zotero_source::{self, Group, LiveError, ZoteroError, ZoteroMode, ZoteroSource};
use ibis_sources::zotero_web::WebCopy;
use std::{collections::BTreeMap, sync::Arc};

pub(crate) struct Module;

impl Source for Module {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            label: "choice-use-zotero",
            control: SourceControl::Zotero {
                web_label: "choice-use-zotero-web",
            },
        }
    }
}

pub(crate) enum LocalRead {
    Refresh(bool),
    SavedProfile,
}

pub(crate) struct Local<'a> {
    pub source: &'a mut ZoteroSource,
    pub read: LocalRead,
    pub port: Option<u16>,
    pub on_full: &'a mut dyn FnMut() -> Result<(), LiveError>,
    #[cfg(test)]
    pub discovery: Option<&'a (Arc<zotero_source::discovery::Discovery>, PathBuf)>,
}

impl Local<'_> {
    fn acquire(&mut self, cancel: &Cancellation) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        let cancel = cancel.clone();
        let cancelled = move || cancel.is_cancelled();
        if cancelled() {
            return Err(LiveError::Cancelled.into());
        }
        let LocalRead::Refresh(reload) = self.read else {
            (self.on_full)()?;
            #[cfg(test)]
            if let Some((found, cache)) = self.discovery {
                return self.source.refresh_saved_discovered(found, cache, Arc::new(cancelled));
            }
            return self.source.refresh_saved_profile(Arc::new(cancelled));
        };
        #[cfg(test)]
        if let Some((found, cache)) = self.discovery {
            let port = self.port.unwrap_or(zotero_source::DEFAULT_PORT);
            return self.source.refresh_discovered(
                port,
                Ok(found),
                Some(ibis_sources::zotero_local::closed::ClosedReader::for_fixture(cache)),
                reload,
                Arc::new(cancelled),
                &mut self.on_full,
            );
        }
        match self.port {
            Some(port) => self
                .source
                .refresh_observed(port, reload, &cancelled, &mut self.on_full),
            None => self
                .source
                .refresh_native(reload, Arc::new(cancelled), &mut self.on_full),
        }
    }
}

impl Reader<Local<'_>> for Module {
    type Output = Vec<(LibraryInfo, Arc<LoadedLibrary>)>;
    type Error = ZoteroError;

    fn read(&self, cx: Context<'_>, mut choice: Local<'_>) -> Result<Self::Output, ZoteroError> {
        let loaded = choice.acquire(cx.cancel)?;
        let source = choice.source;
        Ok(loaded
            .into_iter()
            .zip(source.libraries())
            .map(|(loaded, library)| {
                let mut entry = info(&loaded);
                entry.zotero = Some(library);
                entry.zotero_read = source.mode().map(|mode| match mode {
                    ZoteroMode::Live => ZoteroRead::Live,
                    ZoteroMode::Closed => ZoteroRead::Closed,
                    ZoteroMode::Cached { read_at_ms } => {
                        let sharing = zotero_error(LiveError::NotAllowed.into());
                        entry.refresh_error = Some(sharing.code);
                        entry.refresh_reason = sharing.reason;
                        entry.updated_at_ms = read_at_ms;
                        ZoteroRead::Cached
                    }
                });
                (entry, loaded)
            })
            .collect())
    }
}

/// The web owner passes only its authorized, complete group/user copies.
pub(crate) struct Web<'a> {
    pub libraries: &'a [WebLibrary],
    pub copies: &'a BTreeMap<WebLibrary, Arc<WebCopy>>,
    pub previous: &'a Snapshot,
}

impl Reader<Web<'_>> for Module {
    type Output = Vec<(LibraryInfo, Arc<LoadedLibrary>)>;
    type Error = ZoteroError;

    fn read(&self, cx: Context<'_>, choice: Web<'_>) -> Result<Self::Output, ZoteroError> {
        choice
            .libraries
            .iter()
            .map(|library| {
                let copy = choice
                    .copies
                    .get(library)
                    .filter(|copy| copy.library() == *library)
                    .ok_or(ZoteroError::LibraryNotFound)?;
                let mut read = copy.loaded(&|| cx.cancel.is_cancelled())?;
                if let Some(read) = Arc::get_mut(&mut read) {
                    read.snapshot.reuse_unchanged(choice.previous);
                }
                let mut observed = info(&read);
                observed.zotero_web = Some(copy.library());
                Ok((observed, read))
            })
            .collect()
    }
}

pub(crate) fn zotero_error(failure: ZoteroError) -> EngineError {
    let code = if failure.cancelled() {
        ErrorCode::Cancelled
    } else if failure.limited() {
        ErrorCode::ResourceLimit
    } else if failure.newer() {
        ErrorCode::NewerFormat
    } else if failure == ZoteroError::InvalidData || failure == ZoteroError::Selection {
        ErrorCode::BadInput
    } else if failure == ZoteroError::LibraryNotFound {
        ErrorCode::NotFound
    } else {
        ErrorCode::SourceUnavailable
    };
    EngineError {
        reason: failure.reason(),
        detail: failure.schema_table().map(|table| ErrorDetail { table }),
        ..EngineError::new(code)
    }
}

pub fn find_zotero(
    policy: InspectionPolicy,
    include_closed: bool,
    cancel: &Cancellation,
) -> Result<ZoteroPresence, EngineError> {
    if policy != InspectionPolicy::Setup {
        return Err(ErrorCode::BadInput.into());
    }
    let result = bounded(cancel, move |token| {
        let presence = api::presence(&mut zotero_source::LocalZotero::default());
        token.check()?;
        Ok(match presence {
            Presence::TooOld => return Err(zotero_error(LiveError::TooOld.into())),
            Presence::Available => ZoteroPresence::Available,
            Presence::AccessOff => ZoteroPresence::AccessOff,
            Presence::Absent if include_closed && zotero_source::installed() => ZoteroPresence::Closed,
            Presence::Absent => ZoteroPresence::Absent,
        })
    });
    cancel.check()?;
    result.ok_or(EngineError::new(ErrorCode::SourceUnavailable))?
}

/// Profile names a setup screen can offer. An observed sharing refusal uses
/// only the committed copy, even if a later connection would fail.
pub fn zotero_profile_choices(sharing_off: bool, cancel: &Cancellation) -> Result<(Vec<String>, bool), EngineError> {
    let presence = find_zotero(InspectionPolicy::Setup, false, cancel)?;
    let presence = if sharing_off && presence == ZoteroPresence::Absent {
        ZoteroPresence::AccessOff
    } else {
        presence
    };
    let names = bounded(cancel, move |token| match presence {
        ZoteroPresence::Available => Ok(Vec::new()),
        ZoteroPresence::AccessOff => zotero_source::committed_profiles(Arc::new(move || token.is_cancelled())),
        ZoteroPresence::Closed | ZoteroPresence::Absent => zotero_source::profiles(),
    });
    cancel.check()?;
    let names = names
        .ok_or(EngineError::new(ErrorCode::SourceUnavailable))?
        .map_err(|_| EngineError::new(ErrorCode::SourceUnavailable))?;
    Ok((
        names,
        matches!(presence, ZoteroPresence::Available | ZoteroPresence::AccessOff),
    ))
}

pub(crate) fn groups(port: u16, closed: impl FnOnce() -> Option<Vec<Group>>) -> Result<Vec<ZoteroGroup>, EngineError> {
    let groups = match zotero_source::live_groups(port) {
        Ok(groups) => groups,
        Err(ZoteroError::Live(LiveError::Transport(TransportError::Unreachable))) => {
            closed().ok_or_else(|| EngineError::new(ErrorCode::SourceUnavailable))?
        }
        Err(failure) => {
            return Err(EngineError {
                code: ErrorCode::SourceUnavailable,
                ..zotero_error(failure)
            });
        }
    };
    Ok(groups
        .into_iter()
        .map(|group| ZoteroGroup {
            id: group.id,
            name: group.name,
        })
        .collect())
}

use crate::write::{
    WriteError, WriteProblem,
    zotero::{self, Client, Route},
};
use ibis_core::zotero::Library;

impl Module {
    pub(crate) fn destination(
        &self,
        engine: &crate::Engine,
        settings: &Path,
        info: &LibraryInfo,
    ) -> Result<(Library, Route), WriteError> {
        if let Some(library) = info.zotero {
            if info.zotero_read != Some(ZoteroRead::Live) || info.refresh_error.is_some() {
                return Err(WriteProblem::NotOpen.into());
            }
            let server = zotero::server_id(&engine.zotero_root())?;
            return Ok((
                library,
                Route::Local {
                    server,
                    profile: info.id.clone(),
                },
            ));
        }
        let target = info.zotero_web.ok_or(WriteProblem::LibraryKind)?;
        let (account, _) = crate::service::zotero_web::write_key(settings, target)?;
        Ok((zotero::library(target), Route::Web { account }))
    }

    pub(crate) fn writer(
        &self,
        engine: &crate::Engine,
        settings: &Path,
        route: &Route,
        target: WebLibrary,
    ) -> Result<Client, WriteError> {
        let client = zotero::connect(settings, &engine.zotero_root(), route, zotero::library(target))?;
        match route {
            Route::Web { account } if matches!(target,WebLibrary::User(id) if id!=*account) => {
                return Err(WriteProblem::ZoteroAuthorization.into());
            }
            Route::Local { profile, .. } => {
                if !engine.libraries().is_ok_and(|list| {
                    list.libraries.iter().any(|info| {
                        &info.id == profile
                            && info.zotero == Some(zotero::library(target))
                            && info.refresh_error.is_none()
                            && info.zotero_read == Some(ZoteroRead::Live)
                    })
                }) {
                    return Err(WriteProblem::NotOpen.into());
                }
                client.verify_scope(target)?;
            }
            _ => (),
        }
        Ok(client)
    }
}
