//! The CLI parses arguments and presents typed engine results; no source or citation rules live here.
use clap::builder::{PossibleValue, TypedValueParser};
use clap::{Arg, ArgAction, ArgMatches, Command};
use commands::bib::{bib_dialect, bib_dialect_args};
use commands::cite::{output_ids, output_name, request_citing};
use headless::{Backend, KeyAdvice};
use human::cli;
use ibis_core::contract::*;
use ibis_engine::actions::{ActionId, Route};
use ibis_engine::{Cancellation, Engine, Method, Reply, protocol, request::*};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
mod agents;
mod app_libraries;
mod commands;
mod completions;
pub mod daemon;
/// `ibis __demo_profile` and `ibis __demo_render`, for the desktop apps' Demo.
pub mod demo;
mod doctor;
#[cfg(test)]
mod generated;
mod headless;
mod human;
mod keys;
/// The MCP face of the engine, served by `ibis mcp` and the daemon.
pub mod mcp;
mod out;
/// `ibis __extract-pdf`: a PDF's text, labels and details.
pub mod pdf_text;
/// `ibis __render`: the Reader's pages.
pub mod render;

/// `ibis __document`: the document child, under the PDF child's CPU, core
/// and address-space limits.
pub fn run_document_child() -> u8 {
    #[cfg(unix)]
    if pdf_text::limit_resources().is_err() {
        return 1;
    }
    ibis_sources::document::child::serve(std::io::stdin().lock(), std::io::stdout().lock())
}

pub fn run_daemon() -> u8 {
    match daemon::run() {
        Ok(()) => ExitCode::Ok.value(),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => ExitCode::Ok.value(),
        Err(_) => ExitCode::SourceUnavailable.value(),
    }
}
mod accounts;
mod libreoffice;
mod look;
mod obsidian;
mod proposals;
/// JSON-RPC messages, for `ibis serve` and the daemon.
pub mod rpc;
/// Ordered JSON-RPC execution with cancellation.
pub mod server;
mod settings_backup;
mod shared_bib;
mod sources;
mod toggle;
mod uninstall;
mod usage;
mod word;
#[doc(hidden)]
pub use word::picker::Shells as PaneShells;
mod writings;
mod zotero_web;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Terminal,
    Plain,
    /// Native streams are detected independently; tests may select both with Terminal.
    Streams {
        stdout: bool,
        stderr: bool,
        stdin: bool,
    },
}
impl OutputMode {
    fn stdout_terminal(self) -> bool {
        matches!(self, Self::Terminal | Self::Streams { stdout: true, .. })
    }
    fn stderr_terminal(self) -> bool {
        matches!(self, Self::Terminal | Self::Streams { stderr: true, .. })
    }
    fn stdin_terminal(self) -> bool {
        matches!(self, Self::Terminal | Self::Streams { stdin: true, .. })
    }
}

const LIBRARIES: &str = "Libraries";
const OUTPUT: &str = "Output";
const PER_KEY: &str = "Per key";
const SCRIPTS: &str = "For scripts and the look of the output";
/// What `ibis` alone lists, in this order. `ibis help` lists every command.
const EVERYDAY: [&str; 10] = [
    "search", "show", "cite", "add", "undo", "check", "bib", "read", "quote", "pack",
];

/// With no library chosen in the app, the file is named each time.
const FIRST_STEPS: &str = "\
Try it with your own file:
  ibis search lantern --file refs.bib
  ibis cite vale2024lanterns --file refs.bib

Choose your library in the Ibis app and you can leave out --file.";
/// It searches the library chosen in the app.
const FIRST_STEPS_CHOSEN: &str = "\
Try it with your own words:
  ibis search lantern          find a reference and its key
  ibis cite vale2024lanterns   write the citation for that key";
const FIRST_MORE: &str = "\
More help:
  ibis help cite   one command
  ibis help        all commands";

const ROOT_HELP: &str = "\
Examples:
  ibis search lantern --file refs.bib
  ibis cite vale2024lanterns --file refs.bib --style apa
  ibis search lantern --zotero --json

Add --json to any command for one versioned JSON envelope on stdout (serve and
mcp speak their own protocols instead). Messages go to stderr.

Exit codes:
{exits}
Reference for scripts and agents: https://github.com/ibiscite/ibis/blob/main/docs/cli.md";

/// The help of `ibis` itself, with every exit code there is.
fn root_help() -> String {
    let exits: String = ExitCode::ALL
        .into_iter()
        .map(|code| format!("  {:<4} {}\n", code.value(), code.meaning()))
        .collect();
    ROOT_HELP.replace("{exits}", &exits)
}

/// A number of search results a person can ask for.
fn search_limit(text: &str) -> Result<usize, String> {
    text.parse()
        .ok()
        .filter(|limit| (1..=1000).contains(limit))
        .ok_or_else(|| "give a whole number from 1 to 1000".to_owned())
}

fn public_actions() -> impl Iterator<Item = Method> {
    ActionId::ALL.iter().filter_map(|id| {
        let spec = id.spec();
        spec.eligible(actions::Surface::Public).ok()?;
        match spec.route {
            Route::Public(method) => Some(method),
            Route::Shell(_) => None,
        }
    })
}

// Schema describes the protocol too. Only product actions are call targets.
fn cli_methods() -> impl Iterator<Item = Method> {
    public_actions().chain([Method::Schema, Method::Call])
}

