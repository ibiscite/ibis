//! Where the app keeps its settings, for every part that reads them: the
//! engine, the command line and the shells before the engine starts.
use crate::own;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The most a settings file, or any small file Ibis reads beside it, may hold.
pub const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

/// The app's settings folder under the config directory, one name per system.
/// Every channel of the app (Nightly and the numbered releases) shares it. The
/// pickers write it and the command line's `--app-libraries` reads it, so both
/// always name the same file.
pub const PROFILE: &str = if cfg!(target_os = "macos") {
    "com.ibiscite.ibis.native"
} else {
    "com.ibiscite.ibis.nightly"
};

pub fn test_profile() -> bool {
    std::env::var_os("IBIS_TEST_PROFILE").is_some_and(|value| value == "1" || value == "shots")
}

/// A desktop check must never fall back to the installed profile in a child.
fn isolated_dir(root: &Path, config: PathBuf) -> Option<PathBuf> {
    if !test_profile()
        || !root.is_absolute()
        || config != root.join("config")
        || root.components().any(|part| part == std::path::Component::ParentDir)
    {
        return None;
    }
    for path in config.ancestors() {
        let metadata = fs::symlink_metadata(path).ok()?;
        if !metadata.is_dir() {
            return None;
        }
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&metadata) & 0x400 != 0 {
            return None; // Reparse point, including a junction.
        }
    }
    Some(config)
}

/// [`own::REFUSED`] when this build may not open the folders it would use. An
/// app shows it and quits; every folder below is refused as well.
pub fn refusal() -> Option<&'static str> {
    guarded(Kept::Config).err()
}

fn guarded(kept: Kept) -> Result<Option<PathBuf>, &'static str> {
    if own::may_touch() {
        return Ok(kept.folder(environment));
    }
    static CHECKED: Mutex<Option<Profile>> = Mutex::new(None);
    checked(kept, environment, crate::account::home().as_deref(), &CHECKED).map_err(|()| own::say_refused())
}

