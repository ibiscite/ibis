//! Open the committed Ibis database in the active local profile.
use ibis_core::contract::{EngineError, ErrorCode, hex};
use ibis_os::paths;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, EngineError>;
pub(crate) fn unavailable(_: impl std::fmt::Debug) -> EngineError {
    ErrorCode::SourceUnavailable.into()
}

fn random_id() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(unavailable)?;
    Ok(hex(&bytes))
}

pub(crate) fn directory(settings: &Path) -> Result<PathBuf> {
    // A caller-supplied profile (including tests) is self-contained.
    if paths::settings_file().as_deref() != Some(settings)
        || std::env::var_os("IBIS_CONFIG_DIR").is_some()
        || cfg!(target_os = "macos")
    {
        return Ok(settings.with_file_name("library"));
    }
    let root = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    Ok(root
        .filter(|p| p.is_absolute())
        .ok_or(ErrorCode::SourceUnavailable)?
        .join(paths::PROFILE))
}

pub(crate) fn open(settings: &Path) -> Result<Connection> {
    let dir = directory(settings)?;
    paths::private_folder(&dir).map_err(unavailable)?;
    let db = Connection::open_with_flags(
        dir.join("library.sqlite"),
        OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(unavailable)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS library(singleton INTEGER PRIMARY KEY CHECK(singleton=1), id TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS items(id TEXT PRIMARY KEY, data TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS searches(name TEXT PRIMARY KEY, data TEXT NOT NULL);",
    )
    .map_err(unavailable)?;
    db.execute("INSERT OR IGNORE INTO library VALUES(1,?1)", [random_id()?])
        .map_err(unavailable)?;
    Ok(db)
}
