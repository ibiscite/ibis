//! Ibis in desktop Word: one-step setup (a localhost certificate this account
//! trusts, and the add-in installed in Word), its status, its removal, and the
//! pane's loopback-only HTTPS origin. One request per connection.
//!
//! The pane reads the libraries the app chose, Zotero included, through the
//! warm engine the picker shares; it holds the engine only while Word uses it.
use crate::{Backend, Defaults, Failure};
use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::system_actions::WordCopies;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, ExitCode};
use ibis_engine::word::{self as document, Problem};
use ibis_engine::{Cancellation, Engine, Method, WordStatus as Status, protocol};
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::pem::PemObject};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

#[cfg(any(target_os = "macos", windows, test))]
mod certificate;
#[cfg(any(target_os = "macos", windows, test))]
mod desktop;
pub(crate) mod gdocs;
#[cfg(any(target_os = "macos", windows))]
mod install;
pub(crate) mod picker;

const PORT: u16 = 37477;
const CERT: &str = "localhost.pem";
const KEY: &str = "localhost-key.pem";
const HEADER_LIMIT: usize = 8192;
/// The engine is let go after this long without a pane request, so the warm
/// engine can stop when nothing else uses it.
const IDLE: Duration = Duration::from_secs(120);
/// A server the app starts waits this long for an older one to let go of the port.
const BIND_WAIT: Duration = Duration::from_secs(15);

