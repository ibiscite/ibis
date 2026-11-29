//! Private command for the file-backed native reader proof.
use ibis_engine::request::{ItemSelector, OutlineRequest};
use ibis_engine::{Cancellation, Engine, PreviewPageRequest};
use serde_json::json;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn refused(err: ibis_core::contract::EngineError) -> io::Error {
    io::Error::other(format!("{:?}", err.code))
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 5 {
        return Err("expected action, extractor, library, reference key, and query".into());
    }
    let config = std::env::var_os("IBIS_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("provide an absolute isolated IBIS_CONFIG_DIR")?;
    ibis_engine::identity::use_key_file(config.join("reader-proof.key"), true)?;
    let engine = Engine::new().map_err(refused)?.with_pdf_reader(args[1].clone().into());
    let cancel = Cancellation::default();
    let library = engine.open_file_id(Path::new(&args[2]), &cancel).map_err(refused)?;
    let generation = engine.preview_generation(&library).map_err(refused)?;
    match args[0].to_str() {
        Some("catalog") => {
            let outline = engine
                .outline(
                    &OutlineRequest {
                        item: ItemSelector::Key(args[3].to_string_lossy().into_owned()),
                    },
                    &cancel,
                )
                .map_err(refused)?;
            let query = args[4].to_string_lossy();
            let mut entries = Vec::new();
            for attachment in outline.value.attachments {
                let Some(pages) = attachment.pages.filter(|_| attachment.pages_known) else {
                    continue;
                };
                let found = engine
                    .preview_matches(&attachment.id, &generation, &query, &cancel)
                    .map_err(refused)?;
                entries.push(json!({"attachment": found.attachment, "title": attachment.title,
                    "pages": pages, "matches": found.passages}));
            }
            serde_json::to_writer(
                io::stdout().lock(),
                &json!({"generation": generation, "entries": entries}),
            )?;
        }
        Some("page") => {
            let mut stdin = io::BufReader::new(io::stdin());
            let mut request = String::new();
            (&mut stdin).take(4096).read_line(&mut request)?;
            let request: PreviewPageRequest = serde_json::from_str(&request).map_err(|_| "invalid request")?;
            let stop = cancel.clone();
            std::thread::spawn(move || {
                let mut byte = [0];
                let _ = stdin.read(&mut byte);
                stop.cancel();
            });
            eprintln!("reader load started");
            let (preview, bytes) = engine.preview_page(&request, &cancel).map_err(refused)?;
            cancel.check().map_err(refused)?;
            // A stalled client must still be able to cancel via stdin. The
            // parser child has already exited. Exiting this private broker
            // closes its output even if the writer is blocked on a full pipe.
            let response = std::thread::spawn(move || -> io::Result<()> {
                let mut output = io::stdout().lock();
                serde_json::to_writer(&mut output, &preview)?;
                output.write_all(b"\n")?;
                output.write_all(&bytes)
            });
            while !response.is_finished() {
                cancel.check().map_err(refused)?;
                std::thread::sleep(Duration::from_millis(5));
            }
            response.join().map_err(|_| "response failed")??;
        }
        _ => return Err("unknown proof action".into()),
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("reader proof refused: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