type Profile = [(&'static str, Option<std::ffi::OsString>); 7];

/// Walk once per process while the profile stays the same. Return a path
/// from exactly the environment we checked, even if the caller changes it.
fn checked(
    kept: Kept,
    read: impl Fn(&str) -> Option<PathBuf>,
    account: Option<&Path>,
    last: &Mutex<Option<Profile>>,
) -> Result<Option<PathBuf>, ()> {
    let profile = [
        "IBIS_CONFIG_DIR",
        HOME,
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
    ]
    .map(|name| (name, read(name).map(PathBuf::into_os_string)));
    let variable = |name: &str| {
        let (_, value) = profile.iter().find(|(key, _)| *key == name)?;
        value.as_ref().map(PathBuf::from)
    };
    let folder = kept.folder(variable);
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_ref() != Some(&profile) {
        *last = None;
        if !test_folders(variable, account) {
            return Err(());
        }
        *last = Some(profile);
    }
    Ok(folder)
}

/// The settings root for the current platform, with an explicit override.
pub fn config_dir() -> Option<PathBuf> {
    let config = guarded(Kept::Config).ok()??;
    match std::env::var_os("IBIS_TEST_ROOT") {
        Some(root) => {
            (config == environment("IBIS_CONFIG_DIR")?).then_some(())?;
            isolated_dir(Path::new(&root), config)
        }
        None => Some(config),
    }
}

/// The local profile on Windows. Explicit profiles keep their own data.
#[cfg(windows)]
pub fn local_profile() -> Option<PathBuf> {
    guarded(Kept::Data).ok()?.map(|data| data.join(PROFILE))
}

/// What Ibis can make again.
pub fn cache_dir() -> Option<PathBuf> {
    guarded(Kept::Cache).ok()?
}

/// Where the environment names a person's home.
const HOME: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

fn environment(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

/// The folders Ibis makes inside the ones below.
const FOLDERS: [&str; 3] = [
    "com.ibiscite.ibis",
    "com.ibiscite.ibis.nightly",
    "com.ibiscite.ibis.native",
];

/// Where a path leads once every link on its way is followed; the part that does
/// not exist yet is kept as written. `None` when a link leads nowhere.
fn real(path: &Path) -> Option<PathBuf> {
    for known in path.ancestors() {
        if let Ok(known_real) = fs::canonicalize(known) {
            return Some(known_real.join(path.strip_prefix(known).ok()?));
        }
        if let Ok(there) = fs::symlink_metadata(known) {
            if there.is_symlink() {
                return None;
            }
            // Another Ibis made it since the line above.
            return Some(fs::canonicalize(known).ok()?.join(path.strip_prefix(known).ok()?));
        }
    }
    None
}

/// The home that the environment names, when it was made for a test: neither the
/// person's own nor a folder around it.
fn made_home(variable: impl Fn(&str) -> Option<PathBuf>, account: Option<&Path>) -> Option<PathBuf> {
    let home = real(&variable(HOME).filter(|home| home.is_absolute())?)?;
    (!real(account?)?.starts_with(&home)).then_some(home)
}

/// Whether Ibis may change what is set up in a home: always the person's own
/// build, and any build in a home made for a test.
pub fn may_change_home() -> bool {
    own::may_touch() || made_home(environment, crate::account::home().as_deref()).is_some()
}

/// What Ibis keeps. Each system has a folder for each kind, and Ibis asks only
/// for the one it needs: another one can be missing, such as a roaming folder
/// on a network drive.
#[derive(Clone, Copy)]
enum Kept {
    Config,
    Data,
    Cache,
}

/// Check the whole profile before returning even one path. A named profile
/// contains its cache. A temporary home has separate platform roots.
fn test_folders(variable: impl Fn(&str) -> Option<PathBuf>, account: Option<&Path>) -> bool {
    let made = made_home(&variable, account);
    let named = variable("IBIS_CONFIG_DIR").is_some_and(|profile| profile.is_absolute());
    if !named && made.is_none() {
        return false;
    }
    // The person's folders are where the system has their home, and wherever
    // else the environment puts them, unless that is inside the made home.
    let moved = |name: &str| variable(name).filter(|_| name != "IBIS_CONFIG_DIR");
    let places = Kept::ALL.iter().flat_map(|kept| {
        let moved = kept.folder(moved).filter(|folder| {
            made.as_ref()
                .is_none_or(|made| real(folder).is_none_or(|folder| !folder.starts_with(made)))
        });
        [account.map(|account| kept.usual(account)), moved]
    });
    let own: Vec<PathBuf> = places
        .flatten()
        .flat_map(|place| FOLDERS.iter().filter_map(move |name| real(&place.join(name))))
        .collect();

    for kept in Kept::ALL {
        if matches!(kept, Kept::Data) && (named || cfg!(any(windows, target_os = "macos"))) {
            continue; // Same as Cache on Windows, Config otherwise.
        }
        let Some(folder) = kept.folder(&variable) else {
            continue;
        };
        let inside_profile = named && matches!(kept, Kept::Cache);
        match fs::symlink_metadata(&folder) {
            Ok(m) if m.is_dir() && crate::checked_file::resident(&m) => {}
            Err(e) if inside_profile && e.kind() == io::ErrorKind::NotFound => {}
            _ => return false,
        }
        if !inside_profile && !test_root(&folder) {
            return false;
        }
        for name in FOLDERS {
            let path = folder.join(name);
            if real(&path).is_none_or(|path| own.iter().any(|own| path.starts_with(own) || own.starts_with(&path)))
                || !unlinked(&path)
            {
                return false;
            }
        }
        if matches!(kept, Kept::Config)
            && (!unlinked(&folder.join("styles")) || !unlinked(&folder.join("pdf-text-index")))
        {
            return false;
        }
    }
    true
}

/// Whether this process is in a test folder. Any trace of a mark counts, also
/// one [`marked_config`] refuses: behind a link, not empty, or a demo's parent's.
/// `None` when that can't be told now, as for a folder Ibis may not read.
pub(crate) fn test_config() -> Option<bool> {
    let config = config_dir()?;
    for folder in [Some(config.as_path()), demo_parent(&config)].into_iter().flatten() {
        match fs::symlink_metadata(folder.join(MARK)) {
            Ok(_) => return Some(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(false)
}

/// Secrets require their own mark even in a release build, after the cached
/// folder check, and in a demo (which normally borrows its parent's mark).
/// A mark that got into the person's usual folder opens no file for keys.
pub(crate) fn marked_config() -> Option<PathBuf> {
    let root: PathBuf = config_dir()?.components().collect();
    made_for_tests(&root, environment, crate::account::home().as_deref()).then_some(())?;
    let meta = fs::symlink_metadata(&root).ok()?;
    (meta.is_dir() && crate::checked_file::resident(&meta) && marked(&root).ok()?).then_some(root)
}

/// A folder that someone named or whose home was made for a test, never the usual one.
fn made_for_tests(root: &Path, variable: impl Fn(&str) -> Option<PathBuf>, account: Option<&Path>) -> bool {
    let named = variable("IBIS_CONFIG_DIR").is_some_and(|profile| profile.is_absolute());
    let usual = account.and_then(|account| real(&Kept::Config.usual(account)));
    (named || made_home(&variable, account).is_some()) && usual.is_some_and(|usual| real(root) != Some(usual))
}

const MARK: &str = ".ibis-test-profile";

fn marked(folder: &Path) -> io::Result<bool> {
    let marker = folder.join(MARK);
    let metadata = fs::symlink_metadata(&marker)?;
    Ok(metadata.len() == 0 && single_file(&marker, &metadata)?)
}

/// The demo runs another engine in an immediate subdirectory
/// of the marked profile. It never makes a mark of its own.
fn demo_parent(folder: &Path) -> Option<&Path> {
    let name = folder.file_name()?.as_encoded_bytes();
    name.starts_with(b"IbisDemo-").then(|| folder.parent())?
}

fn test_root(folder: &Path) -> bool {
    let mark = marked(folder);
    if matches!(&mark, Err(e) if e.kind() == io::ErrorKind::NotFound)
        && let Some(parent) = demo_parent(folder)
    {
        return marked(parent).unwrap_or(false);
    }
    mark.unwrap_or(false)
}

/// Check the files as well as their containing directories, including backups,
/// keys and caches. A file with multiple names could have one outside the profile.
fn unlinked(root: &Path) -> bool {
    let mut paths = vec![root.to_owned()];
    while let Some(path) = paths.pop() {
        // A writer can retire a temporary file between listing it, reading
        // its metadata and opening it for the Windows link count.
        if !check_entry(&path, &mut paths).unwrap_or_else(|e| e.kind() == io::ErrorKind::NotFound) {
            return false;
        }
    }
    true
}

fn check_entry(path: &Path, paths: &mut Vec<PathBuf>) -> io::Result<bool> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || !crate::checked_file::resident(&metadata) {
        return single_file(path, &metadata);
    }
    for entry in fs::read_dir(path)? {
        match entry {
            Ok(entry) => paths.push(entry.path()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

pub(crate) fn single_file(_path: &Path, metadata: &fs::Metadata) -> io::Result<bool> {
    if !metadata.is_file() || !crate::checked_file::resident(metadata) {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // None at all: the file was deleted while it was read.
        Ok(metadata.nlink() <= 1)
    }
    #[cfg(windows)]
    {
        one_link(_path)
    }
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "Read the hard link count from a file handle on stable Rust.")]
pub(crate) fn one_link(path: &Path) -> io::Result<bool> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
    };
    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle for the call and info is writable.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    Ok(ok != 0 && crate::checked_file::resident_windows_attributes(info.dwFileAttributes) && info.nNumberOfLinks == 1)
}

impl Kept {
    const ALL: [Self; 3] = [Self::Config, Self::Data, Self::Cache];

    /// The folder under a person's home, unless they moved it.
    fn usual(self, home: &Path) -> PathBuf {
        home.join(if cfg!(windows) {
            match self {
                Self::Config => "AppData/Roaming",
                Self::Data | Self::Cache => "AppData/Local",
            }
        } else if cfg!(target_os = "macos") {
            match self {
                Self::Config | Self::Data => "Library/Application Support",
                Self::Cache => "Library/Caches",
            }
        } else {
            match self {
                Self::Config => ".config",
                Self::Data => ".local/share",
                Self::Cache => ".cache",
            }
        })
    }

    fn folder(self, variable: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
        let absolute = |name: &str| variable(name).filter(|path| path.is_absolute());
        // A profile kept elsewhere, as every test's is, keeps everything with it.
        if let Some(profile) = absolute("IBIS_CONFIG_DIR") {
            return Some(match self {
                Self::Config | Self::Data => profile,
                Self::Cache => profile.join("cache"),
            });
        }
        if cfg!(windows) {
            return absolute(match self {
                Self::Config => "APPDATA",
                Self::Data | Self::Cache => "LOCALAPPDATA",
            });
        }
        let usual = || absolute(HOME).map(|home| self.usual(&home));
        if cfg!(target_os = "macos") {
            return usual();
        }
        absolute(match self {
            Self::Config => "XDG_CONFIG_HOME",
            Self::Data => "XDG_DATA_HOME",
            Self::Cache => "XDG_CACHE_HOME",
        })
        .or_else(usual)
    }
}

/// The app's settings file.
pub fn settings_file() -> Option<PathBuf> {
    config_dir().map(|config| config.join(PROFILE).join("settings.json"))
}

/// Makes `folder` if it is missing and closes it to everyone else, then fails
/// unless only this person can put files in it: on Unix a real folder (not a
/// link) that they own, open to nobody else. Elsewhere the per-person folders
/// Ibis uses are already private.
pub fn private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)?;
    #[cfg(unix)]
    {
        use nix::{fcntl::OFlag, sys::stat::Mode};
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let directory = fs::File::from(nix::fcntl::open(
            folder,
            OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        )?);
        let metadata = directory.metadata()?;
        require_owner(&metadata, nix::unistd::geteuid().as_raw())?;
        if metadata.mode() & 0o077 != 0 {
            directory.set_permissions(fs::Permissions::from_mode(0o700))?;
        }
    }
    #[cfg(not(unix))]
    if !fs::symlink_metadata(folder)?.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

/// Opens a regular file that only this person can access.
pub fn open_private_file(path: &Path) -> io::Result<fs::File> {
    private_file(path, false)
}

/// Close an older history file to other readers before using it.
pub fn open_history(path: &Path) -> io::Result<fs::File> {
    private_file(path, true)
}

fn private_file(path: &Path, history: bool) -> io::Result<fs::File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use nix::fcntl::OFlag;
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK).bits());
    }
    #[cfg(windows)]
    if history {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        require_owner(&metadata, nix::unistd::geteuid().as_raw())?;
        if history && metadata.nlink() != 1 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if metadata.mode() & 0o077 != 0 {
            if !history {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(metadata.mode() & 0o600))?;
        }
    }
    Ok(file)
}

#[cfg(unix)]
fn require_owner(metadata: &fs::Metadata, uid: u32) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    if metadata.uid() == uid {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// Fails unless `path` is a regular file.
pub fn require_regular(path: &Path) -> io::Result<()> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "settings path is not a regular file",
        ));
    }
    Ok(())
}

