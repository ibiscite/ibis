//! Where the app keeps its settings, for every part that reads them: the
//! engine, the command line and the shells before the engine starts.
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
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

/// Built by a release run (IBIS_BUNDLE_VERSION) or a package manager. Only such
/// a build opens the person's own library without being asked to.
const OFFICIAL: bool = named(option_env!("IBIS_BUNDLE_VERSION")) || named(option_env!("IBIS_PACKAGER"));

const fn named(value: Option<&str>) -> bool {
    matches!(value, Some(value) if !value.is_empty())
}

/// What a test build says instead of opening the person's own Ibis folder.
pub const REFUSED: &str = "This is a test build of Ibis, so it does not open your own library. \
    Name a test profile with IBIS_CONFIG_DIR=/full/path, or set IBIS_OWN_LIBRARY=1 to use your own.";

/// [`REFUSED`] when this build may not open the folders it would use. An app
/// shows it and quits; every folder below is refused as well.
pub fn refusal() -> Option<&'static str> {
    if OFFICIAL {
        return None;
    }
    let account = crate::account::home();
    let allowed = |kept: &Kept| kept.is_for_tests(environment, account.as_deref());
    (!Kept::ALL.iter().all(allowed)).then(say_refused)
}

fn guarded(kept: Kept) -> Option<PathBuf> {
    if OFFICIAL || kept.is_for_tests(environment, crate::account::home().as_deref()) {
        return kept.folder(environment);
    }
    say_refused();
    None
}

/// Once per process, for whoever started this build in a terminal.
fn say_refused() -> &'static str {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| eprintln!("{REFUSED}"));
    REFUSED
}

/// The settings root for the current platform, with an explicit override.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("IBIS_TEST_ROOT") {
        return isolated_dir(Path::new(&root), std::env::var_os("IBIS_CONFIG_DIR")?.into());
    }
    guarded(Kept::Config)
}

/// Where the library Ibis keeps itself lives: on this computer, never in a
/// folder that travels between computers.
pub fn data_dir() -> Option<PathBuf> {
    guarded(Kept::Data)
}

/// What Ibis can make again.
pub fn cache_dir() -> Option<PathBuf> {
    guarded(Kept::Cache)
}

/// Where the environment names a person's home.
const HOME: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

fn environment(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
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

impl Kept {
    const ALL: [Self; 3] = [Self::Config, Self::Data, Self::Cache];

    /// Whether a test build may use this folder: a named profile that is not
    /// one of the person's own folders, or a folder in a home made for a test.
    /// `account` is the home the system has for this person, whatever the
    /// environment says; without one, no home counts as made for a test.
    fn is_for_tests(self, variable: impl Fn(&str) -> Option<PathBuf>, account: Option<&Path>) -> bool {
        if variable("IBIS_OWN_LIBRARY").is_some_and(|value| value == Path::new("1")) {
            return true;
        }
        let place = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let home = variable(HOME).filter(|home| home.is_absolute());
        let made = match (&home, account) {
            (Some(home), Some(account)) => place(home) != place(account),
            _ => false,
        };
        let Some(folder) = self.folder(&variable) else {
            return true; // Nothing to open.
        };
        let Some(profile) = variable("IBIS_CONFIG_DIR").filter(|profile| profile.is_absolute()) else {
            return made && home.is_some_and(|home| folder.starts_with(home));
        };
        let profile = place(&profile);
        let usual = |name: &str| variable(name).filter(|_| !made && name != "IBIS_CONFIG_DIR");
        Self::ALL.iter().all(|kept| {
            let own = [account.map(|account| kept.usual(account)), kept.folder(usual)];
            own.into_iter().flatten().all(|own| place(&own) != profile)
        })
    }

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
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        require_owner(&metadata, nix::unistd::geteuid().as_raw())?;
        if metadata.mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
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

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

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
        Kept::ALL.iter().all(|kept| kept.is_for_tests(variable, Some(&me)))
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
        assert!(allowed(&with(&[("IBIS_CONFIG_DIR", me.join("ibis/.local/profile"))])));
        assert!(allowed(&with(&[("IBIS_OWN_LIBRARY", "1".into())])));
        assert!(!allowed(&with(&[("IBIS_OWN_LIBRARY", "0".into())])));
        // A home made for a test, wherever it lies, with or without a profile.
        let test = me.join("ibis/target/tmp/home");
        assert!(allowed(&at_home(&test)));
        assert!(allowed(
            &[at_home(&test), vec![("IBIS_CONFIG_DIR", Kept::Config.usual(&test))]].concat()
        ));
    }

    #[test]
    fn without_the_systems_word_for_it_no_home_is_a_tests() {
        let set = at_home(&root().join("test"));
        let variable = |name: &str| {
            set.iter()
                .find(|(known, _)| *known == name)
                .map(|(_, path)| path.clone())
        };
        assert!(!Kept::Config.is_for_tests(variable, None));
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