#[derive(Clone)]
struct Targets(Vec<(&'static str, Method)>);

impl Targets {
    fn named(methods: impl Iterator<Item = Method>) -> Self {
        Self(methods.map(|method| (method.as_str(), method)).collect())
    }
}

impl TypedValueParser for Targets {
    type Value = Method;

    fn parse_ref(&self, _: &Command, _: Option<&Arg>, value: &std::ffi::OsStr) -> Result<Method, clap::Error> {
        self.0
            .iter()
            .find_map(|&(name, method)| (value == name).then_some(method))
            .ok_or_else(|| {
                let names = self.0.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ");
                clap::Error::raw(
                    clap::error::ErrorKind::InvalidValue,
                    cli(
                        "cli-method-unknown",
                        &[("method", &human::field(&value.to_string_lossy())), ("names", &names)],
                    ),
                )
            })
    }

    fn possible_values(&self) -> Option<Box<dyn Iterator<Item = PossibleValue> + '_>> {
        Some(Box::new(self.0.iter().map(|&(name, _)| PossibleValue::new(name))))
    }
}

fn sends_a_pack(name: &str) -> bool {
    ibis_engine::abilities::find(name).is_some_and(|ability| ability.sends().is_some())
}

/// The engine method behind a command. Every ability is a command of its own.
fn command_method(name: &str) -> Result<Method, ErrorCode> {
    Method::parse(name).or_else(|unknown| {
        ibis_engine::abilities::find(name)
            .map(|_| Method::Ability)
            .ok_or(unknown)
    })
}

fn reference_args() -> [Arg; 2] {
    [
        Arg::new("key")
            .value_name("KEY")
            .required_unless_present("id")
            .conflicts_with("id")
            .help("The citation key of the reference"),
        Arg::new("id")
            .long("id")
            .value_name("ID_JSON")
            .help("The reference's id, as the JSON that ibis search --json prints"),
    ]
}

// Scalar flags keep the request field's spelling, help, type and default.
// Only the arguments with a terminal-specific syntax need their own parser.
fn option(schema: &Value, field: &str, label: &'static str) -> Arg {
    let property = &schema["properties"][field];
    let name = field.replace('_', "-");
    let arg = Arg::new(name.clone())
        .long(name)
        .help(property["description"].as_str().unwrap_or_default().replace('\n', " "));
    if property["type"] == "boolean" {
        return arg.action(ArgAction::SetTrue);
    }
    let mut arg = arg.value_name(label);
    if let Some(default) = property["default"].as_u64() {
        arg = arg.default_value(default.to_string());
    }
    match property["format"].as_str() {
        Some("uint") => arg.value_parser(clap::value_parser!(usize)),
        Some("uint32") => arg.value_parser(clap::value_parser!(u32).range(property["minimum"].as_i64().unwrap_or(0)..)),
        _ => arg,
    }
}

fn attachment_arg() -> Arg {
    Arg::new("attachment")
        .value_name("ATTACHMENT")
        .required(true)
        .help("The reference's citation key, or an attachment's id from ibis attachments when it has several")
}

/// `--pages 3-5` or `--pages 3`: the first and last page, from 1.
fn page_range(text: &str) -> Result<(u32, u32), String> {
    let page = |text: &str| text.trim().parse::<u32>().ok().filter(|page| *page > 0);
    let (first, last) = text.split_once('-').unwrap_or((text, text));
    match (page(first), page(last)) {
        (Some(first), Some(last)) if first <= last => Ok((first, last)),
        _ => Err("give a page or a range of pages, like 3 or 3-5".to_owned()),
    }
}

#[doc(hidden)]
pub fn command() -> Command {
    usage::with_examples(tree())
}

fn tree() -> Command {
    // Keep list values in their own scope: clap's global propagation replaces
    // root values when the same flag also appears after the subcommand.
    let file = Arg::new("file")
        .long("file")
        .value_name("PATH")
        .value_parser(clap::value_parser!(PathBuf))
        .action(ArgAction::Append)
        .help_heading(LIBRARIES)
        .display_order(1000)
        .help(ibis_engine::catalogue::text("cli-file-help", None, &[]).unwrap_or_default());
    let group = Arg::new("zotero-group")
        .long("zotero-group")
        .value_name("GROUP_ID")
        .value_parser(clap::value_parser!(u64))
        .action(ArgAction::Append)
        .help_heading(LIBRARIES)
        .display_order(1002)
        .help("Read a local Zotero group library by its group ID; repeat for several");
    let source = Arg::new("source")
        .long("source")
        .value_name("NAME[=LIBRARY]")
        .value_parser(source_spec)
        .action(ArgAction::Append)
        .help_heading(LIBRARIES)
        .display_order(1004)
        .help("Read a library through a source adapter, such as endnote=Invented.enl or endnote=export.xml; repeat for several");
    let profile = Arg::new("zotero-profile")
        .long("zotero-profile")
        .value_name("NAME")
        .help_heading(LIBRARIES)
        .display_order(1003)
        .help("Which Zotero profile to read while Zotero is closed, when there are several");
    let web = Arg::new("zotero-web")
            .long("zotero-web")
            .value_name("LIBRARY")
            .value_parser(|text: &str| text.parse::<ibis_engine::settings::WebLibrary>())
            .action(ArgAction::Append)
            .help_heading(LIBRARIES)
            .display_order(1006)
            .help(
                "Read a zotero.org library, user/ID or group/ID, with the key `ibis zotero-web key` saved; repeat for several",
            );
    let shared = Arg::new("shared-bib")
        .long("shared-bib")
        .value_name("URL")
        .value_parser(|text: &str| text.parse::<ibis_engine::settings::SharedBib>())
        .help_heading(LIBRARIES)
        .display_order(1007)
        .help("Read the copy of a shared .bib that `ibis shared-bib URL` fetched; never goes online");
    let mut root = Command::new("ibis")
        .version(ibis_core::VERSION)
        .about("Find references and cite them anywhere.")
        .after_help(root_help())
        .subcommand_required(true)
        .arg_required_else_help(true)
        // Our own help command takes the global options, so `ibis help search --json` works.
        .disable_help_subcommand(true)
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .help_heading(SCRIPTS)
                .display_order(1100)
                .action(ArgAction::SetTrue)
                .help("Print the versioned JSON envelope, including errors and findings"),
        )
        .arg(
            Arg::new("color")
                .long("color")
                .global(true)
                .help_heading(SCRIPTS)
                .display_order(1101)
                .value_name("WHEN")
                .value_parser(["auto", "always", "never"])
                .default_value("auto")
                .help("Colour human output: auto, always or never; auto respects each terminal, NO_COLOR and TERM"),
        )
        .arg(
            Arg::new("width")
                .long("width")
                .global(true)
                .help_heading(SCRIPTS)
                .display_order(1102)
                .value_name("N")
                .value_parser(clap::value_parser!(u16).range(1..))
                .help("Use N columns for human terminal output instead of the detected width"),
        )
        .arg(
            Arg::new("contract")
                .long("contract")
                .global(true)
                .help_heading(SCRIPTS)
                .display_order(1103)
                .value_name("VERSION")
                .value_parser([ibis_core::contract::CONTRACT_VERSION.to_string()])
                .help("The JSON contract version your client expects; one this Ibis doesn’t speak is refused"),
        );
    root = root.arg(
        Arg::new("zotero")
            .long("zotero")
            .global(true)
            .action(ArgAction::SetTrue)
            .help_heading(LIBRARIES)
            .display_order(1001)
            .help("Read the personal library of Zotero 10 or newer on this computer, open or closed"),
    );
    root = root.arg(
        Arg::new("app-libraries")
            .long("app-libraries")
            .global(true)
            .action(ArgAction::SetTrue)
            .help_heading(LIBRARIES)
            .display_order(1005)
            .help(
                "Use the libraries chosen in the Ibis app. Search, show, cite, libraries and doctor use them when no library is named.",
            ),
    );
    for method in cli_methods() {
        let subcommand = Command::new(method.as_str()).about(about_line(method));
        if let Some(subcommand) = commands::declare(method, subcommand) {
            root = root.subcommand(subcommand);
        }
    }
    for ability in ibis_engine::abilities::ALL {
        if ability.mode.is_none() {
            root = root.subcommand(commands::abilities::declare(ability));
        }
    }
    root = root
        .subcommand(
            Command::new("serve")
                .about("Serve JSON-RPC to other programs over stdio")
                .arg(
                    Arg::new("stdio")
                        .long("stdio")
                        .required(true)
                        .action(ArgAction::SetTrue)
                        .help("Use stdin and stdout, the only transport"),
                )
                .arg(
                    Arg::new("language")
                        .long("language")
                        .hide(true)
                        .value_name("TAG")
                        .help("Started by the app: word notices in the app's interface language"),
                ),
        )
        .subcommand(
            Command::new("mcp")
                .about("Serve Ibis to AI agents: search, cite, check, read attachments, look up and add references, over MCP on stdio")
                .arg(
                    Arg::new("settings-client")
                        .long("settings-client")
                        .hide(true)
                        .value_parser(ibis_engine::agent_apps::ids().collect::<Vec<_>>()),
                ),
        )
        .subcommand(
            Command::new("preview")
                .about("Open a PDF or library reference in the desktop Preview window")
                .arg(Arg::new("target").required_unless_present("evidence").value_name("TARGET").help("PDF path, citation key, or DOI"))
                .arg(Arg::new("page").long("page").value_name("LABEL").help("Go to a printed page"))
                .arg(Arg::new("find").long("find").value_name("QUERY").help("Find text or a caption in the PDF"))
                .arg(Arg::new("evidence").long("evidence").value_name("FILE")
                    .value_parser(clap::value_parser!(PathBuf)).conflicts_with_all(["target", "page", "find"])
                    .help("Check a row of a saved evidence table again and open its passage; FILE holds its JSON, or - for stdin"))
                .arg(Arg::new("row").long("row").value_name("N").requires("evidence").conflicts_with("target")
                    .value_parser(clap::value_parser!(u32)).help("The row to open, by its number in the table"))
                .arg(Arg::new("app").long("app").value_name("PATH")
                    .value_parser(clap::value_parser!(PathBuf)).help("Use a specific Ibis app")),
        )
        .subcommand(
            Command::new("toggle").about("Show or hide the desktop picker").arg(
                Arg::new("app")
                    .long("app")
                    .value_name("PATH")
                    .value_parser(clap::value_parser!(PathBuf))
                    .help("The Ibis app to start when it isn’t running"),
            ),
        )
        .subcommand(
            Command::new("doctor")
                .about(ibis_engine::catalogue::text("cli-doctor-about", None, &[]).unwrap_or_default())
                .arg(
                    Arg::new("config")
                        .long("config")
                        .value_name("PATH")
                        .value_parser(clap::value_parser!(PathBuf))
                        .help("Check a chosen Ibis settings file without repairing it or loading its libraries"),
                )
                .arg(
                    Arg::new("report")
                        .long("report")
                        .action(ArgAction::SetTrue)
                        .help("Print the offline diagnostics report the Mac app copies, with no titles, keys or paths"),
                ),
        )
        .subcommand(
            Command::new("feedback")
                .about(ibis_engine::catalogue::text("cli-feedback-about", None, &[]).unwrap_or_default())
                .arg(
                    Arg::new("idea")
                        .long("idea")
                        .action(ArgAction::SetTrue)
                        .help(ibis_engine::catalogue::text("cli-feedback-idea", None, &[]).unwrap_or_default()),
                ),
        )
        .subcommand(agents::command())
        .subcommand(settings_backup::command())
        .subcommand(writings::command())
        .subcommand(proposals::command())
        .subcommand(sources::command())
        .subcommand(zotero_web::command())
        .subcommand(shared_bib::command())
        .subcommand(accounts::command())
        // The sidebar's build and tests use it while people are not offered it.
        .subcommand(word::gdocs::command())
        .subcommand(word::command())
        .subcommand(obsidian::command())
        .subcommand(libreoffice::command())
        .subcommands(uninstall::commands())
        .subcommand(
            Command::new("completions").about("Print shell completions").arg(
                Arg::new("shell")
                    .value_name("SHELL")
                    .required(true)
                    .value_parser(clap::value_parser!(clap_complete::Shell))
                    .help("The shell to generate completions for"),
            ),
        );
    // The command list comes from the tree itself, so completions offer every help target.
    let mut targets: Vec<String> = root
        .get_subcommands()
        .map(|command| command.get_name().to_owned())
        .collect();
    targets.push("help".to_owned());
    let root = root.subcommand(
        Command::new("help")
            .about("Print this message or the help of the given command")
            .arg(
                Arg::new("command")
                    .value_name("COMMAND")
                    .value_parser(clap::builder::PossibleValuesParser::new(targets))
                    .hide_possible_values(true)
                    .help("The command to explain, such as cite"),
            ),
    );
    fn with_libraries(command: Command, libraries: &[Arg]) -> Command {
        command
            .args(libraries.iter().cloned())
            .mut_subcommands(|child| with_libraries(child, libraries))
    }
    with_libraries(root, &[file, group, source, profile, web, shared])
}

/// A method's catalogue line as a command's help line: sentence case, no leading space or full stop.
fn about_line(method: Method) -> String {
    method.docs().trim().trim_end_matches('.').to_owned()
}

/// Help, version and early errors may have no parsed matches.
#[doc(hidden)]
pub fn json_before_options_end(arguments: &[std::ffi::OsString]) -> bool {
    arguments
        .iter()
        .skip(1)
        .take_while(|argument| *argument != "--")
        .any(|argument| argument == "--json")
}

/// Native entry point, with streams kept explicit for script and terminal clients.
pub fn run<R: BufRead, W: Write + Send, E: Write>(
    arguments: Vec<std::ffi::OsString>,
    input: R,
    output: W,
    errors: E,
    mode: OutputMode,
) -> u8 {
    run_engine(None, arguments, input, output, errors, mode, Defaults::App)
}
/// Finish forgetting what a stopped command left when Citation history was turned off.
pub fn finish_clearing() {
    if let Ok((_, settings)) = settings_backup::settings_file() {
        ibis_engine::recents::finish_clearing(&settings);
    }
}

/// The same parser and dispatcher can run over a preloaded engine without reading user
/// files: with no library named, it uses the engine as given, never the app's choice.
pub fn run_with<R: BufRead, W: Write + Send, E: Write>(
    engine: Engine,
    arguments: Vec<std::ffi::OsString>,
    input: R,
    output: W,
    errors: E,
    mode: OutputMode,
) -> u8 {
    run_engine(Some(engine), arguments, input, output, errors, mode, Defaults::None)
}

/// What a command that reads libraries uses when none is named.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Defaults {
    /// The libraries chosen in the Ibis app.
    App,
    /// Only what the engine already holds.
    None,
}

fn run_engine<R: BufRead, W: Write + Send, E: Write>(
    supplied: Option<Engine>,
    arguments: Vec<std::ffi::OsString>,
    mut input: R,
    mut output: W,
    mut errors: E,
    mode: OutputMode,
    defaults: Defaults,
) -> u8 {
    let look = look::Look::of(mode, &arguments);
    // A person at a terminal gets a start; a script still gets the usage error.
    if arguments.len() < 2 && mode.stdout_terminal() {
        return emit_plain(
            false,
            Ok(local(success(
                Value::Null,
                Some(format!(
                    "{}\n\n{}",
                    cli("cli-greeting", &[("version", ibis_core::VERSION)]),
                    first_screen(defaults == Defaults::App && app_libraries::load().is_ok())
                )),
            ))),
            &mut output,
            &mut errors,
            mode,
            look,
        );
    }
    let program = program_name(arguments.first());
    let matches = match command().bin_name(&program).try_get_matches_from(arguments.iter()) {
        Ok(matches) => matches,
        Err(error) => {
            let json = json_before_options_end(&arguments);
            if matches!(
                error.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) {
                return emit_plain(
                    json,
                    Ok(local(success(
                        if error.kind() == clap::error::ErrorKind::DisplayVersion {
                            json!({"version":ibis_core::VERSION})
                        } else {
                            json!({"help":error.to_string()})
                        },
                        Some(error.to_string().trim_end().to_owned()),
                    ))),
                    &mut output,
                    &mut errors,
                    mode,
                    look,
                );
            }
            // A line break typed in an argument must not start a forged line.
            let words: Vec<_> = arguments
                .iter()
                .skip(1)
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let mut message = usage::sentence(&program, &words, &error).unwrap_or_else(|| error.to_string());
            // clap may quote a whole argument or only the value after `--flag=`.
            for argument in &arguments {
                let text = argument.to_string_lossy();
                let value = text.split_once('=').map(|(_, value)| value);
                for fragment in std::iter::once(text.as_ref()).chain(value) {
                    if fragment.contains(['\n', '\r']) {
                        message = message.replace(fragment, &fragment.escape_debug().to_string());
                    }
                }
            }
            return emit_plain(
                json,
                Err(Failure::new(
                    ErrorCode::Usage,
                    message.trim_start_matches("error: ").trim_end(),
                )),
                &mut output,
                &mut errors,
                mode,
                look,
            );
        }
    };
    let json = matches.get_flag("json");
    if defaults == Defaults::App {
        ibis_engine::held::keep_with(Box::new(daemon::words::Kept));
        // Doctor writes nothing: without a saved key its ids last only for its report.
        if ibis_engine::identity::use_saved_key(matches.subcommand_name() != Some("doctor")).is_err() {
            return emit_plain(
                json,
                Err(Failure::new(
                    ErrorCode::Internal,
                    "library ids were already made with another key",
                )),
                &mut output,
                &mut errors,
                mode,
                look,
            );
        }
    }
    if let Some(("help", args)) = matches.subcommand() {
        let help = command_help(&program, args.get_one::<String>("command"));
        return emit_plain(json, Ok(help), &mut output, &mut errors, mode, look);
    }
    let libraries = library_options(&matches);
    let done = execute(supplied, &matches, defaults, &mut input, &mut output, &mut errors, mode);
    match done.map_err(|failure| missing_document(&matches, failure)) {
        Ok(Execution::Stdio(code)) => code.value(),
        Ok(Execution::Noted(result, notes)) => emit(
            json,
            Ok(result),
            None,
            Presentation {
                look,
                libraries: &libraries,
                terminal_summary: true,
                notes: &notes,
                keys_only: matches
                    .subcommand_matches("search")
                    .is_some_and(|args| args.get_flag("keys")),
            },
            &mut output,
            &mut errors,
            mode,
        ),
        Ok(Execution::Result(mut result, citing)) => {
            // `ibis libraries` lists the warnings itself; no note to run it.
            result.source_findings &= matches.subcommand_name() != Some("libraries");
            emit(
                json,
                Ok(result),
                citing.as_ref(),
                Presentation {
                    look,
                    libraries: &libraries,
                    terminal_summary: matches.subcommand_name() == Some("libraries"),
                    notes: &[],
                    keys_only: false,
                },
                &mut output,
                &mut errors,
                mode,
            )
        }
        Err(Failure {
            error: Diagnostic::Engine(error),
            ..
        }) if matches.subcommand_name() == Some("serve") => {
            if protocol::write_frame(&mut output, &crate::rpc::failure(None, error)).is_err() {
                ExitCode::Internal.value()
            } else {
                error.code.exit_code().value()
            }
        }
        Err(failure) => emit_plain(json, Err(failure), &mut output, &mut errors, mode, look),
    }
}

