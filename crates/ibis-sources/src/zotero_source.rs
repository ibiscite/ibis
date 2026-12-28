//! Raw live acquisition and immutable publication through the shared mapper.
use crate::pdf::{LocalPdf, PdfRevision, Refusal};
use crate::reading::{DocumentText, PdfRead, SourceAttachment, TextState};
use crate::zotero_local::api::{Presence, Transport, TransportError, presence};
use crate::zotero_local::bbt::{BbtError, BbtLibrary, KeyBudget, KeyScan, LiveBbt};
use crate::zotero_local::closed;
pub use crate::zotero_local::closed::ClosedError;
pub use crate::zotero_local::discovery;
use crate::zotero_local::fulltext;
pub use crate::zotero_local::fulltext::ChildKind;
pub use crate::zotero_local::libraries::Group;
use crate::zotero_local::live::{Budget, Limits, LiveReader, LiveWarning};
pub use crate::zotero_local::live::{Library, LiveError};
pub use crate::zotero_local::{DEFAULT_PORT, LocalZotero};
use crate::zotero_local::{libraries, valid_key};
use crate::{
    LoadedLibrary, SourceWarning, WarningCode,
    zotero::{self, MappingError, MappingWarning, ZoteroItem},
};
use ibis_core::contract::{
    CitationKeySource, Collection, ErrorReason, Fingerprint, ItemRef, LibraryId, LibraryKind, LibraryObject, Snapshot,
    Tag,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use thiserror::Error;

/// The most libraries one choice may name.
pub const MAX_LIBRARIES: usize = 32;

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ZoteroError {
    #[error(transparent)]
    Live(#[from] LiveError),
    #[error("Zotero returned invalid bibliographic data")]
    InvalidData,
    #[error(transparent)]
    Closed(#[from] closed::ClosedError),
    #[error("the default Zotero directory is unavailable")]
    Location,
    #[error("Zotero is closed and which profile to read is not settled; choose one")]
    ProfileNeeded,
    #[error("a chosen Zotero library was not found")]
    LibraryNotFound,
    #[error("the choice of Zotero libraries is invalid")]
    Selection,
    #[error("the attachment file is outside the library's folder; Settings › Libraries can allow it")]
    AttachmentOutsideLibrary,
    /// See [`ZoteroSource::only`].
    #[error("this Zotero library may not be read here")]
    NotPermitted,
}
impl ZoteroError {
    pub fn cancelled(self) -> bool {
        matches!(
            self,
            Self::Live(LiveError::Cancelled) | Self::Closed(closed::ClosedError::Cancelled)
        )
    }
    pub fn newer(self) -> bool {
        matches!(self, Self::Closed(closed::ClosedError::TooNew { .. }))
    }
    pub fn schema_table(self) -> Option<ibis_core::contract::ZoteroTable> {
        match self {
            Self::Closed(closed::ClosedError::TooNew { table }) => Some(table),
            _ => None,
        }
    }
    pub fn limited(self) -> bool {
        matches!(
            self,
            Self::Closed(closed::ClosedError::TooLarge)
                | Self::Live(LiveError::Limit | LiveError::Transport(TransportError::TooLarge))
        )
    }
    /// What a person can do about this failure, when the kind of failure says.
    pub fn reason(self) -> Option<ErrorReason> {
        match self {
            Self::AttachmentOutsideLibrary => Some(ErrorReason::AttachmentOutsideLibrary),
            Self::Live(LiveError::TooOld) | Self::Closed(closed::ClosedError::TooOld) => {
                Some(ErrorReason::ZoteroUpdateNeeded)
            }
            Self::Live(LiveError::NotAllowed) => Some(ErrorReason::ZoteroSharingOff),
            Self::ProfileNeeded => Some(ErrorReason::ZoteroProfileNeeded),
            Self::NotPermitted => Some(ErrorReason::ShortcutsPermission),
            Self::Closed(closed::ClosedError::NotFound) => Some(ErrorReason::ZoteroNotFound),
            Self::Closed(closed::ClosedError::NoSpace) => Some(ErrorReason::ZoteroNoSpace),
            Self::Closed(closed::ClosedError::CloudOnly) => Some(ErrorReason::OnlineOnlyFile),
            Self::Location
            | Self::Closed(
                closed::ClosedError::UnsafeSource
                | closed::ClosedError::Unreadable
                | closed::ClosedError::Damaged
                | closed::ClosedError::NeedsRecovery,
            ) => Some(ErrorReason::ZoteroNeedsOpening),
            // Passing trouble: the same read may work, so nothing else is advised.
            _ => None,
        }
    }
}
/// Whether the database answers after a live read failed so: `Some` when the
/// running Zotero shares nothing, `None` when it is closed.
fn live_refusal(error: ZoteroError) -> Result<Option<ZoteroError>, ZoteroError> {
    match error {
        ZoteroError::Live(LiveError::NotAllowed) => Ok(Some(error)),
        ZoteroError::Live(LiveError::Transport(TransportError::Unreachable)) => Ok(None),
        error => Err(error),
    }
}
fn closed_failure(refusal: Option<ZoteroError>, error: ZoteroError) -> ZoteroError {
    match refusal {
        // Zotero runs, so its switch is the way out of a file Ibis cannot read.
        Some(refusal)
            if !error.cancelled() && !matches!(error, ZoteroError::ProfileNeeded | ZoteroError::NotPermitted) =>
        {
            refusal
        }
        _ => error,
    }
}
fn live_error(error: LiveError) -> ZoteroError {
    if error == LiveError::GroupNotFound {
        ZoteroError::LibraryNotFound
    } else {
        error.into()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoteroMode {
    Live,
    Closed,
}
/// What tells one Zotero profile from another, so two profiles never share an
/// id. Live and closed reads of one profile must agree on it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Profile {
    /// The identity of the lone data directory, or one a caller fixed.
    Known(Vec<u8>),
    /// Several directories are configured. Zotero's API never says which
    /// directory it runs on, so both reads go by whose library the profile
    /// holds: a live read asks the running Zotero, a closed read the chosen
    /// profile's database, and the two name the owner the same way.
    Running,
}
impl Profile {
    /// The identity of this profile, whose database says `owner` holds it.
    fn owned_by(&self, owner: u64) -> Vec<u8> {
        match self {
            Self::Known(profile) => profile.clone(),
            Self::Running => owner_identity(owner),
        }
    }
}

/// One Zotero library's opaque identity: its profile plus the library. Live and
/// closed reads share it, so the same item keeps its reference whether Zotero
/// runs or not; group IDs are Zotero's public group IDs, which both readers see.
fn library_id(profile: &[u8], library: Library) -> LibraryId {
    crate::identity::library_id(LibraryKind::Zotero, &[profile, library.to_string().as_bytes()])
}
#[derive(Clone)]
pub struct ZoteroSource {
    /// One reader per chosen library, in the chosen order.
    readers: Vec<LiveReader>,
    profile: Profile,
    current: Vec<Arc<LoadedLibrary>>,
    mode: Option<ZoteroMode>,
    /// The profile to read while Zotero is closed, by its safe name.
    profile_name: Option<String>,
    better_bibtex: bool,
    /// The only ids this source may read; see [`Self::only`].
    only: Option<Arc<BTreeSet<LibraryId>>>,
    live_bbt: Vec<LiveBbtState>,
    next_bbt_library: usize,
    live_inventory: Arc<()>,
    /// Groups the last closed read listed; Zotero has no API while closed.
    closed_groups: Vec<Group>,
    /// What the last closed read found of attachments; nothing after a live
    /// read, which asks Zotero instead.
    closed_attachments: Option<Arc<ClosedAttachments>>,
    search_children: Arc<SearchChildren>,
    annotations: AnnotationCache,
    /// What Zotero's retraction check marked, from the last closed read; the
    /// local API has no such list, so a live read keeps it.
    retracted: Arc<Retracted>,
    /// The data directory whose storage folder holds attachment files and
    /// Zotero's text cache: the one a closed read used, or while Zotero runs
    /// the lone or chosen directory found on this computer.
    data: Option<PathBuf>,
    /// The database the last closed read came from, and its state then.
    closed_stamp: Option<(Profile, PathBuf, Arc<closed::Stamp>)>,
}

type AnnotationCache = Arc<std::sync::Mutex<BTreeMap<LibraryId, Arc<fulltext::AnnotationList>>>>;
type SearchChildren = BTreeMap<LibraryId, fulltext::SearchChildren>;
type Retracted = BTreeMap<LibraryId, BTreeSet<String>>;

type ClosedAttachments = BTreeMap<LibraryId, BTreeMap<String, Vec<closed::ClosedAttachment>>>;
impl Default for ZoteroSource {
    fn default() -> Self {
        Self::for_libraries(&[Library::User])
    }
}
impl ZoteroSource {
    fn for_libraries(libraries: &[Library]) -> Self {
        Self {
            readers: Self::readers(libraries),
            profile: Profile::Known(vec![]),
            current: vec![],
            mode: None,
            profile_name: None,
            better_bibtex: true,
            only: None,
            live_bbt: vec![],
            next_bbt_library: 0,
            live_inventory: Arc::default(),
            closed_groups: vec![],
            closed_attachments: None,
            search_children: Arc::default(),
            annotations: Arc::default(),
            retracted: Arc::default(),
            data: None,
            closed_stamp: None,
        }
    }
    /// A source that reads `libraries`, in that order. The personal library
    /// is read only when chosen; a group is never replaced by another library.
    pub fn new(libraries: &[Library]) -> Result<Self, ZoteroError> {
        let valid = |library: &Library| match library {
            Library::User => true,
            Library::Group(id) => *id != 0 && i64::try_from(*id).is_ok(),
        };
        let unique = libraries
            .iter()
            .enumerate()
            .all(|(n, library)| !libraries[..n].contains(library));
        if libraries.is_empty() || libraries.len() > MAX_LIBRARIES || !unique || !libraries.iter().all(valid) {
            return Err(ZoteroError::Selection);
        }
        Ok(Self::for_libraries(libraries))
    }
    /// Choose the profile for private reads. Zotero's API answers for whichever
    /// profile it opened.
    pub fn with_profile(mut self, profile: Option<String>) -> Self {
        self.profile_name = profile;
        self
    }
    pub fn profile(&self) -> Option<&str> {
        self.profile_name.as_deref()
    }
    pub fn with_better_bibtex(mut self, enabled: bool) -> Self {
        self.better_bibtex = enabled;
        self.closed_stamp = None;
        self
    }
    /// Read nothing from now on unless every chosen library has one of `ids`.
    /// Each read finds whose libraries they are before it asks for an item, so
    /// a profile opened since the ids were found is never read. A new choice
    /// made with [`Self::choosing`] keeps the limit.
    pub fn only(&mut self, ids: Arc<BTreeSet<LibraryId>>) {
        self.only = Some(ids);
    }
    pub fn better_bibtex(&self) -> bool {
        self.better_bibtex
    }
    /// Group libraries the last private read listed.
    pub fn closed_groups(&self) -> Option<&[Group]> {
        (self.mode == Some(ZoteroMode::Closed)).then_some(&self.closed_groups)
    }
    /// Read as this profile from now on, whatever discovery would say.
    pub fn on_profile(mut self, identity: &[u8]) -> Self {
        self.profile = Profile::Known(identity.to_vec());
        self
    }
    /// Only a uniquely identified local profile can validate a saved
    /// snapshot before the running owner has answered.
    pub fn use_native_profile(&mut self) {
        self.profile = read_profile(here().as_ref().map_err(|error| *error));
    }
    /// Resolve live/closed identity from read-only, caller-supplied discovery.
    pub fn use_discovery(&mut self, found: &discovery::Discovery) {
        self.profile = read_profile(Ok(found));
    }
    /// The same profile, reading a new choice of libraries.
    pub fn choosing(&self, libraries: &[Library]) -> Result<Self, ZoteroError> {
        let mut chosen = Self::new(libraries)?;
        chosen.profile = self.profile.clone();
        chosen.profile_name = self.profile_name.clone();
        chosen.better_bibtex = self.better_bibtex;
        chosen.only = self.only.clone();
        Ok(chosen)
    }
    /// The id this source gives `library`, for a known profile.
    pub fn id_of(&self, library: Library) -> Option<LibraryId> {
        match &self.profile {
            Profile::Known(profile) => Some(library_id(profile, library)),
            Profile::Running => None,
        }
    }
    /// Establish identity without requesting a personal item from the live API.
    /// Multiple profiles require an explicit directory and a known account.
    pub fn identify(
        &self,
        found: Result<&discovery::Discovery, ZoteroError>,
        libraries: &[Library],
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Vec<LibraryId>, ZoteroError> {
        let profile = match &self.profile {
            Profile::Known(profile) => profile.clone(),
            Profile::Running => {
                let data = chosen_directory(found?, self.profile_name.as_deref())?;
                let owner = closed::holder(&data, cancelled)
                    .map_err(|error| chosen_read_failed(error.into(), self.profile_name.as_deref()))?;
                account(owner_identity(owner))?
            }
        };
        Ok(libraries.iter().map(|library| library_id(&profile, *library)).collect())
    }
    /// Resolve the library ids in the supplied discovery.
    pub fn identify_discovered(
        &mut self,
        found: Result<&discovery::Discovery, ZoteroError>,
        libraries: &[Library],
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Vec<LibraryId>, ZoteroError> {
        self.profile = read_profile(found);
        self.identify(found, libraries, cancelled)
    }
    /// Resolve the library ids on this computer.
    pub fn identify_native(
        &mut self,
        libraries: &[Library],
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Vec<LibraryId>, ZoteroError> {
        let found = here();
        self.identify_discovered(found.as_ref().map_err(|error| *error), libraries, cancelled)
    }
    fn readers(libraries: &[Library]) -> Vec<LiveReader> {
        libraries.iter().copied().map(LiveReader::new).collect()
    }
    pub fn libraries(&self) -> Vec<Library> {
        self.readers.iter().map(LiveReader::library).collect()
    }
    /// The last published libraries, in the chosen order.
    pub fn current(&self) -> &[Arc<LoadedLibrary>] {
        &self.current
    }
    pub fn mode(&self) -> Option<ZoteroMode> {
        self.mode
    }
    /// Whether an independent Better BibTeX check is needed. Such a refresh
    /// reuses the raw and mapped libraries when their respective inputs match.
    pub fn check_better_bibtex(&self) -> bool {
        self.mode == Some(ZoteroMode::Live)
            && self.better_bibtex
            && self.readers.iter().any(|reader| reader.iter_items().any(needs_bbt))
    }

    /// Compare the Zotero inventories without fetching bibliographic payloads.
    pub fn picker_unchanged(
        &self,
        transport: &mut impl Transport,
        cancelled: &impl Fn() -> bool,
    ) -> Result<bool, ZoteroError> {
        if self.mode != Some(ZoteroMode::Live) {
            return Ok(false);
        }
        let mut budget = Budget::new(Limits::default(), cancelled);
        if self.profile == Profile::Running {
            if self.only.is_some() {
                return Err(ZoteroError::NotPermitted);
            }
            let owner = running_owner(transport, &mut budget)?;
            if self
                .readers
                .iter()
                .zip(&self.current)
                .any(|(reader, loaded)| library_id(&owner, reader.library()) != loaded.library)
            {
                return Ok(false);
            }
        }
        for reader in &self.readers {
            if !reader.matches_inventory(transport, &mut budget).map_err(live_error)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    #[cfg(test)]
    fn refresh_local(
        &mut self,
        port: u16,
        reload: bool,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        self.refresh_observed(port, reload, cancelled, &mut || Ok(()))
    }
    pub fn refresh_observed(
        &mut self,
        port: u16,
        reload: bool,
        cancelled: &impl Fn() -> bool,
        on_full: &mut impl FnMut() -> Result<(), LiveError>,
    ) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        self.refresh_live(
            &mut crate::zotero_local::LocalZotero::on_port(port),
            Some(LiveBbt::on_port(port)),
            reload,
            cancelled,
            on_full,
        )
    }
    pub fn refresh_native(
        &mut self,
        reload: bool,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        on_full: &mut impl FnMut() -> Result<(), LiveError>,
    ) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        let found = here();
        self.refresh_discovered(
            DEFAULT_PORT,
            found.as_ref().map_err(|error| *error),
            reload,
            cancelled,
            on_full,
        )
    }

    fn live_directory(&self, choice: Result<PathBuf, ZoteroError>) -> Option<PathBuf> {
        // A profile selected for closed reads cannot establish which
        // directory the running API serves.
        match self.profile {
            Profile::Known(_) => choice.ok().map(|data| closed::trusted_folder(&data)),
            Profile::Running => None,
        }
    }

    /// Refresh through Zotero's local API, or from its database in one of the
    /// caller's discovered directories when Zotero is closed or shares nothing.
    pub fn refresh_discovered(
        &mut self,
        port: u16,
        found: Result<&discovery::Discovery, ZoteroError>,
        reload: bool,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        on_full: &mut impl FnMut() -> Result<(), LiveError>,
    ) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        match found {
            Ok(found) => self.use_discovery(found),
            Err(_) => self.profile = Profile::Running,
        }
        let data = found.and_then(|found| chosen_directory(found, self.profile_name.as_deref()));
        // With several profiles the live API only identifies the account by
        // returning a personal item. A group-only grant cannot authorize that.
        if self.only.is_some() && self.profile == Profile::Running {
            return self.refresh_closed(data?, reload, cancelled, on_full);
        }
        // The next live read is a whole one after a read from the file, so a
        // check first asks whether Zotero would answer it.
        let asked =
            (!reload && self.mode == Some(ZoteroMode::Closed)).then(|| presence(&mut LocalZotero::on_port(port)));
        let live = match asked {
            Some(Presence::AccessOff) => Err(LiveError::NotAllowed.into()),
            Some(Presence::Absent) => Err(LiveError::Transport(TransportError::Unreachable).into()),
            _ => self.refresh_observed(port, reload, &|| cancelled(), on_full),
        };
        let refusal = match live {
            Ok(loaded) => {
                self.data = self.live_directory(data);
                return Ok(loaded);
            }
            Err(error) => live_refusal(error)?,
        };
        data.and_then(|data| self.refresh_closed(data, reload, cancelled, on_full))
            .map_err(|error| closed_failure(refusal, error))
    }

    fn refresh_closed(
        &mut self,
        data: PathBuf,
        reload: bool,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        on_full: &mut impl FnMut() -> Result<(), LiveError>,
    ) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        let profile = self.profile_name.clone();
        let failed = |error: ClosedError| chosen_read_failed(error.into(), profile.as_deref());
        let stamp = closed::stamp(&data, cancelled.clone()).map_err(failed)?;
        if !reload
            && self.mode == Some(ZoteroMode::Closed)
            && self
                .closed_stamp
                .as_ref()
                .is_some_and(|(profile, folder, seen)| profile == &self.profile && folder == &data && **seen == stamp)
        {
            return Ok(self.current.clone());
        }
        on_full()?;
        if cancelled() {
            return Err(LiveError::Cancelled.into());
        }
        let libraries = self.libraries();
        let acquired = if let Some(only) = self.only.clone() {
            let (held, chosen) = (self.profile.clone(), libraries.clone());
            let permitted = move |owner| permitted(Some(&only), &held.owned_by(owner), &chosen);
            closed::read_permitted(&data, libraries, permitted, cancelled.clone())
                .map_err(failed)?
                .ok_or(ZoteroError::NotPermitted)?
        } else {
            closed::read_selected(&data, libraries, cancelled.clone()).map_err(failed)?
        };
        let loaded = self.publish_closed(&acquired, Some(&data), &|| cancelled())?;
        self.closed_stamp = Some((self.profile.clone(), data, Arc::new(stamp)));
        Ok(loaded)
    }

    pub fn refresh(
        &mut self,
        transport: &mut impl Transport,
        reload: bool,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        self.refresh_live(transport, None, reload, cancelled, &mut || Ok(()))
    }
    fn refresh_live(
        &mut self,
        transport: &mut impl Transport,
        bbt: Option<LiveBbt>,
        reload: bool,
        cancelled: &impl Fn() -> bool,
        on_full: &mut impl FnMut() -> Result<(), LiveError>,
    ) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        let mut budget = Budget::new(Limits::default(), cancelled);
        let profile = match &self.profile {
            Profile::Known(profile) => profile.clone(),
            Profile::Running => {
                if self.only.is_some() {
                    return Err(ZoteroError::NotPermitted);
                }
                running_owner(transport, &mut budget)?
            }
        };
        if !permitted(self.only.as_deref(), &profile, &self.libraries()) {
            return Err(ZoteroError::NotPermitted);
        }
        // Every chosen library is read before any is published, so a
        // failure keeps the last complete set.
        let ids: Vec<_> = self
            .readers
            .iter()
            .map(|reader| library_id(&profile, reader.library()))
            .collect();
        let same_selection =
            self.mode == Some(ZoteroMode::Live) && self.current.iter().map(|loaded| &loaded.library).eq(&ids);
        let mut readers = if same_selection {
            self.readers.clone()
        } else {
            Self::readers(&self.libraries())
        };
        for reader in &mut readers {
            reader
                .refresh_with_budget(transport, reload, &mut budget, on_full)
                .map_err(live_error)?;
        }
        // The same owner on both sides of the read: the items are that owner's.
        if self.profile == Profile::Running && running_owner(transport, &mut budget)? != profile {
            return Err(LiveError::Changing.into());
        }
        let mut key_states = vec![LiveBbtState::default(); readers.len()];
        let next_bbt_library = if let Some(bbt) = bbt.filter(|_| self.better_bibtex) {
            self.refresh_bbt(transport, bbt, &readers, same_selection, &mut key_states, cancelled)
        } else {
            0
        };
        let mut loaded = Vec::with_capacity(readers.len());
        for (i, ((reader, id), keys)) in readers.iter().zip(ids).zip(&key_states).enumerate() {
            if cancelled() {
                return Err(LiveError::Cancelled.into());
            }
            if same_selection && reader.same_state(&self.readers[i]) {
                let previous = &self.current[i];
                if self
                    .live_bbt
                    .get(i)
                    .map_or(keys.scan.values.is_empty() && !keys.unknown, |old| {
                        keys.same_publication(old)
                    })
                {
                    loaded.push(previous.clone());
                    continue;
                }
                if let Some(previous) = reuse_live_mapping(previous, reader, keys, self.live_bbt.get(i), cancelled)? {
                    loaded.push(previous);
                    continue;
                }
            }
            let warnings: Vec<_> = reader
                .warnings()
                .map(|warning| SourceWarning {
                    code: match warning {
                        LiveWarning::ItemTooLarge => WarningCode::WorkLimit,
                        LiveWarning::MalformedItem => WarningCode::Field,
                    },
                    line: None,
                    key: None,
                    entry: None,
                    cause: None,
                    field: None,
                })
                .collect();
            let mut mapped = self.map_items(
                id,
                reader.iter_items().map(|raw| keys.item(raw)),
                reader.collections(),
                warnings,
                cancelled,
            )?;
            if keys.unknown {
                Arc::make_mut(&mut mapped)
                    .warnings
                    .push(SourceWarning::at(WarningCode::CitationKeysUnavailable, None));
            }
            loaded.push(mapped);
        }
        if cancelled() {
            return Err(LiveError::Cancelled.into());
        }
        if !same_selection
            || readers
                .iter()
                .zip(&self.readers)
                .any(|(next, old)| !next.same_state(old))
        {
            self.live_inventory = Arc::default();
            self.search_children = Arc::default();
        }
        self.readers = readers;
        self.live_bbt = key_states;
        self.next_bbt_library = next_bbt_library;
        self.current = loaded.clone();
        self.mode = Some(ZoteroMode::Live);
        self.closed_attachments = None;
        Ok(loaded)
    }

    fn refresh_bbt(
        &self,
        transport: &mut impl Transport,
        bbt: LiveBbt,
        readers: &[LiveReader],
        same_selection: bool,
        states: &mut [LiveBbtState],
        cancelled: &impl Fn() -> bool,
    ) -> usize {
        let mut budget = KeyBudget::default();
        let mut lookup = BbtKeys {
            bbt,
            libraries: None,
            groups: None,
        };
        let start = if same_selection { self.next_bbt_library } else { 0 };
        let mut resume = None;
        for offset in 0..readers.len() {
            if cancelled() {
                break;
            }
            let i = (start + offset) % readers.len();
            let reader = &readers[i];
            let old_reader = &self.readers[i];
            let continuous = same_selection
                && reader.revision().zip(old_reader.revision()).is_some_and(
                    |((server, version), (old_server, old_version))| server == old_server && version >= old_version,
                );
            let old = self.live_bbt.get(i).filter(|_| continuous);
            let mut keys = reader
                .iter_items()
                .filter(|raw| needs_bbt(raw))
                .map(|raw| raw.key.as_str())
                .peekable();
            if keys.peek().is_none() {
                continue;
            }
            let state = &mut states[i];
            if budget.exhausted() {
                // The mapping of a previously resolved group has not been
                // rechecked this pass. Keep its cursor for its next turn.
                *state = old.cloned().unwrap_or_default();
                if !reader.same_state(old_reader) {
                    state.retain(reader);
                    state.unknown = true;
                }
                state.unknown |= old.is_none();
                continue;
            }
            match lookup.library_id(transport, reader.library(), budget.until) {
                Ok(local_id) => {
                    if let Some(old) = old.filter(|old| old.local_id == local_id) {
                        *state = old.clone();
                    }
                    state.local_id = local_id;
                    if !reader.same_state(old_reader) {
                        state.retain(reader);
                    }
                    match state.scan.advance(keys, &mut budget, cancelled, |batch, until| {
                        bbt.key_batch(local_id, batch, until)
                    }) {
                        Ok(complete) => state.unknown = !complete,
                        Err(BbtError::Unavailable) => *state = LiveBbtState::default(),
                        Err(_) => state.unknown = true,
                    }
                }
                Err(BbtError::Unavailable) => {}
                Err(_) => state.unknown = true,
            }
            if budget.exhausted() {
                resume.get_or_insert((i + 1) % readers.len());
            }
        }
        resume.unwrap_or(start)
    }
    pub(crate) fn publish_closed(
        &mut self,
        snapshot: &closed::ClosedSnapshot,
        data: Option<&Path>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Vec<Arc<LoadedLibrary>>, ZoteroError> {
        let mut attachments = BTreeMap::new();
        let mut children = BTreeMap::new();
        let mut retracted = Retracted::new();
        let attachment_rows = snapshot.attachments.as_ref();
        let chosen = self.libraries();
        let profile = self.profile.owned_by(snapshot.owner);
        let mut loaded = Vec::with_capacity(chosen.len());
        for &library in &chosen {
            let group_id = match library {
                Library::User => None,
                Library::Group(id) => Some(i64::try_from(id).map_err(|_| ZoteroError::Selection)?),
            };
            let Some(found) = snapshot.libraries.iter().find(|found| found.group_id == group_id) else {
                // Every Zotero database has a personal library.
                return Err(if group_id.is_none() {
                    ZoteroError::InvalidData
                } else {
                    ZoteroError::LibraryNotFound
                });
            };
            let warnings = snapshot
                .warnings
                .iter()
                .filter_map(|warning| match warning {
                    closed::ClosedWarning::NewerThanTested => Some(WarningCode::ZoteroNewerThanTested),
                    closed::ClosedWarning::CloudSyncedDirectory => Some(WarningCode::CloudSyncedDirectory),
                    closed::ClosedWarning::ItemTooLarge { library_id, .. } if *library_id == found.library_id => {
                        Some(WarningCode::WorkLimit)
                    }
                    _ => None,
                })
                .chain(
                    (self.better_bibtex && snapshot.better_bibtex_unknown)
                        .then_some(WarningCode::CitationKeysUnavailable),
                )
                .map(|code| SourceWarning {
                    code,
                    line: None,
                    key: None,
                    entry: None,
                    cause: None,
                    field: None,
                })
                .collect();
            let id = library_id(&profile, library);
            retracted.insert(
                id.clone(),
                snapshot
                    .retracted
                    .iter()
                    .filter(|(library_id, _)| *library_id == found.library_id)
                    .map(|(_, key)| key.clone())
                    .collect(),
            );
            let pdfs = snapshot
                .attachments
                .iter()
                .flatten()
                .filter(|attachment| {
                    attachment.library_id == found.library_id
                        && attachment.content_type.eq_ignore_ascii_case("application/pdf")
                })
                .map(|attachment| attachment.parent.clone())
                .collect();
            let notes = snapshot.notes.iter().filter(|note| note.library_id == found.library_id);
            children.insert(
                id,
                fulltext::SearchChildren {
                    revision: None,
                    pdfs: snapshot.attachments.as_ref().map(|_| pdfs),
                    notes: Some(notes.clone().map(|note| note.parent.clone()).collect()),
                    note_text: notes.map(|note| (note.parent.clone(), note.text.clone())).collect(),
                    highlights: snapshot.highlights.as_ref().map(|rows| {
                        rows.iter()
                            .filter(|(library, _, _)| *library == found.library_id)
                            .map(|(_, parent, mark)| (parent.clone(), mark.clone()))
                            .collect()
                    }),
                    attachments: Vec::new(),
                    read: snapshot
                        .attachments
                        .iter()
                        .flatten()
                        .filter(|attachment| attachment.library_id == found.library_id)
                        .filter_map(|attachment| Some((attachment.parent.clone(), attachment.last_read?)))
                        .fold(BTreeMap::new(), |mut read, (parent, time)| {
                            let newest: &mut i64 = read.entry(parent).or_default();
                            *newest = (*newest).max(time);
                            read
                        }),
                },
            );
            if let Some(found_attachments) = attachment_rows {
                let mut by_parent = BTreeMap::<String, Vec<closed::ClosedAttachment>>::new();
                for attachment in found_attachments
                    .iter()
                    .filter(|attachment| attachment.library_id == found.library_id)
                {
                    by_parent
                        .entry(attachment.parent.clone())
                        .or_default()
                        .push(attachment.clone());
                }
                attachments.insert(library_id(&profile, library), by_parent);
            }
            loaded.push(self.map_items(
                library_id(&profile, library),
                found.items.iter().cloned().map(|mut item| {
                    if !self.better_bibtex {
                        item.better_bibtex_keys.clear();
                    }
                    item
                }),
                &found.collections,
                warnings,
                cancelled,
            )?);
        }
        self.current = loaded.clone();
        self.mode = Some(ZoteroMode::Closed);
        self.closed_attachments = attachment_rows.map(|_| Arc::new(attachments));
        self.search_children = Arc::new(children);
        self.retracted = Arc::new(retracted);
        self.data = data.map(closed::trusted_folder);
        self.readers = Self::readers(&chosen);
        self.live_bbt.clear();
        self.next_bbt_library = 0;
        self.closed_groups = closed_groups(snapshot);
        Ok(loaded)
    }
    fn map_items<'a>(
        &self,
        library: LibraryId,
        items: impl IntoIterator<Item = ZoteroItem>,
        collections: impl IntoIterator<Item = (&'a String, &'a crate::zotero_local::CollectionData)>,
        warnings: Vec<SourceWarning>,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<LoadedLibrary>, ZoteroError> {
        map_zotero_items(
            library,
            LibraryKind::Zotero,
            crate::SourceCapability::ZOTERO,
            items,
            collections,
            warnings,
            cancelled,
        )
    }
}

/// Zotero items, from Zotero or zotero.org, as one published library.
pub(crate) fn map_zotero_items<'a>(
    library: LibraryId,
    kind: LibraryKind,
    capabilities: &'static [crate::SourceCapability],
    items: impl IntoIterator<Item = ZoteroItem>,
    collections: impl IntoIterator<Item = (&'a String, &'a crate::zotero_local::CollectionData)>,
    mut warnings: Vec<SourceWarning>,
    cancelled: &impl Fn() -> bool,
) -> Result<Arc<LoadedLibrary>, ZoteroError> {
    // An uncertain closed BBT sidecar cannot supply keys. Live reads pass
    // only keys from validated batches and attach their progress warning
    // after mapping.
    let keys_unknown = warnings
        .iter()
        .any(|warning| warning.code == WarningCode::CitationKeysUnavailable);
    let mut parsed = crate::ParsedLibrary::default();
    let collection_id = |key: &str| ItemRef {
        library: library.clone(),
        key: format!("collection:{key}"),
    };
    let mut collections: BTreeMap<_, _> = collections
        .into_iter()
        .map(|(key, data)| {
            (
                key.as_str(),
                Collection {
                    id: collection_id(key),
                    parent: data.parent.as_deref().map(collection_id),
                    name: data.name.clone(),
                    items: Vec::new(),
                },
            )
        })
        .collect();
    let mut tags = BTreeMap::<String, Vec<ItemRef>>::new();
    let candidates = crate::candidates::Candidates::collect(items, |item| (vec![(item.key.clone(), None)], item));
    for item in candidates.finish(&mut parsed.duplicate_keys, &mut parsed.warnings) {
        if cancelled() {
            return Err(LiveError::Cancelled.into());
        }
        match zotero::map_item(library.clone(), &item) {
            Ok(mut mapped) => {
                if keys_unknown
                    && !mapped
                        .record
                        .citation_keys
                        .iter()
                        .any(|key| matches!(key.source, CitationKeySource::Zotero | CitationKeySource::Extra))
                {
                    mapped.record.citation_keys.clear();
                }
                let label = mapped
                    .record
                    .citation_keys
                    .first()
                    .map(|key| key.value.clone())
                    .or_else(|| {
                        mapped
                            .record
                            .csl
                            .get("title")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                    });
                warnings.extend(mapped.warnings.into_iter().map(|warning| {
                    let (code, cause, field) = match warning {
                        MappingWarning::UnknownField => (WarningCode::Field, crate::WarningCause::UnknownField, None),
                        MappingWarning::SkippedCreator => {
                            (WarningCode::Field, crate::WarningCause::Names, Some("creators"))
                        }
                        MappingWarning::InvalidCitationKey => {
                            (WarningCode::Field, crate::WarningCause::Value, Some("citationKey"))
                        }
                        MappingWarning::InvalidAlias => (WarningCode::Field, crate::WarningCause::Value, Some("extra")),
                        MappingWarning::PrivateUrl => (WarningCode::Field, crate::WarningCause::Link, Some("url")),
                        MappingWarning::DateParseLimit(field) => {
                            (WarningCode::WorkLimit, crate::WarningCause::TooLarge, Some(field))
                        }
                    };
                    SourceWarning::at(code, None)
                        .because(cause, field)
                        .for_entry(label.as_deref())
                }));
                for name in item.tags {
                    tags.entry(name).or_default().push(mapped.record.id.clone());
                }
                for key in item.collections {
                    if let Some(collection) = collections.get_mut(key.as_str()) {
                        collection.items.push(mapped.record.id.clone());
                    }
                }
                parsed.records.push(mapped.record);
            }
            Err(MappingError::UnsupportedType) => warnings.push(
                SourceWarning::at(WarningCode::Field, None)
                    .because(crate::WarningCause::UnknownType, Some("itemType"))
                    .for_entry(
                        item.fields
                            .get("citationKey")
                            .or_else(|| item.fields.get("title"))
                            .map(String::as_str),
                    ),
            ),
            Err(MappingError::InputLimit) => warnings.push(
                SourceWarning::at(WarningCode::WorkLimit, None).for_entry(
                    item.fields
                        .get("citationKey")
                        .or_else(|| item.fields.get("title"))
                        .map(String::as_str),
                ),
            ),
            Err(_) => return Err(ZoteroError::InvalidData),
        }
    }
    warnings.extend(parsed.warnings);
    let ordered = |mut items: Vec<ItemRef>| {
        items.sort_unstable();
        items.dedup();
        items
    };
    let objects = parsed
        .records
        .into_iter()
        .map(LibraryObject::Record)
        .chain(collections.into_values().map(|mut collection| {
            collection.items = ordered(collection.items);
            LibraryObject::Collection(collection)
        }))
        .chain(tags.into_iter().map(|(name, items)| {
            LibraryObject::Tag(Tag {
                id: ItemRef {
                    library: library.clone(),
                    key: format!(
                        "tag:{}",
                        ibis_core::contract::Fingerprint::of_bytes(name.as_bytes()).as_str()
                    ),
                },
                name,
                items: ordered(items),
            })
        }));
    let snapshot = Snapshot::new(objects.collect()).map_err(|_| ZoteroError::InvalidData)?;
    if cancelled() {
        return Err(LiveError::Cancelled.into());
    }
    let loaded = Arc::new(LoadedLibrary {
        library,
        kind,
        capabilities,
        snapshot,
        warnings,
        duplicate_keys: parsed.duplicate_keys,
        cut_short: false,
        damaged_keys: Default::default(),
        repeats: vec![],
        entries: Default::default(),
    });
    Ok(loaded)
}

impl ZoteroSource {
    pub fn search_reading(&self) -> ZoteroReading {
        let mut reading = self.reading();
        if self.mode == Some(ZoteroMode::Live) {
            reading.live_revisions = Some(
                self.readers
                    .iter()
                    .map(|reader| reader.revision().map(|(server, version)| (server.to_owned(), version)))
                    .collect(),
            );
        }
        reading
    }

    /// What reading attachments needs, taken out of the source so that no lock
    /// is held while Zotero answers or a file is read.
    pub fn reading(&self) -> ZoteroReading {
        ZoteroReading {
            libraries: self
                .current
                .iter()
                .map(|loaded| loaded.library.clone())
                .zip(self.libraries())
                .collect(),
            mode: self.mode,
            closed: self.closed_attachments.clone(),
            database: self.closed_stamp.as_ref().map(|(_, _, stamp)| stamp.clone()),
            search_children: self.search_children.clone(),
            annotations: self.annotations.clone(),
            live_revisions: None,
            tries: 0,
            live_inventory: self.live_inventory.clone(),
            retracted: self.retracted.clone(),
            data: self.data.clone(),
            base_folder: Arc::default(),
        }
    }
}

#[derive(Clone, Copy)]
struct FileLocation<'a> {
    key: &'a str,
    location: &'a str,
    imported: bool,
}

/// An import can have indexed text before the file is downloaded. A
/// missing link has no location against which to check permission.
enum CheckedFile {
    Allowed(Option<PathBuf>),
    Missing,
}

impl FileLocation<'_> {
    fn checked(self, path: Option<PathBuf>) -> CheckedFile {
        if path.is_none() && !self.imported {
            CheckedFile::Missing
        } else {
            CheckedFile::Allowed(path)
        }
    }
}

impl<'a> From<&'a SourceAttachment> for FileLocation<'a> {
    fn from(file: &'a SourceAttachment) -> Self {
        Self {
            key: &file.key,
            location: &file.location,
            imported: file.imported,
        }
    }
}

/// What the result needs from an attachment.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchUse {
    Contributor,
    Exclusion,
    Coverage,
}