pub(super) fn command(libraries: [&Arg; 4]) -> Command {
    let insert = Command::new("insert")
        .about("Insert a live citation at the cursor in the front Word document")
        .args(libraries.map(Arg::clone))
        .arg(
            Arg::new("key")
                .value_name("KEY")
                .num_args(1..)
                .required_unless_present("with-app")
                .help("Citation keys of the references to cite"),
        )
        .arg(
            Arg::new("page")
                .long("page")
                .value_name("PAGE")
                .requires("key")
                .help("Page locator for the cited references"),
        )
        .arg(style(
            "CSL style ID or Ibis format for a document that has none yet, default APA",
        ))
        .arg(
            Arg::new("with-app")
                .long("with-app")
                .hide(true)
                .action(ArgAction::SetTrue)
                .conflicts_with("key")
                .help("Started by the picker: read its citation from standard input"),
        )
        .arg(
            Arg::new("offer-citation")
                .long("offer-citation")
                .hide(true)
                .action(ArgAction::SetTrue)
                .requires("with-app")
                .help("First write a line with the citation at the cursor, for the picker to open on"),
        )
        .arg(
            Arg::new("document")
                .long("document")
                .hide(true)
                .requires("with-app")
                .value_parser(clap::value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("window-title")
                .long("window-title")
                .hide(true)
                .requires("with-app"),
        )
        .arg(
            Arg::new("window-handle")
                .long("window-handle")
                .hide(true)
                .requires("with-app")
                .allow_negative_numbers(true)
                .value_parser(clap::value_parser!(i32)),
        );
    #[cfg(windows)]
    let insert = insert.arg(
        Arg::new("document-digest")
            .long("document-digest")
            .hide(true)
            .requires("window-handle"),
    );
    let refresh = Command::new("refresh")
        .about("Update every citation and the bibliography in the front Word document")
        .args(libraries.map(Arg::clone))
        .arg(style("Change the document's style to this CSL style ID or Ibis format"));
    #[cfg(target_os = "macos")]
    let refresh = refresh.arg(
        Arg::new("style-window")
            .long("style-window")
            .hide(true)
            .requires("style")
            .value_parser(clap::value_parser!(PathBuf)),
    );
    // Refresh and bibliography must bind to the same document as an insertion.
    let bound = |command: Command| {
        command
            .arg(
                Arg::new("document")
                    .long("document")
                    .hide(true)
                    .value_parser(clap::value_parser!(PathBuf)),
            )
            .arg(Arg::new("window-title").long("window-title").hide(true))
            .arg(
                Arg::new("window-handle")
                    .long("window-handle")
                    .hide(true)
                    .allow_negative_numbers(true)
                    .value_parser(clap::value_parser!(i32)),
            )
            .arg(
                Arg::new("document-digest")
                    .long("document-digest")
                    .hide(true)
                    .requires("window-handle"),
            )
    };
    Command::new("word")
        .about("Cite in desktop Word with the Ibis pane")
        .subcommand_required(true)
        .subcommand(
            Command::new("setup")
                .about("Set up the Ibis pane in Word: a localhost certificate this account trusts, and the add-in"),
        )
        .subcommand(Command::new("status").about("Show whether the Ibis pane is set up in Word and running"))
        .subcommand(Command::new("remove").about("Remove the Ibis pane from Word, with its certificate"))
        .subcommand(insert)
        .subcommand(
            Command::new("bibliography")
                .about("Insert the bibliography at the cursor in the front Word document")
                .args(libraries.map(Arg::clone))
                .arg(style(
                    "CSL style ID or Ibis format for a document that has none yet, default APA",
                )),
        )
        .mut_subcommand("bibliography", bound)
        .subcommand(bound(refresh))
        .subcommand(bound(
            Command::new("undo").about("Undo the last Ibis change in the front Word document"),
        ))
        .subcommand(
            Command::new("steps")
                .arg(Arg::new("front").long("front").hide(true).action(ArgAction::SetTrue))
                .hide(true)
                .about(
                    "Change a document that another program holds, one step at a time, over standard input and output",
                )
                .args(libraries.map(Arg::clone)),
        )
        .subcommand(
            Command::new("serve")
                .about("Serve the Ibis pane on 127.0.0.1:37477; the Ibis app runs this for you")
                .args(libraries.map(Arg::clone))
                .arg(
                    Arg::new("with-app")
                        .long("with-app")
                        .hide(true)
                        .action(ArgAction::SetTrue)
                        .help("Started by the app: wait for the port, and stop when standard input closes"),
                )
                .arg(
                    Arg::new("language")
                        .long("language")
                        .hide(true)
                        .value_name("TAG")
                        .help("Started by the app: word the pane in the app's interface language"),
                )
                .arg(
                    Arg::new("test-certificate")
                        .long("test-certificate")
                        .hide(true)
                        .value_parser(clap::value_parser!(PathBuf))
                        .value_name("CERTIFICATE_DIRECTORY")
                        .help("Use a test certificate from this directory"),
                ),
        )
}

fn style(help: &'static str) -> Arg {
    Arg::new("style").long("style").value_name("STYLE").help(help)
}

/// The folder under the config directory that holds the Word certificate. It is
/// not the app's settings folder; keep the name so existing certificates stay put.
const CERTIFICATE_PROFILE: &str = "com.ibiscite.ibis";

/// Where setup keeps the certificate, its key and the manifest.
fn folder() -> Result<PathBuf, Failure> {
    ibis_engine::identity::config_dir()
        .map(|root| root.join(CERTIFICATE_PROFILE).join("word"))
        .ok_or_else(|| unavailable("Ibis could not find its settings folder."))
}

pub(super) fn run(
    engine: &Engine,
    matches: &ArgMatches,
    args: &ArgMatches,
    defaults: Defaults,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<ExitCode, Failure> {
    let (name, action) = args.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
    let test_certificate = (name == "serve")
        .then(|| action.get_one::<PathBuf>("test-certificate"))
        .flatten();
    #[cfg(any(target_os = "macos", windows))]
    if name == "steps" && action.get_flag("front") {
        return front(&Libraries::new(engine, matches, defaults), input, output)
            .map_err(|p| unavailable(&p.sentence()));
    }
    if name == "steps" {
        return steps(&Libraries::new(engine, matches, defaults), input, output);
    }
    if !cfg!(any(target_os = "macos", windows)) && test_certificate.is_none() {
        return Err(Failure::new(
            ErrorCode::Usage,
            "The Word pane needs desktop Word on Mac or Windows.",
        ));
    }
    #[cfg(any(target_os = "macos", windows))]
    let json = matches.get_flag("json");
    match name {
        #[cfg(any(target_os = "macos", windows))]
        "setup" => {
            let status = install::setup(&folder()?)?;
            report(status, None, json, output)?;
            Ok(ExitCode::Ok)
        }
        #[cfg(any(target_os = "macos", windows))]
        "status" => {
            let directory = folder()?;
            let status = install::status(&directory);
            #[cfg(target_os = "macos")]
            let copies = if json {
                install::add_in_copies(&directory).map(|(manifest, targets)| WordCopies {
                    manifest: manifest.display().to_string(),
                    add_in_files: targets.iter().map(|path| path.display().to_string()).collect(),
                })
            } else {
                None
            };
            #[cfg(windows)]
            let copies = None;
            report(status, copies, json, output)?;
            Ok(ExitCode::Ok)
        }
        #[cfg(any(target_os = "macos", windows))]
        "remove" => {
            let status = install::remove(&folder()?)?;
            report(status, None, json, output)?;
            Ok(ExitCode::Ok)
        }
        #[cfg(any(target_os = "macos", windows))]
        "insert" | "bibliography" | "refresh" | "undo" => edit(engine, matches, args, defaults, json, input, output),
        "serve" => {
            // The pane is interface, so it speaks the app's language; the
            // rest of the command line stays English.
            if let Some(tag) = action.get_one::<String>("language") {
                ibis_engine::catalogue::use_language(ibis_core::contract::Language::negotiate([tag.as_str()]));
            }
            serve(
                engine,
                matches,
                action.get_flag("with-app"),
                defaults,
                test_certificate.map(PathBuf::as_path),
                input,
                output,
            )
        }
        _ => Err(EngineError::new(ErrorCode::Usage).into()),
    }
}

/// What Ibis set up for Word on this account, for uninstall and repair; none
/// where Word has no pane, or where this settings profile never set it up (its
/// Word folder holds the certificate and manifest), so another profile's or a
/// test's setup is left alone.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn setup_state() -> Option<Status> {
    folder()
        .ok()
        .filter(|folder| folder.is_dir())
        .map(|folder| install::status(&folder))
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn setup_state() -> Option<Status> {
    None
}

/// Takes the add-in and the certificate's trust out, as `ibis word remove` does.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn take_out() -> Result<(), Failure> {
    install::remove(&folder()?).map(|_| ())
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn take_out() -> Result<(), Failure> {
    Ok(())
}

/// Runs setup again, as `ibis word setup` does; the system may ask to trust the certificate.
#[cfg(any(target_os = "macos", windows))]
pub(crate) fn set_up_again() -> Result<(), Failure> {
    install::setup(&folder()?).map(|_| ())
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn set_up_again() -> Result<(), Failure> {
    Ok(())
}

/// The desktop scripts use the same reader and writer as the picker.
#[cfg(any(target_os = "macos", windows))]
fn front(libraries: &Libraries<'_>, input: &mut impl BufRead, output: &mut impl Write) -> Result<ExitCode, Problem> {
    use document::{Command, Document};
    let request: Option<(Value, document::Start)> = serde_json::from_reader(input).map_err(|_| Problem::Changed)?;
    let mut word = desktop::Word::front(None, None)?;
    let Some((shown, start)) = request else {
        serde_json::to_writer(output, &word.read()?).map_err(|_| Problem::Engine)?;
        return Ok(ExitCode::Ok);
    };
    let Some(command @ (Command::Revise(..) | Command::Transfer { .. })) = start.command else {
        return Err(Problem::Changed);
    };
    let work = |word: &mut desktop::Word| {
        document::run_shown(
            word,
            ibis_engine::FieldsApp::Word,
            command,
            &start.look,
            &mut |r, o| libraries.fields(r, o, &mut |_, _| ()),
            Some(&shown),
        )
    };
    #[cfg(windows)]
    let answer = work(&mut word)?;
    #[cfg(target_os = "macos")]
    let answer = word.writing(work)?;
    serde_json::to_writer(output, &answer).map_err(|_| Problem::Engine)?;
    Ok(ExitCode::Ok)
}

/// The app reads either a report or an offer it then answers, never both. A
/// warning goes first: an offer behind it would leave both sides waiting.
#[cfg(any(target_os = "macos", test))]
fn unless_warned<T>(
    warning: Option<String>,
    offer: Option<T>,
    output: &mut impl Write,
) -> Result<Option<T>, ibis_engine::word::Problem> {
    let Some(warning) = warning else { return Ok(offer) };
    writeln!(output, "{warning}").map_err(|_| ibis_engine::word::Problem::Changed)?;
    Ok(None)
}

#[test]
fn a_warning_about_a_stopped_write_replaces_the_offer_to_go_back() {
    let mut output = Vec::new();
    assert_eq!(unless_warned(None, Some(1), &mut output).unwrap(), Some(1));
    assert!(output.is_empty());
    let warned = unless_warned(Some("Check it.".into()), Some(1), &mut output).unwrap();
    assert_eq!((warned, output.as_slice()), (None, b"Check it.\n".as_slice()));
}

/// One JSON message on each line, as the pane sends them, and one answer.
fn steps(libraries: &Libraries<'_>, input: &mut impl BufRead, output: &mut impl Write) -> Result<ExitCode, Failure> {
    let bad = || EngineError::new(ErrorCode::BadInput);
    for line in input.lines() {
        let message = serde_json::from_str(&line.map_err(|_| bad())?).map_err(|_| bad())?;
        let answer = libraries.turn(message).ok_or_else(bad)?;
        serde_json::to_writer(&mut *output, &answer)
            .map_err(io::Error::from)
            .and_then(|()| writeln!(output))
            .and_then(|()| output.flush())
            .map_err(|_| unavailable("Ibis could not write to the terminal."))?;
    }
    Ok(ExitCode::Ok)
}

/// One line before preview. The citation is opaque to the app, the style is a CSL id.
#[cfg(any(target_os = "macos", windows))]
fn offer(
    here: Option<&ibis_engine::Asked>,
    style: Option<String>,
    read_failed: bool,
    output: &mut impl Write,
) -> Result<(), Failure> {
    let citation = here.and_then(|asked| serde_json::to_string(asked).ok());
    let mut line = json!({});
    if read_failed {
        line["unavailable"] = json!(true);
    }
    if let Some(citation) = citation {
        line["citation"] = json!(citation);
    }
    if let Some(style) = style {
        line["style"] = json!(style);
    }
    writeln!(output, "{line}")
        .and_then(|()| output.flush())
        .map_err(|_| unavailable("Ibis could not write to the terminal."))
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn preview_distinguishes_a_style_at_an_empty_caret_from_a_failed_read() {
    let mut line = Vec::new();
    assert!(offer(None, Some("ieee".into()), false, &mut line).is_ok());
    assert_eq!(line.as_slice(), b"{\"style\":\"ieee\"}\n");
    line.clear();
    assert!(offer(None, None, true, &mut line).is_ok());
    assert_eq!(line.as_slice(), b"{\"unavailable\":true}\n");
}

fn names_library(matches: &ArgMatches) -> bool {
    matches.get_flag("app-libraries") || names_source(matches)
}

pub(crate) fn names_source(matches: &ArgMatches) -> bool {
    !crate::source_arguments(matches).is_empty()
        || !crate::source_values::<ibis_engine::settings::WebLibrary>(matches, "zotero-web").is_empty()
}

#[cfg(any(test, target_os = "macos", windows))]
fn refresh_command(matches: &ArgMatches) -> document::Command {
    if names_library(matches) {
        document::Command::RefreshFromLibrary
    } else {
        document::Command::Refresh
    }
}

/// What a refresh did. One that wrote nothing says so, and where its details came from.
#[cfg(any(test, target_os = "macos", windows))]
fn refreshed(written: usize, restyle: bool, from_library: bool) -> &'static str {
    match (written > 0 || restyle, from_library) {
        (true, _) => "Updated the document.",
        (false, true) => "Nothing changed.",
        (false, false) => "Nothing changed. Citations keep the details saved in the document.",
    }
}

#[cfg(any(target_os = "macos", windows))]
fn held_words(left: &[document::Left]) -> Vec<String> {
    use document::HeldBy;
    let mut counts = std::collections::BTreeMap::new();
    for field in left {
        if field.kept.reason != ibis_engine::KeptReason::Held {
            continue;
        }
        let key = match field.cause {
            Some(HeldBy::Comment) => "word-pane-kept-comment",
            Some(HeldBy::Revision) => "word-pane-kept-revision",
            Some(HeldBy::Picture) => "word-pane-kept-picture",
            Some(HeldBy::Note) => "word-pane-kept-note",
            Some(HeldBy::Unplaced) => continue, // Named by Word::notice.
            None => "word-pane-kept-held",
        };
        *counts.entry(key).or_insert(0usize) += 1;
    }
    counts
        .into_iter()
        .map(|(key, count)| ibis_engine::catalogue::say(None, key, &[("count", &count.to_string())]))
        .collect()
}

/// Edits the front Word document: a citation or bibliography at the cursor,
/// or every field brought up to date. The picker runs `insert --with-app`
/// with the resolved citation it granted.
#[cfg(any(target_os = "macos", windows))]
fn edit(
    engine: &Engine,
    matches: &ArgMatches,
    args: &ArgMatches,
    defaults: Defaults,
    json: bool,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<ExitCode, Failure> {
    use document::{Command, Look, Outcome};
    let (name, action) = args.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
    use ibis_core::contract::picker::WordInsertion;
    use ibis_core::contract::{Locator, LocatorTerm};
    use ibis_engine::{FieldCite, request::ItemSelector};
    let mut style = action.try_get_one::<String>("style").ok().flatten().cloned();
    let with_app = name == "insert" && action.get_flag("with-app");
    let offered = with_app && action.get_flag("offer-citation");
    let target = action.get_one::<PathBuf>("document");
    #[cfg(target_os = "macos")]
    let style_window = (name == "refresh")
        .then(|| action.get_one::<PathBuf>("style-window"))
        .flatten();
    #[cfg(target_os = "macos")]
    let mut word = desktop::Word::front(
        target.map(PathBuf::as_path),
        action.get_one::<String>("window-title").map(String::as_str),
    );
    // Capture once, before reading the picker's reply. A failed opening must
    // never be retried against wherever the cursor happens to be on Return.
    #[cfg(target_os = "macos")]
    if name == "insert" {
        word = word.and_then(|mut word| {
            word.read_ahead(offered)?;
            Ok(word)
        });
    }
    // Kept for the same reason: this Word took the place, and only it may write there.
    #[cfg(windows)]
    let mut opened = None;
    let command = match name {
        "insert" if with_app => {
            let mut text = String::new();
            #[cfg(windows)]
            let mut offer_made = None;
            if offered {
                #[cfg(target_os = "macos")]
                let (here, document_style) = word.as_ref().map(desktop::Word::offer).unwrap_or_default();
                #[cfg(windows)]
                let (here, document_style) = {
                    let window = action.get_one::<i32>("window-handle").copied();
                    let digest = action.get_one::<String>("document-digest").cloned();
                    let read = window
                        .filter(|window| *window != 0)
                        .ok_or(Problem::NoDocument)
                        .and_then(|window| desktop::Word::front(Some(window), digest))
                        .and_then(|mut word| Ok((word.offer()?, word)));
                    let (offer, word) = match read {
                        Ok((offer, word)) => (offer, Ok(word)),
                        Err(problem) => ((None, None), Err(problem)),
                    };
                    opened = Some(word);
                    offer
                };
                #[cfg(target_os = "macos")]
                let unavailable = word.is_err();
                #[cfg(windows)]
                let unavailable = false;
                offer(here.as_ref(), document_style, unavailable, output)?;
                #[cfg(windows)]
                {
                    offer_made = here;
                }
            }
            input
                .read_to_string(&mut text)
                .map_err(|_| EngineError::new(ErrorCode::Usage))?;
            let citation: ibis_core::contract::picker::PickerWordCitation =
                serde_json::from_str(&text).map_err(|_| EngineError::new(ErrorCode::Usage))?;
            style = Some(citation.style);
            match citation.change {
                Some(change) => {
                    let change: ibis_engine::Corrected =
                        serde_json::from_str(&change).map_err(|_| EngineError::new(ErrorCode::Usage))?;
                    #[cfg(target_os = "macos")]
                    if let Ok(opened) = &word
                        && opened.offer().0.as_ref() != Some(&change.asked)
                    {
                        word = Err(Problem::Changed);
                    }
                    #[cfg(windows)]
                    if offered && offer_made.as_ref() != Some(&change.asked) {
                        opened = Some(Err(Problem::Changed));
                    }
                    Command::Correct(change)
                }
                None => Command::InsertResolved(citation.references),
            }
        }
        "insert" => {
            let locator = action
                .get_one::<String>("page")
                .map(|page| page.trim())
                .filter(|page| !page.is_empty())
                .map(|page| Locator {
                    term: LocatorTerm::Page,
                    value: page.to_owned(),
                });
            Command::Insert(
                action
                    .get_many::<String>("key")
                    .into_iter()
                    .flatten()
                    .map(|key| FieldCite {
                        item: ItemSelector::Key(key.clone()),
                        record: None,
                        locator: locator.clone(),
                        prefix: String::new(),
                        suffix: String::new(),
                        suppress_author: false,
                    })
                    .collect(),
            )
        }
        "bibliography" => Command::Bibliography,
        "undo" => Command::Undo,
        _ => refresh_command(matches),
    };
    // An Ibis format id, as the picker sends it, names its CSL style.
    let style = style.map(
        |style| match ibis_engine::outputs::find(&style).map(|format| format.into_owned().output) {
            Some(ibis_core::contract::OutputSpec::Csl { style }) => style,
            _ => style,
        },
    );
    let restyle = name == "refresh" && style.is_some();
    let from_library = matches!(command, Command::RefreshFromLibrary);
    // A new document takes APA, as the help says; one with a style keeps it.
    let style = style.or_else(|| (name != "refresh").then(|| "apa".to_owned()));
    let libraries = Libraries::new(engine, matches, defaults);
    if matches!(command, Command::RefreshFromLibrary) && names_source(matches) {
        // Surface the source's own error before opening the Word session.
        libraries.prepare()?;
    }
    if name == "insert" && !with_app {
        let keys: Vec<String> = action
            .get_many::<String>("key")
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        libraries.check_keys(&keys)?;
    }
    let mut fields = |request: &ibis_engine::FieldsRequest, options| libraries.fields(request, options, &mut |_, _| ());
    #[cfg(windows)]
    let word = if let Some(word) = opened {
        word
    } else if target.is_none() {
        let handle = action.get_one::<i32>("window-handle").copied();
        match handle {
            Some(0) => Err(Problem::NoDocument),
            None if with_app => Err(Problem::NoDocument),
            expected => {
                let digest = action.get_one::<String>("document-digest");
                desktop::Word::front(expected, digest.cloned())
            }
        }
    } else {
        Err(Problem::NoDocument)
    };
    #[cfg(target_os = "macos")]
    let mut dismissed = false;
    let outcome = match word.and_then(|mut word| {
        #[cfg(target_os = "macos")]
        if let Some(path) = style_window
            && !from_library
            && !json
            && let Some(style) = &style
        {
            let (outcome, offer) = word.writing(|word| document::restyle(word, path, style, &mut fields))?;
            if let Some(offer) = unless_warned(word.notice(), offer, output)? {
                // The picker's private pipe: one record separator offers a
                // return. Only an explicit click sends R. EOF dismisses it.
                if output.write_all(b"\x1e").and_then(|()| output.flush()).is_err() {
                    return Ok(outcome);
                }
                let mut choice = [0];
                if input.read_exact(&mut choice).is_ok() && choice == *b"R" {
                    return word.writing(|word| offer.apply(word, &mut fields));
                }
                dismissed = true;
            }
            return Ok(outcome);
        }
        let look = Look::new(style.as_deref(), restyle);
        let run =
            |word: &mut desktop::Word| document::run(word, ibis_engine::FieldsApp::Word, command, &look, &mut fields);
        #[cfg(windows)]
        return run(&mut word);
        #[cfg(target_os = "macos")]
        {
            let result = word.writing(run);
            if let Some(message) = word.notice() {
                if let Ok(mut outcome) = result {
                    outcome.warning = Some(match outcome.warning {
                        Some(old) => format!("{message} {old}"),
                        None => message,
                    });
                    return Ok(outcome);
                }
                eprintln!("{message}");
            }
            result
        }
    }) {
        // The app puts what happened, unread, in the picker's receipt.
        result if with_app => {
            let result = result.map(|mut outcome| {
                for message in held_words(&outcome.left) {
                    outcome.warning = Some(match outcome.warning {
                        Some(old) => format!("{old} {message}"),
                        None => message,
                    });
                }
                outcome
            });
            let (insertion, code) = match result {
                Ok(Outcome {
                    warning: Some(warning),
                    stale,
                    ..
                }) => {
                    // Both name something to settle, so both are said.
                    let message = stale.into_iter().fold(warning, |said, more| format!("{said} {more}"));
                    (WordInsertion::WrittenWithWarning { message }, ExitCode::Ok)
                }
                Ok(Outcome {
                    edited, held, stale, ..
                }) => {
                    let edited = edited + held;
                    (WordInsertion::Written { edited, stale }, ExitCode::Ok)
                }
                Err(problem) => (problem.insertion(), ExitCode::Findings),
            };
            serde_json::to_writer(&mut *output, &insertion)
                .map_err(std::io::Error::from)
                .and_then(|()| writeln!(output))
                .and_then(|()| output.flush())
                .map_err(|_| unavailable("Ibis could not write to the terminal."))?;
            return Ok(code);
        }
        outcome => outcome.map_err(|problem| unavailable(&problem.sentence()))?,
    };
    #[cfg(target_os = "macos")]
    if dismissed {
        return Ok(ExitCode::Ok);
    }
    let written = if json {
        serde_json::to_string(&outcome)
            .map_err(|_| EngineError::new(ErrorCode::Internal))
            .map(|line| writeln!(output, "{line}"))?
    } else if name == "undo" {
        writeln!(output, "{}", outcome.warning.unwrap_or_default())
    } else {
        let Outcome {
            written,
            kept,
            style_back,
            held,
            left,
            unresolved,
            outdated,
            tracked,
            warning,
            stale,
            ..
        } = outcome;
        let done = match name {
            "insert" => "Inserted the citation.",
            "bibliography" => "Inserted the bibliography.",
            _ => refreshed(written, restyle, from_library),
        };
        writeln!(output, "{done}").and_then(|()| {
            if outdated {
                writeln!(
                    output,
                    "Could not read the library. Kept the document's reference details."
                )?;
            }
            // Each line names something else to settle, so none hides another.
            if let Some(unresolved) = unresolved {
                writeln!(output, "{unresolved}")?;
            }
            if let Some(warning) = warning {
                writeln!(output, "{warning}")?;
            }
            if let Some(stale) = stale {
                writeln!(output, "{stale}")?;
            }
            if restyle && tracked {
                writeln!(output, "Track Changes doesn't show this.")?;
            }
            for message in held_words(&left) {
                writeln!(output, "{message}")?;
            }
            let kept = kept - held;
            if kept > 0 {
                writeln!(output, "Left {kept} field(s) as they were: edited by hand.")?;
            }
            if let Some(back) = style_back {
                writeln!(output, "{back}")?;
            }
            Ok(())
        })
    };
    written
        .and_then(|()| output.flush())
        .map_err(|_| unavailable("Ibis could not write to the terminal."))?;
    Ok(ExitCode::Ok)
}

#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
fn report(status: Status, copies: Option<WordCopies>, json: bool, output: &mut impl Write) -> Result<(), Failure> {
    let written = if json {
        let value = serde_json::to_string(&ibis_engine::WordReport {
            details: status,
            state: status.state(),
            ready: status.ready(),
            copies,
        })
        .map_err(|_| EngineError::new(ErrorCode::Internal))?;
        writeln!(output, "{value}")
    } else {
        let yes = |done: bool| if done { "yes" } else { "no" };
        writeln!(
            output,
            "Word on this computer: {}\nCertificate: {}\nTrusted by this account: {}\nAdd-in in Word: {}\nPane server running: {}",
            yes(status.word),
            yes(status.certificate),
            yes(status.trusted),
            yes(status.add_in),
            yes(status.serving),
        )
        .and_then(|()| match (status.configured(), status.word) {
            (true, _) => writeln!(
                output,
                "Restart Word if it is open, then click Ibis on the Home tab. If it isn't there, open it once from Add-ins > Developer Add-ins."
            ),
            (false, false) => writeln!(output, "Install Word, open it once, then run ibis word setup."),
            (false, true) => writeln!(output, "Run ibis word setup to finish."),
        })
    };
    written
        .and_then(|()| output.flush())
        .map_err(|_| unavailable("Ibis could not write to the terminal."))
}

/// The lock a pane server holds while it serves, beside the setup lock, so
/// status can tell Ibis on the port from another program.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
fn serve_lock(directory: &Path) -> Option<std::fs::File> {
    ibis_os::atomic_file::open_private(&directory.parent()?.join("word-serve.lock")).ok()
}

/// Whether an Ibis pane server holds the port; one Ibis cannot check counts.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
fn ibis_serves(directory: &Path) -> bool {
    serve_lock(directory).is_none_or(|lock| lock.try_lock().is_err())
}

/// Whether something already answers on the pane's port.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
fn serving() -> bool {
    TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, PORT)),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// The libraries the pane searches and cites from: the ones named on the
/// command line, or the app's, through the warm engine when there is one.
/// They are reopened when the app's library choice changes, and let go after
/// a quiet spell so the warm engine can stop.
pub(crate) struct Libraries<'a> {
    engine: &'a Engine,
    matches: Option<&'a ArgMatches>,
    defaults: Defaults,
    open: Mutex<Option<Opened<'a>>>,
    shells: picker::Shells,
    exchanges: document::Exchanges,
    /// What the pane shows with every request; see [`pane_key`].
    pane_key: String,
}

struct Opened<'a> {
    backend: Backend<'a>,
    settings: Option<SystemTime>,
    used: Instant,
}

/// When the app's settings file last changed, so a new library choice reopens.
fn settings_stamp() -> Option<SystemTime> {
    std::fs::metadata(settings_file()?)
        .and_then(|file| file.modified())
        .ok()
}

/// The person's library with what its source says now, or nothing when the
/// source cannot answer in time. The panes give up on a request after 20
/// seconds, so half of that is left for the document.
fn current_library() -> Option<Engine> {
    let settings = settings_file()?;
    let cancel = Cancellation::default();
    let stop = cancel.clone();
    let (send, read) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(
            Engine::new().and_then(|engine| ibis_engine::picker::connection::current_library(engine, &settings, &stop)),
        );
    });
    let answer = read.recv_timeout(Duration::from_secs(10));
    cancel.cancel();
    match answer {
        Ok(Ok(library)) => return Some(library),
        Ok(Err(failure)) => eprintln!("ibis: the linked library could not be read ({:?})", failure.code),
        Err(_) => eprintln!("ibis: the linked library did not answer in time"),
    }
    None
}

