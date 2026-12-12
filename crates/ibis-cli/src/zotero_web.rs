//! `ibis zotero-web`: zotero.org libraries for people who use Zotero without
//! its app. `key` saves the person's API key in this computer's password
//! store, the one the Ibis app uses; `list` shows the libraries it reads;
//! `sync` brings the kept copies up to date; `forget` removes the key or the
//! copies. Any command reads a zotero.org library with `--zotero-web`.
//! Read-only: nothing is written to zotero.org.

use std::io::BufRead;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, ExitCode};
use ibis_engine::request::LibrariesRequest;
use ibis_engine::settings::WebLibrary;
use ibis_engine::{Cancellation, DispatchResult, LibrariesResult, Method, Reply};
use serde_json::json;

use crate::Failure;

/// Rounds one `sync` runs while zotero.org is still sending, each up to the engine's sync time.
const SYNC_ROUNDS: usize = 40;
use crate::headless::Backend;

pub(crate) fn command() -> Command {
    Command::new("zotero-web")
        .about("Use zotero.org libraries without the Zotero app: save your API key, list, sync or forget them")
        .after_help(
            "Make a read-only key at https://www.zotero.org/settings/keys/new, then:\n  \
             ibis zotero-web key < key.txt\n  ibis zotero-web list\n  ibis zotero-web sync user/475\n  \
             ibis search tides --zotero-web user/475",
        )
        .arg(
            Arg::new("action")
                .value_name("ACTION")
                .required(true)
                .value_parser(["key", "list", "sync", "forget"])
                .help(
                    "key: check the API key read from stdin with zotero.org and save it in this computer's \
                     password store; list: the libraries the key reads; sync: bring the kept copies of the \
                     libraries named up to date now; forget: remove the kept copies of the libraries named, \
                     and the key with --key",
                ),
        )
        .arg(
            Arg::new("library")
                .value_name("LIBRARY")
                .value_parser(|text: &str| text.parse::<WebLibrary>())
                .action(ArgAction::Append)
                .help("A zotero.org library, user/ID or group/ID, as list shows it"),
        )
        .arg(
            Arg::new("key")
                .long("key")
                .action(ArgAction::SetTrue)
                .help("With forget: remove the saved API key too"),
        )
}

/// A failure to open a zotero.org library, in the app's words.
pub(crate) fn open_failure(error: EngineError) -> Failure {
    Failure::explained(error, sentence(error))
}

fn sentence(error: EngineError) -> String {
    let text = ibis_engine::library::LoadError::ZoteroWeb(error).to_string();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str().trim_end_matches('.')),
        None => text,
    }
}

fn libraries(engine: &Backend<'_>, request: LibrariesRequest) -> Result<LibrariesResult, Failure> {
    let params = serde_json::to_value(request).map_err(|_| EngineError::new(ErrorCode::Internal))?;
    let reply = engine
        .reply(Method::Libraries, &params, &Cancellation::default())
        .map_err(open_failure)?;
    match reply.data {
        Reply::Libraries(result) => Ok(result.value),
        _ => Err(EngineError::new(ErrorCode::Internal).into()),
    }
}