fn cache_stamp(
    data: &Path,
    key: &str,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<crate::pdf::PdfStamp, Refusal> {
    let path = data.join("storage").join(key).join(".zotero-ft-cache");
    LocalPdf::open_any(&path, cancelled).map(|file| file.stamp())
}

/// The desktop reads Zotero's index directly. Connected apps additionally
/// require the location and grant checks recorded in a SearchFile.
#[derive(Clone)]
pub enum SearchOrigin {
    Desktop(Fingerprint),
    Agent(SearchFile),
}

/// Location from the same bulk inventory that supplied the indexed words.
#[derive(Clone)]
pub struct SearchFile {
    stamp: Option<crate::pdf::PdfStamp>,
    revision: Fingerprint,
    base: Option<PathBuf>,
    parent: ItemRef,
    location: String,
    imported: bool,
}

/// Coverage of an attachment in the text search index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchRead {
    Complete,
    Partial,
    OutsideLibrary,
    Refused(Refusal),
    Budget,
    CouldNotOpen,
}

impl SearchRead {
    fn failure(error: ZoteroError) -> Self {
        match error {
            ZoteroError::AttachmentOutsideLibrary => Self::OutsideLibrary,
            ZoteroError::Closed(ClosedError::CloudOnly) => Self::Refused(Refusal::CloudOnly),
            ZoteroError::Closed(ClosedError::TimedOut | ClosedError::Cancelled)
            | ZoteroError::Live(LiveError::Transport(TransportError::TimedOut)) => Self::Refused(Refusal::TimedOut),
            ZoteroError::Live(LiveError::Transport(TransportError::TooLarge)) => Self::Budget,
            error if error.limited() => Self::Refused(Refusal::TooLarge),
            _ => Self::CouldNotOpen,
        }
    }
}

