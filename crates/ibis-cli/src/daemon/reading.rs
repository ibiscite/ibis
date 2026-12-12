//! A Library view's selection lives on one public RPC stream.
use ibis_core::contract::{EngineError, ErrorCode, Language};
use ibis_engine::{
    Cancellation, Engine, Method,
    protocol::{self, FrameError},
    request::LibrariesRequest,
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
    mut reader: impl BufRead,
    mut writer: impl Write + Send,
) -> Result<(), FrameError> {
    let _speaking = ibis_engine::catalogue::speak(selection.language);
    let engine = match engine.and_then(|engine| open(engine, selection.file)) {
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

fn open(engine: Engine, file: Option<PathBuf>) -> Result<Engine, EngineError> {
    let cancel = Cancellation::default();
    if let Some(file) = file {
        if !file.is_absolute() {
            return Err(EngineError::new(ErrorCode::BadInput));
        }
        engine.open_file_id(&file, &cancel)?;
        return Ok(engine);
    }
    let selected = crate::app_libraries::load().map_err(|failure| failure.engine_error())?;
    for file in selected.files {
        engine.open_file_id(&file, &cancel)?;
    }
    if !selected.zotero.is_empty() {
        let params = serde_json::to_value(LibrariesRequest::OpenZotero {
            libraries: Some(selected.zotero),
            profile: selected.zotero_profile,
            reload: false,
        })
        .map_err(|_| EngineError::new(ErrorCode::Internal))?;
        engine.dispatch(Method::Libraries, &params, &cancel)?;
    }
    if !selected.zotero_web.is_empty() {
        let params = serde_json::to_value(LibrariesRequest::OpenZoteroWeb {
            libraries: Some(selected.zotero_web),
            reload: false,
        })
        .map_err(|_| EngineError::new(ErrorCode::Internal))?;
        engine.dispatch(Method::Libraries, &params, &cancel)?;
    }
    Ok(engine)
}