pub(crate) fn document_default() -> String {
    settings_file()
        .and_then(|path| {
            let loaded = ibis_engine::settings::load(&path);
            Some(ibis_engine::outputs::document_style(loaded.cites().ok()?))
        })
        .unwrap_or_else(|| ibis_engine::outputs::DEFAULT_STYLE.to_owned())
}

fn settings_file() -> Option<PathBuf> {
    let root = ibis_engine::identity::config_dir()?;
    Some(root.join(ibis_engine::settings::PROFILE).join("settings.json"))
}

impl<'a> Libraries<'a> {
    /// Only what `engine` already holds: for tests.
    #[cfg(test)]
    pub(crate) fn local(engine: &'a Engine) -> Self {
        Self {
            engine,
            matches: None,
            defaults: Defaults::None,
            open: Mutex::new(None),
            shells: picker::Shells::new(None),
            exchanges: document::Exchanges::default(),
            pane_key: String::new(),
        }
    }

    pub(crate) fn new(engine: &'a Engine, matches: &'a ArgMatches, defaults: Defaults) -> Self {
        Self {
            engine,
            matches: Some(matches),
            defaults,
            open: Mutex::new(None),
            shells: picker::Shells::new(None),
            exchanges: document::Exchanges::new(settings_file()),
            pane_key: String::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Opened<'a>>> {
        self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn opened(&self) -> Result<Opened<'a>, Failure> {
        let mut settings = settings_stamp();
        let mut backend = Backend::new(self.engine, self.defaults == Defaults::App);
        if let Some(matches) = self.matches
            && let Err(failure) = crate::open_libraries(&backend, matches, "word", self.defaults)
        {
            if self.defaults != Defaults::App || names_library(matches) {
                return Err(failure);
            }
            // A library that can't be read must never stop a document that
            // carries its own details. With no stamp the next request tries again.
            backend = Backend::Local(self.engine);
            settings = None;
        }
        Ok(Opened {
            backend,
            settings,
            used: Instant::now(),
        })
    }

    /// Open now, so a library that cannot be read is reported at startup.
    fn prepare(&self) -> Result<(), Failure> {
        let opened = self.opened()?;
        *self.lock() = Some(opened);
        Ok(())
    }

    /// Names the first key no library gives, as `ibis cite` does, before
    /// Word is touched.
    #[cfg(any(target_os = "macos", windows))]
    fn check_keys(&self, keys: &[String]) -> Result<(), Failure> {
        use ibis_engine::request::{ItemSelector, ShowRequest};
        let Some(matches) = self.matches else {
            return Ok(());
        };
        let mut open = self.lock();
        if open.is_none() {
            *open = Some(self.opened()?);
        }
        let Some(opened) = open.as_ref() else {
            return Ok(());
        };
        for key in keys {
            let item = ItemSelector::Key(key.clone());
            if let Err(error) = opened.backend.show(&ShowRequest { item }) {
                let any = opened
                    .backend
                    .libraries()
                    .is_ok_and(|result| !result.libraries.is_empty());
                return Err(crate::key_failure(&opened.backend, matches, key, error, any));
            }
        }
        Ok(())
    }

    /// Whether the last answer came without any library: none is chosen, or it can't be read.
    pub(crate) fn none_open(&self) -> bool {
        let open = self.lock();
        let Some(opened) = open.as_ref() else { return false };
        opened
            .backend
            .libraries()
            .is_ok_and(|result| result.libraries.is_empty())
    }

    /// Let the warm engine go after a quiet spell. Libraries opened in this
    /// process stay, since they belong to its own engine.
    fn release_idle(&self) {
        self.shells.release_idle(picker::IDLE);
        let mut open = self.lock();
        if open
            .as_ref()
            .is_some_and(|opened| matches!(opened.backend, Backend::Remote(_)) && opened.used.elapsed() >= IDLE)
        {
            *open = None;
        }
    }

    /// The next step of a change in a document that another program holds.
    pub(crate) fn turn(&self, message: document::Message) -> Option<document::Answer> {
        self.exchanges.turn(message, &mut |request, options| {
            self.fields(request, options, &mut |_, _| ())
        })
    }

    /// Picker grants carry the app's stable IDs, not the provider handles
    /// exposed by the command line. Read a fresh committed view only on
    /// explicit refresh, never for a named source. `moved` hears how far it is.
    pub(crate) fn fields(
        &self,
        request: &ibis_engine::FieldsRequest,
        options: Option<ibis_engine::DocumentOptions>,
        moved: &mut dyn FnMut(u32, u32),
    ) -> Result<ibis_engine::FieldsResult, Problem> {
        let started = crate::mcp::operation_start();
        let answer = self.write_fields(request, options, moved);
        crate::mcp::operation_status(started, "word", "engine");
        answer
    }

    fn write_fields(
        &self,
        request: &ibis_engine::FieldsRequest,
        options: Option<ibis_engine::DocumentOptions>,
        moved: &mut dyn FnMut(u32, u32),
    ) -> Result<ibis_engine::FieldsResult, Problem> {
        let cancel = Cancellation::default();
        let own = request.current_library
            && self.defaults == Defaults::App
            && self.matches.is_some_and(|args| !names_source(args));
        let answer = if own {
            match current_library() {
                Some(library) => library.document_fields_moving(request, &cancel, moved),
                None => self.engine.embedded_fields(request, &cancel, moved),
            }
        } else if request.needs_library() {
            let data = self
                .call(&json!({ "method": "fields", "params": request }))
                .map_err(|_| Problem::Engine)?;
            return serde_json::from_value(data).map_err(|_| Problem::Engine);
        } else {
            self.engine
                .document_fields_with_options(request, options, &cancel, moved)
        };
        answer.map_err(|_| Problem::Engine)
    }

    pub(crate) fn call(&self, call: &Value) -> Result<Value, Refusal> {
        let mut open = self.lock();
        // Only the method row can permit a repeat after a lost reply.
        let repeatable = call["method"]
            .as_str()
            .and_then(|name| Method::parse(name).ok())
            .is_some_and(Method::repeatable);
        for attempt in 0..2 {
            let stale = open
                .as_ref()
                .is_none_or(|opened| self.matches.is_some() && opened.settings != settings_stamp());
            if stale || attempt > 0 {
                *open = None;
                *open = Some(
                    self.opened()
                        .map_err(|_| refuse("503 Service Unavailable", "library"))?,
                );
            }
            let Some(opened) = open.as_mut() else {
                return Err(refuse("503 Service Unavailable", "library"));
            };
            opened.used = Instant::now();
            match opened.backend.reply(Method::Call, call, &Cancellation::default()) {
                Ok(reply) => {
                    return serde_json::to_value(reply.data).map_err(|_| refuse("500 Internal Server Error", "reply"));
                }
                // The pane names why a lookup failed, so it can say what to do.
                Err(EngineError {
                    reason: Some(ErrorReason::OnlineActionsOff),
                    ..
                }) => {
                    return Err(refuse(BAD, "online-off"));
                }
                Err(EngineError {
                    reason: Some(ErrorReason::OnlineNotFound),
                    ..
                }) => {
                    return Err(refuse(BAD, "online-not-found"));
                }
                Err(EngineError {
                    reason:
                        Some(
                            ErrorReason::OnlineService
                            | ErrorReason::OnlineOffline
                            | ErrorReason::OnlineLimited
                            | ErrorReason::OnlineInput,
                        ),
                    ..
                }) => {
                    return Err(refuse(BAD, "online-service"));
                }
                Err(error) if error.code == ErrorCode::TimedOut => {
                    *open = None;
                    return Err(refuse("504 Gateway Timeout", "timed-out"));
                }
                Err(error) if repeatable && error.code == ErrorCode::SourceUnavailable && attempt == 0 => {}
                Err(error) => {
                    eprintln!("ibis word: the engine refused a request ({:?})", error.code);
                    return Err(refuse(BAD, "engine-request"));
                }
            }
        }
        Err(refuse("503 Service Unavailable", "engine"))
    }
}

/// Serves the pane from the folder setup made, or from `test_certificate`.
fn serve(
    engine: &Engine,
    matches: &ArgMatches,
    with_app: bool,
    defaults: Defaults,
    test_certificate: Option<&Path>,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<ExitCode, Failure> {
    let own = test_certificate.is_none();
    let directory = match test_certificate {
        Some(directory) => directory.to_owned(),
        None => folder()?,
    };
    let directory = directory.as_path();
    let tls = match tls(directory) {
        Ok(tls) => tls,
        // The app starts the server whether or not Word is set up.
        Err(_) if with_app => return serve_status(output, "unavailable"),
        Err(_) => {
            return Err(unavailable(
                "Ibis could not load its Word certificate and key. Run ibis word setup first.",
            ));
        }
    };
    let mut libraries = Libraries::new(engine, matches, defaults);
    libraries.pane_key = pane_key(directory)?;
    if let Err(failure) = libraries.prepare() {
        // The app's server keeps running: the pane says what to choose.
        if !with_app {
            return Err(failure);
        }
    }
    let deadline = Instant::now() + if with_app { BIND_WAIT } else { Duration::ZERO };
    let listener = loop {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)) {
            Ok(listener) => break listener,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(250)),
            // Another server already serves the pane.
            Err(_) if with_app => return serve_status(output, "busy"),
            Err(_) => {
                return Err(unavailable(
                    "Ibis could not open localhost port 37477. Is the Ibis app serving Word already?",
                ));
            }
        }
    };
    // Held while this server runs, so status can tell Ibis on the port from
    // another program. Taken only once the port is Ibis's.
    let _serving = own
        .then(|| serve_lock(directory))
        .flatten()
        .filter(|lock| lock.try_lock().is_ok());
    if with_app {
        serve_status(output, "ready")?;
    } else {
        writeln!(
            output,
            "Ibis for Word is serving https://localhost:{PORT}/taskpane.html"
        )
        .and_then(|()| output.flush())
        .map_err(|_| unavailable("Ibis could not write to the terminal."))?;
    }
    std::thread::scope(|scope| {
        scope.spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(15));
                libraries.release_idle();
            }
        });
        // Each active pane may have one library change request outstanding.
        // Keep the ordinary request workers available even when all do.
        for _ in 0..(4 + picker::MOST) {
            scope.spawn(|| listen(&listener, &libraries, &tls));
        }
        if with_app {
            // The app holds this pipe open while it runs; the server stops with
            // it. The caller already holds standard input's lock, so this reads
            // the reader it was given rather than locking it again.
            let _ = std::io::copy(input, &mut std::io::sink());
            std::process::exit(0);
        }
    });
    Ok(ExitCode::Ok)
}