/// Fits a fresh engine to the command: what it watches, reads and adapts.
fn set_up(engine: Engine, matches: &ArgMatches, defaults: Defaults) -> Engine {
    let engine = if matches!(matches.subcommand_name(), Some("serve" | "mcp")) {
        engine
    } else {
        engine.without_file_watches()
    };
    let needs_adapters = matches!(matches.subcommand_name(), Some("serve" | "call"))
        || !source_values::<String>(matches, "source").is_empty();
    if defaults == Defaults::App && needs_adapters && matches.subcommand_name() != Some("doctor") {
        engine.with_external_sources(sources::configuration().unwrap_or_default())
    } else {
        engine
    }
}

/// The library options of this run, as they would be typed again.
fn library_options(matches: &ArgMatches) -> String {
    library_arguments(matches)
        .iter()
        .map(|arg| format!(" {}", human::quoted(arg)))
        .collect()
}

fn library_arguments(matches: &ArgMatches) -> Vec<String> {
    let mut options = source_arguments(matches);
    if matches.get_flag("app-libraries") {
        options.push("--app-libraries".into());
    }
    options
}

/// The shared bibliography a command names; one at a time.
fn named_shared_bib(matches: &ArgMatches) -> Option<ibis_engine::settings::SharedBib> {
    source_values(matches, "shared-bib").pop()
}

fn source_arguments(matches: &ArgMatches) -> Vec<String> {
    let mut options = Vec::new();
    for path in source_values::<PathBuf>(matches, "file") {
        options.extend(["--file".into(), path.display().to_string()]);
    }
    options.extend(other_source_arguments(matches));
    options
}

fn other_source_arguments(matches: &ArgMatches) -> Vec<String> {
    let mut options = Vec::new();
    if matches.get_flag("zotero") {
        options.push("--zotero".into());
    }
    for group in source_values::<u64>(matches, "zotero-group") {
        options.extend(["--zotero-group".into(), group.to_string()]);
    }
    for web in source_values::<ibis_engine::settings::WebLibrary>(matches, "zotero-web") {
        options.extend(["--zotero-web".into(), web.to_string()]);
    }
    if let Some(bib) = named_shared_bib(matches) {
        options.extend(["--shared-bib".into(), bib.to_string()]);
    }
    for source in source_values::<String>(matches, "source") {
        options.extend(["--source".into(), source]);
    }
    if let Some(profile) = source_values::<String>(matches, "zotero-profile").last() {
        options.extend(["--zotero-profile".into(), profile.clone()]);
    }
    options
}

/// The name this program was started as, such as `ibis.exe`; `ibis` when that name is
/// empty or not text, so parsing and help always show the same one.
fn program_name(program: Option<&std::ffi::OsString>) -> String {
    program
        .and_then(|program| Path::new(program).file_name())
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("ibis")
        .to_owned()
}

/// A manuscript that isn't there says so, not that its citations can't be read.
fn missing_document(matches: &ArgMatches, failure: Failure) -> Failure {
    let Some((_, args)) = matches.subcommand() else {
        return failure;
    };
    let unread =
        matches!(&failure.error, Diagnostic::Engine(error) if error.reason == Some(ErrorReason::DocumentCitations));
    let named = args.try_get_many::<PathBuf>("document").ok().flatten();
    match named.into_iter().flatten().find(|path| !path.exists()) {
        Some(path) if unread => Failure::explained(
            EngineError::because(ErrorCode::BadInput, ErrorReason::MissingFile),
            human::unopened(path, &cli("cli-file-missing", &[])),
        ),
        _ => failure,
    }
}

/// The everyday commands, each with a short line for someone new.
fn first_screen(chosen: bool) -> String {
    let all = command();
    let everyday = EVERYDAY.iter().enumerate().filter_map(|(at, name)| {
        all.find_subcommand(name)?;
        let about = cli(&format!("cli-everyday-{name}"), &[]);
        Some(Command::new(*name).about(about).display_order(at))
    });
    Command::new("ibis")
        .disable_help_subcommand(true)
        .help_template("Every day:\n{subcommands}{after-help}")
        .after_help(format!(
            "{}\n\n{FIRST_MORE}",
            if chosen { FIRST_STEPS_CHOSEN } else { FIRST_STEPS }
        ))
        .subcommands(everyday)
        .render_help()
        .to_string()
        .trim_end()
        .to_owned()
}

/// What `ibis help <command>` prints: for an everyday command what it takes and
/// lines to copy, for any other the whole of `ibis <command> --help`.
fn command_help(program: &str, target: Option<&String>) -> DispatchResult {
    let mut root = command().bin_name(program);
    root.build();
    // The parser only accepts names from the tree, so an unknown target cannot get here.
    let mut shown = target
        .and_then(|target| root.find_subcommand(target).cloned())
        .unwrap_or(root);
    let help = shown.render_help().to_string();
    let everyday = target.is_some_and(|name| EVERYDAY.contains(&name.as_str()));
    let text = if everyday {
        usage::short_help(program, &shown)
    } else {
        help.trim_end().to_owned()
    };
    local(success(json!({"help":help}), Some(text)))
}

#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
enum Response {
    Engine(Reply),
    Writing(Box<ibis_engine::WritingCitation>),
    Local(Value),
}
type DispatchResult = ibis_engine::DispatchResult<Response>;
/// The public page for a problem or an idea, filled with the version and
/// system only. Opening it gives GitHub those two.
fn feedback(args: &ArgMatches) -> ibis_engine::DispatchResult {
    use ibis_core::contract::diagnostics::FeedbackKind;
    let kind = if args.get_flag("idea") {
        FeedbackKind::Idea
    } else {
        FeedbackKind::Problem
    };
    let link = ibis_engine::about::feedback(kind, None);
    let text = cli("cli-feedback-link", &[("url", link.url.as_str())]);
    success(json!(link), Some(text))
}

fn success(data: Value, text: Option<String>) -> ibis_engine::DispatchResult {
    ibis_engine::DispatchResult {
        data,
        text,
        source_findings: false,
        exit_code: ExitCode::Ok,
    }
}

fn local(result: ibis_engine::DispatchResult) -> DispatchResult {
    result.map_data(Response::Local)
}
fn dispatch(
    engine: &Backend<'_>,
    method: Method,
    params: &Value,
    cancel: &Cancellation,
) -> Result<DispatchResult, EngineError> {
    if let Some(id) = method.action() {
        id.spec().eligible(actions::Surface::Public)?;
    }
    engine
        .reply(method, params, cancel)
        .map(|result| result.map_data(Response::Engine))
}
enum Execution {
    /// A result with notes for stderr.
    Noted(DispatchResult, Vec<String>),
    Result(DispatchResult, Option<human::Citing>),
    Stdio(ExitCode),
}

impl Execution {
    fn local(result: ibis_engine::DispatchResult) -> Self {
        Self::Result(local(result), None)
    }
}

/// Names for the refusal, read only once a read has been refused.
fn zotero_profiles(engine: &Backend<'_>, cancel: &Cancellation) -> Vec<String> {
    let request = json!({"action":"zotero-profiles"});
    dispatch(engine, Method::Libraries, &request, cancel)
        .ok()
        .and_then(|result| match result.data {
            Response::Engine(Reply::Libraries(result)) => result.value.zotero_profiles,
            _ => None,
        })
        .unwrap_or_default()
}

/// `NAME` or `NAME=LIBRARY`: an adapter's name, then its library in its own terms.
fn source_spec(value: &str) -> Result<String, String> {
    let (name, library) = split_source(value);
    if !ibis_sources::adapter::valid_name(name) {
        return Err("name an adapter in lowercase letters, digits and hyphens, such as endnote".into());
    }
    if library.is_some_and(str::is_empty) {
        return Err("name the library after =, or leave out =".into());
    }
    Ok(value.to_owned())
}

pub(crate) fn split_source(value: &str) -> (&str, Option<&str>) {
    match value.split_once('=') {
        Some((name, library)) => (name, Some(library)),
        None => (value, None),
    }
}

fn source_values<T: Clone + Eq + Send + Sync + 'static>(matches: &ArgMatches, id: &str) -> Vec<T> {
    let mut values = Vec::new();
    // Nested commands such as `word serve` take library options too.
    let scopes = std::iter::successors(Some(matches), |scope| scope.subcommand().map(|(_, args)| args));
    for scope in scopes {
        for value in scope.get_many::<T>(id).into_iter().flatten() {
            if !values.contains(value) {
                values.push(value.clone());
            }
        }
    }
    values
}

fn preview_library(matches: &ArgMatches) -> Result<Option<String>, Failure> {
    let files = source_values::<PathBuf>(matches, "file");
    // The app accepts one file or its own libraries. Never drop a second source.
    if !other_source_arguments(matches).is_empty()
        || files.len() > 1
        || !files.is_empty() && matches.get_flag("app-libraries")
    {
        return Err(Failure::new(ErrorCode::Usage, cli("cli-preview-library", &[])));
    }
    let Some(path) = files.first() else { return Ok(None) };
    let file = std::path::absolute(path)
        .ok()
        .and_then(|file| file.into_os_string().into_string().ok());
    Ok(Some(file.ok_or(EngineError::new(ErrorCode::BadInput))?))
}

fn open_preview(args: &ArgMatches, library_file: Option<String>, input: &mut impl BufRead) -> Result<(), Failure> {
    if let Some(saved) = args.get_one::<PathBuf>("evidence") {
        return open_evidence(saved, args, library_file, input);
    }
    let target = args
        .get_one::<String>("target")
        .ok_or(EngineError::new(ErrorCode::Usage))?;
    let path = Path::new(target);
    let is_file = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")) || path.is_file();
    let target = if is_file {
        commands::real(path)?
            .into_os_string()
            .into_string()
            .map_err(|_| EngineError::new(ErrorCode::BadInput))?
    } else {
        target.clone()
    };
    let printed = args.get_one::<String>("page");
    let find = args.get_one::<String>("find");
    let app = args.get_one::<PathBuf>("app").map(PathBuf::as_path);
    #[cfg(target_os = "macos")]
    toggle::preview(
        app,
        &json!({
            "target":if is_file { json!({"kind":"file","path":target}) } else { json!({"kind":"key","key":target}) },
            "printed":printed, "find":find,
            "library_file":library_file
        }),
    )?;
    #[cfg(not(target_os = "macos"))]
    {
        let mut arguments = vec!["--preview", target.as_str()];
        if let Some(file) = &library_file {
            arguments.extend(["--file", file]);
        }
        if let Some(printed) = printed {
            arguments.extend(["--page", printed]);
        }
        if let Some(find) = find {
            arguments.extend(["--find", find]);
        }
        toggle::launch_with(app, &arguments)?;
    }
    Ok(())
}