pub(crate) fn run(
    engine: &Backend<'_>,
    args: &ArgMatches,
    input: &mut impl BufRead,
) -> Result<DispatchResult, Failure> {
    let action = args.get_one::<String>("action").map_or("list", String::as_str);
    let named: Vec<WebLibrary> = args
        .get_many::<WebLibrary>("library")
        .into_iter()
        .flatten()
        .copied()
        .collect();
    let done = |text: String, data| DispatchResult {
        text: Some(text),
        data,
        source_findings: false,
        exit_code: ExitCode::Ok,
    };
    match action {
        "key" => {
            let mut key = String::new();
            input
                .read_line(&mut key)
                .map_err(|_| Failure::new(ErrorCode::BadInput, "Could not read the key from stdin."))?;
            let key = key.trim().to_owned();
            if key.is_empty() {
                return Err(Failure::new(
                    ErrorCode::Usage,
                    "Send the key on stdin, such as: ibis zotero-web key < key.txt",
                ));
            }
            let result = libraries(engine, LibrariesRequest::ZoteroWebKey { key })?;
            let account = result
                .zotero_web
                .unwrap_or(ibis_engine::ZoteroWebAccount { libraries: vec![] });
            let mut text = String::from("Saved your zotero.org key in this computer's password store.\n");
            text.push_str(&listing(&account));
            Ok(done(text, json!({"key_saved": true, "libraries": account.libraries})))
        }
        "list" => {
            let result = libraries(engine, LibrariesRequest::ZoteroWebAccount {})?;
            if result.zotero_web_key_saved != Some(true) {
                return Ok(done(
                    "No zotero.org key is saved. Make a read-only key at https://www.zotero.org/settings/keys/new, \
                     then run: ibis zotero-web key < key.txt\n"
                        .to_owned(),
                    json!({"key_saved": false, "libraries": []}),
                ));
            }
            let account = result
                .zotero_web
                .unwrap_or(ibis_engine::ZoteroWebAccount { libraries: vec![] });
            Ok(done(
                listing(&account),
                json!({"key_saved": true, "libraries": account.libraries}),
            ))
        }
        "sync" => {
            let chosen = if named.is_empty() {
                let result = libraries(engine, LibrariesRequest::ZoteroWebAccount {})?;
                result
                    .zotero_web
                    .map(|account| account.libraries.into_iter().map(|choice| choice.library).collect())
                    .unwrap_or_default()
            } else {
                named
            };
            if chosen.is_empty() {
                return Err(Failure::new(
                    ErrorCode::Usage,
                    "Name the libraries to sync, such as: ibis zotero-web sync user/475",
                ));
            }
            // A large library takes several rounds; each carries on where the last stopped.
            let mut result = libraries(
                engine,
                LibrariesRequest::OpenZoteroWeb {
                    libraries: Some(chosen.clone()),
                    reload: true,
                },
            );
            for _ in 0..SYNC_ROUNDS {
                let arriving = match &result {
                    Err(failure) => failure.engine_error().reason == Some(ErrorReason::ZoteroWebUnfinished),
                    Ok(listed) => listed.libraries.iter().any(|info| {
                        info.zotero_web.is_some() && info.refresh_reason == Some(ErrorReason::ZoteroWebUnfinished)
                    }),
                };
                if !arriving {
                    break;
                }
                eprintln!("Still reading zotero.org…");
                result = libraries(
                    engine,
                    LibrariesRequest::OpenZoteroWeb {
                        libraries: Some(chosen.clone()),
                        reload: true,
                    },
                );
            }
            let result = result?;
            let mut text = String::new();
            let mut synced = Vec::new();
            let mut exit_code = ExitCode::Ok;
            for info in result.libraries.iter().filter(|info| info.zotero_web.is_some()) {
                let Some(library) = info.zotero_web else { continue };
                let problem = info.refresh_error.map(|code| EngineError {
                    code,
                    reason: info.refresh_reason,
                    ..EngineError::new(code)
                });
                match problem {
                    Some(error) => {
                        exit_code = ExitCode::SourceUnavailable;
                        text.push_str(&format!(
                            "{library}: {} references kept from the last sync. {}\n",
                            info.objects,
                            sentence(error)
                        ));
                    }
                    None => text.push_str(&format!("{library}: {} references, up to date.\n", info.objects)),
                }
                synced.push(json!({
                    "library": library,
                    "references": info.objects,
                    "synced_at_ms": info.updated_at_ms,
                    "problem": problem.map(sentence),
                }));
            }
            Ok(DispatchResult {
                text: Some(text),
                data: json!({"libraries": synced}),
                source_findings: false,
                exit_code,
            })
        }
        "forget" => {
            let key = args.get_flag("key");
            if named.is_empty() && !key {
                return Err(Failure::new(
                    ErrorCode::Usage,
                    "Name the libraries whose kept copies to remove, or add --key to remove the saved key.",
                ));
            }
            let result = libraries(
                engine,
                LibrariesRequest::ForgetZoteroWeb {
                    libraries: named.clone(),
                    key,
                },
            )?;
            let mut text = String::new();
            for library in &named {
                text.push_str(&format!("Removed the kept copy of {library} from this computer.\n"));
            }
            if key {
                text.push_str("Removed your zotero.org key from this computer's password store.\n");
            }
            text.push_str("Nothing was changed on zotero.org.\n");
            Ok(done(
                text,
                json!({"forgotten": named, "key_saved": result.zotero_web_key_saved}),
            ))
        }
        _ => Err(EngineError::new(ErrorCode::Usage).into()),
    }
}

fn listing(account: &ibis_engine::ZoteroWebAccount) -> String {
    if account.libraries.is_empty() {
        return "The key reads no library. Make a key that may read your library at \
                https://www.zotero.org/settings/keys/new\n"
            .to_owned();
    }
    let mut text = String::from("The key reads:\n");
    for choice in &account.libraries {
        text.push_str(&format!(
            "  {}  {}\n",
            choice.library,
            crate::human::field(&choice.name)
        ));
    }
    text.push_str("Use one with --zotero-web, such as: ibis search tides --zotero-web ");
    text.push_str(&account.libraries[0].library.to_string());
    text.push('\n');
    text
}

#[test]
fn empty_web_library_search_names_the_web_flag() {
    use ibis_sources::zotero_local::api::{Response, TransportError};
    use ibis_sources::zotero_web::{WebCopy, WebTransport};

    struct Empty;
    impl WebTransport for Empty {
        fn get(&mut self, path: &str, _: Option<u64>) -> Result<Response, TransportError> {
            let body = match path {
                "users/475/items/top?format=versions" => b"{}",
                "users/475/collections?format=json&include=data&limit=100&start=0" => b"[]",
                _ => return Err(TransportError::Malformed),
            };
            Ok(Response {
                status: 200,
                headers: vec![
                    ("Last-Modified-Version".into(), "5".into()),
                    ("Total-Results".into(), "0".into()),
                ],
                body: body.to_vec(),
            })
        }
    }

    let mut copy = WebCopy::new(WebLibrary::User(475));
    copy.sync(&mut Empty, 1, &|| false).unwrap();
    let engine = ibis_engine::Engine::new().unwrap();
    engine.publish_library(&copy.loaded(&|| false).unwrap()).unwrap();
    let mut output = Vec::new();
    let status = crate::run_with(
        engine,
        ["ibis", "search", "tides"].map(Into::into).to_vec(),
        std::io::empty(),
        &mut output,
        std::io::sink(),
        crate::OutputMode::Plain,
    );
    let text = String::from_utf8(output).unwrap();
    assert_eq!(status, 0, "{text}");
    assert!(text.contains("--zotero-web"), "{text}");
}
