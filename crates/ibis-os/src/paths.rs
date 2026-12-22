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
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(root) = std::env::var_os("IBIS_TEST_ROOT") {
        return isolated_dir(Path::new(&root), var("IBIS_CONFIG_DIR")?);
    }
    if let Some(config) = var("IBIS_CONFIG_DIR").filter(|path| path.is_absolute()) {
        Some(config)
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_CONFIG_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| var("HOME").map(|home| home.join(".config")))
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