/// Hands a row of a saved evidence table to the desktop app, which checks it
/// against the library and the PDF. The app is told a name, never the words.
fn open_evidence(
    saved: &Path,
    args: &ArgMatches,
    library_file: Option<String>,
    input: &mut impl BufRead,
) -> Result<(), Failure> {
    let row = evidence_row(saved, args.get_one("row").copied(), input)?;
    let (_, settings) = settings_backup::settings_file()?;
    let ticket = ibis_engine::preview::EvidenceTicket::issue(&settings, row, library_file)?;
    let app = args.get_one::<PathBuf>("app").map(PathBuf::as_path);
    #[cfg(target_os = "macos")]
    toggle::preview(app, &json!({"target":{"kind":"quote","offer":ticket.offer()}}))?;
    #[cfg(not(target_os = "macos"))]
    toggle::launch_with(app, &["--evidence", ticket.offer()])?;
    if !ticket.claimed_within(Duration::from_secs(30)) {
        return Err(EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NoAnswer).into());
    }
    Ok(())
}

fn evidence_row(
    saved: &Path,
    row: Option<u32>,
    input: &mut impl BufRead,
) -> Result<ibis_engine::preview::EvidenceRow, Failure> {
    let saved = if saved == Path::new("-") {
        stdin_json(input)
    } else {
        let file = std::fs::File::open(commands::real(saved)?).map_err(|_| EngineError::new(ErrorCode::BadInput))?;
        stdin_json(&mut std::io::BufReader::new(file))
    };
    let chosen = saved.and_then(|saved| ibis_engine::preview::EvidenceRow::choose(&saved, row));
    explain(chosen, |error| match error.code {
        ErrorCode::NotFound => cli("cli-evidence-row", &[]),
        _ => cli("cli-evidence-help", &[]),
    })
}

/// Runs a filesystem wait on its own thread for at most the two seconds that
/// docs/architecture.md allows, so a stalled disk cannot hold a command. A
/// one-shot command leaves at most one such call behind before it exits.
pub(crate) fn bounded<T: Send + 'static>(operation: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    bounded_for(Duration::from_secs(2), operation)
}

fn bounded_for<T: Send + 'static>(timeout: Duration, operation: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    use ibis_os::file_io::{Admission, Pool, Scope};
    static POOL: std::sync::OnceLock<Pool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| Pool::new(8, 0))
        .run(&Scope::new(&|| false, timeout), Admission::Immediate, operation)
        .ok()
}

#[derive(Clone)]
struct Failure {
    error: Diagnostic,
    message: Option<String>,
    recovery: Option<Recovery>,
}

#[derive(Clone)]
enum Recovery {
    Keys(Vec<String>, Vec<String>),
    CompletedVaults(Value),
}

#[derive(Clone)]
enum Diagnostic {
    Engine(EngineError),
    Proposal(ibis_engine::write::WriteError),
}

impl Failure {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::explained(EngineError::new(code), message)
    }
    fn explained(error: EngineError, message: impl Into<String>) -> Self {
        Self {
            error: Diagnostic::Engine(error),
            message: Some(message.into()),
            recovery: None,
        }
    }
    fn sentence(&self) -> String {
        use ibis_engine::catalogue::{self, Audience};
        self.message.clone().unwrap_or_else(|| match &self.error {
            Diagnostic::Engine(error) => catalogue::error(error, Audience::Cli),
            Diagnostic::Proposal(error) => catalogue::problem(error.problem(), Audience::Cli),
        })
    }
    fn code(&self) -> ErrorCode {
        match &self.error {
            Diagnostic::Engine(error) => error.code,
            Diagnostic::Proposal(error) => error.category(),
        }
    }
    fn engine_error(&self) -> EngineError {
        match self.error {
            Diagnostic::Engine(error) => error,
            Diagnostic::Proposal(_) => EngineError::new(self.code()),
        }
    }
    /// What an agent reads when its libraries did not open. Agents never see paths.
    fn refusal(&self) -> crate::mcp::Refusal {
        match &self.error {
            Diagnostic::Engine(error) => crate::mcp::Refusal::startup(*error),
            Diagnostic::Proposal(error) => error.clone().into(),
        }
    }
}
impl From<EngineError> for Failure {
    fn from(error: EngineError) -> Self {
        Self {
            error: Diagnostic::Engine(error),
            message: None,
            recovery: None,
        }
    }
}

impl From<ibis_engine::write::WriteError> for Failure {
    fn from(error: ibis_engine::write::WriteError) -> Self {
        Self {
            error: Diagnostic::Proposal(error),
            message: None,
            recovery: None,
        }
    }
}
/// Why Zotero did not open. Profile names are the person's own choosing, so
/// an agent reads the sentence without them, as it reads none of their paths.
fn zotero_open_failure(error: EngineError, profiles: &[String]) -> Failure {
    Failure::explained(error, human::zotero_failure(error, profiles))
}
/// Why a citation key selected no single reference, with every line that
/// repeats it or the damaged entry that names it.
fn key_failure(
    engine: &Backend<'_>,
    matches: &ArgMatches,
    key: &str,
    error: EngineError,
    libraries_open: bool,
) -> Failure {
    let suggest = error.code == ErrorCode::NotFound && error.reason.is_none() && libraries_open;
    let KeyAdvice {
        warnings,
        suggestions,
        libraries,
    } = if suggest
        || matches!(
            error.reason,
            Some(ErrorReason::DuplicateKey | ErrorReason::DamagedEntry | ErrorReason::AmbiguousKey)
        ) {
        engine.key_advice(key, error.reason)
    } else {
        KeyAdvice::default()
    };
    let mut failure = Failure::explained(
        error,
        human::key_failure(key, error, libraries_open, &warnings, &libraries),
    );
    if suggest {
        let unique = suggestions.first().filter(|key| {
            engine
                .show(&ShowRequest {
                    item: ItemSelector::Key((*key).clone()),
                })
                .is_ok()
        });
        let (command, argument) = match unique {
            Some(key) => ("show", key.as_str()),
            None => ("search", suggestions.first().map_or(key, String::as_str)),
        };
        let mut next = vec!["ibis".into(), command.into()];
        if unique.is_none() && !suggestions.is_empty() {
            next.push("--json".into());
        }
        if argument.starts_with('-') {
            next.extend(library_arguments(matches));
            next.extend(["--".into(), argument.into()]);
        } else {
            next.push(argument.into());
            next.extend(library_arguments(matches));
        }
        let choices = if suggestions.is_empty() {
            String::new()
        } else {
            let keys = suggestions
                .iter()
                .map(|key| format!("'{}'", human::field(key)))
                .collect::<Vec<_>>()
                .join(", ");
            ibis_engine::catalogue::text("cli-key-suggestions", None, &[("keys", &keys)])
                .map(|text| format!("\n{text}"))
                .unwrap_or_default()
        };
        let command = next.iter().map(|arg| human::quoted(arg)).collect::<Vec<_>>().join(" ");
        let route = if unique.is_none() && !suggestions.is_empty() {
            ibis_engine::catalogue::text("cli-ambiguous-suggestion", None, &[])
                .map(|text| format!("\n{text}"))
                .unwrap_or_default()
        } else {
            String::new()
        };
        failure.message = ibis_engine::catalogue::text(
            "cli-key-not-found",
            None,
            &[
                ("key", &human::field(key)),
                ("choices", &choices),
                ("command", &command),
                ("route", &route),
            ],
        );
        failure.recovery = Some(Recovery::Keys(suggestions, next));
    }
    failure
}

fn failed_citation_key(engine: &Backend<'_>, matches: &ArgMatches, keys: &[KeyItem], error: EngineError) -> Failure {
    if error.citation_error.is_some() {
        return error.into();
    }
    // The error names no key; the first key that fails the same way is the one.
    keys.iter()
        .map(|item| &item.key)
        .find(|key| {
            engine
                .show(&ShowRequest {
                    item: ItemSelector::Key((*key).clone()),
                })
                .err()
                == Some(error)
        })
        .map_or_else(
            || Failure::from(error),
            |key| {
                key_failure(
                    engine,
                    matches,
                    key,
                    error,
                    engine.libraries().is_ok_and(|result| !result.libraries.is_empty()),
                )
            },
        )
}
/// Attach a sentence to an engine error without changing its code or reason.
/// A reason has its own sentence; front ends never guess one from the code.
fn explain<T>(result: Result<T, EngineError>, message: impl FnOnce(EngineError) -> String) -> Result<T, Failure> {
    result.map_err(|error| {
        if error.reason.is_some() || error.citation_error.is_some() || error.refusal.is_some() {
            error.into()
        } else {
            Failure::explained(error, message(error))
        }
    })
}

/// What the online reviews `bib fix --dois --names` asks for suggest for
/// `path`, ready for the fix to show and write.
fn suggested_fixes(
    engine: &Backend<'_>,
    path: &Path,
    args: &ArgMatches,
    cancel: &Cancellation,
) -> Result<Vec<EntryFields>, Failure> {
    let mut suggested = Vec::new();
    for (flag, method) in ibis_engine::abilities::bib::suggestions() {
        if !args.get_flag(flag) {
            continue;
        }
        let mut params = json!({"target": {"scope": "bib", "path": path}});
        if method == Method::CheckIdentifiers {
            params["search_titles"] = json!(true);
        }
        if let Response::Engine(Reply::Changes(review)) = dispatch(engine, method, &params, cancel)?.data {
            suggested.extend(review.changes);
        }
    }
    Ok(ibis_engine::online::fixes(&suggested))
}

