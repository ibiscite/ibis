//! Private homes for engine and CLI tests.

use crate::agent_apps::Home;
use ibis_core::contract::{ItemRef, picker::PickerActionId};
use ibis_core::destination::{AppId, AppPaste, System};
use std::ffi::OsStr;
use std::io;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

/// Whether a test can use an outside tool. On GitHub a missing tool fails the
/// test, so a check never passes there without checking anything.
pub fn usable(tool: &str, found: bool) -> bool {
    assert!(found || std::env::var_os("CI").is_none(), "{tool} is missing on GitHub");
    if !found {
        eprintln!("{tool} is missing; this check is skipped");
    }
    found
}

/// Whether `program` runs here, by the rule of [`usable`].
pub fn has_program(program: &str) -> bool {
    let run = std::process::Command::new(program).arg("--version").output();
    usable(program, run.is_ok_and(|output| output.status.success()))
}

/// The pinned PDFium library, by the rule of [`usable`].
pub fn has_pdfium() -> bool {
    usable("PDFium (IBIS_PDFIUM)", std::env::var_os("IBIS_PDFIUM").is_some())
}

/// Choose how Ibis delivers into `app` as a person does: Ibis meets the app at
/// a delivery, then Settings changes its row.
pub fn choose_delivery(
    grants: &crate::grants::Grants,
    app: &AppId,
    paste: AppPaste,
    identity: Option<&str>,
) -> io::Result<()> {
    // Linux lists an app only by the name its capture gave.
    let name = (app.system == System::Linux).then_some("Invented Editor");
    grants.remember(app, identity, name);
    grants.edit_delivery(app, Some(paste))
}

/// Count `items` as cited in `app`, as a delivery from the picker does.
pub fn cited_in(settings: &Path, app: &AppId, items: &[ItemRef]) -> io::Result<()> {
    use crate::recents::learning;
    let context = learning::Context {
        app: Some(app),
        ..Default::default()
    };
    learning::record(settings, context, items)
}

/// Whether the engine runs a picker command, rather than the app itself.
pub fn engine_runs(id: PickerActionId) -> bool {
    use crate::picker::commands::{Run, command};
    !matches!(command(id).run, Run::Native | Run::Link(_) | Run::Deliver(_))
}

/// Whether the engine answers a picker command with a delivery.
pub fn engine_delivers(id: PickerActionId) -> bool {
    use crate::picker::commands::{Run, command};
    matches!(command(id).run, Run::Deliver(_))
}

/// A scratch folder under its real path: macOS links /var, and Ibis never
/// follows a link to a library or an attachment.
pub fn scratch() -> io::Result<TempDir> {
    let root = std::env::temp_dir();
    // Windows would spell the real path in its verbatim form.
    let root = if cfg!(unix) { root.canonicalize()? } else { root };
    tempfile::tempdir_in(root)
}

/// Only for new directories owned by the fixture, never a path from the environment.
pub fn mark_test_profile(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    if std::fs::read_dir(folder)?.next().is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::File::create_new(folder.join(".ibis-test-profile"))?;
    Ok(())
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
        mark_test_profile(&home.join("config"))?;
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
            .env_remove("CLAUDE_CONFIG_DIR")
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
                packages: Some(root.join("packages")),
                path: vec![bin],
                program_dirs: Vec::new(),
                locks: Some(root.join("ibis-cache").join("agent-app-locks")),
                claude_config_dir: None,
                codex_home: None,
                copilot_home: None,
                off_limits: false,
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

/// The desktop side of a local quote handoff, without a renderer or shell.
pub struct QuoteDesktop {
    pub owner: std::sync::Arc<crate::settings::Owner>,
    listener: std::sync::Arc<crate::events::Subscription>,
}

impl QuoteDesktop {
    pub fn new(path: PathBuf) -> Result<Self, ibis_core::contract::EngineError> {
        use ibis_os::sync::MutexExt;
        use std::sync::Arc;
        let owner = Arc::new(crate::settings::Owner::open(path));
        let listener = Arc::new(owner.subscribe(None, Arc::new(|| {}))?);
        owner.quotes.recover_lock().attach(&listener);
        Ok(Self { owner, listener })
    }

    pub fn pending_quote(&self) -> Option<String> {
        use ibis_os::sync::MutexExt;
        match self.owner.quotes.recover_lock().change(&self.listener, &self.owner)? {
            ibis_core::contract::events::Event::QuoteOffer { offer, .. } => offer,
            _ => None,
        }
    }

    pub fn open_quote(&self, id: &str) -> Option<crate::QuoteLocation> {
        use ibis_os::sync::MutexExt;
        self.owner
            .quotes
            .recover_lock()
            .claim(&self.owner, id, |_, location| Ok(location))
            .ok()
    }
}