fn serve_status(output: &mut impl Write, status: &str) -> Result<ExitCode, Failure> {
    protocol::write_frame(output, &json!(status))
        .map_err(|_| unavailable("Ibis could not report the Word server’s status."))?;
    Ok(ExitCode::Ok)
}

fn unavailable(message: &str) -> Failure {
    Failure::new(ErrorCode::SourceUnavailable, message)
}

/// What tells the pane from another program on this computer. Only the add-in's
/// manifest names it, in the pane's address, and only this person can read
/// that. It follows the certificate's private key, so both change together.
fn pane_key(directory: &Path) -> Result<String, Failure> {
    let mut key = std::fs::read(directory.join(KEY))
        .map_err(|_| unavailable("Ibis could not load its Word certificate and key. Run ibis word setup first."))?;
    key.extend_from_slice(b"ibis word pane");
    Ok(ibis_core::contract::Fingerprint::of_bytes(&key).as_str().to_owned())
}

fn tls(directory: &Path) -> io::Result<Arc<ServerConfig>> {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let certificate = CertificateDer::from_pem_file(directory.join(CERT)).map_err(io::Error::other)?;
    let key = PrivateKeyDer::from_pem_file(directory.join(KEY)).map_err(io::Error::other)?;
    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .map_err(io::Error::other)?;
    Ok(Arc::new(config))
}