fn execute<R: BufRead, W: Write + Send, E: Write>(
    supplied: Option<Engine>,
    matches: &ArgMatches,
    defaults: Defaults,
    input: &mut R,
    output: &mut W,
    errors: &mut E,
    mode: OutputMode,
) -> Result<Execution, Failure> {
    let (name, args) = matches.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
    // Unlike files and groups, each of these chooses a single source for the whole command.
    if source_values::<ibis_engine::settings::SharedBib>(matches, "shared-bib").len() > 1 {
        return Err(Failure::new(
            ErrorCode::Usage,
            "Choose only one shared bibliography with --shared-bib.",
        ));
    }
    if source_values::<String>(matches, "zotero-profile").len() > 1 {
        return Err(Failure::new(
            ErrorCode::Usage,
            "Choose only one Zotero profile with --zotero-profile.",
        ));
    }
    // Most commands, including a connected MCP session, never need a second engine.
    let local_engine = std::sync::LazyLock::new(|| {
        supplied
            .map_or_else(headless::engine, Ok)
            .map(|engine| set_up(engine, matches, defaults))
    });
    let engine = || local_engine.as_ref().map_err(|error| *error);
    // `bib export` from the open libraries is the engine's `export-bib`; from a file it is a `bib` change.
    let (name, args) = match args.subcommand() {
        Some(("export", export)) if name == "bib" && export.get_one::<PathBuf>("from").is_none() => {
            (Method::ExportBib.as_str(), export)
        }
        _ => (name, args),
    };
    // Read only the two chosen files, even if the first one names a library.
    let name = if name == Method::Check.as_str() {
        for ability in ibis_engine::abilities::file_checks() {
            let Some(file) = args.get_one::<PathBuf>(ability.id) else {
                continue;
            };
            let manuscript = args
                .get_one::<PathBuf>("document")
                .ok_or(EngineError::new(ErrorCode::Usage))?;
            let absolute = |path: &Path| std::path::absolute(path).map_err(|_| EngineError::new(ErrorCode::BadInput));
            let (data, text, settled) = ability.check_files(
                &absolute(manuscript)?,
                &absolute(file)?,
                ibis_engine::catalogue::language(),
                &Cancellation::default(),
            )?;
            let mut result = success(data, Some(text));
            result.exit_code = ExitCode::from_check(settled);
            return Ok(Execution::local(result));
        }
        if let Some(ability) = ibis_engine::abilities::for_quotation()
            && let Some(doi) = args.get_one::<String>(ability.id)
        {
            return commands::documents::check_quotation(engine()?, ability.id, doi, args, input);
        }
        // `check --online WHAT` is one of the engine's online checks.
        args.get_one::<Method>("online").map_or(name, |method| method.as_str())
    } else {
        name
    };
    // Select the backend where the command runs. A supplied engine is always local.
    let backend = |shared: bool| {
        if shared
            && defaults == Defaults::App
            && let Some(remote) = Backend::shared({
                let saved = matches.clone();
                move || headless::engine().ok().map(|local| set_up(local, &saved, defaults))
            })
        {
            Ok(remote)
        } else {
            engine().map(Backend::Local)
        }
    };
    match name {
        "gdocs" => return word::gdocs::run(engine()?, matches, args, defaults, input, output).map(Execution::Stdio),
        "word" => return word::run(engine()?, matches, args, defaults, input, output),
        "libreoffice" => return libreoffice::run(engine()?, matches, args, defaults, input, output),
        "obsidian" => return obsidian::run(args).map(Execution::local),
        "doctor" => return doctor::run(engine()?, matches, mode, defaults).map(Execution::local),
        "feedback" => return Ok(Execution::local(feedback(args))),
        "uninstall" | "repair" => {
            return uninstall::run(name, args, input, errors, mode.stdin_terminal()).map(Execution::local);
        }
        "agents" => return agents::run(args, input, errors, mode.stdin_terminal()).map(Execution::local),
        "accounts" => return accounts::run(args, input, mode.stdin_terminal()).map(Execution::local),
        "shared-bib" => return shared_bib::run(args).map(Execution::local),
        "proposals" => return proposals::run(args).map(Execution::local),
        "completions" => {
            let shell = args
                .get_one::<clap_complete::Shell>("shell")
                .ok_or(EngineError::new(ErrorCode::Usage))?;
            let script = completions::generate(command(), *shell);
            return Ok(Execution::local(success(
                json!({"shell":shell.to_string(), "script":script}),
                Some(script),
            )));
        }
        "toggle" => {
            explain(
                toggle::run(args.get_one::<PathBuf>("app").map(PathBuf::as_path)),
                |_| cli("cli-toggle-unprepared", &[]),
            )?;
            return Ok(Execution::local(success(json!({"toggled":true}), None)));
        }
        "preview" => {
            open_preview(args, preview_library(matches)?, input)?;
            return Ok(Execution::local(success(json!({"opened":true}), None)));
        }
        "serve" => return serve(engine()?, matches, args, defaults, input, output),
        "zotero-web" => return zotero_web::run(&Backend::Local(engine()?), args, input).map(Execution::local),
        "settings" => {
            let import = args
                .subcommand_matches("import")
                .is_some_and(|args| !args.get_flag("dry-run"));
            return settings_backup::run(args, &backend(import)?).map(Execution::local);
        }
        "projects" => {
            let write = matches!(args.subcommand_name(), Some("create" | "rename" | "remove" | "update"));
            return writings::run(engine()?, args, &backend(write)?).map(Execution::local);
        }
        // A folder is kept before any library opens: until then it has none.
        "sources" if args.get_one::<String>("action").is_some_and(|action| action == "keep") => {
            return sources::keep(&backend(true)?, matches).map(Execution::local);
        }
        _ => {}
    }
    if name == "mcp" {
        let backend = backend(true)?;
        let started = mcp::operation_start();
        if let Backend::Remote(remote) = &backend {
            // A lost relay falls back with a fresh selection in Resume.
            remote
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .fallback = None;
        }
        let mut libraries = ServedLibraries::new(matches, "mcp", defaults);
        let startup = libraries.open(&backend);
        if let Some(failure) = &startup {
            write_stream(
                errors,
                format!("ibis: {}\n", terminal_display(&failure.sentence())).as_bytes(),
            )
            .map_err(|error| Failure::new(ErrorCode::Internal, human::write_failure(&error)))?;
        }
        let settings_client = args.get_one::<String>("settings-client").map(String::as_str);
        let resume = daemon::mcp::relay(
            &backend,
            &mut *input,
            &mut *output,
            crate::headless::McpOptions {
                client: settings_client.map(str::to_owned),
                library_problem: startup.as_ref().map(Failure::engine_error),
            },
            &mut libraries,
        );
        let result = match resume {
            Ok(Some(resume)) => {
                let engine = engine()?;
                let startup = if matches!(backend, Backend::Remote(_)) {
                    libraries.open(&Backend::Local(engine))
                } else {
                    startup
                };
                let session = mcp_session(settings_client, startup.as_ref().map(Failure::refusal));
                resume.serve(engine, session, input, output, &mut libraries)
            }
            Ok(None) => Ok(()),
            Err(error) => Err(error),
        };
        if let Some(started) = started {
            let status = match &result {
                Ok(()) => "ok",
                Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => "disconnected",
                Err(_) => "error",
            };
            let _ = write_stream(errors, mcp::operation_line(started, "mcp", status).as_bytes());
        }
        return Ok(Execution::Stdio(match result {
            Ok(()) => ExitCode::Ok,
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::Ok,
            Err(_) => ExitCode::Internal,
        }));
    }
    // Consent to sending a pack belongs to this process, never the shared engine.
    let sends = sends_a_pack(name);
    let backend = backend(!sends && command_method(name).is_ok())?;
    // Keep stdout machine-readable and tell the person before any lookup, even with --json.
    if !sends
        && let Some(ability) = ibis_engine::abilities::find(name)
        && ability.mode.is_none()
        && matches!(ability.online, ibis_engine::abilities::Online::Asks(_))
    {
        let notice = cli(&format!("{}-sends", ability.id), &[]);
        write_stream(errors, format!("{notice}\n").as_bytes())
            .map_err(|error| Failure::new(ErrorCode::Internal, human::write_failure(&error)))?;
    }
    let opened = open_libraries(&backend, matches, name, defaults)?;
    if let Some(file) = &opened.beside {
        let note = cli("cli-bib-beside", &[("path", &human::field(file))]);
        write_stream(errors, format!("ibis: {}\n", terminal_display(&note)).as_bytes())
            .map_err(|error| Failure::new(ErrorCode::Internal, human::write_failure(&error)))?;
    }
    if name == "sources" {
        return sources::run(engine()?, matches, args, &opened.names, &opened.tokens).map(Execution::local);
    }
    if name == "cite"
        && args
            .get_one::<PathBuf>("keys-from")
            .is_some_and(|path| path == Path::new("-"))
        && mode.stdin_terminal()
    {
        write_stream(errors, format!("ibis: {}\n", cli("cli-keys-waiting", &[])).as_bytes())
            .map_err(|error| Failure::new(ErrorCode::Internal, human::write_failure(&error)))?;
    }
    run_method(&backend, matches, name, args, opened, input, mode).map_err(|failure| match backend.lost() {
        Some(sentence) => Failure::new(ErrorCode::SourceUnavailable, cli(sentence, &[])),
        None => failure,
    })
}

fn mcp_session(settings_client: Option<&str>, startup: Option<crate::mcp::Refusal>) -> crate::mcp::Session {
    let session = startup
        .map_or_else(crate::mcp::Session::default, crate::mcp::Session::without_libraries)
        .with_settings_client(settings_client);
    // `for_app` follows the same settings as `cite --for-app`. Proposals live beside them.
    match settings_backup::settings_file() {
        Ok((_, path)) => session.with_formats(path),
        Err(failure) => session.without_formats(failure.refusal()),
    }
}

/// `ibis serve`. With `--app-libraries` it follows the app: when the
/// choice changes, the next request runs on a fresh engine with the new
/// libraries, since an engine has no way to close one.
fn serve<R: BufRead, W: Write + Send>(
    engine: &Engine,
    matches: &ArgMatches,
    args: &ArgMatches,
    defaults: Defaults,
    input: R,
    output: W,
) -> Result<Execution, Failure> {
    let mut libraries = ServedLibraries::new(matches, "serve", defaults);
    let engine = libraries.configure(engine.clone());
    if let Some(failure) = libraries.open(&Backend::Local(&engine)) {
        return Err(failure);
    }
    // A process the app starts speaks the app's language, as the Word
    // pane does; the command line otherwise stays English.
    if let Some(tag) = args.get_one::<String>("language") {
        ibis_engine::catalogue::use_language(ibis_core::contract::Language::negotiate([tag.as_str()]));
    }
    let refresh = || {
        if !libraries.refresh() {
            return None;
        }
        let engine = libraries.configure(set_up(headless::engine().ok()?, matches, defaults));
        // A failed open still swaps: requests then say why, and the next one retries.
        let problem = libraries
            .open(&Backend::Local(&engine))
            .as_ref()
            .map(Failure::engine_error);
        Some((engine, problem))
    };
    Ok(Execution::Stdio(
        match crate::server::serve_refreshing(engine, input, output, refresh) {
            Ok(()) => ExitCode::Ok,
            Err(protocol::FrameError::Io) => ExitCode::Internal,
            Err(_) => ExitCode::BadInput,
        },
    ))
}

/// The libraries a long-running server opened, and the app choice it follows.
struct ServedLibraries<'a> {
    matches: &'a ArgMatches,
    name: &'static str,
    defaults: Defaults,
    app: Option<app_libraries::Watch>,
    retry_open: bool,
}

impl<'a> ServedLibraries<'a> {
    fn new(matches: &'a ArgMatches, name: &'static str, defaults: Defaults) -> Self {
        Self {
            matches,
            name,
            defaults,
            app: (defaults == Defaults::App && matches.get_flag("app-libraries")).then(app_libraries::Watch::new),
            retry_open: false,
        }
    }

    fn configure(&self, engine: Engine) -> Engine {
        match self.app.as_ref().and_then(|app| app.choice.as_ref().ok()) {
            Some(app) => engine.with_zotero_better_bibtex(app.better_bibtex),
            None => engine,
        }
    }

    fn open(&mut self, backend: &Backend<'_>) -> Option<Failure> {
        let failure = open_libraries_using(backend, self.matches, self.name, self.defaults, || {
            self.app
                .as_ref()
                .map_or_else(app_libraries::load, |app| app.choice.clone())
        })
        .err();
        self.retry_open = failure.is_some() && self.app.as_ref().is_some_and(|app| app.choice.is_ok());
        failure
    }

    fn refresh(&mut self) -> bool {
        self.app.as_mut().is_some_and(|app| app.refresh() || self.retry_open)
    }
}

#[derive(Default)]
struct OpenedLibraries {
    unread_bibliography: Vec<ibis_engine::BibliographyName>,
    /// The only `.bib` in this folder, read because nothing was named or chosen.
    beside: Option<String>,
    names: std::collections::BTreeMap<String, String>,
    tokens: std::collections::BTreeMap<LibraryId, String>,
}

/// With no library named or chosen, a folder's only `.bib` is the one meant. Of
/// several, the person says which.
fn bib_beside(unchosen: Failure) -> Result<(String, PathBuf), Failure> {
    let folder = std::env::current_dir().ok().and_then(|folder| folder.read_dir().ok());
    let mut found: Vec<_> = folder
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) && path.is_file())
        .filter_map(|path| Some((path.file_name()?.to_str()?.to_owned(), path)))
        .filter(|(name, _)| !name.starts_with('.'))
        .collect();
    found.sort();
    if found.len() > 1 {
        let names: Vec<_> = found.iter().map(|(name, _)| human::field(name)).collect();
        return Err(Failure::explained(
            unchosen.engine_error(),
            cli(
                "cli-bibs-beside",
                &[("names", &names.join(", ")), ("first", &human::quoted(&found[0].0))],
            ),
        ));
    }
    found.pop().ok_or(unchosen)
}