/// A regular file of at most [`MAX_SETTINGS_BYTES`]. A FIFO or device at the
/// path is refused without blocking, so a shell that reads its settings before
/// its window opens cannot hang.
pub fn read_regular_bytes(path: &Path) -> io::Result<Vec<u8>> {
    require_regular(path)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::fcntl::OFlag::O_NONBLOCK.bits());
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "settings path is not a regular file",
        ));
    }
    if metadata.len() > MAX_SETTINGS_BYTES {
        return Err(settings_too_large());
    }
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(settings_too_large());
    }
    Ok(bytes)
}

/// The error for a settings file over [`MAX_SETTINGS_BYTES`].
pub fn settings_too_large() -> io::Error {
    io::Error::new(io::ErrorKind::FileTooLarge, "settings file exceeds 1 MiB")
}

/// New files in this directory must inherit access for their owner alone.
pub fn private_cache_folder(folder: &Path) -> io::Result<()> {
    private_folder(folder)?;
    #[cfg(windows)]
    owner_access(folder)?;
    Ok(())
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "Apply a protected, inheritable owner-only DACL to the cache directory."
)]
fn owner_access(folder: &Path) -> io::Result<()> {
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, SetFileSecurityW,
        },
    };
    let path: Vec<_> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut descriptor = ptr::null_mut();
    // SAFETY: Both strings are NUL terminated. The converted descriptor
    // remains live through SetFileSecurityW and is released exactly once.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows_sys::core::w!("D:P(A;OICI;FA;;;OW)"),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let result = if SetFileSecurityW(
            path.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descriptor,
        ) == 0
        {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        };
        LocalFree(descriptor);
        result
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn a_mark_in_the_persons_usual_folder_opens_no_file_for_keys() {
        let me = tempfile::tempdir().unwrap();
        let usual = Kept::Config.usual(me.path());
        let other = me.path().join("tries");
        for folder in [&usual, &other] {
            fs::create_dir_all(folder).unwrap();
        }
        let holds = |root: &Path, set: &[(&str, &Path)]| {
            let variable = |name: &str| {
                set.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, path)| path.to_path_buf())
            };
            made_for_tests(root, variable, Some(me.path()))
        };
        assert!(!holds(&usual, &[(HOME, me.path())]), "unnamed");
        assert!(!holds(&usual, &[("IBIS_CONFIG_DIR", &usual)]), "named");
        assert!(
            !holds(&other, &[(HOME, me.path()), ("XDG_CONFIG_HOME", &other)]),
            "moved"
        );
        assert!(holds(&other, &[("IBIS_CONFIG_DIR", &other)]));
    }

    #[test]
    fn private_folder_closes_an_owned_directory_and_refuses_a_link() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("requests");
        private_folder(&folder).unwrap();
        let mode = || fs::metadata(&folder).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(), 0o700);

        fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();
        let link = root.path().join("link");
        symlink(&folder, &link).unwrap();
        assert!(private_folder(&link).is_err());
        assert_eq!(mode(), 0o777);
        private_folder(&folder).unwrap();
        assert_eq!(mode(), 0o700);
    }

    #[test]
    fn open_private_file_refuses_permissive_and_non_regular_requests() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("request.json");
        fs::write(&path, b"example").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(open_private_file(&path).is_ok());

        let link = root.path().join("link");
        symlink(&path, &link).unwrap();
        assert!(open_private_file(&link).is_err());
        assert!(open_private_file(root.path()).is_err());
        let pipe = root.path().join("pipe");
        nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).unwrap();
        assert!(open_private_file(&pipe).is_err());

        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            open_private_file(&path).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn owner_check_refuses_files_and_directories_owned_by_other_users() {
        let root = tempfile::tempdir().unwrap();
        let file = tempfile::NamedTempFile::new_in(root.path()).unwrap();
        let uid = nix::unistd::geteuid().as_raw();
        // An unrelated caller UID exercises the owner check without chown privileges.
        for metadata in [fs::metadata(root.path()).unwrap(), file.as_file().metadata().unwrap()] {
            assert!(require_owner(&metadata, uid).is_ok());
            assert_eq!(
                require_owner(&metadata, uid ^ 1).unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
        }
    }
}

