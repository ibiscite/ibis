//! A Library view's selection lives on one public RPC stream.
use ibis_core::contract::{EngineError, ErrorCode, Language};
use ibis_engine::{
    Cancellation, Engine, Method,
    picker::connection::Checks,
    protocol::{self, FrameError},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    pub language: Language,
    /// An explicit file replaces the profile's library for this connection.
    pub file: Option<PathBuf>,
}

pub(super) fn serve(
    engine: Result<Engine, EngineError>,
    selection: Selection,
    checks: &Checks,
    mut reader: impl BufRead,
    mut writer: impl Write + Send,
) -> Result<(), FrameError> {
    let _speaking = ibis_engine::catalogue::speak(selection.language);
    let engine = match engine.and_then(|engine| open(engine, selection.file, checks)) {
        Ok(engine) => engine,
        Err(error) => {
            protocol::write_frame(&mut writer, &crate::rpc::failure(None, error))?;
            // In particular, closing a Windows pipe can discard the unread refusal.
            // The client closes this failed opening after it sees the error.
            return io::copy(&mut reader, &mut io::sink())
                .map(|_| ())
                .map_err(|_| FrameError::Io);
        }
    };
    crate::server::serve_reading(engine, reader, writer)
}

fn open(mut engine: Engine, file: Option<PathBuf>, checks: &Checks) -> Result<Engine, EngineError> {
    use crate::app_libraries;

    let selected = match file {
        Some(file) if !file.is_absolute() => return Err(EngineError::new(ErrorCode::BadInput)),
        Some(file) => app_libraries::Selection {
            files: vec![file],
            ..app_libraries::Selection::default()
        },
        None => {
            app_libraries::load()
                .map_err(|failure| failure.engine_error())?
                .selection
        }
    };
    engine = selected.configure(engine);
    let cancel = Cancellation::default();
    if !selected.zotero.is_empty() {
        checks.open_zotero(
            &mut engine,
            &selected.zotero,
            selected.zotero_profile.as_deref(),
            &cancel,
        )?;
    }
    for file in &selected.files {
        engine.open_file_id(file, &cancel)?;
    }
    if let Some(request) = selected.web_request() {
        let params = serde_json::to_value(request).map_err(|_| EngineError::new(ErrorCode::Internal))?;
        engine.dispatch(Method::Libraries, &params, &cancel)?;
    }
    Ok(engine)
}