/// Opens the libraries named here (or chosen in the app), retaining each
/// display name and the adapter token from that exact initial read.
fn open_libraries(
    engine: &Backend<'_>,
    matches: &ArgMatches,
    name: &str,
    defaults: Defaults,
) -> Result<OpenedLibraries, Failure> {
    open_libraries_using(engine, matches, name, defaults, app_libraries::load)
}

fn union<T: Clone + Eq>(named: &mut Vec<T>, chosen: &[T]) -> Vec<T> {
    let mut all = std::mem::take(named);
    for id in chosen {
        if !all.contains(id) {
            all.push(id.clone());
        }
    }
    all
}

fn open_libraries_using(
    engine: &Backend<'_>,
    matches: &ArgMatches,
    name: &str,
    defaults: Defaults,
    load_app: impl FnOnce() -> Result<app_libraries::AppLibraries, Failure>,
) -> Result<OpenedLibraries, Failure> {
    let cancel = Cancellation::default();
    let mut names = std::collections::BTreeMap::new();
    let mut tokens = std::collections::BTreeMap::new();
    let mut files = source_values::<PathBuf>(matches, "file");
    let named_groups = source_values::<u64>(matches, "zotero-group");
    let named_personal = matches.get_flag("zotero");
    let sources = source_values::<String>(matches, "source");
    let web = source_values::<ibis_engine::settings::WebLibrary>(matches, "zotero-web");
    let shared = named_shared_bib(matches);
    let mut named = !files.is_empty()
        || !named_groups.is_empty()
        || named_personal
        || !sources.is_empty()
        || !web.is_empty()
        || shared.is_some();
    let mut allow_partial = false;
    let mut unread_bibliography = Vec::new();
    // A manuscript checked or packed with no library named goes by the .bib
    // it names itself, as LaTeX, Pandoc or Typst would build it. A check can do
    // with part of it; the others can't, or they would leave papers out or cite the wrong one.
    if !named
        && !matches.get_flag("app-libraries")
        && let Some((verb, args)) = matches.subcommand()
        && (sends_a_pack(verb)
            || matches!(verb, "check" | "pack" | "carry" | "correct-pages")
            || ibis_engine::abilities::find(verb)
                .is_some_and(|ability| ability.takes.contains(&ibis_engine::abilities::Takes::Document)))
        // Beside the real manuscript, wherever the person's link to it is.
        && let Some(document) = commands::chosen(args, "document")?
    {
        (files, unread_bibliography) = ibis_engine::bibliography_files(&document, &cancel)?;
        allow_partial = verb == "check" && files.len() + unread_bibliography.len() > 1;
        if let Some(missing) = unread_bibliography.first()
            && !(allow_partial && !files.is_empty())
        {
            let shown = |path: &Path| {
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                human::field(&ibis_core::syntax::manuscript::bibliography_label(&name))
            };
            let missing = missing.as_ref().map_err(|line| {
                Failure::new(
                    ErrorCode::BadInput,
                    cli(
                        "cli-own-bibliography-unreadable",
                        &[("document", &shown(&document)), ("line", &human::field(line))],
                    ),
                )
            })?;
            return Err(Failure::new(
                ErrorCode::NotFound,
                cli(
                    "cli-own-bibliography-missing",
                    &[("document", &shown(&document)), ("path", &shown(missing))],
                ),
            ));
        }
        named = !files.is_empty();
    }
    // Named libraries replace the app's; servers read the app's only when asked. A
    // preloaded engine never reads the app's settings, and says so if asked to.
    let asked = matches.get_flag("app-libraries");
    if asked && defaults == Defaults::None {
        return Err(Failure::new(
            ErrorCode::Usage,
            cli("cli-app-libraries-unavailable", &[]),
        ));
    }
    // Both would be the one chosen library: never read one in place of the other.
    if asked && shared.is_some() {
        return Err(Failure::new(ErrorCode::Usage, cli("cli-shared-bib-with-app", &[])));
    }
    // Records sent on stdin are cited with no library: none is opened.
    if matches
        .subcommand_matches("cite")
        .is_some_and(|cite| cite.get_flag("records"))
    {
        return if named || asked {
            Err(Failure::new(ErrorCode::Usage, cli("cli-records-with-libraries", &[])))
        } else {
            Ok(OpenedLibraries::default())
        };
    }
    // An explicit libraries call manages its own sources.
    let called = matches
        .subcommand_matches("call")
        .and_then(|call| call.get_one::<Method>("method"))
        .copied();
    let transient = called == Some(Method::Libraries);
    let reads_app = name == "word"
        || matches
            .subcommand_matches("reference-set")
            .is_some_and(|args| args.contains_id("collection") || args.contains_id("cited"))
        || command_method(name).is_ok_and(Method::reads_app)
            && !ibis_engine::abilities::find(name)
                .is_some_and(|ability| ability.reads == ibis_engine::abilities::Reads::Nothing)
        || (!transient && called.is_some_and(Method::reads_app));
    // Checking references online needs no library, so with none chosen only
    // the online services are asked. Settings that exist but fail still stop it.
    let online_only = matches
        .subcommand_matches("verify")
        .is_some_and(|verify| verify.get_flag("online"));
    let mut beside = None;
    let app = if asked || (defaults == Defaults::App && !named && reads_app) {
        match load_app() {
            Ok(app) => Some(app),
            Err(failure)
                if online_only && !asked && failure.engine_error().reason == Some(ErrorReason::NoLibraryChosen) =>
            {
                None
            }
            Err(failure) if !asked && failure.engine_error().reason == Some(ErrorReason::NoLibraryChosen) => {
                let (name, file) = bib_beside(failure)?;
                beside = Some(name);
                files.push(file);
                None
            }
            Err(failure) => return Err(failure),
        }
    } else {
        None
    };
    use ibis_engine::settings::LibrarySetting::*;
    let mut selection = app_libraries::Selection {
        chosen: shared
            .map(SharedBib)
            .or_else(|| app.as_ref().map(|app| app.choice.clone())),
        files,
        adapter_directory: (!sources.is_empty() || transient)
            .then(|| std::env::current_dir().ok())
            .flatten(),
        adapters: sources,
        zotero: named_personal
            .then_some(ZoteroLibrary::User)
            .into_iter()
            .chain(named_groups.iter().copied().map(ZoteroLibrary::Group))
            .collect(),
        zotero_profile: source_values::<String>(matches, "zotero-profile")
            .pop()
            .or_else(|| app.as_ref()?.profile.clone()),
        kept_web: name == "verify"
            && !online_only
            && (!web.is_empty() || app.as_ref().is_some_and(|app| matches!(app.choice, ZoteroWeb(_)))),
        zotero_web: web,
        better_bibtex: app.as_ref().map(|app| app.better_bibtex).or_else(|| {
            (defaults == Defaults::App && (named_personal || !named_groups.is_empty()))
                .then(app_libraries::better_bibtex)
        }),
    };
    // Explicit inputs take precedence. Each manager replaces its whole
    // selection on open, so request the union in a single read.
    match &mut selection.chosen {
        Some(Bibtex(file)) if selection.files.contains(file) => selection.chosen = None,
        Some(Zotero(groups)) if !selection.zotero.is_empty() => {
            let all = union(&mut selection.zotero, groups.libraries());
            *groups = ibis_engine::settings::ZoteroLibraries::new(all).ok_or(EngineError::new(ErrorCode::BadInput))?;
        }
        Some(ZoteroWeb(groups)) if !selection.zotero_web.is_empty() => {
            let all = union(&mut selection.zotero_web, groups.libraries());
            *groups = ibis_engine::settings::WebLibraries::new(all).ok_or(EngineError::new(ErrorCode::BadInput))?;
        }
        _ => {}
    }
    if let Some(path) = selection.files.iter().find(|path| path.to_str().is_none()) {
        return Err(Failure::new(
            ErrorCode::BadInput,
            cli(
                "cli-file-name-invalid",
                &[("path", &human::field(&path.display().to_string()))],
            ),
        ));
    }
    let zotero_failure = |error: EngineError| {
        let profiles = if error.reason == Some(ErrorReason::ZoteroProfileNeeded) {
            zotero_profiles(engine, &cancel)
        } else {
            vec![]
        };
        zotero_open_failure(error, &profiles)
    };
    let explain = |error: EngineError| match selection.chosen.as_ref() {
        _ if selection.kept_web && error.reason == Some(ErrorReason::ZoteroWebUnfinished) => {
            zotero_web::open_failure(error)
        }
        Some(Bibtex(path)) => Failure::explained(
            error,
            cli(
                "cli-chosen-library-unopened",
                &[
                    ("app", ibis_engine::settings::APP),
                    ("reason", &human::file_reason(path, error)),
                ],
            ),
        ),
        Some(Zotero(_)) => zotero_failure(error),
        Some(ZoteroWeb(_)) => zotero_web::open_failure(error),
        Some(SharedBib(_)) => shared_bib::failure(error),
        None => Failure::from(error),
    };
    let lifetime = match name {
        "mcp" => headless::Lifetime::Session,
        // Do not reuse a cached copy of a bibliography that failed to reopen.
        _ if allow_partial || transient || (asked && named) => headless::Lifetime::Transient,
        // A shared session would go on with the copy it read before the last fetch.
        _ if matches!(selection.chosen, Some(SharedBib(_))) => headless::Lifetime::Transient,
        _ => headless::Lifetime::Shared,
    };
    let mut scope = selection.clone();
    scope.files = headless::selection_paths(&selection.files);
    engine.select(scope, lifetime).map_err(explain)?;
    if let Some(app) = &app
        && selection.chosen.is_some()
    {
        for library in engine.libraries()?.libraries {
            let shown = match library.zotero {
                Some(ZoteroLibrary::Group(group)) => format!("Zotero group {group} (chosen in {})", app.app),
                Some(_) => format!("Zotero (chosen in {})", app.app),
                None => format!("Library chosen in {}", app.app),
            };
            names.insert(library.id.as_str().to_owned(), shown);
        }
    } else if let Some(SharedBib(bib)) = &selection.chosen {
        for library in engine.libraries()?.libraries {
            if library.kind == ibis_core::contract::LibraryKind::SharedBib {
                names.insert(library.id.as_str().to_owned(), bib.name());
            }
        }
    }
    for path in &selection.files {
        match engine.open_file(path, &cancel) {
            Ok(library) => {
                names.insert(library.as_str().to_owned(), path.display().to_string());
            }
            Err(error)
                if allow_partial
                    && error.code != ErrorCode::Cancelled
                    && (!names.is_empty() || Some(path) != selection.files.last()) =>
            {
                unread_bibliography.push(Ok(path.clone()));
            }
            Err(error) => return Err(Failure::explained(error, human::file_failure(path, error))),
        }
    }
    for source in &selection.adapters {
        let (name, library) = split_source(source);
        let (info, token) = engine.open_source(name, library, &cancel)?;
        // People see the source as they typed it.
        names.insert(info.id.as_str().to_owned(), source.clone());
        tokens.insert(info.id, token);
    }
    // An explicit Word refresh needs the corrections before it writes fields.
    let reload = matches
        .subcommand_matches("word")
        .is_some_and(|word| word.subcommand_name() == Some("refresh"));
    if !selection.zotero.is_empty() {
        let params = json!({"action":"open-zotero","libraries":selection.zotero,"profile":selection.zotero_profile,"reload":reload});
        let configured = match engine {
            Backend::Local(engine) => {
                Some(Engine::clone(engine).with_zotero_better_bibtex(selection.better_bibtex.unwrap_or(true)))
            }
            Backend::Remote(_) => None,
        };
        let local = configured.as_ref().map(Backend::Local);
        dispatch(local.as_ref().unwrap_or(engine), Method::Libraries, &params, &cancel).map_err(zotero_failure)?;
    }
    if !selection.kept_web && !selection.zotero_web.is_empty() {
        let params = json!({"action":"open-zotero-web","libraries":selection.zotero_web,"reload":reload});
        dispatch(engine, Method::Libraries, &params, &cancel).map_err(zotero_web::open_failure)?;
    }
    Ok(OpenedLibraries {
        beside,
        names,
        tokens,
        unread_bibliography,
    })
}

