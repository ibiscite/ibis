//! Private homes for engine and CLI tests.

use crate::agent_apps::Home;
use std::ffi::OsStr;
use std::io;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

/// A scratch folder under its real path: macOS links /var, and Ibis never
/// follows a link to a library or an attachment.
#[expect(clippy::expect_used, reason = "a test without a scratch folder has to stop")]
pub fn scratch() -> TempDir {
    let root = std::env::temp_dir();
    // Windows would spell the real path in its verbatim form.
    let root = if cfg!(unix) {
        root.canonicalize().expect("the scratch root exists")
    } else {
        root
    };
    tempfile::tempdir_in(root).expect("a scratch folder can be made")
}

/// Owns an invented home and removes it when the test ends.
pub struct TestHome {
    directory: TempDir,
    home: PathBuf,
}

impl TestHome {
    pub fn new() -> io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        // Leave room for a daemon socket under macOS's canonical scratch path.
        builder.prefix("ibis-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        // Resolve the test runner's scratch root before passing it to a
        // child. Attachment readers never follow a symlink in that path.
        let directory = builder.tempdir_in(std::env::temp_dir().canonicalize()?)?;
        let home = directory.path().join("home");
        std::fs::create_dir(&home)?;
        Ok(Self { directory, home })
    }

    pub fn path(&self) -> &Path {
        &self.home
    }

    pub fn config_dir(&self) -> PathBuf {
        self.path().join("config")
    }

    /// Keep daemon state outside the home whose contents a test may inspect.
    pub fn runtime_dir(&self) -> &Path {
        self.directory.path()
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let root = self.path();
        let config = self.config_dir();
        let runtime = self.runtime_dir();
        let mut command = Command::new(program);
        command
            .env("HOME", root)
            .env("USERPROFILE", root)
            .env("IBIS_CONFIG_DIR", &config)
            .env("APPDATA", &config)
            .env("XDG_CONFIG_HOME", &config)
            .env("LOCALAPPDATA", runtime)
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_RUNTIME_DIR", runtime)
            // A test home never reaches a real server.
            .env("IBIS_TEST_PROFILE", "1");
        if cfg!(target_os = "macos") {
            command.env("TMPDIR", runtime);
        }
        command
    }
}

/// An agent-app home passed directly to the code under test.
pub struct AgentHome {
    home: Home,
    _directory: TempDir,
}

impl AgentHome {
    pub fn new() -> io::Result<Self> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let bin = root.join("bin");
        std::fs::create_dir(&bin)?;
        Ok(Self {
            home: Home {
                root: root.to_path_buf(),
                config: Some(root.join("config")),
                path: vec![bin],
                program_dirs: Vec::new(),
                locks: Some(root.join("ibis-cache").join("agent-app-locks")),
                codex_home: None,
                copilot_home: None,
                ibis: None,
            },
            _directory: directory,
        })
    }
}

impl Deref for AgentHome {
    type Target = Home;

    fn deref(&self) -> &Home {
        &self.home
    }
}

impl DerefMut for AgentHome {
    fn deref_mut(&mut self) -> &mut Home {
        &mut self.home
    }
}

/// Compare the stable wire fields and rendered words selected by an inline
/// snapshot. Missing fields differ from explicit nulls.
#[cfg(test)]
#[track_caller]
pub(crate) fn snapshot(reply: &serde_json::Value, expected: serde_json::Value) {
    for (key, value) in expected.as_object().unwrap() {
        assert_eq!(reply.get(key), Some(value), "snapshot field {key}");
    }
}