/// The next connection. One that fails, or a moment without file handles, ends no worker.
fn accept(listener: &TcpListener) -> TcpStream {
    loop {
        match listener.accept() {
            Ok((socket, _)) => return socket,
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn listen(listener: &TcpListener, libraries: &Libraries<'_>, tls: &Arc<ServerConfig>) {
    loop {
        let _ = connection(accept(listener), PORT, libraries, tls);
    }
}

/// A fixed per-connection read deadline also covers clients that send bytes slowly.
struct Socket {
    stream: TcpStream,
    deadline: Instant,
}

impl Read for Socket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.read(bytes)
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

fn connection(socket: TcpStream, port: u16, libraries: &Libraries<'_>, tls: &Arc<ServerConfig>) -> io::Result<()> {
    use std::io::BufReader;
    socket.set_write_timeout(Some(Duration::from_secs(3)))?;
    let socket = Socket {
        stream: socket,
        deadline: Instant::now() + Duration::from_secs(5),
    };
    let tls = ServerConnection::new(Arc::clone(tls)).map_err(io::Error::other)?;
    let mut stream = BufReader::new(StreamOwned::new(tls, socket));
    let mut changes = None;
    let response = response(&mut stream, port, libraries, &mut changes);
    let output = stream.get_mut();
    match response {
        Ok(Some((kind, body))) => send(output, "200 OK", kind, &body)?,
        Ok(None) => {
            if let Some(changes) = changes {
                picker::stream(output, changes, "Cross-Origin-Resource-Policy: same-origin\r\n", || {
                    true
                })?;
            } else {
                return Ok(());
            }
        }
        Err(refused) => {
            send(
                output,
                refused.status,
                "application/json",
                &serde_json::to_vec(&json!({"ok":false,"error":refused.kind}))?,
            )?;
        }
    }
    output.conn.send_close_notify();
    output.flush()
}

fn send(output: &mut impl Write, status: &str, kind: &str, body: &[u8]) -> io::Result<()> {
    // Word's Add-ins list and ribbon load the manifest's PNG icons from
    // another origin and keep a copy; with same-origin or no-store they fall
    // back to a generic icon. The icons are public brand marks.
    let (cache, resource) = if kind == "image/png" {
        ("max-age=86400", "cross-origin")
    } else {
        ("no-store", "same-origin")
    };
    // Show Page puts a drawn PDF page in the pane as a data: image.
    // With no-referrer, a browser sends the pane's own requests as
    // `Origin: null`, which this server refuses.
    write!(
        output,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
        Connection: close\r\nCache-Control: {cache}\r\nX-Content-Type-Options: nosniff\r\n\
        Cross-Origin-Resource-Policy: {resource}\r\nReferrer-Policy: same-origin\r\n\
        Content-Security-Policy: default-src 'self'; script-src 'self' https://appsforoffice.microsoft.com; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'; object-src 'none'; base-uri 'none'\r\n\r\n",
        body.len()
    )?;
    output.write_all(body)
}

pub struct Refusal {
    status: &'static str,
    kind: &'static str,
}

fn refuse(status: &'static str, kind: &'static str) -> Refusal {
    Refusal { status, kind }
}

const BAD: &str = "400 Bad Request";
const FORBIDDEN: &str = "403 Forbidden";
type Response = (&'static str, std::borrow::Cow<'static, [u8]>);

fn read_head(reader: &mut impl io::BufRead) -> Result<Option<Vec<u8>>, Refusal> {
    let mut head = Vec::new();
    let mut limited = reader.take(HEADER_LIMIT as u64);
    while !head.ends_with(b"\r\n\r\n") {
        let read = limited
            .read_until(b'\n', &mut head)
            .map_err(|_| refuse(BAD, "transport"))?;
        if read == 0 {
            return if head.is_empty() {
                Ok(None)
            } else {
                Err(refuse(BAD, "headers"))
            };
        }
    }
    Ok(Some(head))
}

fn only<'a>(request: &httparse::Request<'_, 'a>, name: &str) -> Option<&'a [u8]> {
    let mut values = request
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case(name));
    let value = values.next()?.value;
    values.next().is_none().then_some(value)
}

/// A document sends all its citations at once.
const MAX_DOCUMENT_BYTES: usize = protocol::MAX_RESPONSE_BYTES;

fn json_body(
    reader: &mut impl io::BufRead,
    request: &httparse::Request<'_, '_>,
    limit: usize,
) -> Result<Value, Refusal> {
    if !only(request, "content-type").is_some_and(|kind| kind.eq_ignore_ascii_case(b"application/json")) {
        return Err(refuse("415 Unsupported Media Type", "content-type"));
    }
    if request
        .headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case("transfer-encoding"))
    {
        return Err(refuse(BAD, "framing"));
    }
    let length = only(request, "content-length")
        .filter(|value| !value.is_empty() && value.iter().all(u8::is_ascii_digit))
        .ok_or_else(|| refuse(BAD, "framing"))?;
    let length = std::str::from_utf8(length)
        .ok()
        .and_then(|len| len.parse::<usize>().ok())
        .filter(|&len| len <= limit)
        .ok_or_else(|| refuse("413 Content Too Large", "size"))?;
    let mut body = vec![0; length];
    reader.read_exact(&mut body).map_err(|_| refuse(BAD, "transport"))?;
    protocol::parse_json_with_limit(&body, limit).map_err(|_| refuse(BAD, "json"))
}

fn pane_call(libraries: &Libraries<'_>, call: &Value) -> Result<Value, Refusal> {
    let data = match call.get("method").and_then(Value::as_str) {
        Some("fields") => {
            let request: ibis_engine::FieldsRequest =
                serde_json::from_value(call["params"].clone()).map_err(|_| refuse(BAD, "engine-request"))?;
            let answer = libraries
                .fields(&request, None, &mut |_, _| ())
                .map_err(|_| refuse(BAD, "engine-request"))?;
            serde_json::to_value(answer).map_err(|_| refuse(BAD, "reply"))?
        }
        // A change to the document, step by step.
        Some("edit") => {
            let message = serde_json::from_value(call["params"].clone()).map_err(|_| refuse(BAD, "engine-request"))?;
            let answer = libraries.turn(message).ok_or_else(|| refuse(BAD, "engine-request"))?;
            serde_json::to_value(answer).map_err(|_| refuse(BAD, "reply"))?
        }
        Some("field-review") => {
            let request: ibis_engine::ReviewRequest =
                serde_json::from_value(call["params"].clone()).map_err(|_| refuse(BAD, "engine-request"))?;
            let started = crate::mcp::operation_start();
            let review = request.answer();
            crate::mcp::operation_status(started, "word", "field-review");
            json!(review)
        }
        Some("placement") => {
            let request = serde_json::from_value(call["params"].clone()).map_err(|_| refuse(BAD, "engine-request"))?;
            serde_json::to_value(ibis_engine::plan_placement(request)).map_err(|_| refuse(BAD, "reply"))?
        }
        // What the pane reads: never a method that writes files or settings.
        Some(name) if ibis_engine::Method::parse(name).is_ok_and(ibis_engine::Method::word_pane) => {
            let mut data = libraries.call(call)?;
            if name == "styles" {
                data["installed"] = json!(
                    ibis_engine::outputs::installed_styles()
                        .into_iter()
                        .map(|style| json!({"id":style.id, "title":style.name}))
                        .collect::<Vec<_>>()
                );
                data["defaultStyle"] = json!(document_default());
            }
            data
        }
        // The pane's picker session: the same turns as the desktop pickers.
        Some("picker") => libraries
            .shells
            .call(&call["params"])
            .ok_or_else(|| refuse("503 Service Unavailable", "picker"))?,
        _ => return Err(refuse(FORBIDDEN, "rpc-method")),
    };
    Ok(data)
}

fn response(
    reader: &mut impl io::BufRead,
    port: u16,
    libraries: &Libraries<'_>,
    changes: &mut Option<picker::Changes>,
) -> Result<Option<Response>, Refusal> {
    let Some(head) = read_head(reader)? else {
        return Ok(None);
    };
    let mut slots = [httparse::EMPTY_HEADER; 64];
    let mut request = httparse::Request::new(&mut slots);
    if !request.parse(&head).is_ok_and(|result| result.is_complete()) {
        return Err(refuse(BAD, "headers"));
    }
    let only = |name: &str| only(&request, name);
    let localhost = format!("localhost:{port}");
    let loopback = format!("127.0.0.1:{port}");
    if !only("host").is_some_and(|host| host == localhost.as_bytes() || host == loopback.as_bytes()) {
        return Err(refuse(FORBIDDEN, "host"));
    }
    match (request.method, request.path) {
        (Some("GET"), Some(path)) if path != "/rpc" => {
            // Word can include host information in the pane URL.
            let path = path.split_once('?').map_or(path, |(path, _)| path);
            if path == "/words.mjs" {
                return Ok(Some((
                    "text/javascript; charset=utf-8",
                    words_module().into_bytes().into(),
                )));
            }
            return asset(path)
                .map(|(kind, bytes)| Some((kind, bytes.into())))
                .ok_or_else(|| refuse("404 Not Found", "path"));
        }
        (Some("POST"), Some("/rpc")) => {}
        _ => return Err(refuse("405 Method Not Allowed", "method")),
    }
    if only("origin") != Some(format!("https://{localhost}").as_bytes()) {
        return Err(refuse(FORBIDDEN, "origin"));
    }
    if only("x-ibis-pane").unwrap_or_default() != libraries.pane_key.as_bytes() {
        return Err(refuse(FORBIDDEN, "pane"));
    }
    // A pane loaded from an earlier server: its words and picker session are
    // gone, so it reloads rather than show refusals.
    if only("x-ibis-server").is_some_and(|served| served != server_id().as_bytes()) {
        return Err(refuse("409 Conflict", "restarted"));
    }
    let call = json_body(reader, &request, MAX_DOCUMENT_BYTES)?;
    if call["method"] == "changes" {
        *changes = Some(libraries.shells.follow(&call["params"])?);
        return Ok(None);
    }
    let data = pane_call(libraries, &call)?;
    let encoded = serde_json::to_vec(&json!({"ok":true,"data":data}))
        .map_err(|_| refuse("500 Internal Server Error", "reply"))?;
    Ok(Some(("application/json", encoded.into())))
}

/// This server process, as the pane learns it from its words.
fn server_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        format!("{}-{started}", std::process::id())
    })
}