/// Whether any library is open.
fn libraries_open(engine: &Backend<'_>) -> bool {
    engine.libraries().is_ok_and(|result| !result.libraries.is_empty())
}

/// What the open libraries hold, so an empty answer can say why.
fn holdings(engine: &Backend<'_>) -> human::Holdings {
    match engine.libraries() {
        // Entries Ibis skipped are still references; the note about warnings says why they are absent.
        Ok(result)
            if result
                .libraries
                .iter()
                .any(|library| library.objects > 0 || library.warnings_total > 0) =>
        {
            human::Holdings::References
        }
        Ok(result) if !result.libraries.is_empty() => human::Holdings::Empty,
        _ => human::Holdings::NoLibrary,
    }
}

/// Options that describe themselves from the method's own schema.
fn flags(method: Method) -> impl Fn(&str, &'static str) -> Arg {
    let schema = method.params_schema();
    move |field, label| option(&schema, field, label)
}

/// Runs an engine method once its libraries are open.
fn run_method<R: BufRead>(
    engine: &Backend<'_>,
    matches: &ArgMatches,
    name: &str,
    args: &ArgMatches,
    opened: OpenedLibraries,
    input: &mut R,
    mode: OutputMode,
) -> Result<Execution, Failure> {
    let names = opened.names;
    let out = out::Out::configured(mode, matches);
    let cancel = Cancellation::default();
    let method = command_method(name).map_err(EngineError::new)?;
    let step = commands::run(commands::Run {
        engine,
        matches,
        args,
        names: &names,
        unread_bibliography: &opened.unread_bibliography,
        input,
        mode,
        out,
        cancel: &cancel,
        method,
        command: name,
    })?;
    let params = match step {
        commands::Step::Ask(params) => params,
        commands::Step::Done(execution) => return Ok(*execution),
    };
    let result = explain(
        dispatch(engine, method, &params, &cancel),
        |EngineError { code, .. }| match code {
            ErrorCode::BadInput
                if method == Method::Styles && params["query"].as_str().is_some_and(|query| query.len() > 1024) =>
            {
                cli("cli-search-words-too-long", &[])
            }
            ErrorCode::BadInput if method == Method::Styles => cli("cli-styles-limit", &[]),
            ErrorCode::NotFound if matches!(method, Method::Quote | Method::PageImage) => {
                cli("cli-attachment-not-found", &[])
            }
            code => human::code_sentence(code),
        },
    )?;
    // A report command's JSON is the report itself, without the ability protocol's tag and metadata.
    if matches.get_flag("json")
        && let Response::Engine(Reply::Ability(answer)) = result.data
    {
        let data = match answer.value {
            ability::AbilityAnswer::Report(report) => Response::Local(Value::Object(report)),
            _ => Response::Engine(Reply::Ability(answer)),
        };
        return Ok(Execution::Result(DispatchResult { data, ..result }, None));
    }
    if method == Method::Styles && args.get_flag("locales") && !matches.get_flag("json") {
        return Ok(Execution::Result(human::locale_list(result), None));
    }
    Ok(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(engine), &names, out),
        None,
    ))
}

fn parse_json(bytes: &[u8]) -> Result<Value, EngineError> {
    protocol::parse_json(bytes).map_err(|_| EngineError::new(ErrorCode::BadInput))
}
/// Records on stdin: more than a request may hold is a resource limit (#1539).
fn stdin_records(input: &mut impl BufRead) -> Result<Value, EngineError> {
    let mut bytes = vec![];
    input
        .take(protocol::MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
    if bytes.len() > protocol::MAX_REQUEST_BYTES {
        return Err(EngineError::new(ErrorCode::ResourceLimit));
    }
    parse_json(&bytes)
}
fn stdin_json(input: &mut impl BufRead) -> Result<Value, EngineError> {
    let mut bytes = vec![];
    input
        .take(protocol::MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
    parse_json(&bytes)
}
#[derive(Default)]
struct Presentation<'a> {
    look: look::Look,
    libraries: &'a str,
    // Only search/libraries: every source field was escaped before styling.
    terminal_summary: bool,
    notes: &'a [String],
    keys_only: bool,
}

fn emit_plain(
    json: bool,
    result: Result<DispatchResult, Failure>,
    output: &mut impl Write,
    errors: &mut impl Write,
    mode: OutputMode,
    look: look::Look,
) -> u8 {
    let presentation = Presentation {
        look,
        ..Presentation::default()
    };
    emit(json, result, None, presentation, output, errors, mode)
}

/// What a terminal shows in its own way.
fn kind(result: &DispatchResult) -> look::Kind {
    match &result.data {
        Response::Engine(Reply::Check(_)) => look::Kind::Check,
        Response::Engine(Reply::Show(_)) => look::Kind::Reference,
        Response::Local(data) if data.is_null() || data.get("help").is_some() => look::Kind::Help,
        _ => look::Kind::Other,
    }
}

fn emit(
    json: bool,
    result: Result<DispatchResult, Failure>,
    citing: Option<&human::Citing>,
    presentation: Presentation<'_>,
    output: &mut impl Write,
    errors: &mut impl Write,
    mode: OutputMode,
) -> u8 {
    // Continuation lines are indented, so no text inside a message can pass
    // for a separate `ibis:` diagnostic.
    let mut diagnostics = String::new();
    let look = presentation.look;
    let failed = result.is_err();
    let kind = result.as_ref().map(kind).unwrap_or_default();
    let mut say = |line: &str| {
        let text = look::dress(look::Kind::Help, &terminal_display(line), look.errors);
        let mut lines = text.split('\n');
        let name = if failed {
            look.errors.red("ibis:")
        } else {
            look.errors.bold("ibis:")
        };
        diagnostics.push_str(&name);
        diagnostics.push(' ');
        diagnostics.push_str(lines.next().unwrap_or_default());
        diagnostics.push('\n');
        for line in lines {
            if !line.is_empty() {
                diagnostics.push_str("  ");
                diagnostics.push_str(line);
            }
            diagnostics.push('\n');
        }
    };
    let (mut code, encoded) = (|| {
        let source_note = result.as_ref().is_ok_and(|result| result.source_findings).then(|| {
            let json_flag = if json { " --json" } else { "" };
            cli(
                "cli-source-findings",
                &[("libraries", presentation.libraries), ("json", json_flag)],
            )
        });
        let refused_citation = !json && citing.is_some() && result.as_ref().is_ok_and(|result| result.text.is_none());
        if !refused_citation && let Some(note) = &source_note {
            say(note);
        }
        if !json {
            for note in presentation.notes {
                say(note);
            }
            if let Ok(result) = &result
                && let Response::Engine(Reply::Quote(quote)) = &result.data
            {
                say(&quote.value.notice);
            }
        }
        if !json && let (Ok(result), Some(citing)) = (&result, citing) {
            let (citation, writing) = match &result.data {
                Response::Engine(Reply::Citation(result)) => (Some(&result.value), None),
                Response::Writing(writing) => (Some(&writing.citation), Some(writing)),
                _ => (None, None),
            };
            let project_blocked = writing
                .and_then(|writing| writing.assessment.as_ref())
                .is_some_and(|assessment| assessment.state == ibis_engine::ProjectAssessmentState::Conflict);
            if let Some(citation) = citation
                && (!project_blocked
                    || citation.outcomes.iter().any(|outcome| {
                        matches!(
                            outcome,
                            ItemOutcome::Refused {
                                error: CitationError::ChangedItem | CitationError::MissingItem,
                                ..
                            }
                        )
                    }))
            {
                for line in human::citation_report(citation, citing, result.text.is_some()) {
                    say(&line);
                }
                for line in &citing.repeated {
                    say(line);
                }
            }
            if let Some(project) = writing.and_then(|writing| writing.bibliography.as_ref()) {
                say(&human::project_report(project));
            }
            if let Some(message) = writing
                .and_then(|writing| writing.assessment.as_ref())
                .and_then(|assessment| assessment.message.as_deref())
            {
                say(message);
            }
            if refused_citation {
                if let Some(note) = &source_note {
                    say(note);
                }
                return (result.exit_code.value(), Vec::new());
            }
        }
        let (code, envelope, text) = match result.and_then(|result| result.bounded().map_err(Failure::from)) {
            Ok(result) => (result.exit_code, json!(Envelope::success(result.data)), result.text),
            Err(failure) => {
                // The sentence goes to stderr in both modes; --json adds the diagnostic on stdout.
                say(&failure.sentence());
                let code = failure.code().exit_code();
                if !json {
                    return (code.value(), Vec::new());
                }
                let mut envelope = match failure.error {
                    Diagnostic::Engine(error) => json!(Envelope::<Value>::failure(error)),
                    Diagnostic::Proposal(error) => json!(Envelope::<Value, _>::failure_with(Problem::from(error))),
                };
                match failure.recovery {
                    Some(Recovery::Keys(suggestions, next)) => {
                        envelope["error"]["suggestions"] = json!(suggestions);
                        envelope["error"]["next"] = json!(next);
                    }
                    Some(Recovery::CompletedVaults(vaults)) => envelope["error"]["completed_vaults"] = vaults,
                    None => (),
                }
                (code, envelope, None)
            }
        };
        let encoded = if json {
            ibis_engine::wire::encode(&envelope, protocol::MAX_RESPONSE_BYTES).ok()
        } else if let Some(text) = text {
            Some(text.into_bytes())
        } else {
            envelope
                .get("data")
                .and_then(|data| serde_json::to_vec_pretty(data).ok())
        };
        let Some(mut encoded) = encoded else {
            return (
                ExitCode::Internal.value(),
                if json {
                    format!("{}\n", json!(Envelope::<Value>::failure(ErrorCode::Internal))).into_bytes()
                } else {
                    Vec::new()
                },
            );
        };
        let person = mode.stdout_terminal() || look.output.width.is_some();
        if !json && person && !presentation.terminal_summary {
            let safe = terminal_display(&String::from_utf8_lossy(&encoded));
            encoded = look::dress(kind, &safe, look.output).into_bytes();
        }
        // An empty keys-only selection has no lines, including no trailing newline.
        if json || !presentation.keys_only || !encoded.is_empty() {
            encoded.push(b'\n');
        }
        (code.value(), encoded)
    })();
    if let Err(error) = write_stream(output, &encoded) {
        // A reader that closed the pipe early (`| head`) asked for no more, so nothing went wrong.
        if error.kind() != std::io::ErrorKind::BrokenPipe {
            say(&human::write_failure(&error));
            code = ExitCode::Internal.value();
        }
    }
    if let Err(error) = write_stream(errors, diagnostics.as_bytes())
        && error.kind() != std::io::ErrorKind::BrokenPipe
    {
        code = ExitCode::Internal.value();
    }
    code
}

/// Tell a person at a terminal what Ibis found out after an earlier command had
/// ended. A script is told nothing, so the next person still is.
pub fn tell_news(errors: &mut impl Write, mode: OutputMode) {
    if mode.stderr_terminal()
        && let Ok((_, settings)) = settings_backup::settings_file()
        && let Some(news) = ibis_engine::write::Proposals::beside(&settings).news(Language::English)
    {
        let _ = write_stream(
            errors,
            format!("ibis: {}\n", terminal_display(&news).replace('\n', "\n  ")).as_bytes(),
        );
    }
}

fn write_stream(stream: &mut impl Write, bytes: &[u8]) -> std::io::Result<()> {
    stream.write_all(bytes).and_then(|()| stream.flush())
}

/// Terminal presentation escapes control sequences and invisible direction overrides;
/// canonical strings in --json output remain byte-for-byte unchanged.
fn terminal_display(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        if human::is_hidden(character) || matches!(character, '\u{200e}' | '\u{200f}') {
            output.extend(character.escape_unicode());
        } else {
            output.push(character);
        }
    }
    output
}

