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

/// The settings root for the current platform, with an explicit override.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("IBIS_TEST_ROOT") {
        return isolated_dir(Path::new(&root), std::env::var_os("IBIS_CONFIG_DIR")?.into());
    }
    Kept::Config.folder(environment)
}

/// Where the library Ibis keeps itself lives: on this computer, never in a
/// folder that travels between computers.
pub fn data_dir() -> Option<PathBuf> {
    Kept::Data.folder(environment)
}

/// What Ibis can make again.
pub fn cache_dir() -> Option<PathBuf> {
    Kept::Cache.folder(environment)
}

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
        let home = |folder: &str| absolute("HOME").map(|home| home.join(folder));
        if cfg!(target_os = "macos") {
            return home(match self {
                Self::Config | Self::Data => "Library/Application Support",
                Self::Cache => "Library/Caches",
            });
        }
        let (chosen, usual) = match self {
            Self::Config => ("XDG_CONFIG_HOME", ".config"),
            Self::Data => ("XDG_DATA_HOME", ".local/share"),
            Self::Cache => ("XDG_CACHE_HOME", ".cache"),
        };
        absolute(chosen).or_else(|| home(usual))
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