/// The attachments of the published Zotero libraries and their text:
/// Zotero's local API while it runs, the last closed read and Zotero's
/// text cache while it is closed, and the PDF itself through the extractor's
/// child process when Zotero's index is missing or partial. Nothing is written.
#[derive(Clone)]
pub struct ZoteroReading {
    libraries: Vec<(LibraryId, Library)>,
    mode: Option<ZoteroMode>,
    closed: Option<Arc<ClosedAttachments>>,
    database: Option<Arc<closed::Stamp>>,
    search_children: Arc<SearchChildren>,
    annotations: AnnotationCache,
    live_revisions: Option<Vec<Option<(String, u64)>>>,
    /// How often the holdings were read for these revisions.
    tries: u8,
    /// Changes with the top-level inventory, including a full reread. A
    /// Better BibTeX edit preserves it, as does completion of the holdings.
    live_inventory: Arc<()>,
    retracted: Arc<Retracted>,
    data: Option<PathBuf>,
    /// The closed profile's base folder, read from its preferences once.
    base_folder: Arc<std::sync::OnceLock<Option<PathBuf>>>,
}
impl ZoteroReading {
    pub fn is_live(&self) -> bool {
        self.mode == Some(ZoteroMode::Live)
    }

    pub fn database_current(&self, verify_log: bool, cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> bool {
        if self.mode != Some(ZoteroMode::Closed) {
            return true;
        }
        self.data
            .as_deref()
            .zip(self.database.as_deref().copied())
            .is_some_and(|(data, stamp)| closed::current(data, stamp, verify_log, cancelled))
    }

    pub fn missing_inventory(&self, library: &LibraryId) -> bool {
        self.is_live()
            && self
                .search_children
                .get(library)
                .is_none_or(|children| children.pdfs.is_none())
    }

    pub fn needs_child_inventory(&self) -> bool {
        self.live_revisions.is_some()
    }

    /// Read holdings for this exact live publication, outside source locks.
    pub fn with_child_inventory(self, port: u16, cancelled: &dyn Fn() -> bool) -> Self {
        self.child_inventory(
            || {
                LocalZotero::on_port(port)
                    .with_deadline(Duration::from_secs(10))
                    .with_byte_budget(256 * 1024 * 1024)
            },
            cancelled,
        )
    }

    fn child_inventory<T: Transport>(mut self, mut transport: impl FnMut() -> T, cancelled: &dyn Fn() -> bool) -> Self {
        let Some(revisions) = self.live_revisions.take() else {
            return self;
        };
        let mut unfinished = false;
        let libraries = self
            .libraries
            .iter()
            .zip(revisions.clone())
            .filter_map(|((id, library), revision)| Some((id, *library, revision?)))
            .collect::<Vec<_>>();
        let mut holdings = transport();
        let deadline = Instant::now() + Duration::from_secs(30);
        let stop = || cancelled() || Instant::now() >= deadline;
        let mut children = SearchChildren::new();
        for (id, library, (server, version)) in &libraries {
            children.insert(
                (*id).clone(),
                fulltext::search_children(&mut holdings, *library, (server, *version), &stop),
            );
        }
        let mut marks = transport();
        let deadline = Instant::now() + Duration::from_secs(30);
        let stop = || cancelled() || Instant::now() >= deadline;
        for (id, library, (server, version)) in libraries {
            let Some(found) = children.get_mut(id).filter(|found| found.pdfs.is_some()) else {
                unfinished = true;
                continue;
            };
            let cache = || self.annotations.lock().unwrap_or_else(|error| error.into_inner());
            let old = cache().get(id).cloned();
            // Each change to a highlight or its PDF gives the library a new version.
            if let Some(list) = old.as_ref().filter(|old| old.is_at(&server, version)) {
                list.join(found);
                continue;
            }
            match fulltext::annotations(&mut marks, library, (&server, version), old.as_deref(), &stop) {
                Ok(list) => {
                    list.join(found);
                    cache().insert(id.clone(), Arc::new(list));
                }
                Err(_) => unfinished = true,
            }
        }
        self.search_children = Arc::new(children);
        // A read that broke off is tried again when the picker next opens. One that
        // cannot succeed stops there until Zotero changes.
        self.tries += 1;
        self.live_revisions = (unfinished && self.tries < 3).then_some(revisions);
        self
    }

    pub fn same_search_content(&self, other: &Self) -> bool {
        if self.mode == Some(ZoteroMode::Live) && other.mode == self.mode {
            return Arc::ptr_eq(&self.live_inventory, &other.live_inventory);
        }
        self.mode == other.mode
            && self.libraries == other.libraries
            && self.search_children == other.search_children
            && self.retracted == other.retracted
            && self.database == other.database
            && self.closed == other.closed
            && self.data == other.data
    }

    /// Items whose attachments Zotero's reader showed, each with the newest
    /// time in seconds since 1970, with no source I/O.
    pub fn read_times(&self) -> impl Iterator<Item = (ItemRef, i64)> + '_ {
        self.search_children.iter().flat_map(|(library, children)| {
            children.read.iter().map(|(key, time)| {
                (
                    ItemRef {
                        library: library.clone(),
                        key: key.clone(),
                    },
                    *time,
                )
            })
        })
    }

    /// Whether Zotero's own retraction check marked `item`, as the last read
    /// of Zotero while it was closed found, with no source I/O.
    pub fn retracted(&self, item: &ItemRef) -> bool {
        self.retracted
            .get(&item.library)
            .is_some_and(|keys| keys.contains(&item.key))
    }

    /// Parent keys from the current publication, with no source I/O.
    pub fn holding_parents(&self, id: &LibraryId, kind: ChildKind) -> Option<&BTreeSet<String>> {
        let children = self.search_children.get(id)?;
        match kind {
            ChildKind::Pdf => children.pdfs.as_ref(),
            ChildKind::Note => children.notes.as_ref(),
        }
    }

