//! Private homes for engine and CLI tests.

use crate::agent_apps::Home;
use std::ffi::OsStr;
use std::io;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

/// Owns an invented home and removes it when the test ends.
pub struct TestHome(TempDir);

impl TestHome {
    pub fn new() -> io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("ibis-test-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        // Keep macOS Unix socket paths short and free of the /tmp symlink.
        if cfg!(target_os = "macos") {
            builder.tempdir_in("/private/tmp").map(Self)
        } else {
            builder.tempdir().map(Self)
        }
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    pub fn config_dir(&self) -> PathBuf {
        self.path().join("config")
    }

    pub fn runtime_dir(&self) -> PathBuf {
        if cfg!(windows) {
            self.path().join("cache")
        } else {
            self.path().to_path_buf()
        }
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let root = self.path();
        let config = self.config_dir();
        let cache = root.join("cache");
        let mut command = Command::new(program);
        command
            .env("HOME", root)
            .env("USERPROFILE", root)
            .env("IBIS_CONFIG_DIR", &config)
            .env("APPDATA", &config)
            .env("XDG_CONFIG_HOME", &config)
            .env("LOCALAPPDATA", &cache)
            .env("XDG_CACHE_HOME", &cache)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_RUNTIME_DIR", root);
        if cfg!(target_os = "macos") {
            command.env("TMPDIR", root);
        }
        command
    }
}

/// An agent-app home passed directly to the code under test.
pub struct AgentHome {
    home: Home,
    _directory: TestHome,
}

impl AgentHome {
    pub fn new() -> io::Result<Self> {
        let directory = TestHome::new()?;
        let bin = directory.path().join("bin");
        std::fs::create_dir(&bin)?;
        Ok(Self {
            home: Home {
                root: directory.path().to_path_buf(),
                config: Some(directory.config_dir()),
                path: vec![bin],
                codex_home: None,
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