/// The pane's words as a module, in the language this server speaks.
fn words_module() -> String {
    let pane = ibis_engine::picker::word_pane_words(ibis_engine::catalogue::language());
    format!(
        "export const server = {};\nexport const language = {};\nexport const direction = {};\nexport const terms = {};\nexport const picker = {};\nexport const timings = {};\nexport default {};\n",
        json!(server_id()),
        json!(pane.language),
        json!(pane.direction),
        json!(pane.terms),
        json!(pane.picker),
        crate::mcp::operation_start().is_some(),
        json!(pane.words),
    )
}

fn asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        "/" | "/taskpane.html" => (
            "text/html; charset=utf-8",
            include_bytes!("../../../plugins/word/taskpane.html"),
        ),
        "/shortcuts.json" => (
            "application/json",
            include_bytes!("../../../plugins/word/shortcuts.json"),
        ),
        "/taskpane.css" => (
            "text/css; charset=utf-8",
            include_bytes!("../../../plugins/word/taskpane.css"),
        ),
        "/ibis-mark.svg" => ("image/svg+xml", include_bytes!("../../../brand/exports/ibis-mark.svg")),
        "/ibis-mark-on-dark.svg" => (
            "image/svg+xml",
            include_bytes!("../../../brand/exports/ibis-mark-on-dark.svg"),
        ),
        "/scene.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/scene.mjs"),
        ),
        "/taskpane.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/taskpane.mjs"),
        ),
        "/office.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/office.mjs"),
        ),
        "/client.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/client.mjs"),
        ),
        "/action-errors.generated.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/action-errors.generated.mjs"),
        ),
        "/deadlines.generated.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/deadlines.generated.mjs"),
        ),
        "/session.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/session.mjs"),
        ),
        "/vendor/web-components.min.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/web-components.min.js"),
        ),
        "/vendor/fluent-themes.mjs" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/fluent-themes.mjs"),
        ),
        "/vendor/LICENSE-fluent-web-components.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/LICENSE-fluent-web-components.txt"),
        ),
        "/vendor/NOTICE-fluent-web-components.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/NOTICE-fluent-web-components.txt"),
        ),
        "/vendor/LICENSE-fluent-tokens.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/LICENSE-fluent-tokens.txt"),
        ),
        "/vendor/LICENSE-fluent-system-icons.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../../../plugins/word/vendor/LICENSE-fluent-system-icons.txt"),
        ),
        "/icon-16.png" => (
            "image/png",
            include_bytes!("../../../brand/exports/png/ibis-app-icon-16.png"),
        ),
        "/icon-32.png" => (
            "image/png",
            include_bytes!("../../../brand/exports/png/ibis-app-icon-32.png"),
        ),
        "/icon-48.png" => (
            "image/png",
            include_bytes!("../../../brand/exports/png/ibis-app-icon-48.png"),
        ),
        "/icon-64.png" => (
            "image/png",
            include_bytes!("../../../brand/exports/png/ibis-app-icon-64.png"),
        ),
        "/icon-80.png" => (
            "image/png",
            include_bytes!("../../../brand/exports/png/ibis-app-icon-80.png"),
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