/// An unknown style's message, naming up to three styles whose titles or ids hold
/// the words typed ("chicago", "harvard"), so the next try can succeed.
fn unknown_style(style: &str) -> String {
    if ibis_engine::outputs::is_custom_style(style) {
        return cli("reason-unknown-style", &[]);
    }
    let choices = ibis_engine::outputs::close_styles(style, 3);
    if choices.is_empty() {
        return cli("cli-style-unknown", &[("style", &human::field(style))]);
    }
    cli(
        "cli-style-unknown-close",
        &[("style", &human::field(style)), ("choices", &choices.join(", "))],
    )
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn ibis_alone_lists_the_everyday_commands_in_order_and_names_the_rest() {
        let mut shown = Vec::new();
        let ran = run(
            vec!["ibis".into()],
            &b""[..],
            &mut shown,
            Vec::new(),
            OutputMode::Terminal,
        );
        let shown = look::plain(&String::from_utf8(shown).unwrap());
        assert_eq!(ran, 0);
        let listed = shown.lines().skip_while(|line| *line != "Every day:").skip(1);
        let listed: Vec<_> = listed.take_while(|line| !line.is_empty()).collect();
        let names: Vec<_> = listed
            .iter()
            .filter_map(|line| {
                line.strip_prefix("  ")?
                    .split(' ')
                    .next()
                    .filter(|name| !name.is_empty())
            })
            .collect();
        assert_eq!(names, EVERYDAY, "{shown}");
        assert!(shown.contains("ibis help        all commands"));
        let all = command_help("ibis", None).text.unwrap();
        assert!(
            command()
                .get_subcommands()
                .all(|c| c.is_hide_set() || all.contains(c.get_name()))
        );
    }

    #[test]
    fn a_mistyped_command_says_what_to_type_instead() {
        let said = |typed: &[&str]| {
            let mut errors = Vec::new();
            let words = std::iter::once("ibis")
                .chain(typed.iter().copied())
                .map(Into::into)
                .collect();
            let ran = run(words, &b""[..], Vec::new(), &mut errors, OutputMode::Terminal);
            assert_eq!(ran, ExitCode::Usage.value(), "{typed:?}");
            look::plain(&String::from_utf8(errors).unwrap())
        };
        for (typed, told) in [
            (&["serch", "lantern"][..], "ibis search lantern"),
            (&["10.1234/lanterns"], "ibis add 10.1234/lanterns --bib"),
            // The .bib may already have it.
            (&["10.1234/lanterns"], "ibis search 10.1234/lanterns"),
            (&["northern caves"], "ibis search \"northern caves\""),
            (&["bib", "draft.md"], "check, fix"),
            (&["cite", "--styel", "apa", "fen2023clouds"], "Did you mean:  --style"),
            (&["add", "10.1234/lanterns"], "--to-zotero"),
        ] {
            let text = said(typed);
            assert!(text.contains(told), "{typed:?}: {text}");
            assert!(!text.contains("Usage:"), "{text}");
        }
        // Every everyday command explains itself when it is typed alone.
        let listed = command();
        for name in EVERYDAY {
            let help = listed
                .find_subcommand(name)
                .unwrap()
                .get_after_help()
                .map(ToString::to_string);
            let example = help.is_some_and(|help| help.contains(&format!("  ibis {name} ")));
            let short = command_help("ibis", Some(&name.to_owned())).text.unwrap();
            assert!(
                short.lines().count() <= 16 && short.ends_with(&format!("ibis {name} --help")),
                "{short}"
            );
            assert_eq!(short.contains("Examples:"), example, "{short}");
            // `undo` alone does something: it shows the last change.
            if name != "undo" {
                let text = said(&[name]);
                assert!(text.contains(&format!("ibis help {name}")), "{text}");
                assert_eq!(text.contains("For example:  ibis "), example, "{text}");
            }
        }
    }

    #[test]
    fn the_help_and_the_guide_name_every_exit_code() {
        let guide = include_str!("../../../docs/cli.md");
        let help = root_help();
        for code in ExitCode::ALL {
            let (value, meaning) = (code.value(), code.meaning());
            assert!(help.contains(&format!("  {value:<4} {meaning}\n")), "{value}");
            assert!(guide.contains(&format!("| {value} | {meaning} |")), "{value}");
        }
    }

    #[test]
    fn every_command_has_an_example_that_ibis_can_read() {
        fn shown(of: &Command, typed: &str, all: &mut Vec<(String, Command)>) {
            for inner in of
                .get_subcommands()
                .filter(|c| !c.is_hide_set() && c.get_name() != "help")
            {
                let typed = format!("{typed}{} ", inner.get_name());
                shown(inner, &typed, all);
                all.push((typed, inner.clone()));
            }
        }
        let mut all = Vec::new();
        shown(&command(), "ibis ", &mut all);
        for (start, shown) in all {
            let help = shown.get_after_help().map(ToString::to_string).unwrap_or_default();
            let lines = help
                .lines()
                .map(str::trim)
                .map(|line| line.split("  #").next().unwrap_or(line).trim());
            let lines: Vec<_> = lines.filter(|line| format!("{line} ").starts_with(&start)).collect();
            assert!(!lines.is_empty(), "{start}has no example");
            // What a shell would do with a pipe or a file is not Ibis's to read.
            for line in lines.iter().filter(|line| !line.contains(['|', '<', '>', '\''])) {
                let quoted = line.split('"').enumerate().flat_map(|(at, part)| match at % 2 {
                    1 => vec![part],
                    _ => part.split_whitespace().collect(),
                });
                let read = command().try_get_matches_from(quoted);
                assert!(read.is_ok(), "{line}: {}", read.unwrap_err());
            }
        }
    }

    #[test]
    fn preview_never_picks_one_of_several_libraries() {
        for extra in [["--file", "next.bib"].as_slice(), &["--app-libraries"], &["--zotero"]] {
            let args = ["ibis", "--file", "first.bib", "preview", "atlas"];
            let parsed = command().try_get_matches_from(args.iter().chain(extra)).unwrap();
            assert!(preview_library(&parsed).is_err());
        }
    }

    #[test]
    fn a_saved_evidence_row_is_read_from_a_file_or_stdin() {
        for args in [
            &["ibis", "preview"][..],
            &["ibis", "preview", "atlas", "--evidence", "rows.json"],
            &["ibis", "preview", "--evidence", "rows.json", "--page", "417"],
            &["ibis", "preview", "--evidence", "rows.json", "--find", "30"],
            &["ibis", "preview", "atlas", "--row", "2"],
        ] {
            assert!(command().try_get_matches_from(args).is_err(), "{args:?}");
        }
        let rows = json!([
            {"row":1,"value":"30","unit":"litres","attachment":"att:a.0.0","pdf_page":2,"cite_page":"417","quote":"30 litres"},
            {"row":2,"value":"30","unit":"percent","attachment":"att:a.0.0","pdf_page":3,"cite_page":null,"quote":"30 percent"},
        ])
        .to_string();
        let choose = |saved: &str, row| evidence_row(Path::new(saved), row, &mut rows.as_bytes());
        let piped = choose("-", Some(2)).unwrap_or_else(|_| panic!());
        assert_eq!(
            json!(piped),
            json!({"attachment":"att:a.0.0","pdf_page":3,"quote":"30 percent"})
        );
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("rows.json");
        std::fs::write(&file, &rows).unwrap();
        assert!(choose(file.to_str().unwrap(), Some(2)).is_ok_and(|kept| kept == piped));
        assert_eq!(
            choose("-", None).err().unwrap().sentence(),
            cli("cli-evidence-row", &[])
        );
        std::fs::write(&file, "| 30 | litres |").unwrap();
        assert_eq!(
            choose(file.to_str().unwrap(), None).err().unwrap().sentence(),
            cli("cli-evidence-help", &[])
        );
    }

    /// With no library chosen, the agent learns that and what the person does,
    /// never that its own arguments were wrong.
    #[test]
    fn a_session_without_a_chosen_library_says_so_to_the_agent() {
        let failure = Failure::explained(
            EngineError::because(ErrorCode::Usage, ErrorReason::NoLibraryChosen),
            cli("cli-app-settings-missing", &[]),
        );
        let mut session = crate::mcp::Session::without_libraries(failure.refusal());
        let engine = Engine::new().unwrap_or_else(|error| panic!("{error:?}"));
        let reply = crate::mcp::handle(&engine, &mut session, &json!({
            "jsonrpc":"2.0", "id":1, "method":"tools/call", "params":{
                "name":"search", "arguments":{"query":"invented"},
                "_meta":{"io.modelcontextprotocol/protocolVersion":crate::mcp::PROTOCOL_VERSION, "io.modelcontextprotocol/clientCapabilities":{}}
            }
        })).unwrap_or_default();
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        let problem = &reply["result"]["structuredContent"]["error"];
        assert_eq!(problem["code"], "no-library-chosen", "{reply}");
        assert_eq!(problem["recovery"]["action"], "choose-library", "{reply}");
        let words = reply["result"]["content"][0]["text"].as_str().unwrap_or_default();
        assert!(words.starts_with("error: source-unavailable."), "{reply}");
        assert!(words.contains("No library is chosen in Ibis"), "{reply}");
        assert!(
            words.contains("choose their Zotero library or a reference file"),
            "{reply}"
        );
        assert!(words.contains("start a new MCP session"), "{reply}");
        assert!(
            !words.contains("not valid") && !words.contains("input schema"),
            "{reply}"
        );
    }

    #[test]
    fn an_agent_never_reads_the_zotero_profile_names_a_person_does() {
        let error = EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::ZoteroProfileNeeded);
        let failure = zotero_open_failure(error, &["Invented Home".into(), "Invented Work".into()]);
        assert!(failure.sentence().contains("Profiles: Invented Home, Invented Work."));
        let refusal = format!("{:?}", failure.refusal());
        assert!(!refusal.contains("Invented"), "{refusal}");
        assert!(!refusal.contains("Profiles"), "{refusal}");
        assert!(refusal.contains("--zotero-profile"), "{refusal}");
        // Without profile names, the agent still receives the engine diagnostic.
        let plain = zotero_open_failure(EngineError::new(ErrorCode::SourceUnavailable), &[]);
        assert!(format!("{:?}", plain.refusal()).contains("source-unavailable"));
    }

    #[test]
    fn output_that_cannot_be_written_is_explained_unless_the_reader_left() {
        struct Failing(std::io::ErrorKind);
        impl std::io::Write for Failing {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(self.0.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let result = || DispatchResult {
            data: Response::Local(json!({"invented":true})),
            text: Some("(Lee, 2024)".into()),
            source_findings: false,
            exit_code: ibis_core::contract::ExitCode::Ok,
        };
        for (kind, expected) in [
            (
                std::io::ErrorKind::StorageFull,
                "ibis: the output couldn’t be written because the disk is full; free some space and try again.\n",
            ),
            (
                std::io::ErrorKind::PermissionDenied,
                "ibis: the output couldn’t be written; check where it is sent and try again.\n",
            ),
            (std::io::ErrorKind::BrokenPipe, ""),
        ] {
            for json in [false, true] {
                let mut errors = Vec::new();
                let code = emit(
                    json,
                    Ok(result()),
                    None,
                    Presentation::default(),
                    &mut Failing(kind),
                    &mut errors,
                    OutputMode::Plain,
                );
                assert_eq!(code, if expected.is_empty() { 0 } else { 70 });
                assert_eq!(String::from_utf8_lossy(&errors), expected, "{kind:?} json={json}");
            }
        }
    }
}