    /// The same marks as local search, restricted to PDFs of this library.
    /// Missing holdings are different from a successful read with no marks.
    pub fn pdf_highlights<'a>(
        &'a self,
        id: &LibraryId,
    ) -> Option<impl Iterator<Item = (&'a str, &'a crate::zotero_local::HighlightText)> + 'a> {
        let children = self.search_children.get(id)?;
        children.pdfs.as_ref()?;
        let marks = children.highlights.as_ref()?;
        let closed = self.closed.as_ref().and_then(|libraries| libraries.get(id));
        let live: BTreeSet<_> = children
            .attachments
            .iter()
            .filter(|file| file.content_type.eq_ignore_ascii_case("application/pdf"))
            .map(|file| (&file.parent, &file.key))
            .collect();
        Some(marks.iter().filter_map(move |(parent, mark)| {
            let pdf = live.contains(&(parent, &mark.attachment))
                || closed.and_then(|files| files.get(parent)).is_some_and(|files| {
                    files.iter().any(|file| {
                        !file.link_only
                            && file.key == mark.attachment
                            && file.content_type.eq_ignore_ascii_case("application/pdf")
                    })
                });
            pdf.then_some((parent.as_str(), mark))
        }))
    }

    /// Feed a local search index with notes and highlights, which are read already.
    pub fn index_marks(&self, content: &mut ibis_core::search::SearchContent) {
        for (id, children) in self.search_children.iter() {
            let item = |key: &String| ItemRef {
                library: id.clone(),
                key: key.clone(),
            };
            for (parent, note) in &children.note_text {
                content.add_note(item(parent), note);
            }
            for (parent, mark) in children.highlights.iter().flatten() {
                let page = mark.page_label.as_deref();
                content.add_highlight(item(parent), &mark.text, &mark.comment, page, mark.whole);
            }
        }
    }

    pub fn visit_pdf_attachments(&self, mut visit: impl FnMut(&LibraryId, &str, &str)) {
        for (id, _) in &self.libraries {
            if let Some(children) = self.search_children.get(id) {
                for file in &children.attachments {
                    if file.content_type.eq_ignore_ascii_case("application/pdf") {
                        visit(id, &file.key, &file.parent);
                    }
                }
            }
            if let Some(parents) = self.closed.as_ref().and_then(|closed| closed.get(id)) {
                for (parent, attachments) in parents {
                    for a in attachments {
                        if a.content_type.eq_ignore_ascii_case("application/pdf") {
                            visit(id, &a.key, parent);
                        }
                    }
                }
            }
        }
    }

    // Profile preferences can change independently of the database. Share
    // the first lookup only across the attachments of this pass.
    fn search_pass(&self) -> Self {
        Self {
            base_folder: Arc::default(),
            ..self.clone()
        }
    }

    /// Check the published locations again, sharing the verified storage root
    /// within each library. Indexed text does not require a local PDF.
    pub fn search_check<'a>(
        &'a self,
        port: u16,
        outside: bool,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        deadline: Instant,
        permitted: impl Fn() -> bool + 'a,
    ) -> impl FnMut(&ItemRef, &SearchFile, SearchUse) -> Result<bool, Refusal> + 'a {
        let pass = self.search_pass();
        let mut texts = LocalZotero::on_port(port)
            .until(deadline)
            .with_byte_budget(32 * 1024 * 1024);
        let mut inventory = LocalZotero::on_port(port)
            .until(deadline)
            .with_byte_budget(256 * 1024 * 1024);
        let mut live = BTreeMap::new();
        let mut transport = LocalZotero::on_port(port)
            .until(deadline)
            .with_byte_budget(32 * 1024 * 1024);
        let mut storage = BTreeMap::new();
        move |id, file, usage| {
            if self.mode == Some(ZoteroMode::Live) {
                let children = self.search_children.get(&id.library).ok_or(Refusal::Unavailable)?;
                let (server, version) = children.revision.as_ref().ok_or(Refusal::Unavailable)?;
                let library = self.library(&id.library).map_err(|_| Refusal::Unavailable)?;
                let current = live.entry(id.library.clone()).or_insert_with(|| {
                    let latest = fulltext::search_attachments(&mut inventory, library, (server, *version), &*cancelled);
                    latest.revision.as_ref()?;
                    let by_key: BTreeMap<_, _> = latest.attachments.iter().map(|a| (a.key.as_str(), a)).collect();
                    Some(
                        children
                            .attachments
                            .iter()
                            .filter(|a| a.listed && by_key.get(a.key.as_str()) == Some(a))
                            .map(|a| a.key.clone())
                            .collect::<BTreeSet<_>>(),
                    )
                });
                if !current.as_ref().ok_or(Refusal::Unavailable)?.contains(&id.key) {
                    return Ok(false);
                }
                // Excluding a paper also depends on its current words.
                if usage == SearchUse::Coverage {
                    return Ok(true);
                }
            }
            let location = FileLocation {
                key: &id.key,
                location: &file.location,
                imported: file.imported,
            };
            if cancelled() {
                return Err(Refusal::TimedOut);
            }
            if !permitted() {
                return Ok(false);
            }
            match pass.checked_file(
                &mut transport,
                &file.parent,
                location,
                outside,
                storage.entry(id.library.clone()).or_default(),
            ) {
                Ok(CheckedFile::Allowed(_)) => {}
                Ok(CheckedFile::Missing) | Err(ZoteroError::AttachmentOutsideLibrary) => return Ok(false),
                Err(_) => return Err(Refusal::Unavailable),
            }
            if id.library != file.parent.library
                || file
                    .base
                    .as_ref()
                    .is_some_and(|base| pass.base_folder.get().and_then(Option::as_ref) != Some(base))
            {
                return Ok(false);
            }
            if cancelled() || !permitted() {
                return Err(Refusal::Unavailable);
            }
            if self.mode == Some(ZoteroMode::Closed) && usage != SearchUse::Contributor {
                let data = self.data.as_deref().ok_or(Refusal::Unavailable)?;
                if Some(cache_stamp(data, &id.key, cancelled.clone())?) == file.stamp {
                    return Ok(true);
                }
            }
            self.check_indexed(&mut texts, id, &file.revision, cancelled.clone())
        }
    }

    /// A local command may use the indexed words even without a downloadable
    /// PDF. Recheck only the source that supplied those words.
    pub fn desktop_search_check(
        &self,
        port: u16,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        deadline: Instant,
    ) -> impl FnMut(&ItemRef, &Fingerprint) -> bool + '_ {
        let mut texts = LocalZotero::on_port(port)
            .until(deadline)
            .with_byte_budget(32 * 1024 * 1024);
        move |id, revision| !cancelled() && self.check_indexed(&mut texts, id, revision, cancelled.clone()).is_ok()
    }

    fn check_indexed(
        &self,
        texts: &mut LocalZotero,
        id: &ItemRef,
        revision: &Fingerprint,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<bool, Refusal> {
        let current = match self.mode {
            Some(ZoteroMode::Live) => {
                let library = self.library(&id.library).map_err(|_| Refusal::Unavailable)?;
                fulltext::indexed(texts, library, &id.key)
                    .map_err(|_| Refusal::Unavailable)?
                    .map(|found| found.revision)
            }
            Some(ZoteroMode::Closed) => {
                let data = self.data.as_deref().ok_or(Refusal::Unavailable)?;
                closed::read_text_cache(data, &id.key, cancelled)?.map(|text| Fingerprint::of_bytes(text.as_bytes()))
            }
            None => return Err(Refusal::Unavailable),
        };
        // The attachment is still listed but its cached words no longer
        // describe it. Report that gap until the next read.
        if current.as_ref() == Some(revision) {
            Ok(true)
        } else {
            Err(Refusal::Unavailable)
        }
    }

    /// Feed a search index with Zotero's already indexed attachment text.
    /// For an app, restrict the pass to its grant and, on retry, just the failed attachments.
    pub fn index_search_text(
        &self,
        transport: LocalZotero,
        content: &mut ibis_core::search::SearchContent,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
        allowed: Option<(&BTreeSet<LibraryId>, bool, &BTreeSet<ItemRef>)>,
        permitted: &dyn Fn() -> bool,
        mut searched: impl FnMut(ItemRef, SearchRead, Option<SearchOrigin>),
    ) {
        if !self.database_current(false, cancelled.clone()) {
            return;
        }
        let allowed = allowed.map(|(libraries, outside, retry)| (libraries, outside, retry, self.search_pass()));
        // The child inventory already has its own budget. Location replies
        // must not consume any of the allowance for full text either.
        let mut locations = transport.with_byte_budget(32 * 1024 * 1024);
        let mut transport = transport.with_byte_budget(32 * 1024 * 1024);
        let add = |content: &mut ibis_core::search::SearchContent,
                   parent,
                   key: &str,
                   text: &str,
                   (pages, total): (Option<u32>, Option<u32>),
                   media: &str| {
            let (fits, partial) = if media.eq_ignore_ascii_case("application/pdf") {
                let verified = fulltext::pages(text, pages);
                // Only verified breaks establish that a particular page has no words.
                let partial = pages.zip(total).is_some_and(|(read, total)| read < total)
                    || verified
                        .as_deref()
                        .unwrap_or(&[text])
                        .iter()
                        .any(|page| !crate::reading::has_searchable_text(page));
                let first = verified.as_ref().map(|_| 1);
                let parts = verified.unwrap_or_else(|| text.split('\u{c}').collect());
                (content.add_pdf(parent, key, &parts, first, Some(text)), partial)
            } else {
                (content.add_other_attachment(parent, key, text), false)
            };
            if !fits {
                SearchRead::Budget
            } else if partial {
                SearchRead::Partial
            } else {
                SearchRead::Complete
            }
        };
        let item = |library: &LibraryId, key: &str| ItemRef {
            library: library.clone(),
            key: key.into(),
        };
        for (id, library) in &self.libraries {
            if let Some((libraries, outside, retry, ref pass)) = allowed {
                if !libraries.contains(id) {
                    continue;
                }
                // Only reuse a verified storage root for this library in this pass.
                let mut storage = None;
                let mut read = |parent: &ItemRef, file: FileLocation<'_>, counts: Option<closed::IndexedCounts>| {
                    if transport.exhausted() {
                        return Err(SearchRead::Budget);
                    }
                    let CheckedFile::Allowed(path) = pass
                        .checked_file(&mut locations, parent, file, outside, &mut storage)
                        .map_err(SearchRead::failure)?
                    else {
                        return Err(SearchRead::Refused(Refusal::Missing));
                    };
                    if cancelled() || !permitted() {
                        return Err(SearchRead::Refused(Refusal::TimedOut));
                    }
                    let indexed = match self.mode {
                        Some(ZoteroMode::Live) => fulltext::indexed(&mut transport, *library, file.key)
                            .map_err(|error| SearchRead::failure(text_error(error)))?,
                        Some(ZoteroMode::Closed) => match self.data.as_deref().zip(counts) {
                            Some((data, counts)) => closed::read_text_cache(data, file.key, cancelled.clone())
                                .map_err(|error| SearchRead::failure(error.into()))?
                                .map(|text| fulltext::Indexed {
                                    revision: Fingerprint::of_bytes(text.as_bytes()),
                                    text,
                                    indexed_pages: counts.indexed_pages,
                                    total_pages: counts.total_pages,
                                }),
                            None => None,
                        },
                        None => None,
                    };
                    // Only diagnose the file if Zotero had no words to search.
                    indexed.filter(|found| !found.text.trim().is_empty()).ok_or_else(|| {
                        let Some(path) = path else {
                            return SearchRead::Refused(Refusal::Missing);
                        };
                        if !permitted() {
                            return SearchRead::Refused(Refusal::Unavailable);
                        }
                        match LocalPdf::open_any(&path, cancelled.clone()) {
                            Err(reason) => SearchRead::Refused(reason),
                            Ok(_) => SearchRead::CouldNotOpen,
                        }
                    })
                };
                let mut index = |parent: &str, file: FileLocation<'_>, counts, media: &str| {
                    let parent = item(id, parent);
                    let mut source = None;
                    let status = if cancelled() {
                        SearchRead::Refused(Refusal::TimedOut)
                    } else if !content.has_room() {
                        SearchRead::Budget
                    } else {
                        match read(&parent, file, counts) {
                            _ if cancelled() || !permitted() => SearchRead::Refused(Refusal::TimedOut),
                            Ok(found) => {
                                source = Some(SearchFile {
                                    stamp: self
                                        .data
                                        .as_deref()
                                        .filter(|_| self.mode == Some(ZoteroMode::Closed))
                                        .and_then(|data| cache_stamp(data, file.key, cancelled.clone()).ok()),
                                    revision: found.revision,
                                    base: if file.location.starts_with(BASE_FOLDER) {
                                        pass.base_folder.get().cloned().flatten()
                                    } else {
                                        None
                                    },
                                    parent: parent.clone(),
                                    location: file.location.into(),
                                    imported: file.imported,
                                });
                                add(
                                    content,
                                    parent,
                                    file.key,
                                    &found.text,
                                    (found.indexed_pages, found.total_pages),
                                    media,
                                )
                            }
                            Err(reason) => reason,
                        }
                    };
                    searched(item(id, file.key), status, source.map(SearchOrigin::Agent));
                };
                let needed = |key: &str| retry.is_empty() || retry.contains(&item(id, key));
                if let Some(children) = self.search_children.get(id) {
                    for file in children
                        .attachments
                        .iter()
                        .filter(|file| file.listed && needed(&file.key))
                    {
                        if !permitted() {
                            return;
                        }
                        let location = FileLocation {
                            key: &file.key,
                            location: &file.path,
                            imported: file.imported,
                        };
                        index(&file.parent, location, None, &file.content_type);
                    }
                }
                if let Some(parents) = self.closed.as_ref().and_then(|all| all.get(id)) {
                    for (parent, files) in parents {
                        for file in files
                            .iter()
                            .take(fulltext::MAX_ATTACHMENTS)
                            .filter(|file| !file.link_only && needed(&file.key))
                        {
                            if !permitted() {
                                return;
                            }
                            let location = FileLocation {
                                key: &file.key,
                                location: &file.path,
                                imported: file.imported,
                            };
                            index(parent, location, file.indexed, &file.content_type);
                        }
                    }
                }
                continue;
            }
            if cancelled() || !content.has_room() {
                return;
            }
            let mut searched = |id, revision, read| {
                let read = match read {
                    SearchRead::Budget => SearchRead::Refused(Refusal::TooLarge),
                    other => other,
                };
                searched(id, read, Some(SearchOrigin::Desktop(revision)));
            };
            match self.mode {
                Some(ZoteroMode::Live) => {
                    if let Some(children) = self.search_children.get(id) {
                        for file in &children.attachments {
                            let (parent, key) = (&file.parent, &file.key);
                            if cancelled() || !content.has_room() {
                                return;
                            }
                            if let Ok(Some(indexed)) = fulltext::indexed(&mut transport, *library, key) {
                                searched(
                                    item(id, key),
                                    indexed.revision,
                                    add(
                                        content,
                                        item(id, parent),
                                        key,
                                        &indexed.text,
                                        (indexed.indexed_pages, indexed.total_pages),
                                        &file.content_type,
                                    ),
                                );
                            }
                        }
                    }
                }
                Some(ZoteroMode::Closed) => {
                    if let Some((data, parents)) = self
                        .data
                        .as_deref()
                        .zip(self.closed.as_ref().and_then(|closed| closed.get(id)))
                    {
                        for (parent, attachments) in parents {
                            for attachment in attachments {
                                let Some(counts) = attachment.indexed else { continue };
                                if cancelled() || !content.has_room() {
                                    return;
                                }
                                if let Ok(Some(text)) =
                                    closed::read_text_cache(data, &attachment.key, cancelled.clone())
                                {
                                    searched(
                                        item(id, &attachment.key),
                                        Fingerprint::of_bytes(text.as_bytes()),
                                        add(
                                            content,
                                            item(id, parent),
                                            &attachment.key,
                                            &text,
                                            (counts.indexed_pages, counts.total_pages),
                                            &attachment.content_type,
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Read one PDF highlight for a picker opening, from Zotero's database
    /// when Zotero is closed.
    pub fn newest_highlight(
        &self,
        transport: LocalZotero,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Option<(LibraryId, crate::zotero_local::Highlight)>, ZoteroError> {
        let mut transport = transport.with_byte_budget(1024 * 1024);
        let mut newest = None;
        for (id, library) in &self.libraries {
            let found = match crate::zotero_local::live::newest_highlight(&mut transport, *library, &|| cancelled()) {
                Ok(found) => found,
                Err(LiveError::Transport(TransportError::Unreachable)) => {
                    return self.newest_closed_highlight(cancelled);
                }
                Err(error) => return Err(error.into()),
            };
            if let Some(found) = found
                && newest
                    .as_ref()
                    .is_none_or(|(_, previous): &(LibraryId, crate::zotero_local::Highlight)| {
                        found.modified > previous.modified
                    })
            {
                newest = Some((id.clone(), found));
            }
        }
        Ok(newest)
    }

    fn newest_closed_highlight(
        &self,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Option<(LibraryId, crate::zotero_local::Highlight)>, ZoteroError> {
        let Some(data) = &self.data else {
            return Ok(None);
        };
        let libraries = self.libraries.iter().map(|(_, library)| *library).collect();
        let found = closed::newest_highlight(data, libraries, cancelled)?;
        Ok(found.and_then(|(library, highlight)| {
            let (id, _) = self.libraries.iter().find(|(_, selected)| *selected == library)?;
            Some((id.clone(), highlight))
        }))
    }

    /// The references selected in Zotero's window, in Zotero's order, through
    /// Better BibTeX's picker endpoint. Only libraries Ibis reads count; None
    /// when Zotero or Better BibTeX does not answer.
    /// Whether Ibis reads `library` from this Zotero.
    pub fn reads(&self, library: &LibraryId) -> bool {
        self.libraries.iter().any(|(id, _)| id == library)
    }

    pub fn selected_items(&self, port: u16, deadline: Duration) -> Option<Vec<ItemRef>> {
        let selected = LiveBbt::on_port(port).selected(deadline).ok()?;
        Some(
            selected
                .into_iter()
                .filter_map(|item| {
                    let library = match item.group {
                        None => Library::User,
                        Some(id) => Library::Group(u64::try_from(id).ok()?),
                    };
                    let (id, _) = self.libraries.iter().find(|(_, read)| *read == library)?;
                    Some(ItemRef {
                        library: id.clone(),
                        key: item.key,
                    })
                })
                .take(crate::zotero_local::bbt::MAX_SELECTED)
                .collect(),
        )
    }

    fn library(&self, id: &LibraryId) -> Result<Library, ZoteroError> {
        self.libraries
            .iter()
            .find(|(library, _)| library == id)
            .map(|(_, library)| *library)
            .ok_or(ZoteroError::LibraryNotFound)
    }

    fn closed(&self, parent: &ItemRef) -> Result<&[closed::ClosedAttachment], ZoteroError> {
        let found = self
            .closed
            .as_ref()
            .ok_or(ZoteroError::Closed(closed::ClosedError::Unreadable))?;
        Ok(found
            .get(&parent.library)
            .and_then(|parents| parents.get(&parent.key))
            .map_or(&[], Vec::as_slice))
    }

    /// The attachments of `parent`, a record this source published.
    pub fn attachments(
        &self,
        transport: &mut impl Transport,
        parent: &ItemRef,
    ) -> Result<Vec<SourceAttachment>, ZoteroError> {
        let library = self.library(&parent.library)?;
        Ok(match self.mode {
            Some(ZoteroMode::Live) => fulltext::attachments(transport, library, &parent.key)
                .map_err(text_error)?
                .into_iter()
                .map(|found| SourceAttachment {
                    revision: found.revision,
                    key: found.key,
                    title: found.title,
                    media_type: found.content_type,
                    link_only: found.link_only,
                    location: found.path,
                    imported: found.imported,
                })
                .collect(),
            Some(ZoteroMode::Closed) => self
                .closed(parent)?
                .iter()
                .take(fulltext::MAX_ATTACHMENTS)
                .map(|found| SourceAttachment {
                    revision: found.revision.clone(),
                    key: found.key.clone(),
                    title: found.title.clone(),
                    media_type: found.content_type.clone(),
                    link_only: found.link_only,
                    location: found.path.clone(),
                    imported: found.imported,
                })
                .collect(),
            None => return Err(ZoteroError::LibraryNotFound),
        })
    }

    /// The record that holds the file at `path` in Zotero's storage.
    pub fn stored_parent(
        &self,
        transport: &mut impl Transport,
        path: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<ItemRef> {
        let key = stored_key(path)?;
        let parent = self.libraries.iter().find_map(|(id, library)| {
            if cancelled() {
                return None;
            }
            let parent = match self.mode {
                Some(ZoteroMode::Live) => fulltext::parent_of(transport, *library, key)?,
                _ => self
                    .closed
                    .as_ref()?
                    .get(id)?
                    .iter()
                    .find(|(_, files)| files.iter().any(|file| file.key == key))
                    .map(|(parent, _)| parent.clone())?,
            };
            Some(ItemRef {
                library: id.clone(),
                key: parent,
            })
        })?;
        // A backup or another profile can have a folder of the same name.
        let files = self.attachments(transport, &parent).ok()?;
        let file = files.iter().find(|file| file.key == key)?;
        let stored = self.file(transport, &parent, file, false).ok()??;
        (stored.canonicalize().ok()? == path.canonicalize().ok()?).then_some(parent)
    }

    /// Better BibTeX's own export of `citekeys` from `library`, with the
    /// person's Better BibTeX settings, while Zotero runs; `Unavailable`
    /// while it is closed or without Better BibTeX.
    pub fn better_bibtex_export(
        &self,
        transport: &mut impl Transport,
        port: u16,
        library: &LibraryId,
        citekeys: &[&str],
        biblatex: bool,
    ) -> Result<String, BbtError> {
        if self.mode != Some(ZoteroMode::Live) {
            return Err(BbtError::Unavailable);
        }
        let library = self.library(library).map_err(|_| BbtError::Unavailable)?;
        let bbt = LiveBbt::on_port(port);
        let mut keys = BbtKeys {
            bbt,
            libraries: None,
            groups: None,
        };
        let local = keys.library_id(transport, library, KeyBudget::default().until)?;
        bbt.export(local, citekeys, biblatex)
    }

    /// The reader annotations (highlights, underlines, notes and typed text)
    /// on `parent`'s attachments, in reading order, read only when asked: the
    /// local API while Zotero shares it, else its database.
    pub fn annotations(
        &self,
        transport: &mut impl Transport,
        parent: &ItemRef,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Vec<crate::zotero_local::ItemAnnotation>, ZoteroError> {
        let library = self.library(&parent.library)?;
        if self.mode == Some(ZoteroMode::Live) {
            let attachments: Vec<String> = match fulltext::attachments(transport, library, &parent.key) {
                Ok(found) => found
                    .into_iter()
                    .filter(|found| !found.link_only)
                    .map(|found| found.key)
                    .collect(),
                Err(fulltext::TextError::Live(LiveError::Transport(TransportError::Unreachable))) => {
                    return self.closed_annotations(library, parent, cancelled);
                }
                Err(error) => return Err(text_error(error)),
            };
            return match crate::zotero_local::live::annotations(transport, library, &attachments, &|| cancelled()) {
                Err(LiveError::Transport(TransportError::Unreachable)) => {
                    self.closed_annotations(library, parent, cancelled)
                }
                found => Ok(found?),
            };
        }
        match self.mode {
            Some(ZoteroMode::Closed) => self.closed_annotations(library, parent, cancelled),
            _ => Err(ZoteroError::LibraryNotFound),
        }
    }

    fn closed_annotations(
        &self,
        library: Library,
        parent: &ItemRef,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Vec<crate::zotero_local::ItemAnnotation>, ZoteroError> {
        // Losing the live API without a database to fall back to is not an empty page.
        let data = self.data.as_ref().ok_or(ZoteroError::Location)?;
        Ok(closed::annotations(data, library, &parent.key, cancelled)?)
    }

    /// The text of `attachment`, one of `parent`'s attachments; `pdf` reads
    /// a PDF whose index is missing or partial, and its page labels.
    pub fn text(
        &self,
        transport: &mut impl Transport,
        parent: &ItemRef,
        attachment: &SourceAttachment,
        pdf: Option<PdfRead<'_>>,
        outside_library: bool,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<(TextState, Option<PdfRevision>), ZoteroError> {
        if cancelled() {
            return Err(ZoteroError::Closed(closed::ClosedError::Cancelled));
        }
        if attachment.link_only {
            return Ok((TextState::NoFile, None));
        }
        let CheckedFile::Allowed(file) =
            self.checked_file(transport, parent, attachment.into(), outside_library, &mut None)?
        else {
            return Ok((TextState::Refused(Refusal::Missing), None));
        };
        // Do not fall back to the index when the selected PDF is unavailable.
        if let Some(access @ PdfRead::Current(_)) = pdf {
            let Some(path) = file.as_deref().filter(|_| attachment.is_pdf()) else {
                return Ok((TextState::NoFile, None));
            };
            return Ok(crate::reading::text_of(None, Some((access, path)), cancelled));
        }
        let library = self.library(&parent.library)?;
        let indexed = match self.mode {
            Some(ZoteroMode::Live) => fulltext::indexed(transport, library, &attachment.key)
                .map_err(text_error)?
                .map(|found| (found.text, found.indexed_pages, found.total_pages, Some(found.revision))),
            Some(ZoteroMode::Closed) => {
                let counts = self
                    .closed(parent)?
                    .iter()
                    .find(|found| found.key == attachment.key)
                    .and_then(|found| found.indexed);
                match (counts, self.data.as_deref()) {
                    (Some(counts), Some(data)) => {
                        match closed::read_text_cache(data, &attachment.key, cancelled.clone()) {
                            Ok(text) => text.map(|text| (text, counts.indexed_pages, counts.total_pages, None)),
                            Err(closed::ClosedError::CloudOnly) => None,
                            Err(error) => return Err(error.into()),
                        }
                    }
                    _ => None,
                }
            }
            None => return Err(ZoteroError::LibraryNotFound),
        };
        let indexed = indexed.map(|(text, indexed_pages, total_pages, revision)| {
            let mut text = DocumentText::from_zotero(text, indexed_pages, total_pages);
            if let Some(revision) = revision {
                text.revision = revision;
            }
            text
        });
        if cancelled() {
            return Err(ZoteroError::Closed(closed::ClosedError::Cancelled));
        }
        let file = pdf.filter(|_| attachment.is_pdf()).zip(file);
        let text = crate::reading::text_of(
            indexed,
            file.as_ref().map(|(reader, file)| (*reader, file.as_path())),
            cancelled.clone(),
        );
        if cancelled() {
            return Err(ZoteroError::Closed(closed::ClosedError::Cancelled));
        }
        Ok(text)
    }

    fn checked_file(
        &self,
        transport: &mut impl Transport,
        parent: &ItemRef,
        attachment: FileLocation<'_>,
        outside_library: bool,
        storage: &mut Option<PathBuf>,
    ) -> Result<CheckedFile, ZoteroError> {
        // A base-folder link is contained when Zotero names its base folder:
        // the running Zotero, or the profile's preferences while it is
        // closed. An empty location still permits indexed-only imported
        // attachments.
        let base_folder = attachment.location.starts_with(BASE_FOLDER)
            && matches!(self.mode, Some(ZoteroMode::Live | ZoteroMode::Closed));
        if attachment.location.is_empty() {
            return Ok(attachment.checked(None));
        }
        if !outside_library
            && !base_folder
            && !attachment.location.starts_with("storage:")
            && !Path::new(attachment.location).is_absolute()
        {
            return Err(ZoteroError::AttachmentOutsideLibrary);
        }
        self.resolve_file(transport, parent, attachment, outside_library, storage)
    }

    /// The attachment's stored file or an absolute linked file, inside Zotero's
    /// storage unless `outside_library`. A file linked relative to Zotero's
    /// base folder (Settings › Advanced › Files and Folders, used by ZotFile,
    /// Attanger and ZotMoov) is found where the running Zotero says, or, while
    /// it is closed, in the base folder its profile's preferences name; it
    /// counts as inside the library, as storage does.
    pub fn file(
        &self,
        transport: &mut impl Transport,
        parent: &ItemRef,
        attachment: &SourceAttachment,
        outside_library: bool,
    ) -> Result<Option<PathBuf>, ZoteroError> {
        Ok(
            match self.resolve_file(transport, parent, attachment.into(), outside_library, &mut None)? {
                CheckedFile::Allowed(path) => path,
                CheckedFile::Missing => None,
            },
        )
    }

    fn resolve_file(
        &self,
        transport: &mut impl Transport,
        parent: &ItemRef,
        attachment: FileLocation<'_>,
        outside_library: bool,
        storage: &mut Option<PathBuf>,
    ) -> Result<CheckedFile, ZoteroError> {
        let (path, base) = if let Some(name) = attachment.location.strip_prefix("storage:") {
            let mut parts = Path::new(name).components();
            let (Some(std::path::Component::Normal(name)), None) = (parts.next(), parts.next()) else {
                return Ok(CheckedFile::Missing);
            };
            if !valid_key(attachment.key) {
                return Ok(CheckedFile::Missing);
            }
            let relative = Path::new("storage").join(attachment.key).join(name);
            if self.mode == Some(ZoteroMode::Live) && storage.is_none() {
                let Some(path) = fulltext::attachment_file(transport, self.library(&parent.library)?, attachment.key)?
                else {
                    return Ok(attachment.checked(None));
                };
                if !path.ends_with(&relative) {
                    return Ok(CheckedFile::Missing);
                }
                *storage = path.ancestors().nth(3).map(closed::trusted_folder);
            }
            let data = if self.mode == Some(ZoteroMode::Live) {
                storage.as_ref()
            } else {
                self.data.as_ref()
            };
            let Some(data) = data else {
                return Ok(CheckedFile::Missing);
            };
            (data.join(relative), Some(data.join("storage")))
        } else if let Some(relative) = attachment.location.strip_prefix(BASE_FOLDER) {
            // Zotero writes these with `/` on every system.
            let relative = Path::new(relative);
            let depth = relative.components().count();
            if !valid_key(attachment.key)
                || depth == 0
                || !relative
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
            {
                return Ok(CheckedFile::Missing);
            }
            let base = match self.mode {
                // Zotero joins its base folder and the link; the folder is the
                // rest of the path it reports, which must end with the link.
                Some(ZoteroMode::Live) => {
                    let Some(path) =
                        fulltext::attachment_file(transport, self.library(&parent.library)?, attachment.key)?
                            .filter(|path| path.ends_with(relative))
                    else {
                        return Ok(CheckedFile::Missing);
                    };
                    path.ancestors().nth(depth).map(closed::trusted_folder)
                }
                Some(ZoteroMode::Closed) => self
                    .base_folder
                    .get_or_init(|| self.data.as_deref().and_then(base_folder_of))
                    .clone(),
                _ => return Ok(CheckedFile::Missing),
            };
            match base {
                Some(base) => (base.join(relative), Some(base)),
                None if outside_library => return Ok(CheckedFile::Missing),
                None => return Err(ZoteroError::AttachmentOutsideLibrary),
            }
        } else {
            let path = Path::new(attachment.location);
            if !path.is_absolute() {
                return Ok(CheckedFile::Missing);
            }
            (path.to_owned(), self.data.as_ref().map(|data| data.join("storage")))
        };
        if !outside_library && base.is_none() {
            return Err(ZoteroError::AttachmentOutsideLibrary);
        }
        crate::file::attachment_path(base.as_deref().unwrap_or(Path::new("")), &path, outside_library)
            .map(|path| attachment.checked(path))
            .map_err(|error| match error {
                crate::SourceError::AttachmentOutsideLibrary | crate::SourceError::Missing => {
                    ZoteroError::AttachmentOutsideLibrary
                }
                _ => ZoteroError::Location,
            })
    }
}

/// How Zotero writes a file linked relative to its base folder.
const BASE_FOLDER: &str = "attachments:";

fn text_error(error: fulltext::TextError) -> ZoteroError {
    match error {
        fulltext::TextError::Live(error) => live_error(error),
        fulltext::TextError::TooLarge => LiveError::Limit.into(),
        fulltext::TextError::Malformed => ZoteroError::InvalidData,
    }
}

fn needs_bbt(raw: &ZoteroItem) -> bool {
    raw.fields.get("citationKey").is_none_or(|key| key.trim().is_empty())
}

#[derive(Clone, Default)]
struct LiveBbtState {
    local_id: Option<i64>,
    scan: KeyScan,
    unknown: bool,
}

impl LiveBbtState {
    fn item(&self, raw: &ZoteroItem) -> ZoteroItem {
        ZoteroItem {
            better_bibtex_keys: self
                .scan
                .values
                .get(&raw.key)
                .filter(|_| needs_bbt(raw))
                .cloned()
                .into_iter()
                .collect(),
            ..raw.clone()
        }
    }

    fn retain(&mut self, reader: &LiveReader) {
        let eligible = |key: &String| reader.item(key).is_some_and(needs_bbt);
        if self.scan.values.keys().any(|key| !eligible(key)) {
            Arc::make_mut(&mut self.scan.values).retain(|key, _| eligible(key));
        }
    }

    fn same_publication(&self, old: &Self) -> bool {
        self.unknown == old.unknown
            && (Arc::ptr_eq(&self.scan.values, &old.scan.values) || self.scan.values == old.scan.values)
    }
}

/// Reuse the validated objects for a key-only refresh. When mapping diagnostics
/// need updating, the full mapper also rebuilds their entry labels.
fn reuse_live_mapping(
    previous: &LoadedLibrary,
    reader: &LiveReader,
    keys: &LiveBbtState,
    old: Option<&LiveBbtState>,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Arc<LoadedLibrary>>, ZoteroError> {
    let empty = BTreeMap::new();
    let old = old.map_or(&empty, |old| &old.scan.values);
    let current = &keys.scan.values;
    let mut changed: BTreeSet<_> = old
        .keys()
        .chain(current.keys())
        .filter(|key| old.get(*key) != current.get(*key))
        .map(String::as_str)
        .collect();
    let mut next = previous.clone();
    if !changed.is_empty() {
        if previous.warnings.iter().any(|warning| warning.cause.is_some()) {
            return Ok(None);
        }
        let mut records = Vec::new();
        let mut reused = Vec::new();
        for (position, object) in previous.snapshot.objects().iter().enumerate() {
            if cancelled() {
                return Err(LiveError::Cancelled.into());
            }
            if let LibraryObject::Record(record) = &object.object
                && changed.remove(record.id.key.as_str())
            {
                let Some(raw) = reader.item(&record.id.key) else {
                    return Ok(None);
                };
                let Ok(mapped) = zotero::map_item(previous.library.clone(), &keys.item(raw)) else {
                    return Ok(None);
                };
                if !mapped.warnings.is_empty() {
                    return Ok(None);
                }
                records.push(LibraryObject::Record(mapped.record));
            } else {
                reused.push(position);
            }
        }
        if !changed.is_empty() {
            return Ok(None);
        }
        next.snapshot =
            Snapshot::new_reusing(records, &previous.snapshot, &reused).map_err(|_| ZoteroError::InvalidData)?;
    }
    next.warnings
        .retain(|warning| warning.code != WarningCode::CitationKeysUnavailable);
    if keys.unknown {
        next.warnings
            .push(SourceWarning::at(WarningCode::CitationKeysUnavailable, None));
    }
    Ok(Some(Arc::new(next)))
}

/// Better BibTeX's keys during one live refresh. Its JSON-RPC names a group
/// by Zotero's local library ID, which the local API never shows, so a group
/// is matched by name, asked once per refresh. Both names are compared as
/// Ibis shows them, and each must be unique on both sides: an ambiguous name
/// gives no keys rather than another library's.
struct BbtKeys {
    bbt: LiveBbt,
    libraries: Option<Result<Vec<BbtLibrary>, BbtError>>,
    groups: Option<Option<Vec<Group>>>,
}
impl BbtKeys {
    /// Better BibTeX's own ID for `library`; `None` is the personal library.
    /// `Unavailable` without Better BibTeX; any other error when a group
    /// cannot be placed for certain.
    fn library_id(
        &mut self,
        transport: &mut impl Transport,
        library: Library,
        until: Instant,
    ) -> Result<Option<i64>, BbtError> {
        let Library::Group(id) = library else {
            return Ok(None);
        };
        let known = self
            .libraries
            .get_or_insert_with(|| self.bbt.libraries_until(until))
            .as_ref()
            .map_err(|error| *error)?;
        let groups = self
            .groups
            .get_or_insert_with(|| libraries::groups(&mut BbtGroupTransport { transport, until }).ok())
            .as_ref()
            .ok_or(BbtError::Malformed)?;
        let name = &groups
            .iter()
            .find(|group| group.id == id)
            .ok_or(BbtError::Malformed)?
            .name;
        if groups.iter().filter(|group| group.name == *name).count() != 1 {
            return Err(BbtError::Malformed);
        }
        let mut same = known
            .iter()
            .filter(|library| libraries::clean_name(&library.name) == *name);
        match (same.next(), same.next()) {
            (Some(library), None)
                if known
                    .iter()
                    .filter(|other| other.library_id == library.library_id)
                    .count()
                    == 1 =>
            {
                Ok(Some(library.library_id))
            }
            _ => Err(BbtError::Malformed),
        }
    }
}

struct BbtGroupTransport<'a, T> {
    transport: &'a mut T,
    until: Instant,
}

impl<T: Transport> Transport for BbtGroupTransport<'_, T> {
    fn get(&mut self, path: &str) -> Result<crate::zotero_local::api::Response, TransportError> {
        if Instant::now() >= self.until {
            return Err(TransportError::TimedOut);
        }
        self.transport.get(path)
    }
}

/// The groups a closed copy lists, named as the live list names them.
fn closed_groups(snapshot: &closed::ClosedSnapshot) -> Vec<Group> {
    snapshot
        .libraries
        .iter()
        .filter_map(|library| {
            let id = u64::try_from(library.group_id?).ok()?;
            let name = libraries::clean_name(&library.name);
            Some(Group {
                id,
                name: if name.is_empty() { format!("Group {id}") } else { name },
            })
        })
        .collect()
}

/// The profiles on this computer, by name; reads no library.
pub fn profiles() -> Result<Vec<String>, ZoteroError> {
    profile_names(&here()?)
}

/// Whether a Zotero library is on this computer, Zotero running or not. Reads
/// Zotero's profile configuration and checks that a database file exists; no
/// library is read before a person chooses Zotero.
#[allow(clippy::disallowed_methods)]
pub fn installed() -> bool {
    here().is_ok_and(|found| {
        found
            .directories
            .iter()
            .any(|found| found.path().join("zotero.sqlite").is_file())
    })
}

/// The groups a running Zotero lists; reads no library.
pub fn live_groups(port: u16) -> Result<Vec<Group>, ZoteroError> {
    libraries::groups(&mut crate::zotero_local::LocalZotero::on_port(port)).map_err(live_error)
}

// Names are disambiguated in discovery order. A partial registry can
// assign a saved name to a different profile, even with an explicit choice.
fn check_profiles(found: &discovery::Discovery) -> Result<(), ZoteroError> {
    if !found.warnings.is_empty() || found.directories.is_empty() {
        return Err(ZoteroError::Location);
    }
    Ok(())
}

fn profile_names(found: &discovery::Discovery) -> Result<Vec<String>, ZoteroError> {
    check_profiles(found)?;
    Ok(found.directories.iter().map(|found| found.name().to_owned()).collect())
}

/// The directory to read closed. A profile asked for by name must still be
/// there: like a missing group, it never falls back to another library.
fn chosen_directory(found: &discovery::Discovery, profile: Option<&str>) -> Result<PathBuf, ZoteroError> {
    check_profiles(found)?;
    if let Some(profile) = profile {
        return found
            .directories
            .iter()
            .find(|found| found.name() == profile)
            .map(|found| found.path().to_owned())
            .ok_or(ZoteroError::ProfileNeeded);
    }
    match found.directories.as_slice() {
        [only] => Ok(only.path().to_owned()),
        _ => Err(ZoteroError::ProfileNeeded),
    }
}

/// The profile both reads go by. Zotero's API never says which directory it
/// runs on, so only a lone directory names one; with several, live and closed
/// reads both go by the profile's owner.
fn read_profile(found: Result<&discovery::Discovery, ZoteroError>) -> Profile {
    found
        .and_then(|found| chosen_directory(found, None))
        .map_or(Profile::Running, |data| Profile::Known(directory_identity(&data)))
}

/// A chosen profile on an unplugged drive asks again; otherwise the choice
/// could never be changed from the screen that reports it.
fn chosen_read_failed(error: ZoteroError, profile: Option<&str>) -> ZoteroError {
    if profile.is_some() && error == ZoteroError::Closed(closed::ClosedError::NotFound) {
        ZoteroError::ProfileNeeded
    } else {
        error
    }
}

/// A directory's spelling from discovery, which both read paths share.
fn directory_identity(data: &Path) -> Vec<u8> {
    let mut identity = b"directory:".to_vec();
    let platform = if cfg!(windows) {
        discovery::Platform::Windows
    } else if cfg!(target_os = "macos") {
        discovery::Platform::MacOs
    } else {
        discovery::Platform::Linux
    };
    identity.extend_from_slice(&discovery::path_identity(data, platform));
    identity
}

/// Who owns the running profile's library, from any one item. Two profiles of
/// one Zotero user hold the same synced items, so sharing ids is right for them.
/// A never-synced profile has owner 0 and an empty one shows none; those can't
/// be told apart while Zotero runs, and item keys are random, so a reference
/// from one then finds nothing in the other.
fn running_owner(transport: &mut impl Transport, budget: &mut Budget<'_>) -> Result<Vec<u8>, ZoteroError> {
    let response = budget.get(transport, "users/0/items/top?limit=1&format=json&include=")?;
    let rows: Value = serde_json::from_slice(&response.body).map_err(|_| ZoteroError::InvalidData)?;
    let owner = rows.get(0).and_then(|row| row.pointer("/library/id")?.as_u64());
    Ok(owner_identity(owner.unwrap_or_default()))
}

/// The identity of the profile whose personal library `owner` holds, as a live
/// read finds it and a closed read records it.
fn owner_identity(owner: u64) -> Vec<u8> {
    format!("owner:{owner}").into_bytes()
}

/// `owner`, unless it is the 0 of a profile that never signed in to an account
/// or has an empty personal library, which tells it from no other.
fn account(owner: Vec<u8>) -> Result<Vec<u8>, ZoteroError> {
    if owner == owner_identity(0) {
        return Err(ZoteroError::NotPermitted);
    }
    Ok(owner)
}

/// Whether a source limited to `only` may read these libraries of `profile`.
fn permitted(only: Option<&BTreeSet<LibraryId>>, profile: &[u8], libraries: &[Library]) -> bool {
    only.is_none_or(|only| {
        let mut ids = libraries.iter().map(|library| library_id(profile, *library));
        ids.all(|id| only.contains(&id))
    })
}

/// The linked attachment base folder of the profile whose data directory is
/// `data`, a trusted folder, from that profile's preferences.
fn base_folder_of(data: &Path) -> Option<PathBuf> {
    here()
        .ok()?
        .directories
        .iter()
        .find(|found| closed::trusted_folder(found.path()) == data)?
        .base_folder()
        .map(closed::trusted_folder)
}

/// The attachment key of a file in a Zotero storage folder, where every
/// attachment has a folder named by its key.
pub fn stored_key(path: &Path) -> Option<&str> {
    let folder = path.parent()?;
    let key = folder.file_name()?.to_str().filter(|key| valid_key(key))?;
    (folder.parent()?.file_name()? == "storage").then_some(key)
}

/// The storage folders of the Zotero data directories on this computer,
/// from Zotero's profile configuration; reads no library.
pub(crate) fn storage_folders() -> Vec<PathBuf> {
    here().map_or_else(
        |_| Vec::new(),
        |found| {
            found
                .directories
                .iter()
                .map(|found| closed::trusted_folder(found.path()).join("storage"))
                .collect()
        },
    )
}

fn here() -> Result<discovery::Discovery, ZoteroError> {
    Ok(discovery::discover(&roots()?))
}

/// This computer's Zotero profile roots.
fn roots() -> Result<discovery::DiscoveryRoots, ZoteroError> {
    let platform = if cfg!(target_os = "macos") {
        discovery::Platform::MacOs
    } else if cfg!(windows) {
        discovery::Platform::Windows
    } else if cfg!(target_os = "linux") {
        discovery::Platform::Linux
    } else {
        return Err(ZoteroError::Location);
    };
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok_or(ZoteroError::Location)?;
    Ok(discovery::DiscoveryRoots::new(
        platform,
        home.into(),
        std::env::var_os("APPDATA").map(PathBuf::from),
    ))
}

/// The selected local profile's resolver and optional display name. The caller
/// must validate these untrusted preferences before displaying or using them.
pub fn open_url(profile: Option<&str>) -> Option<(String, Option<String>)> {
    let found = here().ok()?;
    let path = chosen_directory(&found, profile).ok()?;
    found.directories.into_iter().find(|dir| dir.path() == path)?.open_url
}

/// Better BibTeX on this computer, from Zotero's configuration.
pub fn better_bibtex() -> discovery::BetterBibtex {
    roots()
        .map(|roots| discovery::better_bibtex(&roots))
        .unwrap_or_default()
}

/// Whether Better BibTeX on this computer rewrites `file`, a canonical path,
/// by automatic export ([`discovery::BetterBibtex::keeps`]).
pub fn kept_by_better_bibtex(file: &Path) -> bool {
    better_bibtex().keeps(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zotero_local::api::Response;
    use serde_json::{Value, json};

    #[test]
    fn field_warnings_name_the_citation_key_or_title_and_the_date_field() {
        for (field, expected) in [
            ("date", "issued"),
            ("accessDate", "accessed"),
            ("originalDate", "original-date"),
        ] {
            for key in [None, Some("vale2024")] {
                let mut item = ZoteroItem {
                    key: "SYNTH001".into(),
                    item_type: "book".into(),
                    fields: BTreeMap::from([
                        ("title".into(), "Invented Lantern".into()),
                        (field.into(), "x".repeat(5000)),
                    ]),
                    ..ZoteroItem::default()
                };
                if let Some(key) = key {
                    item.fields.insert("citationKey".into(), key.into());
                }
                let loaded = ZoteroSource::default()
                    .map_items(LibraryId::digest(b"invented"), [item], [], vec![], &|| false)
                    .unwrap();
                let warning = loaded
                    .warnings
                    .iter()
                    .find(|warning| warning.field.as_deref() == Some(expected))
                    .unwrap();
                assert_eq!(warning.entry.as_deref(), Some(key.unwrap_or("Invented Lantern")));
                let LibraryObject::Record(record) = &loaded.snapshot.objects()[0].object else {
                    panic!("reference")
                };
                assert_eq!(record.csl[expected], json!({"literal":"x".repeat(5000)}));
            }
        }
    }
    fn registry(profiles: &[(&str, &str)]) -> (tempfile::TempDir, discovery::Discovery) {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".zotero/zotero");
        let mut ini = String::new();
        for (n, (name, directory)) in profiles.iter().enumerate() {
            let folder = root.join(format!("p{n}"));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(
                folder.join("prefs.js"),
                format!(
                    "user_pref(\"extensions.zotero.dataDir\", \"{directory}\");\nuser_pref(\"extensions.zotero.useDataDir\", true);\n"
                ),
            )
            .unwrap();
            ini.push_str(&format!("[Profile{n}]\nName={name}\nIsRelative=1\nPath=p{n}\n"));
        }
        std::fs::write(root.join("profiles.ini"), ini).unwrap();
        let roots = discovery::DiscoveryRoots::new(discovery::Platform::Linux, home.path().into(), None);
        let found = discovery::discover(&roots);
        (home, found)
    }
    #[test]
    fn university_library_discovery_reads_only_explicit_resolvers_and_redacts_them() {
        let (home, _) = registry(&[("One", "/invented/home"), ("Two", "/invented/work")]);
        let roots = discovery::DiscoveryRoots::new(discovery::Platform::Linux, home.path().into(), None);
        let prefs = home.path().join(".zotero/zotero/p1/prefs.js");
        std::fs::write(
            &prefs,
            r#"
            user_pref("extensions.zotero.openURL.name", "Lantern University");
            user_pref("extensions.zotero.openURL.resolver", "https://lantern.example/openurl");
        "#,
        )
        .unwrap();
        let found = discovery::discover(&roots);
        assert!(chosen_directory(&found, None).is_err());
        assert!(found.directories[0].open_url.is_none());
        assert_eq!(
            found.directories[1].open_url,
            Some((
                "https://lantern.example/openurl".into(),
                Some("Lantern University".into())
            ))
        );
        assert!(!format!("{found:?}").contains("lantern.example"));
        std::fs::write(prefs, "user_pref(broken").unwrap();
        assert!(chosen_directory(&discovery::discover(&roots), Some("Two")).is_err());
    }

    #[test]
    fn a_profiles_ini_with_several_profiles_asks_and_a_choice_reads_that_one() {
        let (_home, found) = registry(&[("Home", "/invented/home"), ("Work", "/invented/work")]);
        assert_eq!(profile_names(&found).unwrap(), ["Home", "Work"]);
        let mut live = ZoteroSource::new(&[Library::User])
            .unwrap()
            .with_profile(Some("Work".into()));
        live.use_discovery(&found);
        assert_eq!(live.live_directory(chosen_directory(&found, live.profile())), None);
        assert_eq!(chosen_directory(&found, None), Err(ZoteroError::ProfileNeeded));
        assert_eq!(
            ZoteroError::ProfileNeeded.reason(),
            Some(ErrorReason::ZoteroProfileNeeded)
        );
        assert_eq!(
            chosen_directory(&found, Some("Work")).unwrap(),
            Path::new("/invented/work")
        );
    }
    #[test]
    fn incomplete_registry_cannot_redirect_a_saved_profile_name() {
        // If the first profile becomes unreadable, its name would be
        // reassigned to the second directory on the next discovery.
        let (_home, found) = registry(&[("Lab", "relative"), ("Lab", "/invented/other")]);
        assert!(!found.warnings.is_empty());
        assert_eq!(chosen_directory(&found, Some("Lab")), Err(ZoteroError::Location));
    }

    #[test]
    fn a_chosen_profile_that_is_gone_never_falls_back_to_another() {
        let (_home, found) = registry(&[("Home", "/invented/home")]);
        assert_eq!(chosen_directory(&found, None).unwrap(), Path::new("/invented/home"));
        assert_eq!(chosen_directory(&found, Some("Work")), Err(ZoteroError::ProfileNeeded));
    }
    struct ParityApi;
    impl Transport for ParityApi {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            let collections = path.contains("/collections?");
            let body = if collections {
                json!([])
            } else if path.ends_with("format=versions") {
                json!({"SYNTH001":1,"SYNTH002":1})
            } else {
                json!([{"key":"SYNTH001","version":1,"data":{"key":"SYNTH001","version":1,"itemType":"book",
                "title":"The Synthetic Atlas","date":"Spring 2020","accessDate":"2020-02-03 04:05:06","citationKey":"Synthetic2020",
                "creators":[{"creatorType":"author","firstName":"Ada","lastName":"Example"},{"creatorType":"editor","name":"Synthetic Institute","fieldMode":1}],
                "dateAdded":"2020-01-01T00:00:00Z","dateModified":"2020-02-02T00:00:00Z"}},
                {"key":"SYNTH002","version":1,"data":{"key":"SYNTH002","version":1,"itemType":"book","title":"x".repeat(300_000),"creators":[],"dateAdded":"2020-01-01T00:00:00Z","dateModified":"2020-02-02T00:00:00Z"}}])
            };
            Ok(Response {
                status: 200,
                body: serde_json::to_vec(&body).unwrap(),
                headers: vec![
                    ("Zotero-API-Version".into(), "3".into()),
                    ("X-Zotero-Version".into(), "10.0.6".into()),
                    ("Zotero-Server-ID".into(), "invented-parity".into()),
                    ("Last-Modified-Version".into(), "1".into()),
                    ("Total-Results".into(), if collections { "0" } else { "2" }.into()),
                ],
            })
        }
    }
    #[test]
    fn a_live_item_limit_publishes_other_records_with_a_fixed_warning() {
        let loaded = ZoteroSource::default()
            .refresh(&mut ParityApi, false, &|| false)
            .unwrap()
            .remove(0);
        assert_eq!(loaded.snapshot.objects().len(), 1);
        assert_eq!(
            loaded.warnings,
            vec![SourceWarning {
                code: WarningCode::WorkLimit,
                line: None,
                key: None,
                entry: None,
                cause: None,
                field: None,
            }]
        );
    }
    fn keys(loaded: &LoadedLibrary) -> Vec<(String, CitationKeySource)> {
        loaded
            .snapshot
            .objects()
            .iter()
            .flat_map(|object| match &object.object {
                LibraryObject::Record(record) => record.citation_keys.clone(),
                _ => vec![],
            })
            .map(|key| (key.value, key.source))
            .collect()
    }

    fn unavailable(loaded: &LoadedLibrary) -> bool {
        loaded
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::CitationKeysUnavailable)
    }

    type Answer = Arc<std::sync::Mutex<(u16, Value)>>;

    /// Zotero's local API and Better BibTeX's JSON-RPC on one loopback port,
    /// as in Zotero. SYNTH001 has no key of its own and `extra` as Extra.
    /// `bbt` is the JSON-RPC answer's status and body, changeable between
    /// refreshes. Record the JSON-RPC requests and the bibliographic requests.
    fn serve(
        extra: &'static str,
        bbt: Answer,
    ) -> (
        u16,
        Arc<std::sync::Mutex<Vec<String>>>,
        Arc<std::sync::atomic::AtomicUsize>,
    ) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(std::sync::Mutex::new(vec![]));
        let seen = asked.clone();
        let payloads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let downloaded = payloads.clone();
        // Serves until the test process ends.
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                let (mut head, mut line, mut length) = (String::new(), String::new(), 0);
                while stream.read_line(&mut line).unwrap() > 2 {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    head.push_str(&line);
                    line.clear();
                }
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                crate::zotero_app::assert_known(&head);
                let (status, answer) = if head.starts_with("POST /better-bibtex/json-rpc ") {
                    seen.lock().unwrap().push(String::from_utf8(body).unwrap());
                    bbt.lock().unwrap().clone()
                } else if head.contains("format=versions") {
                    (200, json!({"SYNTH001":1,"SYNTH002":1}))
                } else if head.contains("/collections?") {
                    (200, json!([]))
                } else {
                    downloaded.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    (
                        200,
                        json!([
                            {"key":"SYNTH001","version":1,"data":{"key":"SYNTH001","version":1,"itemType":"book",
                            "title":"Invented atlas","extra":extra,"creators":[],"dateModified":"2026-10-26T12:00:00Z"}},
                            {"key":"SYNTH002","version":1,"data":{"key":"SYNTH002","version":1,"itemType":"book",
                            "title":"Invented field guide","citationKey":"Own2026","creators":[],"dateModified":"2026-10-26T12:00:00Z"}}
                        ]),
                    )
                };
                let total = if head.contains("/collections?") { 0 } else { 2 };
                let answer = serde_json::to_vec(&answer).unwrap();
                let _ = write!(
                    stream.get_mut(),
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\nZotero-API-Version: 3\r\n\
                     X-Zotero-Version: 10.0.6\r\nZotero-Server-ID: invented-bbt\r\nLast-Modified-Version: 1\r\nTotal-Results: {total}\r\n\r\n",
                    answer.len()
                );
                let _ = stream.get_mut().write_all(&answer);
            }
        });
        (port, asked, payloads)
    }

    #[test]
    fn live_reads_ask_better_bibtex_only_for_items_without_their_own_key() {
        let (port, server, _) = serve("", answer(200, json!({"SYNTH001":"Invented2026"})));
        let loaded = ZoteroSource::default()
            .refresh_local(port, false, &|| false)
            .unwrap()
            .remove(0);
        assert_eq!(
            *server.lock().unwrap(),
            vec![r#"{"id":1,"jsonrpc":"2.0","method":"item.citationkey","params":[["SYNTH001"]]}"#]
        );
        let mut found = keys(&loaded);
        found.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            found,
            vec![
                ("Invented2026".into(), CitationKeySource::BetterBibtex),
                ("Own2026".into(), CitationKeySource::Zotero),
            ]
        );
        assert!(!unavailable(&loaded));
    }

    #[test]
    fn a_better_bibtex_edit_reuses_unchanged_payloads_and_records() {
        let bbt = answer(200, json!({"SYNTH001":"Invented2026"}));
        let (port, _, payloads) = serve("", bbt.clone());
        let mut source = ZoteroSource::default();
        let read = |source: &mut ZoteroSource| source.refresh_local(port, false, &|| false).unwrap().remove(0);
        let first = read(&mut source);
        let reading = source.search_reading();
        assert!(Arc::ptr_eq(&first, &read(&mut source)));
        *bbt.lock().unwrap() = answer(200, json!({"SYNTH001":"Edited2026"})).lock().unwrap().clone();
        let next = read(&mut source);
        assert!(reading.same_search_content(&source.search_reading()));
        assert_eq!(payloads.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(keys(&next)[0], ("Edited2026".into(), CitationKeySource::BetterBibtex));
        assert_ne!(first.snapshot.fingerprints().cite, next.snapshot.fingerprints().cite);
        assert!(Arc::ptr_eq(&first.snapshot.objects()[1], &next.snapshot.objects()[1]));
    }

    #[test]
    fn live_better_bibtex_failures_publish_no_guessed_keys() {
        // Without Better BibTeX, Zotero answers 404: those items simply have
        // no key. Any other failure says the keys are unavailable.
        for (status, warned) in [(404, false), (500, true)] {
            let (port, server, _) = serve("", answer(status, json!({})));
            let loaded = ZoteroSource::default()
                .refresh_local(port, false, &|| false)
                .unwrap()
                .remove(0);
            assert_eq!(server.lock().unwrap().len(), 1);
            assert_eq!(keys(&loaded), vec![("Own2026".into(), CitationKeySource::Zotero)]);
            assert_eq!(unavailable(&loaded), warned, "{status}");
        }
    }

    fn answer(status: u16, result: Value) -> Answer {
        Arc::new(std::sync::Mutex::new((
            status,
            json!({"jsonrpc":"2.0","id":1,"result":result}),
        )))
    }

    #[test]
    fn closed_reads_publish_better_bibtex_keys_and_say_when_they_are_unknown() {
        for (unknown, extra) in [(false, ""), (true, ""), (true, "Citation Key: Invented2026")] {
            let item = ZoteroItem {
                key: "SYNTH001".into(),
                item_type: "book".into(),
                fields: [
                    ("title".into(), "Invented atlas".into()),
                    ("dateAdded".into(), "2026-10-26 12:00:00".into()),
                    ("extra".into(), extra.into()),
                ]
                .into(),
                better_bibtex_keys: vec!["Invented2026".into()],
                ..Default::default()
            };
            let snapshot = closed::ClosedSnapshot {
                schema_version: 131,
                libraries: vec![closed::ClosedLibrary {
                    library_id: 1,
                    group_id: None,
                    name: String::new(),
                    items: vec![item],
                    collections: Default::default(),
                }],
                warnings: vec![],
                better_bibtex_unknown: unknown,
                owner: 0,
                attachments: None,
                notes: Vec::new(),
                highlights: None,
                retracted: Vec::new(),
            };
            let loaded = ZoteroSource::default()
                .publish_closed(&snapshot, None, &|| false)
                .unwrap()
                .remove(0);
            // Unknown keys leave an item with neither Zotero's own key nor
            // one pinned in Extra keyless.
            let expected = match (unknown, extra) {
                (true, "") => vec![],
                (true, _) => vec![
                    ("Invented2026".into(), CitationKeySource::Extra),
                    ("Invented2026".into(), CitationKeySource::BetterBibtex),
                ],
                _ => vec![("Invented2026".into(), CitationKeySource::BetterBibtex)],
            };
            assert_eq!(keys(&loaded), expected);
            assert_eq!(unavailable(&loaded), unknown);
        }
    }

    /// Zotero with a personal library and group 7, both holding an item
    /// SYNTH001 without Zotero's own key, plus Better BibTeX. Group 7 is
    /// local library 2; `bbt_libraries` is what `user.groups` answers.
    /// Group 99 does not exist. Returns the port and the JSON-RPC requests.
    fn serve_groups(bbt_libraries: Value) -> (u16, Arc<std::sync::Mutex<Vec<String>>>) {
        serve_groups_with_answer(answer(200, bbt_libraries))
    }

    fn serve_groups_with_answer(bbt_libraries: Answer) -> (u16, Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(std::sync::Mutex::new(vec![]));
        let seen = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                let (mut head, mut line, mut length) = (String::new(), String::new(), 0);
                while stream.read_line(&mut line).unwrap() > 2 {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    head.push_str(&line);
                    line.clear();
                }
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                crate::zotero_app::assert_known(&head);
                let title = if head.contains("groups/7/") {
                    "Invented group atlas"
                } else {
                    "Invented atlas"
                };
                let (status, answer) = if head.starts_with("POST /better-bibtex/json-rpc ") {
                    let request: Value = serde_json::from_slice(&body).unwrap();
                    seen.lock().unwrap().push(request.to_string());
                    if request["method"] == "user.groups" {
                        bbt_libraries.lock().unwrap().clone()
                    } else {
                        let names = request["params"][0].as_array().unwrap();
                        let result: Value = names
                            .iter()
                            .map(|name| {
                                let name = name.as_str().unwrap();
                                let key = match name {
                                    "SYNTH001" => json!("Personal2026"),
                                    "2:SYNTH001" => json!("Group2026"),
                                    _ => Value::Null,
                                };
                                (name.to_owned(), key)
                            })
                            .collect::<serde_json::Map<_, _>>()
                            .into();
                        (200, json!({"jsonrpc":"2.0","id":1,"result":result}))
                    }
                } else if head.contains("groups/99/") {
                    (404, json!({}))
                } else if head.contains("users/0/groups") {
                    (
                        200,
                        json!([{"id":7,"version":1,"data":{"id":7,"name":"Invented group"}}]),
                    )
                } else if head.contains("format=versions") {
                    (200, json!({"SYNTH001":1}))
                } else if head.contains("/collections?") {
                    (200, json!([]))
                } else {
                    (
                        200,
                        json!([{"key":"SYNTH001","version":1,"data":{"key":"SYNTH001","version":1,"itemType":"book",
                        "title":title,"creators":[],"dateAdded":"2026-10-26T12:00:00Z","dateModified":"2026-10-26T12:00:00Z"}}]),
                    )
                };
                let total = if head.contains("/collections?") { 0 } else { 1 };
                let answer = serde_json::to_vec(&answer).unwrap();
                let _ = write!(
                    stream.get_mut(),
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\nZotero-API-Version: 3\r\n\
                     X-Zotero-Version: 10.0.6\r\nZotero-Server-ID: invented-groups\r\nLast-Modified-Version: 1\r\nTotal-Results: {total}\r\n\r\n",
                    answer.len()
                );
                let _ = stream.get_mut().write_all(&answer);
            }
        });
        (port, asked)
    }

    fn invented_libraries() -> Value {
        json!([{"id":1,"name":"My Library"},{"id":2,"name":"Invented group"}])
    }

    fn owner_response(owner: Option<u64>) -> Response {
        Response {
            status: 200,
            headers: vec![
                ("Zotero-API-Version".into(), "3".into()),
                ("X-Zotero-Version".into(), "10.0".into()),
            ],
            body: owner
                .map_or(json!([]), |id| json!([{"library":{"id":id}}]))
                .to_string()
                .into_bytes(),
        }
    }

    #[test]
    fn a_profile_is_its_data_directory_and_several_go_by_the_running_owner() {
        struct Owner(Option<u64>);
        impl Transport for Owner {
            fn get(&mut self, path: &str) -> Result<Response, TransportError> {
                assert_eq!(path, "users/0/items/top?limit=1&format=json&include=");
                Ok(owner_response(self.0))
            }
        }
        let identity = |path: &str| directory_identity(Path::new(path));
        assert_ne!(
            library_id(&identity("/invented/one"), Library::User),
            library_id(&identity("/invented/two"), Library::User)
        );
        assert_ne!(
            library_id(&identity("/invented/one"), Library::User),
            library_id(&identity("/invented/one"), Library::Group(7))
        );
        // A group stays apart across profiles, though its ID is public.
        assert_ne!(
            library_id(&identity("/invented/one"), Library::Group(7)),
            library_id(&identity("/invented/two"), Library::Group(7))
        );
        let owner = |id| running_owner(&mut Owner(id), &mut Budget::new(Limits::default(), &|| false));
        assert_ne!(owner(Some(4)), owner(Some(5)));
        assert_eq!(owner(None), owner(Some(0)));
    }

    #[test]
    fn a_change_of_owner_during_a_read_publishes_nothing() {
        struct Switching(Vec<u64>);
        impl Transport for Switching {
            fn get(&mut self, path: &str) -> Result<Response, TransportError> {
                if path.contains("/items/top?limit=1&") {
                    return Ok(owner_response(Some(self.0.remove(0))));
                }
                let (headers, body) = {
                    let headers = [
                        ("Zotero-API-Version", "3"),
                        ("X-Zotero-Version", "10.0.6"),
                        ("Zotero-Server-ID", "invented"),
                        ("Last-Modified-Version", "1"),
                        ("Total-Results", "0"),
                    ];
                    (
                        headers.map(|(name, value)| (name.into(), value.into())).to_vec(),
                        if path.contains("/collections?") {
                            json!([])
                        } else {
                            json!({})
                        },
                    )
                };
                Ok(Response {
                    status: 200,
                    headers,
                    body: body.to_string().into_bytes(),
                })
            }
        }
        let read = |owners: Vec<u64>| {
            let mut source = ZoteroSource {
                profile: Profile::Running,
                ..ZoteroSource::default()
            };
            source
                .refresh(&mut Switching(owners), false, &|| false)
                .map(|loaded| loaded.len())
        };
        assert_eq!(read(vec![4, 4]), Ok(1));
        assert_eq!(read(vec![4, 5]), Err(ZoteroError::Live(LiveError::Changing)));
    }

    #[test]
    fn a_limited_source_reads_no_item_of_another_profile() {
        struct NoLibraryAccess;
        impl Transport for NoLibraryAccess {
            fn get(&mut self, path: &str) -> Result<Response, TransportError> {
                panic!("A scoped read must not request a personal item to identify the account: {path}");
            }
        }
        let mut source = ZoteroSource {
            profile: Profile::Running,
            ..ZoteroSource::default()
        };
        let group = Library::Group(7);
        source.only(Arc::new([library_id(&owner_identity(4), group)].into()));
        let mut group_only = source.choosing(&[group]).unwrap();
        let result = group_only.refresh(&mut NoLibraryAccess, false, &|| false);
        assert!(matches!(result, Err(ZoteroError::NotPermitted)));
        assert!(group_only.current().is_empty());
    }

    #[test]
    fn a_profile_without_an_account_is_not_identified() {
        assert_eq!(account(owner_identity(0)), Err(ZoteroError::NotPermitted));
        assert_eq!(account(owner_identity(4)), Ok(owner_identity(4)));
        // Zotero sharing nothing does not hide the refusal.
        let off = Some(ZoteroError::Live(LiveError::NotAllowed));
        assert_eq!(
            closed_failure(off, ZoteroError::NotPermitted),
            ZoteroError::NotPermitted
        );
    }

    #[test]
    fn several_data_directories_give_an_item_one_id_live_and_closed() {
        /// A running Zotero names its owner in each item it lists.
        struct Owned(u64, ItemsApi);
        impl Transport for Owned {
            fn get(&mut self, path: &str) -> Result<Response, TransportError> {
                if path.starts_with("users/0/items/top?limit=1&") {
                    return Ok(owner_response(Some(self.0)));
                }
                self.1.get(path)
            }
        }
        let chosen = [Library::User, Library::Group(7)];
        let several = || ZoteroSource {
            profile: Profile::Running,
            ..ZoteroSource::new(&chosen).unwrap()
        };
        let (_home, found) = registry(&[("Home", "/invented/home"), ("Work", "/invented/work")]);
        assert_eq!(read_profile(Ok(&found)), Profile::Running);
        let (_home, found) = registry(&[("Home", "/invented/home")]);
        assert_eq!(
            read_profile(Ok(&found)),
            Profile::Known(directory_identity(Path::new("/invented/home")))
        );
        assert_eq!(several().id_of(Library::User), None);
        let ids = |loaded: Vec<Arc<LoadedLibrary>>| {
            loaded
                .iter()
                .flat_map(|loaded| {
                    loaded
                        .snapshot
                        .objects()
                        .iter()
                        .map(|object| object.object.id().clone())
                })
                .collect::<Vec<_>>()
        };
        let live = |owner| {
            let item = json!({"key":"SYNTH001","itemType":"book","title":"Invented atlas","creators":[]});
            ids(several()
                .refresh(&mut Owned(owner, ItemsApi(vec![item])), false, &|| false)
                .unwrap())
        };
        let closed = |owner| {
            let snapshot = closed::ClosedSnapshot {
                schema_version: 131,
                libraries: vec![
                    closed_library(1, None, "Invented atlas", ""),
                    closed_library(2, Some(7), "Invented atlas", ""),
                ],
                warnings: vec![],
                better_bibtex_unknown: false,
                owner,
                attachments: None,
                notes: Vec::new(),
                highlights: None,
                retracted: Vec::new(),
            };
            let mut source = several();
            let loaded = source.publish_closed(&snapshot, None, &|| false).unwrap();
            assert_eq!(source.mode(), Some(ZoteroMode::Closed));
            ids(loaded)
        };
        let owner = owner_identity(4242);
        let read: Vec<_> = live(4242).into_iter().map(|item| item.library).collect();
        assert_eq!(chosen.map(|library| library_id(&owner, library)).to_vec(), read);
        // Opening or closing Zotero keeps every reference, groups included.
        assert_eq!(closed(4242).len(), 2);
        assert_eq!(closed(4242), live(4242));
        assert_eq!(closed(0), live(0));
        // Another account's profile is another library.
        assert_ne!(closed(4242), closed(4243));
        assert_ne!(closed(4242)[1], closed(4243)[1]);
    }

    #[test]
    fn chosen_libraries_publish_separately_with_their_own_identity_and_keys() {
        let (port, asked) = serve_groups(invented_libraries());
        let mut source = ZoteroSource::new(&[Library::User, Library::Group(7)]).unwrap();
        let loaded = source.refresh_local(port, false, &|| false).unwrap();
        assert_eq!(
            loaded.iter().map(|loaded| loaded.library.clone()).collect::<Vec<_>>(),
            vec![library_id(b"", Library::User), library_id(b"", Library::Group(7))]
        );
        assert_ne!(library_id(b"", Library::Group(7)), library_id(b"", Library::Group(8)));
        // The same item key in two libraries is two references.
        let ids: Vec<_> = loaded
            .iter()
            .flat_map(|loaded| loaded.snapshot.objects())
            .map(|object| object.object.id().clone())
            .collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
        assert_eq!(
            keys(&loaded[0]),
            vec![("Personal2026".into(), CitationKeySource::BetterBibtex)]
        );
        assert_eq!(
            keys(&loaded[1]),
            vec![("Group2026".into(), CitationKeySource::BetterBibtex)]
        );
        assert!(!unavailable(&loaded[0]) && !unavailable(&loaded[1]));
        // Better BibTeX names the group by its local library ID.
        assert!(
            asked
                .lock()
                .unwrap()
                .iter()
                .any(|request| request.contains(r#"["2:SYNTH001"]"#))
        );
        assert_eq!(source.current().len(), 2);
    }

    #[test]
    fn group_names_are_compared_as_shown_and_must_be_unique() {
        // "Invented group " shows as Zotero's "Invented group": two Better
        // BibTeX libraries then share the name, so neither is guessed.
        let (port, asked) = serve_groups(json!([
            {"id":1,"name":"My Library"},{"id":2,"name":"Invented group"},{"id":3,"name":"Invented group\u{200B} "}
        ]));
        let loaded = ZoteroSource::new(&[Library::Group(7)])
            .unwrap()
            .refresh_local(port, false, &|| false)
            .unwrap();
        assert!(unavailable(&loaded[0]));
        assert!(
            !asked
                .lock()
                .unwrap()
                .iter()
                .any(|request| request.contains("item.citationkey"))
        );
        // A name Zotero's list shows cleaned still matches Better BibTeX's raw one.
        let (port, _) = serve_groups(json!([{"id":1,"name":"My Library"},{"id":2,"name":" Invented group\u{202E}"}]));
        let loaded = ZoteroSource::new(&[Library::Group(7)])
            .unwrap()
            .refresh_local(port, false, &|| false)
            .unwrap();
        assert_eq!(
            keys(&loaded[0]),
            vec![("Group2026".into(), CitationKeySource::BetterBibtex)]
        );
    }

    #[test]
    fn a_missing_group_fails_the_read_and_never_becomes_the_personal_library() {
        let (port, _) = serve_groups(invented_libraries());
        for chosen in [vec![Library::Group(99)], vec![Library::User, Library::Group(99)]] {
            let mut source = ZoteroSource::new(&chosen).unwrap();
            assert_eq!(
                source.refresh_local(port, false, &|| false).unwrap_err(),
                ZoteroError::LibraryNotFound
            );
            assert!(source.current().is_empty());
        }
    }

    #[test]
    fn invalid_choices_are_refused() {
        for chosen in [
            vec![],
            vec![Library::Group(0)],
            vec![Library::Group(u64::MAX)],
            vec![Library::User, Library::User],
            (1..=33).map(Library::Group).collect(),
        ] {
            assert_eq!(ZoteroSource::new(&chosen).err(), Some(ZoteroError::Selection));
        }
        assert_eq!(ZoteroSource::default().libraries(), vec![Library::User]);
    }

    #[test]
    fn zoteros_retraction_marks_stay_in_their_own_library() {
        let snapshot = closed::ClosedSnapshot {
            schema_version: 131,
            libraries: vec![
                closed_library(1, None, "Invented atlas", ""),
                closed_library(2, Some(7), "Invented group atlas", ""),
            ],
            warnings: vec![],
            better_bibtex_unknown: false,
            owner: 0,
            attachments: None,
            notes: Vec::new(),
            highlights: None,
            retracted: vec![(2, "SYNTH001".into())],
        };
        let mut source = ZoteroSource::new(&[Library::User, Library::Group(7)]).unwrap();
        let loaded = source.publish_closed(&snapshot, None, &|| false).unwrap();
        let reading = source.reading();
        let marked = |n: usize| {
            reading.retracted(&ItemRef {
                library: loaded[n].library.clone(),
                key: "SYNTH001".into(),
            })
        };
        // The same key in the personal library is another item.
        assert_eq!((marked(0), marked(1)), (false, true));
    }

    #[test]
    fn newer_compatible_zotero_warns_on_the_library_and_not_its_records() {
        let snapshot = closed::ClosedSnapshot {
            schema_version: 132,
            libraries: vec![closed_library(1, None, "Invented atlas", "")],
            warnings: vec![closed::ClosedWarning::NewerThanTested],
            better_bibtex_unknown: false,
            owner: 0,
            attachments: None,
            notes: Vec::new(),
            highlights: None,
            retracted: Vec::new(),
        };
        let loaded = ZoteroSource::default()
            .publish_closed(&snapshot, None, &|| false)
            .unwrap()
            .remove(0);
        assert_eq!(
            loaded.warnings,
            vec![SourceWarning::at(WarningCode::ZoteroNewerThanTested, None)]
        );
        let LibraryObject::Record(record) = &loaded.snapshot.objects()[0].object else {
            panic!("invented record");
        };
        assert!(record.warnings.is_empty());
    }

    fn closed_library(library_id: i64, group_id: Option<i64>, title: &str, bbt: &str) -> closed::ClosedLibrary {
        closed::ClosedLibrary {
            library_id,
            group_id,
            name: String::new(),
            collections: Default::default(),
            items: vec![ZoteroItem {
                key: "SYNTH001".into(),
                item_type: "book".into(),
                fields: [
                    ("title".into(), title.into()),
                    ("dateAdded".into(), "2026-10-26 12:00:00".into()),
                ]
                .into(),
                better_bibtex_keys: vec![bbt.into()],
                ..Default::default()
            }],
        }
    }

    #[test]
    fn an_expired_search_reports_every_remaining_pdf_as_timed_out() {
        let mut reading = ZoteroSource::default().reading();
        let id = library_id(&[], Library::User);
        reading.mode = Some(ZoteroMode::Live);
        reading.libraries = vec![(id.clone(), Library::User)];
        let attachments = (0..2)
            .map(|i| fulltext::SearchAttachment {
                parent: format!("REF{i:05}"),
                key: format!("PDF{i:05}"),
                version: 1,
                content_type: "application/pdf".into(),
                path: String::new(),
                imported: true,
                listed: true,
            })
            .collect();
        reading.search_children = Arc::new(BTreeMap::from([(
            id.clone(),
            fulltext::SearchChildren {
                attachments,
                ..Default::default()
            },
        )]));
        let mut outcomes = Vec::new();
        reading.index_search_text(
            LocalZotero::on_port(0),
            &mut Default::default(),
            Arc::new(|| true),
            Some((&BTreeSet::from([id]), false, &BTreeSet::new())),
            &|| true,
            |_, read, _| outcomes.push(read),
        );
        assert_eq!(outcomes, [SearchRead::Refused(Refusal::TimedOut); 2]);
    }

    #[test]
    fn a_closed_read_lists_attachments_and_reads_zoteros_text_cache() {
        let attachment = |key: &str, library_id, indexed: Option<u32>| closed::ClosedAttachment {
            revision: ibis_core::contract::Fingerprint::of_bytes(b"invented attachment revision"),
            library_id,
            parent: "SYNTH001".into(),
            key: key.into(),
            title: format!("Invented {key}"),
            content_type: "application/pdf".into(),
            link_only: false,
            imported: true,
            path: format!("storage:{key}.pdf"),
            last_read: (key == "PDF00002").then_some(1_780_000_000),
            indexed: indexed.map(|pages| closed::IndexedCounts {
                indexed_pages: Some(pages),
                total_pages: Some(40),
            }),
        };
        let snapshot = closed::ClosedSnapshot {
            schema_version: 131,
            libraries: vec![
                closed_library(1, None, "Invented atlas", ""),
                closed_library(2, Some(7), "Invented group atlas", ""),
            ],
            warnings: vec![],
            better_bibtex_unknown: false,
            owner: 0,
            notes: Vec::new(),
            highlights: None,
            attachments: Some(vec![
                attachment("PDF00001", 1, Some(2)),
                attachment("PDF00002", 1, Some(3)),
                attachment("PDF00003", 1, None),
                attachment("GROUP001", 2, Some(1)),
            ]),
            retracted: Vec::new(),
        };
        let data = tempfile::tempdir().unwrap();
        for key in ["PDF00001", "PDF00002"] {
            let folder = data.path().join("storage").join(key);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("{key}.pdf")), b"%PDF-1.7\n").unwrap();
            std::fs::write(
                folder.join(".zotero-ft-cache"),
                "Invented first page.\n\n\u{c}Invented second page.",
            )
            .unwrap();
        }
        let mut source = ZoteroSource::new(&[Library::User]).unwrap();
        let loaded = source.publish_closed(&snapshot, Some(data.path()), &|| false).unwrap();
        let parent = ItemRef {
            library: loaded[0].library.clone(),
            key: "SYNTH001".into(),
        };
        let mut reading = source.reading();
        // No profile on this computer names a base folder.
        reading.base_folder = Arc::new(std::sync::OnceLock::from(None));
        let unused = &mut LocalZotero::on_port(0);
        let found = reading.attachments(unused, &parent).unwrap();
        // Only the chosen library's own attachments, never the group's.
        assert_eq!(
            found.iter().map(|found| found.key.as_str()).collect::<Vec<_>>(),
            ["PDF00001", "PDF00002", "PDF00003"]
        );
        // A file opened from Zotero's storage says whose it is, once the library was chosen.
        let place = |folder: &str, name: &str| {
            let folder = data.path().join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            let path = folder.join(name);
            std::fs::write(&path, b"%PDF-1.7\n").unwrap();
            path
        };
        let mut owner = |path: &Path| reading.stored_parent(unused, path, &|| false);
        assert_eq!(owner(&place("storage/PDF00002", "PDF00002.pdf")), Some(parent.clone()));
        // Another file in that folder, another library's, and a copy elsewhere are not it.
        assert_eq!(owner(&place("storage/PDF00002", "invented.pdf")), None);
        assert_eq!(owner(&place("storage/GROUP001", "GROUP001.pdf")), None);
        assert_eq!(owner(&place("copy/storage/PDF00002", "PDF00002.pdf")), None);
        assert!(!reading.retracted(&parent));
        // Zotero's reader times reach search by parent, newest per item.
        assert_eq!(
            reading.read_times().collect::<Vec<_>>(),
            [(parent.clone(), 1_780_000_000)]
        );
        // A stored file is looked for only in its own storage folder.
        assert_eq!(
            reading.file(unused, &parent, &found[0], false).unwrap(),
            Some(closed::trusted_folder(data.path()).join("storage/PDF00001/PDF00001.pdf"))
        );
        let mut elsewhere = found[0].clone();
        elsewhere.imported = false;
        for location in ["storage:../PDF00002/x.pdf", "storage:"] {
            elsewhere.location = location.into();
            assert_eq!(
                reading.file(unused, &parent, &elsewhere, false).unwrap(),
                None,
                "{location}"
            );
        }
        for location in ["attachments:papers/x.pdf", "papers/x.pdf"] {
            elsewhere.location = location.into();
            assert_eq!(
                reading
                    .text(unused, &parent, &elsewhere, None, false, Arc::new(|| false))
                    .err(),
                Some(ZoteroError::AttachmentOutsideLibrary)
            );
            assert!(matches!(
                reading.text(unused, &parent, &elsewhere, None, true, Arc::new(|| false)),
                Ok((TextState::Refused(Refusal::Missing), None))
            ));
        }
        // While Zotero is closed, its profile's base folder holds
        // `attachments:` links (ZotFile, Attanger, ZotMoov), inside the library.
        let base = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(base.path().join("papers")).unwrap();
        std::fs::write(base.path().join("papers/x.pdf"), b"%PDF-1.7\n").unwrap();
        let mut with_base = reading.clone();
        with_base.base_folder = Arc::new(std::sync::OnceLock::from(Some(closed::trusted_folder(base.path()))));
        elsewhere.location = "attachments:papers/x.pdf".into();
        assert_eq!(
            with_base.file(unused, &parent, &elsewhere, false).unwrap(),
            Some(closed::trusted_folder(base.path()).join("papers/x.pdf"))
        );
        assert!(matches!(
            with_base.text(unused, &parent, &elsewhere, None, false, Arc::new(|| false)),
            Ok((TextState::Text(_), None))
        ));
        // The profile no longer grants the base that supplied this publication.
        let id = ItemRef {
            library: parent.library.clone(),
            key: elsewhere.key.clone(),
        };
        let file = SearchFile {
            stamp: None,
            base: Some(closed::trusted_folder(base.path())),
            revision: Fingerprint::of_bytes(
                &std::fs::read(data.path().join("storage/PDF00001/.zotero-ft-cache")).unwrap(),
            ),
            parent: parent.clone(),
            location: elsewhere.location.clone(),
            imported: false,
        };
        assert!(
            !with_base.search_check(
                0,
                false,
                Arc::new(|| false),
                Instant::now() + Duration::from_secs(5),
                || true
            )(&id, &file, SearchUse::Contributor)
            .unwrap()
        );
        for location in ["attachments:../x.pdf", "attachments:", "attachments:papers/missing.pdf"] {
            elsewhere.location = location.into();
            assert!(
                !matches!(with_base.file(unused, &parent, &elsewhere, false), Ok(Some(_))),
                "{location}"
            );
        }
        // Absolute linked files obey the same boundary, before indexed text
        // is consulted; enabling this device's permission makes it readable.
        let linked = data.path().join("linked.pdf");
        std::fs::write(&linked, b"%PDF-1.7\n").unwrap();
        elsewhere.location = linked.to_string_lossy().into_owned();
        assert_eq!(
            reading
                .text(unused, &parent, &elsewhere, None, false, Arc::new(|| false))
                .err(),
            Some(ZoteroError::AttachmentOutsideLibrary)
        );
        assert!(matches!(
            reading.text(unused, &parent, &elsewhere, None, true, Arc::new(|| false)),
            Ok((TextState::Text(_), None))
        ));
        // Absolute files inside storage are allowed without that permission.
        elsewhere.location = data
            .path()
            .join("storage/PDF00001/PDF00001.pdf")
            .to_string_lossy()
            .into_owned();
        assert!(matches!(
            reading.text(unused, &parent, &elsewhere, None, false, Arc::new(|| false)),
            Ok((TextState::Text(_), None))
        ));
        #[cfg(unix)]
        {
            let link = data.path().join("storage/escape.pdf");
            std::os::unix::fs::symlink(&linked, &link).unwrap();
            elsewhere.location = link.to_string_lossy().into_owned();
            assert_eq!(
                reading
                    .text(unused, &parent, &elsewhere, None, false, Arc::new(|| false))
                    .err(),
                Some(ZoteroError::AttachmentOutsideLibrary)
            );
        }
        let (TextState::Text(text), None) = reading
            .text(unused, &parent, &found[0], None, false, Arc::new(|| false))
            .unwrap()
        else {
            panic!("indexed text")
        };
        // A partial index cannot establish the document's page numbers.
        assert!(text.body == crate::reading::Body::Whole("Invented first page.\n\n\u{c}Invented second page.".into()));
        assert_eq!((text.indexed_pages, text.total_pages), (Some(2), Some(40)));
        // Zotero counted three pages: the breaks do not match, so pages are unknown.
        let (TextState::Text(text), None) = reading
            .text(unused, &parent, &found[1], None, false, Arc::new(|| false))
            .unwrap()
        else {
            panic!("indexed text")
        };
        assert!(matches!(text.body, crate::reading::Body::Whole(_)));
        assert!(
            reading
                .text(unused, &parent, &found[2], None, false, Arc::new(|| false))
                .unwrap()
                == (TextState::NotIndexed, None)
        );
        let elsewhere = ItemRef {
            library: LibraryId::digest(b"invented other library"),
            key: "SYNTH001".into(),
        };
        assert_eq!(
            reading.attachments(unused, &elsewhere).err(),
            Some(ZoteroError::LibraryNotFound)
        );
    }

    #[test]
    fn closed_and_live_reads_of_chosen_libraries_publish_the_same_records() {
        let snapshot = closed::ClosedSnapshot {
            schema_version: 131,
            libraries: vec![
                closed_library(1, None, "Invented atlas", "Personal2026"),
                closed_library(2, Some(7), "Invented group atlas", "Group2026"),
                closed_library(3, Some(8), "Unchosen group", "Other2026"),
            ],
            warnings: vec![],
            better_bibtex_unknown: false,
            owner: 0,
            attachments: None,
            notes: Vec::new(),
            highlights: None,
            retracted: Vec::new(),
        };
        let (port, _) = serve_groups(invented_libraries());
        for chosen in [
            vec![Library::Group(7)],
            vec![Library::User, Library::Group(7)],
            vec![Library::Group(7), Library::User],
        ] {
            let closed = ZoteroSource::new(&chosen)
                .unwrap()
                .publish_closed(&snapshot, None, &|| false)
                .unwrap();
            let live = ZoteroSource::new(&chosen)
                .unwrap()
                .refresh_local(port, false, &|| false)
                .unwrap();
            assert_eq!(closed.len(), chosen.len());
            for (closed, live) in closed.iter().zip(&live) {
                assert_eq!(closed.library, live.library);
                assert_eq!(
                    serde_json::to_value(&closed.snapshot).unwrap(),
                    serde_json::to_value(&live.snapshot).unwrap()
                );
                assert_eq!(closed.snapshot.fingerprints(), live.snapshot.fingerprints());
                assert_eq!(closed.warnings, live.warnings);
            }
        }
        let mut missing = ZoteroSource::new(&[Library::Group(99)]).unwrap();
        assert_eq!(
            missing.publish_closed(&snapshot, None, &|| false).unwrap_err(),
            ZoteroError::LibraryNotFound
        );
    }

    mod highlights;

    /// The local API serving `items`, each at version 1, with the same creation
    /// metadata as `write_database` below.
    struct ItemsApi(Vec<Value>);
    impl Transport for ItemsApi {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            let collections = path.contains("/collections?");
            let body = if collections {
                json!([])
            } else if path.ends_with("format=versions") {
                Value::Object(
                    self.0
                        .iter()
                        .map(|item| (item["key"].as_str().unwrap().to_owned(), json!(1)))
                        .collect(),
                )
            } else {
                Value::Array(
                    self.0
                        .iter()
                        .map(|item| {
                            let mut data = item.clone();
                            data["version"] = json!(1);
                            data["dateAdded"] = json!("2020-01-01T00:00:00Z");
                            data["dateModified"] = json!("2020-02-02T00:00:00Z");
                            json!({"key": item["key"], "version": 1, "data": data})
                        })
                        .collect(),
                )
            };
            Ok(Response {
                status: 200,
                body: serde_json::to_vec(&body).unwrap(),
                headers: vec![
                    ("Zotero-API-Version".into(), "3".into()),
                    ("X-Zotero-Version".into(), "10.0.6".into()),
                    ("Zotero-Server-ID".into(), "invented-goldens".into()),
                    ("Last-Modified-Version".into(), "1".into()),
                    (
                        "Total-Results".into(),
                        if collections { 0 } else { self.0.len() }.to_string(),
                    ),
                ],
            })
        }
    }

    /// Writes `items` into a synthetic Zotero 10 database the way Zotero stores
    /// them: one row per field value, dates in Zotero's multipart form and
    /// single-field names with `fieldMode` 1.
    fn write_database(db: &rusqlite::Connection, items: &[Value]) {
        db.execute_batch(include_str!("../fixtures/zotero/closed/schema.sql"))
            .unwrap();
        db.execute_batch(
            "DELETE FROM items; DELETE FROM itemData; DELETE FROM itemDataValues; DELETE FROM creators;
             DELETE FROM itemCreators; DELETE FROM deletedItems; INSERT INTO version VALUES('userdata',130);",
        )
        .unwrap();
        let id = |db: &rusqlite::Connection, table: &str, key: &str, name: &str| -> i64 {
            let found = db.query_row(&format!("SELECT rowid FROM {table} WHERE {key}=?1"), [name], |row| {
                row.get(0)
            });
            found.unwrap_or_else(|_| {
                db.execute(&format!("INSERT INTO {table}({key}) VALUES(?1)"), [name])
                    .unwrap();
                db.last_insert_rowid()
            })
        };
        for (row, item) in (1_i64..).zip(items) {
            let kind = id(db, "itemTypesCombined", "typeName", item["itemType"].as_str().unwrap());
            db.execute(
                "INSERT INTO items VALUES(?1,1,?2,1,?3,'2020-01-01 00:00:00','2020-02-02 00:00:00')",
                rusqlite::params![row, item["key"].as_str().unwrap(), kind],
            )
            .unwrap();
            for (field, value) in item.as_object().unwrap() {
                let Some(value) = value.as_str() else { continue };
                if matches!(field.as_str(), "key" | "itemType") {
                    continue;
                }
                let stored = if field == "date" {
                    // Every golden date is a bare year.
                    assert!(value.len() == 4 && value.bytes().all(|b| b.is_ascii_digit()), "{value}");
                    format!("{value}-00-00 {value}")
                } else {
                    value.to_owned()
                };
                let field = id(db, "fieldsCombined", "fieldName", field);
                let value = id(db, "itemDataValues", "value", &stored);
                db.execute("INSERT INTO itemData VALUES(?1,?2,?3)", [row, field, value])
                    .unwrap();
            }
            for (order, creator) in (0_i64..).zip(item["creators"].as_array().unwrap()) {
                let (first, last, mode) = match creator["name"].as_str() {
                    Some(name) => ("", name, 1),
                    None => (
                        creator["firstName"].as_str().unwrap(),
                        creator["lastName"].as_str().unwrap(),
                        0,
                    ),
                };
                db.execute(
                    "INSERT INTO creators(firstName,lastName,fieldMode) VALUES(?1,?2,?3)",
                    rusqlite::params![first, last, mode],
                )
                .unwrap();
                let person = db.last_insert_rowid();
                let role = id(
                    db,
                    "creatorTypes",
                    "creatorType",
                    creator["creatorType"].as_str().unwrap(),
                );
                db.execute(
                    "INSERT INTO itemCreators VALUES(?1,?2,?3,?4)",
                    [row, person, role, order],
                )
                .unwrap();
            }
        }
    }

    /// The command-line goldens replay the local API's records of these items
    /// against pinned Zotero, so a closed read that publishes the same records
    /// formats the same way.
    #[test]
    fn golden_items_read_from_a_closed_database_publish_the_local_api_records() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/formatted/zotero/expected.json")).unwrap();
        let items = fixture["items"].as_array().unwrap().clone();
        let data = tempfile::tempdir().unwrap();
        write_database(
            &rusqlite::Connection::open(data.path().join("zotero.sqlite")).unwrap(),
            &items,
        );
        let acquired = closed::read_selected(data.path(), vec![Library::User], Arc::new(|| false)).unwrap();
        let closed = ZoteroSource::default()
            .publish_closed(&acquired, None, &|| false)
            .unwrap()
            .remove(0);
        let live = ZoteroSource::default()
            .refresh(&mut ItemsApi(items.clone()), false, &|| false)
            .unwrap()
            .remove(0);
        assert_eq!(closed.snapshot.objects().len(), items.len());
        assert_eq!(
            serde_json::to_value(&closed.snapshot).unwrap(),
            serde_json::to_value(&live.snapshot).unwrap()
        );
        assert_eq!(closed.snapshot.fingerprints(), live.snapshot.fingerprints());
        assert_eq!(closed.warnings, live.warnings);
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn a_closed_read_publishes_the_local_api_records() {
        let data = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(data.path().join("zotero.sqlite")).unwrap();
        db.execute_batch(include_str!("../fixtures/zotero/closed/schema.sql"))
            .unwrap();
        db.execute_batch(include_str!("../fixtures/zotero/closed/zotero10.sql"))
            .unwrap();
        db.execute(
            "INSERT INTO itemDataValues(valueID,value) VALUES(6,?1)",
            rusqlite::params!["x".repeat(300_000)],
        )
        .unwrap();
        db.execute_batch("INSERT INTO items VALUES(17,1,'SYNTH002',1,1,'2020-01-01 00:00:00','2020-02-02 00:00:00'); INSERT INTO itemData VALUES(17,1,6);").unwrap();
        drop(db);
        let before = std::fs::read(data.path().join("zotero.sqlite")).unwrap();
        let acquired = closed::read_selected(data.path(), vec![Library::User], Arc::new(|| false)).unwrap();
        let mut closed = ZoteroSource::default();
        let closed_data = closed.publish_closed(&acquired, None, &|| false).unwrap().remove(0);
        let mut live = ZoteroSource::default();
        let live_data = live.refresh(&mut ParityApi, false, &|| false).unwrap().remove(0);
        assert_eq!(closed.mode(), Some(ZoteroMode::Closed));
        assert_eq!(live.mode(), Some(ZoteroMode::Live));
        assert_eq!(closed_data.snapshot.objects().len(), 1);
        assert_eq!(
            serde_json::to_value(&closed_data.snapshot).unwrap(),
            serde_json::to_value(&live_data.snapshot).unwrap()
        );
        assert_eq!(closed_data.snapshot.fingerprints(), live_data.snapshot.fingerprints());
        assert_eq!(closed_data.warnings, live_data.warnings);
        assert_eq!(std::fs::read(data.path().join("zotero.sqlite")).unwrap(), before);
        assert!(!data.path().join("zotero.sqlite-shm").exists());
    }
}