#[cfg(test)]
mod kept_tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from(if cfg!(windows) { r"C:\invented" } else { "/invented" })
    }

    /// The folder Ibis picks for each kind when only `set` is in the environment.
    fn folders(set: &[(&str, PathBuf)]) -> [Option<PathBuf>; 3] {
        [Kept::Config, Kept::Data, Kept::Cache].map(|kept| {
            kept.folder(|name| {
                set.iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, path)| path.clone())
            })
        })
    }

    #[test]
    fn a_profile_kept_elsewhere_keeps_everything_with_it() {
        let profile = root().join("profile");
        let set = [
            ("IBIS_CONFIG_DIR", profile.clone()),
            ("HOME", root()),
            ("LOCALAPPDATA", root()),
            ("XDG_DATA_HOME", root()),
        ];
        assert_eq!(
            folders(&set),
            [
                Some(profile.clone()),
                Some(profile.clone()),
                Some(profile.join("cache"))
            ]
        );
        // A relative one would depend on where Ibis was started.
        assert_eq!(folders(&[("IBIS_CONFIG_DIR", "profile".into())]), [None, None, None]);
    }

    /// Whether a test build may use every folder, for a person whose own home is `root()/me`.
    fn allowed(set: &[(&str, PathBuf)]) -> bool {
        let me = root().join("me");
        let variable = |name: &str| {
            let set = set.iter().find(|(known, _)| *known == name);
            set.map(|(_, path)| path.clone())
        };
        test_folders(variable, Some(&me))
    }

    /// A home and the folders each system would name in it.
    fn at_home(home: &Path) -> Vec<(&'static str, PathBuf)> {
        let mut set = vec![(HOME, home.to_owned())];
        if cfg!(windows) {
            set.push(("APPDATA", home.join("AppData/Roaming")));
            set.push(("LOCALAPPDATA", home.join("AppData/Local")));
        }
        set
    }

    #[test]
    fn a_test_build_never_opens_the_persons_own_folders() {
        let me = root().join("me");
        let own = at_home(&me);
        let with = |more: &[(&'static str, PathBuf)]| [own.as_slice(), more].concat();
        assert!(!allowed(&own));
        // One command with the test switch but no profile was the accident.
        assert!(!allowed(&with(&[("IBIS_TEST_PROFILE", "1".into())])));
        // Ibis passes over a relative profile, so it names none.
        assert!(!allowed(&with(&[("IBIS_CONFIG_DIR", "target/profile".into())])));
        for kept in Kept::ALL {
            assert!(!allowed(&with(&[("IBIS_CONFIG_DIR", kept.usual(&me))])));
            let elsewhere = [("IBIS_CONFIG_DIR", kept.usual(&me)), (HOME, root().join("test"))];
            assert!(!allowed(&elsewhere), "a changed home does not hide it");
        }
        // Folders the person moved are theirs too.
        let moved = if cfg!(windows) { "APPDATA" } else { "XDG_CONFIG_HOME" };
        if !cfg!(target_os = "macos") {
            let moved = (moved, root().join("moved"));
            let home = [(HOME, me.clone()), moved.clone()];
            assert!(!allowed(&home));
            assert!(!allowed(&[&home[..], &[("IBIS_CONFIG_DIR", moved.1.clone())]].concat()));
            assert!(!allowed(&[(HOME, root().join("test")), moved]));
        }
        assert!(!allowed(&with(&[("IBIS_CONFIG_DIR", me.join("ibis/.local/profile"))])));
        assert!(!allowed(&at_home(&me.join("ibis/target/tmp/home"))));
    }

    #[test]
    fn changing_profiles_checks_the_new_one_and_retries_after_refusal() {
        let space = tempfile::tempdir().unwrap();
        let last = Mutex::new(None);
        let ask = |path: &Path| {
            let read = |name: &str| (name == "IBIS_CONFIG_DIR").then(|| path.to_owned());
            checked(Kept::Config, read, Some(&space.path().join("me")), &last)
        };
        for name in ["first", "second"] {
            let path = space.path().join(name);
            fs::create_dir(&path).unwrap();
            assert!(ask(&path).is_err());
            fs::File::create_new(path.join(".ibis-test-profile")).unwrap();
            assert_eq!(ask(&path), Ok(Some(path)));
        }
        // Switching back must check even the word cache before returning settings.
        let first = space.path().join("first");
        let cache = first.join("cache/com.ibiscite.ibis/pdf-words");
        fs::create_dir_all(&cache).unwrap();
        let outside = space.path().join("outside");
        fs::write(&outside, b"invented").unwrap();
        fs::hard_link(outside, cache.join("words")).unwrap();
        assert!(ask(&first).is_err());
    }

    #[test]
    fn a_mark_is_an_empty_file_with_one_name_and_does_not_override_the_account() {
        let space = tempfile::tempdir().unwrap();
        let profile = space.path().join("custom");
        fs::create_dir(&profile).unwrap();
        let set = [("IBIS_CONFIG_DIR", profile.clone())];
        let mark = profile.join(".ibis-test-profile");
        fs::create_dir(&mark).unwrap();
        assert!(!allowed(&set));
        fs::remove_dir(&mark).unwrap();
        fs::write(&mark, b"unrelated").unwrap();
        assert!(!allowed(&set));
        fs::write(&mark, []).unwrap();
        assert!(allowed(&set));
        fs::hard_link(&mark, space.path().join("other")).unwrap();
        assert!(!allowed(&set));

        let me = space.path().join("me");
        let usual = Kept::Config.usual(&me);
        fs::create_dir_all(&usual).unwrap();
        fs::File::create_new(usual.join(".ibis-test-profile")).unwrap();
        let variable = |name: &str| (name == "IBIS_CONFIG_DIR").then(|| usual.clone());
        assert!(!test_folders(variable, Some(&me)));
    }

    /// The home and its real folders exist here, so links can lead into them.
    #[test]
    #[cfg(unix)]
    fn a_link_or_a_home_around_theirs_does_not_open_the_persons_folders() {
        use std::os::unix::fs::symlink;
        let space = tempfile::tempdir().unwrap();
        let (me, test) = (space.path().join("me"), space.path().join("test"));
        let ask = |set: &[(&str, PathBuf)], account: &Path| {
            let variable = |name: &str| {
                let set = set.iter().find(|(known, _)| *known == name);
                set.map(|(_, path)| path.clone())
            };
            test_folders(variable, Some(account))
        };
        for kept in Kept::ALL {
            fs::create_dir_all(kept.usual(&me).join(PROFILE)).unwrap();
            fs::create_dir_all(kept.usual(&me).join("com.ibiscite.ibis")).unwrap();
        }
        for kept in Kept::ALL {
            let folder = kept.usual(&test);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(".ibis-test-profile"), []).unwrap();
        }
        let home = [(HOME, test.clone())];
        assert!(ask(&home, &me));

        // A home around theirs, with their own folders named.
        let around = [
            (HOME, space.path().to_owned()),
            ("XDG_CONFIG_HOME", me.join(".config")),
            ("XDG_DATA_HOME", me.join(".local/share")),
            ("XDG_CACHE_HOME", me.join(".cache")),
        ];
        assert!(!ask(&around, &me));

        // The home made for the test holds a link to a folder of theirs.
        let usual = Kept::Config.usual(&test);
        fs::remove_file(usual.join(".ibis-test-profile")).unwrap();
        fs::remove_dir(&usual).unwrap();
        fs::File::create_new(Kept::Config.usual(&me).join(".ibis-test-profile")).unwrap();
        symlink(Kept::Config.usual(&me), &usual).unwrap();
        assert!(!ask(&home, &me));

        // A profile holds a link to one of theirs, or a cache that is theirs.
        for (name, target) in [
            (PathBuf::from(PROFILE), Kept::Data.usual(&me).join(PROFILE)),
            (
                PathBuf::from("com.ibiscite.ibis"),
                Kept::Config.usual(&me).join("com.ibiscite.ibis"),
            ),
            (PathBuf::from("cache"), Kept::Cache.usual(&me)),
        ] {
            let profile = tempfile::tempdir().unwrap();
            let set = [(HOME, me.clone()), ("IBIS_CONFIG_DIR", profile.path().to_owned())];
            fs::File::create_new(profile.path().join(".ibis-test-profile")).unwrap();
            assert!(ask(&set, &me));
            symlink(target, profile.path().join(&name)).unwrap();
            assert!(!ask(&set, &me), "{}", name.display());
        }

        // A link that leads nowhere yet.
        let profile = tempfile::tempdir().unwrap();
        fs::File::create_new(profile.path().join(".ibis-test-profile")).unwrap();
        symlink(space.path().join("nowhere"), profile.path().join(PROFILE)).unwrap();
        assert!(!ask(
            &[(HOME, me.clone()), ("IBIS_CONFIG_DIR", profile.path().to_owned())],
            &me
        ));

        // Folders they moved stay theirs when only the home is changed.
        #[cfg(not(target_os = "macos"))]
        {
            let moved = space.path().join("moved");
            fs::create_dir_all(&moved).unwrap();
            let home = space.path().join("other");
            let set = [
                (HOME, home),
                ("XDG_CONFIG_HOME", moved.clone()),
                ("IBIS_CONFIG_DIR", moved),
            ];
            assert!(!ask(&set, &me));
        }
    }

    #[test]
    fn without_the_systems_word_for_it_no_home_is_a_tests() {
        let set = at_home(&root().join("test"));
        let variable = |name: &str| {
            set.iter()
                .find(|(known, _)| *known == name)
                .map(|(_, path)| path.clone())
        };
        assert!(!test_folders(variable, None));
    }

    #[test]
    #[cfg(windows)]
    fn the_library_needs_no_roaming_folder() {
        let local = root().join("Local");
        assert_eq!(
            folders(&[("LOCALAPPDATA", local.clone())]),
            [None, Some(local.clone()), Some(local)]
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn each_kind_has_its_mac_folder() {
        let library = root().join("Library");
        let support = library.join("Application Support");
        assert_eq!(
            folders(&[("HOME", root())]),
            [Some(support.clone()), Some(support), Some(library.join("Caches"))]
        );
    }

    #[test]
    #[cfg(not(any(windows, target_os = "macos")))]
    fn each_kind_follows_its_own_variable() {
        let usual = [".config", ".local/share", ".cache"].map(|folder| Some(root().join(folder)));
        assert_eq!(folders(&[("HOME", root())]), usual);
        let data = PathBuf::from("/elsewhere/data");
        let set = [("HOME", root()), ("XDG_DATA_HOME", data.clone())];
        assert_eq!(folders(&set), [usual[0].clone(), Some(data), usual[2].clone()]);
        assert_eq!(folders(&[("HOME", root()), ("XDG_DATA_HOME", "data".into())]), usual);
    }
}
