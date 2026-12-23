//! The CLI parses arguments and presents typed engine results; no source or citation rules live here.
use clap::builder::{PossibleValue, TypedValueParser};
use clap::{Arg, ArgAction, ArgMatches, Command};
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
mod completions;
pub mod daemon;
mod doctor;
#[cfg(test)]
mod generated;
mod headless;
mod human;
mod keys;
/// The MCP face of the engine, served by `ibis mcp` and the daemon.
pub mod mcp;
mod out;
pub mod pdf_text;

/// `ibis __document`: the document child, under the PDF child's CPU, core
/// and address-space limits (decision 0060).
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
mod libreoffice;
mod obsidian;
mod proposals;
/// JSON-RPC messages, for `ibis serve` and the daemon.
pub mod rpc;
/// Ordered JSON-RPC execution with cancellation.
pub mod server;
mod settings_backup;
mod sources;
mod toggle;
mod uninstall;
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
const ROOT_HELP: &str = "\
Examples:
  ibis search lantern --file refs.bib
  ibis cite vale2024lanterns --file refs.bib --style apa
  ibis search lantern --zotero --json

Add --json to any command for one versioned JSON envelope on stdout (serve and
mcp speak their own protocols instead). Messages go to stderr. Exit codes: 0 ok, 1 findings, 2 usage, 3 bad input, 4 not found,
5 source unavailable or resource limit, 6 newer format, 70 internal, 130 cancelled.

Reference for scripts and agents: https://github.com/ibiscite/ibis/blob/main/docs/cli.md";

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

const ONLINE_CHECKS: [(&str, Method); 5] = [
    ("identifiers", Method::CheckIdentifiers),
    ("retractions", Method::RetractionCheck),
    ("links", Method::DeadLinkCheck),
    ("open-access", Method::OpenAccess),
    ("names", Method::SuggestNames),
];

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
        .help("The attachment's id, as ibis attachments prints it")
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
    let mut root = Command::new("ibis")
        .version(ibis_core::VERSION)
        .about("Find references and cite them anywhere.")
        .after_help(ROOT_HELP)
        .subcommand_required(true)
        .arg_required_else_help(true)
        // Our own help command takes the global options, so `ibis help search --json` works.
        .disable_help_subcommand(true)
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Print the versioned JSON envelope, including errors and findings"),
        )
        .arg(
            Arg::new("color")
                .long("color")
                .global(true)
                .value_name("WHEN")
                .value_parser(["auto", "always", "never"])
                .default_value("auto")
                .help("Colour human output: auto, always or never; auto respects each terminal, NO_COLOR and TERM"),
        )
        .arg(
            Arg::new("width")
                .long("width")
                .global(true)
                .value_name("N")
                .value_parser(clap::value_parser!(u16).range(1..))
                .help("Use N columns for human terminal output instead of the detected width"),
        )
        .arg(
            Arg::new("contract")
                .long("contract")
                .global(true)
                .value_name("VERSION")
                .value_parser([ibis_core::contract::CONTRACT_VERSION.to_string()])
                .help("The JSON contract version your client expects; one this Ibis doesn’t speak is refused"),
        )
        .arg(file.clone());
    root = root.arg(
        Arg::new("zotero")
            .long("zotero")
            .global(true)
            .action(ArgAction::SetTrue)
            .help_heading(LIBRARIES)
            .display_order(1001)
            .help("Read the local Zotero 10 personal library, open or closed"),
    );
    root = root.arg(
        Arg::new("zotero-web")
            .long("zotero-web")
            .global(true)
            .value_name("LIBRARY")
            .value_parser(|text: &str| text.parse::<ibis_engine::settings::WebLibrary>())
            .action(ArgAction::Append)
            .help_heading(LIBRARIES)
            .display_order(1006)
            .help(
                "Read a zotero.org library, user/ID or group/ID, with the key `ibis zotero-web key` saved; repeat for several",
            ),
    );
    root = root.arg(group.clone()).arg(source.clone()).arg(profile.clone()).arg(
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
        let schema = std::cell::OnceCell::new();
        let flag = |field, label| option(schema.get_or_init(|| method.params_schema()), field, label);
        let subcommand = match method {
            Method::Records
            | Method::Fields
            | Method::Clues
            | Method::ExportBib
            | Method::RetractionCheck
            | Method::DeadLinkCheck
            | Method::OpenAccess
            | Method::CheckIdentifiers
            | Method::SuggestNames => continue,
            Method::Libraries => subcommand.about("List the libraries and their warnings"),
            Method::Search => subcommand
                .about("Find references")
                .arg(Arg::new("explain").long("explain").action(ArgAction::SetTrue)
                    .help("Print how the query was parsed to stderr"))
                .arg(Arg::new("keys").long("keys").action(ArgAction::SetTrue)
                    .conflicts_with("json").help("Print only citation keys, one per line in rank order"))
                .after_help("Examples:\n  ibis search 'a:garcia y:2019..2021 sort:-year' --file refs.bib --explain\n  ibis search lantern --file refs.bib --json | jq '.data.hits[].item.object.data.csl.title'")
                .arg(
                    Arg::new("query")
                        .value_name("QUERY")
                        .allow_hyphen_values(true)
                        .required_unless_present_any(["tag", "collection"])
                        .help("Words, quoted phrases, or filters such as a:, #tag, in:, y: and sort:"),
                )
                .arg(flag("tag", "NAME"))
                .arg(flag("collection", "NAME_OR_KEY"))
                .arg(flag("limit", "N").value_parser(search_limit).allow_negative_numbers(true)
                    .help("Return at most N results, from 1 to 1000"))
                .arg(
                    Arg::new("shorthand")
                        .long("shorthand")
                        .action(ArgAction::SetTrue)
                        .help("Read a signal before the words (\"see\") and a page after them (\"417\"), as the picker does"),
                ),
            Method::Show | Method::ZoteroLink => {
                let command = subcommand.args(reference_args());
                if method == Method::Show {
                    command.about("Show one reference")
                } else {
                    command.about("Print a link to a reference or PDF in Zotero")
                        .arg(Arg::new("pdf").long("pdf").action(ArgAction::SetTrue).help("Link to the reference's PDF"))
                        .arg(Arg::new("attachment").long("attachment").value_name("KEY").requires("pdf")
                             .help("Choose the PDF by its Zotero attachment key"))
                        .arg(Arg::new("page").long("page").value_name("N").requires("pdf")
                             .value_parser(clap::value_parser!(u32).range(1..))
                             .help("Open at the file's own page, counting from 1"))
                }
            },
            Method::Cite => subcommand
                .about("Write a citation")
                .after_help(
                    "Options after a key apply to that key, as in the picker:\n  \
                     ibis cite vale2024lanterns --locator \"p. 12\" --prefix see fen2023clouds --omit-author\n\n\
                     Examples:\n  \
                     ibis cite vale2024lanterns --file refs.bib --format autocite\n  \
                     ibis cite vale2024lanterns --file refs.bib --style apa --bibliography\n  \
                     ibis cite vale2024lanterns --file refs.bib --for-app com.microsoft.Word\n  \
                     ibis schema cite   # the CitationRequest that --request reads",
                )
                .arg(
                    Arg::new("keys")
                        .value_name("KEY")
                        .help("Citation keys, in the order they appear in the citation")
                        .num_args(1..)
                        .required_unless_present_any(["request", "records", "keys-from"])
                        .conflicts_with_all(["request", "records", "keys-from"]),
                )
                .arg(
                    Arg::new("keys-from").long("keys-from").value_name("FILE")
                        .value_parser(clap::value_parser!(PathBuf))
                        .conflicts_with_all(["keys", "request", "records", "locator", "prefix", "suffix", "omit-author"])
                        .help("Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments"),
                )
                .arg(
                    Arg::new("request")
                        .long("request")
                        .action(ArgAction::SetTrue)
                        .conflicts_with_all([
                            "keys",
                            "format",
                            "style",
                            "writing",
                            "form",
                            "locale",
                            "bibliography",
                            "locator",
                            "prefix",
                            "suffix",
                            "omit-author",
                            "keep-order",
                        ])
                        .help("Read the whole request from stdin as JSON; see: ibis schema cite"),
                )
                .arg(
                    Arg::new("records")
                        .long("records")
                        .action(ArgAction::SetTrue)
                        .conflicts_with_all([
                            "request",
                            "writing",
                            "document",
                            "for-app",
                            "locator",
                            "prefix",
                            "suffix",
                            "omit-author",
                            "keep-order",
                        ])
                        .help("Cite every CSL-JSON record in the array on stdin, with no library; see: ibis schema records"),
                )
                .arg(
                    Arg::new("format")
                        .long("format")
                        .value_name("FORMAT")
                        .help_heading(OUTPUT)
                        .help(format!(
                            "Output to write: a key syntax, a template or a common style [default: {}]; list them with: ibis outputs",
                            ibis_engine::outputs::DEFAULT_STYLE
                        ))
                        .hide_possible_values(true)
                        .conflicts_with("style")
                        .value_parser(output_ids()),
                )
                .args(bib_dialect_args().map(|arg| arg.help_heading(OUTPUT)))
                .arg(
                    Arg::new("style")
                        .long("style")
                        .value_name("STYLE_ID")
                        .help_heading(OUTPUT)
                        .help("Format with any CSL style instead; list them with: ibis styles"),
                )
                .arg(
                    Arg::new("writing").long("project").value_name("NAME")
                        .help_heading(OUTPUT)
                        .conflicts_with_all(["format", "style", "for-app", "request"])
                        .help("Use this project's output and bibliography; list names with: ibis projects list"),
                )
                .group(clap::ArgGroup::new("from-app-settings").args(["writing", "for-app", "document"]).multiple(false))
                .arg(Arg::new("document").long("document").value_name("PATH")
                    .value_parser(clap::value_parser!(PathBuf))
                    .conflicts_with_all(["writing", "request", "for-app"])
                    .help("Use an explicit document's bibliography/csl front matter to select a project"))
                .arg(Arg::new("strict").long("strict").action(ArgAction::SetTrue)
                    .help(ibis_engine::catalogue::text("cli-strict-help", None, &[]).unwrap_or_default()))
                .arg(
                    Arg::new("for-app")
                        .long("for-app")
                        .value_name("APP_ID")
                        .value_parser(clap::builder::NonEmptyStringValueParser::new())
                        .help_heading(OUTPUT)
                        .help("Use the format Ibis uses for this app from its settings, a macOS bundle ID or Windows executable; --style or --format stands in for your usual format"),
                )
                .arg(
                    Arg::new("bibliography")
                        .long("bibliography")
                        .action(ArgAction::SetTrue)
                        .conflicts_with("form")
                        .help_heading(OUTPUT)
                        .help("Format bibliography entries, in --style or a style --format names"),
                )
                .arg(Arg::new("form").long("form").value_name("FORM").help_heading(OUTPUT).help("Citation form [default: normal]").value_parser([
                    "normal",
                    "narrative",
                    "author-only",
                    "year-only",
                    "full",
                    "bibliography-only",
                ]))
                .arg(
                    Arg::new("keep-order")
                        .long("keep-order")
                        .action(ArgAction::SetTrue)
                        .help_heading(OUTPUT)
                        .help("Keep the keys in the order given where a style would sort them"),
                )
                .arg(
                    Arg::new("locale")
                        .long("locale")
                        .value_name("LOCALE")
                        .help_heading(OUTPUT)
                        .help("Language for --style output, such as de-DE; default the style's own. List them with: ibis styles --locales"),
                )
                .arg(
                    Arg::new("locator")
                        .long("locator")
                        .help_heading(PER_KEY)
                        .value_name("LOCATOR")
                        .action(ArgAction::Append)
                        .help("Pinpoint the key before it, such as \"p. 12\", \"ch. 3\" or \"12-14\""),
                )
                .arg(
                    Arg::new("prefix")
                        .long("prefix")
                        .help_heading(PER_KEY)
                        .value_name("TEXT")
                        .action(ArgAction::Append)
                        .help("Text before the key before it, such as \"see\""),
                )
                .arg(
                    Arg::new("suffix")
                        .long("suffix")
                        .help_heading(PER_KEY)
                        .value_name("TEXT")
                        .action(ArgAction::Append)
                        .help("Text after the key before it"),
                )
                .arg(
                    Arg::new("omit-author")
                        .long("omit-author")
                        .help_heading(PER_KEY)
                        // Append keeps every occurrence's index; Count keeps only the last.
                        .num_args(0)
                        .default_missing_value("true")
                        .action(ArgAction::Append)
                        .help("Leave out the author of the key before it"),
                ),
            Method::Project => subcommand
                .after_help(
                    "Each exact key is reported as in the file, missing, repeated, doubtful or not checkable.\n\
                     Name a library too, and a key whose entry disagrees with it is flagged.\n\n\
                     Examples:\n  \
                     ibis project thesis.bib vale2024lanterns fen2023clouds\n  \
                     ibis project thesis.bib vale2024lanterns --file refs.bib --json",
                )
                .arg(
                    Arg::new("bib")
                        .value_name("BIB_FILE")
                        .required(true)
                        .value_parser(clap::value_parser!(PathBuf))
                        .help("The project's own .bib file"),
                )
                .arg(
                    Arg::new("keys")
                        .value_name("KEY")
                        .required_unless_present("undo")
                        .num_args(1..)
                        .help("Citation keys, exactly as the document uses them"),
                )
                .arg(Arg::new("append").long("append").action(ArgAction::SetTrue)
                    .help("Append entries for missing keys from the open libraries"))
                .arg(Arg::new("undo").long("undo").value_name("TOKEN").conflicts_with_all(["append", "keys"])
                    .help("Undo the most recent append if the bibliography is unchanged")),
            Method::Bib => {
                let yes = || Arg::new("yes").long("yes").action(ArgAction::SetTrue).help("Write the change without asking");
                let file = |help: &'static str| {
                    Arg::new("bib")
                        .value_name("BIB_FILE")
                        .required(true)
                        .value_parser(clap::value_parser!(PathBuf))
                        .help(help)
                };
                let keys_from = Arg::new("keys-from")
                    .long("keys-from")
                    .value_name("FILE")
                    .value_parser(clap::value_parser!(PathBuf))
                    .conflicts_with("document")
                    .help("Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments");
                subcommand
                    .about("Check or change a .bib file, with every change shown first and one exact undo")
                    .subcommand_required(true)
                    .arg_required_else_help(true)
                    .after_help(
                        "A change is shown as a diff first. At a terminal Ibis asks before writing; --yes writes\n\
                         without asking. Each write prints a token for one exact undo. @comment groups (BibDesk,\n\
                         JabRef), @string and @preamble blocks are kept byte for byte.\n\n\
                         Examples:\n  \
                         ibis bib check refs.bib\n  \
                         ibis bib fix refs.bib --protect-capitals --sort\n  \
                         ibis bib fix refs.bib --rename-files\n  \
                         ibis bib fix refs.bib --free-pdfs\n  \
                         ibis bib fix refs.bib --key-style author-year-word --document thesis.tex\n  \
                         ibis bib fix refs.bib --dois --names\n  \
                         ibis bib replace refs.bib --field journal --find '^J\\. ' --replace 'Journal of '\n  \
                         ibis bib merge refs.bib colleague.bib --yes\n  \
                         ibis bib add refs.bib lin2021lantern=lin-lanterns\n  \
                         ibis bib export --document thesis.tex --file library.bib --to references.bib\n  \
                         ibis bib undo refs.bib TOKEN",
                    )
                    .subcommand(
                        Command::new("check")
                            .about("Check a .bib file without changing it")
                            .arg(file("The .bib file to check")),
                    )
                    .subcommand(
                        Command::new("fix")
                            .about("Tidy a .bib file: capitals, journal spellings, key style and order")
                            .arg(file("The .bib file to change"))
                            .arg(Arg::new("key-style").long("key-style").value_name("PATTERN")
                                .value_parser(["author-year-word", "author-year-title", "author-title-year", "author-year", "author-colon-year"])
                                .help("Rename keys that don’t follow PATTERN, such as author-year-word (vale2024paper)"))
                            .arg(Arg::new("document").long("document").value_name("MANUSCRIPT").action(ArgAction::Append)
                                .value_parser(clap::value_parser!(PathBuf))
                                .help("With --key-style, report which renamed keys this manuscript cites"))
                            .arg(Arg::new("journals").long("journals").action(ArgAction::SetTrue)
                                .help("Give each journal the spelling the file uses most"))
                            .arg(Arg::new("protect-capitals").long("protect-capitals").action(ArgAction::SetTrue)
                                .help("Put capitals a style would lowercase in braces, such as {DNA}"))
                            .arg(Arg::new("sort").long("sort").action(ArgAction::SetTrue).help("Sort entries by key"))
                            .arg(Arg::new("rename-files").long("rename-files").action(ArgAction::SetTrue)
                                .conflicts_with("key-style")
                                .help("Rename attached files in the .bib file's folder after their references, such as Lee 2026 - Title.pdf"))
                            .arg(Arg::new("free-pdfs").long("free-pdfs").action(ArgAction::SetTrue)
                                .conflicts_with_all(["key-style", "rename-files"])
                                .help("Save free PDFs Unpaywall finds for entries without a file beside the .bib, and attach them (online)"))
                            .arg(Arg::new("dois").long("dois").action(ArgAction::SetTrue)
                                .help("Tidy DOIs, and add ones Crossref finds by exact title and year (online)"))
                            .arg(Arg::new("names").long("names").action(ArgAction::SetTrue)
                                .help("Write authors' full given names where ORCID has them (online)"))
                            .arg(yes()),
                    )
                    .subcommand(
                        Command::new("replace")
                            .about("Find and replace text in chosen fields")
                            .arg(file("The .bib file to change"))
                            .arg(Arg::new("find").long("find").value_name("REGEX").required(true).help("The regular expression to find"))
                            .arg(Arg::new("replace").long("replace").value_name("TEXT").required(true).help("The replacement; $1 names a group"))
                            .arg(Arg::new("field").long("field").value_name("FIELD").required(true).action(ArgAction::Append)
                                .help("A field to change, such as journal; repeat for more"))
                            .arg(yes()),
                    )
                    .subcommand(
                        Command::new("merge")
                            .about("Add another .bib file's entries, keeping what is the same")
                            .arg(file("The .bib file to add to"))
                            .arg(Arg::new("other").value_name("OTHER_BIB").required(true).help("The .bib file to add"))
                            .arg(yes()),
                    )
                    .subcommand(
                        Command::new("add")
                            .about("Add library references under the keys a manuscript already cites")
                            .after_help(
                                "Each CITED=SOURCE writes the open libraries' reference SOURCE (its citation key) as a\n\
                                 new entry under CITED, the key the manuscript uses, so the citation resolves without\n\
                                 editing the manuscript. Existing entries are never changed; a key the file has is refused.\n\
                                 ibis check suggests SOURCE for each missing key.\n\n\
                                 Example:\n  \
                                 ibis bib add refs.bib lin2021lantern=lin-lanterns",
                            )
                            .arg(file("The .bib file to add to"))
                            .arg(
                                Arg::new("entries")
                                    .value_name("CITED=SOURCE")
                                    .num_args(1..)
                                    .required(true)
                                    .help("The key the manuscript cites, = and the library reference's citation key"),
                            )
                            .arg(yes()),
                    )
                    .subcommand(
                        Command::new("export")
                            .about("Write a .bib of chosen references, for Overleaf's Git or Dropbox sync")
                            .after_help(
                                "References come from the open libraries by KEY, --keys-from, --document or --all, or from a\n\
                                 .bib file with --from, keeping what a manuscript cites (--document).\n\
                                 From open libraries, entries are sorted by citation key and keep the key the library\n\
                                 gives them, so the same references always give the same file. Running again changes\n\
                                 nothing, a changed file is replaced all at once, and only a file Ibis wrote is replaced.\n\
                                 The file keeps its dialect, or follows the manuscript and selected libraries. Choose\n\
                                 classic BibTeX with --bibtex or biblatex with --biblatex. Without --to, the entries are printed.\n\
                                 While Zotero runs with Better BibTeX, Zotero references' entries come from Better BibTeX,\n\
                                 with your Better BibTeX settings; --ibis-entries writes Ibis's own instead.\n\
                                 From a file, the change is shown as a diff first and written with --yes, with one exact undo.\n\n\
                                 Examples:\n  \
                                 ibis bib export --document paper.tex --file library.bib --to ~/Overleaf/paper/refs.bib\n  \
                                 ibis bib export vale2024lanterns fen2023clouds | pbcopy\n  \
                                 ibis bib export --all --zotero --to ~/Documents/library.bib\n  \
                                 ibis bib export --from library.bib --document thesis.tex --to references.bib --yes",
                            )
                            .arg(
                                Arg::new("keys")
                                    .value_name("KEY")
                                    .num_args(1..)
                                    .required_unless_present_any(["keys-from", "document", "all"])
                                    .conflicts_with_all(["keys-from", "document", "from", "all"])
                                    .help("Citation keys of the references"),
                            )
                            .arg(keys_from.conflicts_with_all(["from", "all"]))
                            .arg(
                                Arg::new("all")
                                    .long("all")
                                    .action(ArgAction::SetTrue)
                                    .conflicts_with_all(["document", "from"])
                                    .help("Every reference in the open libraries, as Settings › Libraries › Keep a .bib does"),
                            )
                            .arg(
                                Arg::new("document")
                                    .long("document")
                                    .value_name("MANUSCRIPT")
                                    .value_parser(clap::value_parser!(PathBuf))
                                    .help("Use the references this manuscript cites"),
                            )
                            .arg(
                                Arg::new("from")
                                    .long("from")
                                    .value_name("BIB_FILE")
                                    .value_parser(clap::value_parser!(PathBuf))
                                    .requires_all(["document", "to"])
                                    .help("Take the references from this .bib file instead of the open libraries"),
                            )
                            .arg(
                                Arg::new("to")
                                    .long("to")
                                    .value_name("PATH")
                                    .value_parser(clap::value_parser!(PathBuf))
                                    .help("Keep this .bib file, such as one in an Overleaf Git or Dropbox folder"),
                            )
                            .args(bib_dialect_args().map(|arg| arg.conflicts_with("from")))
                            .arg(
                                Arg::new("ibis-entries")
                                    .long("ibis-entries")
                                    .action(ArgAction::SetTrue)
                                    .conflicts_with("from")
                                    .help("Write Ibis's own entries even when Better BibTeX could write them"),
                            )
                            .arg(yes().requires("from")),
                    )
                    .subcommand(
                        Command::new("undo")
                            .about("Undo a write if the file is unchanged since")
                            .arg(file("The .bib file the write changed"))
                            .arg(Arg::new("other").value_name("TOKEN").required(true).help("The token the write printed")),
                    )
            }
            Method::Check => subcommand
                .about("Check a manuscript's citations before it builds or is shared, or a library online")
                .after_help(
                    "Each problem is named at its line and column: keys no library holds or holds twice,\n\
                     damaged citations and, with --set, keys the reference set lacks and records that changed\n\
                     since it was written. Exit 0 means no problems in the markers read. Exit 1 means findings.\n\n\
                     With no library named, the .bib the manuscript names (\\bibliography, bibliography:, or\n\
                     #bibliography) is the library.\n\n\
                     With --online, one named check runs against the manuscript's cited references (retractions,\n\
                     links, open-access), every open library (--library) or one DOI or link (--item). identifiers\n\
                     and names suggest changes to a library and print a diff; nothing is written.\n\n\
                     Examples:\n  \
                     ibis check thesis.md --file library.bib\n  \
                     ibis check thesis.tex --set references.json --quotes --json\n  \
                     ibis check --online retractions --item 10.5555/invented.1\n  \
                     ibis check --online identifiers --library --file refs.bib",
                )
                .arg(
                    Arg::new("document")
                        .value_name("MANUSCRIPT")
                        .required_unless_present_any(["library", "item"])
                        .value_parser(clap::value_parser!(PathBuf))
                        .help("The manuscript: Markdown, Quarto, R Markdown, LaTeX, Typst, Word or OpenDocument; it is never changed"),
                )
                .arg(flag("set", "SET_FILE").conflicts_with("online").value_parser(clap::value_parser!(PathBuf)))
                .arg(flag("quotes", "").conflicts_with("online"))
                .arg(
                    Arg::new("online")
                        .long("online")
                        .value_name("CHECK")
                        .value_parser(Targets(ONLINE_CHECKS.into_iter().filter(|(_, method)| public_actions().any(|m| m == *method)).collect()))
                        .help("Ask an online service: identifiers, retractions, links, open-access or names"),
                )
                .arg(Arg::new("library").long("library").action(ArgAction::SetTrue).requires("online")
                    .conflicts_with_all(["document", "item"]).help("With --online: check every open library"))
                .arg(Arg::new("item").long("item").value_name("DOI_OR_URL").requires("online")
                    .conflicts_with("document").help("With --online: check this one DOI, or link for links")),
            Method::Verify => subcommand
                .arg(Arg::new("text").value_name("TEXT").help("Citations or a reference list, or a text file that holds one. Omit to read stdin."))
                .arg(flag("online", ""))
                .arg(flag("search", "").requires("online"))
                .arg(flag("related", "DIRECTION").requires("online").value_parser(["references", "cited-by"])
                    .help(ibis_engine::catalogue::text("cli-related-help", None, &[]).unwrap_or_default())),
            Method::ImportPreflight => subcommand
                .arg(Arg::new("input").value_name("FILE").value_parser(clap::value_parser!(PathBuf)).required(true)
                    .help("The BibTeX, RIS or EndNote XML file to check")),
            Method::Authorities => subcommand
                .after_help(
                    "Reads full case citations, Id., short forms such as Vale, 512 U.S. at 106, supra, U.S.C. and\n\
                     C.F.R. sections, federal rules and the Constitution. Cases are listed alphabetically, then\n\
                     statutes, rules, regulations and constitutional provisions, each with the lines (paragraphs\n\
                     in Word) that cite it; five or more read passim. A short form Ibis cannot trace to one full\n\
                     citation is listed apart and exits 1; nothing is guessed.\n\n\
                     With --to, a Word brief is copied with Word's own table of authorities fields: an entry after\n\
                     each traced citation, as Word's Mark Citation writes it, and the table where a paragraph\n\
                     reads [table of authorities]. Update the fields in Word (select all, F9) for page numbers.\n\n\
                     Examples:\n  \
                     ibis authorities brief.md\n  \
                     ibis authorities brief.docx --to brief-marked.docx",
                )
                .arg(Arg::new("document").value_name("BRIEF").required(true)
                    .value_parser(clap::value_parser!(PathBuf)).help("A brief in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed"))
                .arg(Arg::new("to").long("to").value_name("NEW_DOCX")
                    .value_parser(clap::value_parser!(PathBuf)).help("Write a copy of a Word brief with Word's table of authorities fields")),
            Method::Trials => subcommand
                .after_help(
                    "Reads registration numbers with their registry's prefix: ClinicalTrials.gov (NCT), ISRCTN,\n\
                     ANZCTR (ACTRN), DRKS, UMIN, jRCT, PACTR, CTRI, ChiCTR, KCT, EU CT numbers, and EudraCT\n\
                     numbers where the text names EudraCT. A number whose registry has a fixed length and that\n\
                     has another is named and exits 1. ICMJE asks for the number in the abstract and at the\n\
                     trial's first mention.\n\n\
                     Example:\n  \
                     ibis trials manuscript.docx",
                )
                .arg(Arg::new("document").value_name("MANUSCRIPT").required(true)
                    .value_parser(clap::value_parser!(PathBuf)).help("A manuscript in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed")),
            Method::Format => subcommand
                .arg(Arg::new("document").value_name("DOCX_OR_ODT").required(true)
                    .value_parser(clap::value_parser!(PathBuf)).help("The original document with citation markers"))
                .arg(Arg::new("to").long("to").value_name("NEW_FILE").required(true)
                    .value_parser(clap::value_parser!(PathBuf)).help("A new file of the same document type"))
                .arg(Arg::new("style").long("style").value_name("STYLE").default_value("apa").help("The CSL style to apply"))
                .arg(Arg::new("locale").long("locale").value_name("LOCALE").help("Override the style's output locale")),
            Method::ReferenceSet => subcommand
                .arg(Arg::new("set").value_name("FILE").required(true)
                    .value_parser(clap::value_parser!(PathBuf)).help(cli("cli-set-path", &[])))
                .arg(Arg::new("collection").long("collection").value_name("LIBRARY_ID").conflicts_with("bibliography")
                    .help(cli("cli-set-collection", &[])))
                .arg(Arg::new("confirm").long("confirm").value_name("TOKEN").requires("collection")
                    .help(cli("cli-set-confirm", &[])))
                .arg(Arg::new("mint").long("mint").value_name("KEY").action(ArgAction::Append)
                    .help("Save a reference by its current library key"))
                .arg(Arg::new("id").long("id").value_name("ID_JSON").action(ArgAction::Append).conflicts_with("mint")
                    .help("Save a reference by the item id from search --json and mint a key if needed"))
                .arg(Arg::new("forget").long("forget").value_name("KEY").conflicts_with("bibliography")
                    .help("Remove an old key from the set"))
                .arg(Arg::new("bibliography").long("bibliography").value_name("BIB_FILE")
                    .value_parser(clap::value_parser!(PathBuf)).help("Use this project's bibliography to avoid keys in use"))
                .group(clap::ArgGroup::new("edit").args(["mint", "id", "forget", "collection"]).required(true)),
            Method::Entry => subcommand
                .about("Print a reference's original BibTeX entry, with what it needs to stand alone")
                .after_help(
                    "The entry comes as written, key included, with its @string, crossref and xdata.\n\n\
                     Example:\n  ibis entry vale2024lanterns --file refs.bib >> thesis.bib",
                )
                .arg(Arg::new("key").value_name("KEY").required(true).help("The citation key of the reference")),
            Method::Outline | Method::IndexPdfs => subcommand
                .after_help("Example:\n  ibis attachments vale2024lanterns\n  ibis read ATTACHMENT --pages 3-5")
                .args(reference_args()),
            Method::IndexStatus => subcommand,
            Method::Highlights => subcommand
                .about("Print the highlights and notes made on a reference in Ibis and Zotero")
                .after_help(
                    "Each marked passage comes with its page and a citation ready to paste, 100 at a time.\n\n\
                     Examples:\n  ibis highlights vale2024lanterns\n  ibis highlights vale2024lanterns --style chicago-author-date --from 100",
                )
                .args(reference_args())
                .arg(flag("style", "STYLE"))
                .arg(flag("from", "N")),
            Method::Read => subcommand
                .about("Print up to five pages of an attachment's text")
                .after_help(
                    "Pages are the file's own pages, and only when Ibis could check where they begin.\n\n\
                     Examples:\n  ibis read ATTACHMENT --pages 3-5\n  ibis read ATTACHMENT --offset 32768",
                )
                .arg(attachment_arg())
                .arg(
                    Arg::new("pages")
                        .long("pages")
                        .value_name("RANGE")
                        .value_parser(page_range)
                        .help("The pages to read, like 3 or 3-5; at most five are read at once"),
                )
                .arg(flag("offset", "N")),
            Method::FindIn => subcommand
                .about("Find short passages of an attachment that hold some words")
                .after_help("Example:\n  ibis find ATTACHMENT \"brass lantern\"")
                .arg(attachment_arg())
                .arg(
                    Arg::new("query")
                        .value_name("WORDS")
                        .required(true)
                        .help("The words to find, ignoring case; quote several words"),
                ),
            Method::Quote => subcommand
                .about("Find and quote words from a PDF with their page citation")
                .after_help("Example:\n  ibis quote ATTACHMENT \"brass lantern\" --page 417")
                .arg(attachment_arg())
                .arg(Arg::new("quote").value_name("WORDS").required(true).help("The exact words to quote"))
                .arg(flag("pdf_page", "N"))
                .arg(flag("page", "LABEL"))
                .arg(flag("style", "STYLE")),
            Method::PageImage => subcommand
                .after_help("Only the Mac app's helper draws pages.\n\nExample:\n  ibis page-image ATTACHMENT 3 --width 1200 --json")
                .arg(attachment_arg())
                .arg(Arg::new("pdf-page").value_name("PAGE").required(true)
                    .value_parser(clap::value_parser!(u32).range(1..))
                    .help("The file's own page number, from 1"))
                .arg(flag("width", "PIXELS")),
            Method::Share => subcommand
                .about("Make a pack of references to send: a reading list, BibTeX, RIS, CSV and optional attached files")
                .after_help(
                    "The pack includes reading lists in plain text, Markdown and HTML.\n\
                     Use References.bib in Pandoc or Quarto, or import it into a reference manager.\n\
                     Upload References.ris or References.csv to a course reading list or library reserves system.\n\
                     Add --pdfs to include an Attachments folder with each reference's files, and --numbered\n\
                     to number the reading list and start each file's name with its number.\n\
                     The metadata omits library notes, annotations and private links. Without --to, preview the pack.\n\n\
                     Examples:\n  \
                     ibis pack vale2024lanterns fen2023clouds --pdfs\n  \
                     ibis pack vale2024lanterns fen2023clouds --pdfs --numbered --to \"Reading pack.zip\"\n  \
                     ibis pack --keys-from keys.txt --style ieee --folder --to pack\n  \
                     ibis pack --document paper.qmd --file library.bib --folder --to pack",
                )
                .arg(
                    Arg::new("keys")
                        .value_name("KEY")
                        .num_args(1..)
                        .required_unless_present_any(["keys-from", "document"])
                        .conflicts_with_all(["keys-from", "document"])
                        .help("Citation keys of the references, in order"),
                )
                .arg(
                    Arg::new("keys-from").long("keys-from").value_name("FILE")
                        .value_parser(clap::value_parser!(PathBuf))
                        .conflicts_with("document")
                        .help("Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments"),
                )
                .arg(
                    Arg::new("document")
                        .long("document")
                        .value_name("MANUSCRIPT")
                        .value_parser(clap::value_parser!(PathBuf))
                        .help("Share the references cited in this manuscript"),
                )
                .arg(
                    Arg::new("to")
                        .long("to")
                        .value_name("PATH")
                        .value_parser(clap::value_parser!(PathBuf))
                        .help("Write the pack here, a new zip file or with --folder a new folder; nothing there is replaced"),
                )
                .arg(
                    Arg::new("pdfs")
                        .long("pdfs")
                        .visible_alias("attachments")
                        .action(ArgAction::SetTrue)
                        .help("Add attached files, PDFs and any other type, from the library folder or Zotero's folders. They are copied as they are, including anything inside them."),
                )
                .arg(
                    Arg::new("numbered")
                        .long("numbered")
                        .action(ArgAction::SetTrue)
                        .help("Number the reading list and start each attached file's name with its number"),
                )
                .arg(
                    Arg::new("folder")
                        .long("folder")
                        .action(ArgAction::SetTrue)
                        .help("Write a plain folder instead of a zip file"),
                )
                .arg(
                    Arg::new("sources")
                        .long("sources")
                        .action(ArgAction::SetTrue)
                        .help("Make a source pack: add Sources.csv with the last online checks, Wayback snapshots and access dates kept on this computer"),
                )
                .args(bib_dialect_args())
                .arg(
                    Arg::new("style")
                        .long("style")
                        .value_name("STYLE_ID")
                        .help("The CSL style of the reading list, default apa; list them with: ibis styles"),
                )
                .arg(
                    Arg::new("locale")
                        .long("locale")
                        .value_name("LOCALE")
                        .help("Language of the reading list, such as de-DE; default the style's own"),
                ),
            Method::Lookup => subcommand
                .group(clap::ArgGroup::new("lookup-input").args(["identifier", "pdf"]).required(true))
                .arg(Arg::new("identifier").value_name("REFERENCE").help("An identifier, software (pypi:NAME, cran:NAME, npm:NAME, github:OWNER/REPO, a Zenodo record or a CITATION.cff path), public URL, legal citation, BibTeX, RIS or CSL JSON, a reference copied from a reference list, title or search phrase"))
                .arg(flag("pdf", "FILE").value_parser(clap::value_parser!(PathBuf)))
                .arg(flag("style", "STYLE")),
            Method::ArchiveLink => subcommand
                .arg(Arg::new("url").value_name("URL").required(true).help("The link to find or save a snapshot of"))
                .arg(flag("save", "")),
            Method::AddLookup => subcommand
                .after_help("Read one CSL-JSON record from stdin.")
                .group(clap::ArgGroup::new("lookup-destination").args(["bib", "to-zotero"]).required(true))
                .arg(Arg::new("bib").long("bib").value_name("FILE").value_parser(clap::value_parser!(PathBuf))
                    .help("Add the record to this BibTeX file"))
                .arg(Arg::new("to-zotero").long("to-zotero").action(ArgAction::SetTrue)
                    .help("Add the record to Zotero, My Library unless --library names another"))
                .arg(Arg::new("library").long("library").value_name("ID").requires("to-zotero")
                    .help("The Zotero library to add to, by its id in `ibis libraries`"))
                .arg(Arg::new("pdf").long("pdf").value_name("FILE").value_parser(clap::value_parser!(PathBuf))
                    .requires("to-zotero").help("Attach this local PDF to the Zotero record"))
                .arg(Arg::new("confirm").long("confirm").value_name("TOKEN")
                    .help("Save the exact addition from an earlier preview")),
            Method::UndoLookup => subcommand
                .after_help("Read the undo receipt from stdin."),
            Method::Styles => subcommand
                .about("Find bundled CSL styles and citation languages")
                .after_help("Examples:\n  ibis styles            # the common styles first\n  ibis styles nature\n  ibis styles \"gb/t 7714\"\n  ibis styles --locales")
                .arg(
                    Arg::new("query")
                        .value_name("WORDS")
                        .num_args(0..)
                        .help("Words from a style's title or id; every word must match"),
                )
                .arg(flag("limit", "N").help("Return at most N styles, up to 20000"))
                .arg(flag("offset", "N").help("Skip the first N styles"))
                .arg(
                    Arg::new("locales")
                        .long("locales")
                        .action(ArgAction::SetTrue)
                        .help("List citation languages instead of styles"),
                ),
            Method::Outputs => subcommand
                .about("List the outputs cite writes: key syntaxes, templates and common styles")
                .after_help("Each id is what --format takes. Any other bundled style: ibis styles"),
            Method::Schema => subcommand
                .about("Print the JSON Schema of each method")
                .arg(
                    Arg::new("method")
                        .value_name("METHOD")
                        .value_parser(Targets::named(cli_methods()))
                        .help("Print only this method's schema; leave out for every method"),
                ),
            Method::Call => subcommand
                .about("Call a method with JSON parameters")
                .after_help("Example:\n  ibis call search --params '{\"query\":\"garcia\",\"limit\":5}' --file refs.bib --json")
                .arg(
                    Arg::new("method")
                        .value_name("METHOD")
                        .required(true)
                        .value_parser(Targets::named(public_actions()))
                        .help("The public action to run, as listed by ibis doctor --json"),
                )
                .arg(
                    Arg::new("params")
                        .long("params")
                        .value_name("JSON")
                        .conflicts_with("stdin")
                        .help("The method's parameters as one JSON object"),
                )
                .arg(
                    Arg::new("stdin")
                        .long("stdin")
                        .action(ArgAction::SetTrue)
                        .help("Read method parameters from stdin"),
                ),
        };
        root = root.subcommand(subcommand);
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
                .arg(Arg::new("target").required(true).value_name("TARGET").help("PDF path, citation key, or DOI"))
                .arg(Arg::new("page").long("page").value_name("LABEL").help("Go to a printed page"))
                .arg(Arg::new("find").long("find").value_name("QUERY").help("Find text or a caption in the PDF"))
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
        .subcommand(word::gdocs::command([&file, &group, &source, &profile]))
        .subcommand(word::command([&file, &group, &source, &profile]))
        .subcommand(obsidian::command())
        .subcommand(libreoffice::command())
        .subcommands(uninstall::commands())
        .subcommand(
            Command::new("completions").about("Print shell completions").arg(
                Arg::new("shell")
                    .value_name("SHELL")
                    .required(true)
                    .value_parser(["bash", "zsh", "fish", "powershell"])
                    .help("The shell to generate completions for"),
            ),
        );
    // The command list comes from the tree itself, so completions offer every help target.
    let mut targets: Vec<String> = root
        .get_subcommands()
        .map(|command| command.get_name().to_owned())
        .collect();
    targets.push("help".to_owned());
    root.subcommand(
        Command::new("help")
            .about("Print this message or the help of the given command")
            .arg(
                Arg::new("command")
                    .value_name("COMMAND")
                    .value_parser(clap::builder::PossibleValuesParser::new(targets))
                    .hide_possible_values(true)
                    .help("The command to explain, such as cite"),
            ),
    )
    .mut_subcommands(|subcommand| {
        let subcommand = subcommand
            .arg(file.clone())
            .arg(group.clone())
            .arg(source.clone())
            .arg(profile.clone());
        // `bib export` reads the open libraries, so each `bib` action takes the library options too.
        if subcommand.get_name() == "bib" {
            return subcommand.mut_subcommands(|action| {
                action
                    .arg(file.clone())
                    .arg(group.clone())
                    .arg(source.clone())
                    .arg(profile.clone())
            });
        }
        subcommand
    })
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
    mut output: W,
    mut errors: E,
    mode: OutputMode,
) -> u8 {
    match headless::engine() {
        Ok(engine) => run_engine(engine, arguments, input, output, errors, mode, Defaults::App),
        Err(error) => emit(
            json_before_options_end(&arguments),
            Err(error.into()),
            None,
            Presentation::default(),
            &mut output,
            &mut errors,
            mode,
        ),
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
    run_engine(engine, arguments, input, output, errors, mode, Defaults::None)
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
    engine: Engine,
    arguments: Vec<std::ffi::OsString>,
    mut input: R,
    mut output: W,
    mut errors: E,
    mode: OutputMode,
    defaults: Defaults,
) -> u8 {
    // A person at a terminal gets a start; a script still gets the usage error.
    if arguments.len() < 2 && mode.stdout_terminal() {
        return emit(
            false,
            Ok(DispatchResult {
                data: Response::Local(Value::Null),
                text: Some(cli("cli-greeting", &[("version", ibis_core::VERSION)])),
                source_findings: false,
                exit_code: ExitCode::Ok,
            }),
            None,
            Presentation::default(),
            &mut output,
            &mut errors,
            mode,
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
                return emit(
                    json,
                    Ok(DispatchResult {
                        data: Response::Local(if error.kind() == clap::error::ErrorKind::DisplayVersion {
                            json!({"version":ibis_core::VERSION})
                        } else {
                            json!({"help":error.to_string()})
                        }),
                        text: Some(error.to_string().trim_end().to_owned()),
                        source_findings: false,
                        exit_code: ExitCode::Ok,
                    }),
                    None,
                    Presentation::default(),
                    &mut output,
                    &mut errors,
                    mode,
                );
            }
            // clap names the argument and prints the usage line; keep its words,
            // but a line break typed in an argument must not start a forged line.
            let mut message = error.to_string();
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
            return emit(
                json,
                Err(Failure::new(
                    ErrorCode::Usage,
                    message.trim_start_matches("error: ").trim_end(),
                )),
                None,
                Presentation::default(),
                &mut output,
                &mut errors,
                mode,
            );
        }
    };
    let json = matches.get_flag("json");
    if defaults == Defaults::App {
        // Doctor writes nothing: without a saved key its ids last only for its report.
        if ibis_engine::identity::use_saved_key(matches.subcommand_name() != Some("doctor")).is_err() {
            return emit(
                json,
                Err(Failure::new(
                    ErrorCode::Internal,
                    "library ids were already made with another key",
                )),
                None,
                Presentation::default(),
                &mut output,
                &mut errors,
                mode,
            );
        }
    }
    let engine = set_up(engine, &matches, defaults);
    if let Some(("help", args)) = matches.subcommand() {
        let help = command_help(&program, args.get_one::<String>("command"));
        return emit(
            json,
            Ok(help),
            None,
            Presentation::default(),
            &mut output,
            &mut errors,
            mode,
        );
    }
    let libraries = library_options(&matches);
    match execute(&engine, &matches, defaults, &mut input, &mut output, &mut errors, mode) {
        Ok(Execution::Stdio(code)) => code.value(),
        Ok(Execution::Noted(result, notes)) => emit(
            json,
            Ok(result),
            None,
            Presentation {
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
        Err(failure) => emit(
            json,
            Err(failure),
            None,
            Presentation::default(),
            &mut output,
            &mut errors,
            mode,
        ),
    }
}

/// Fits a fresh engine to the command: what it watches, reads and adapts.
fn set_up(engine: Engine, matches: &ArgMatches, defaults: Defaults) -> Engine {
    let engine = if matches!(matches.subcommand_name(), Some("serve" | "mcp")) {
        engine
    } else {
        engine.without_file_watches()
    };
    let engine = if defaults == Defaults::App && reads_attachment_text(matches) {
        headless::for_reading(engine)
    } else {
        engine
    };
    let needs_adapters = matches!(matches.subcommand_name(), Some("serve" | "call"))
        || !source_values::<String>(matches, "source").is_empty();
    if defaults == Defaults::App && needs_adapters && matches.subcommand_name() != Some("doctor") {
        engine.with_external_sources(sources::configuration().unwrap_or_default())
    } else {
        engine
    }
}

fn reads_attachment_text(matches: &ArgMatches) -> bool {
    // `check --quotes` reads attachments to find quotations.
    let quotes = |params: Option<&String>| {
        params.is_none_or(|params| serde_json::from_str::<Value>(params).is_ok_and(|params| params["quotes"] == true))
    };
    let reads = |name: &str| Method::parse(name).is_ok_and(Method::reads_attachment_text);
    matches.subcommand_name().is_some_and(reads)
        || matches
            .subcommand_matches("check")
            .is_some_and(|check| check.get_flag("quotes"))
        || matches.subcommand_matches("call").is_some_and(|call| {
            match call.get_one::<Method>("method") {
                Some(method) if method.reads_attachment_text() => true,
                // Parameters on stdin are read later; allow for quotations.
                Some(Method::Check) => quotes(call.get_one::<String>("params")),
                _ => false,
            }
        })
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

fn source_arguments(matches: &ArgMatches) -> Vec<String> {
    let mut options = Vec::new();
    for path in source_values::<PathBuf>(matches, "file") {
        options.extend(["--file".into(), path.display().to_string()]);
    }
    if matches.get_flag("zotero") {
        options.push("--zotero".into());
    }
    for group in source_values::<u64>(matches, "zotero-group") {
        options.extend(["--zotero-group".into(), group.to_string()]);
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

/// The help `ibis <command> --help` prints.
fn command_help(program: &str, target: Option<&String>) -> DispatchResult {
    let mut root = command().bin_name(program);
    root.build();
    // The parser only accepts names from the tree, so an unknown target cannot get here.
    let mut shown = target
        .and_then(|target| root.find_subcommand(target).cloned())
        .unwrap_or(root);
    let help = shown.render_help().to_string();
    DispatchResult {
        text: Some(help.trim_end().to_owned()),
        data: Response::Local(json!({"help":help})),
        source_findings: false,
        exit_code: ibis_core::contract::ExitCode::Ok,
    }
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
/// system only; the person reads it in the browser before sending anything.
fn feedback(args: &ArgMatches) -> ibis_engine::DispatchResult {
    use ibis_core::contract::diagnostics::FeedbackKind;
    let kind = if args.get_flag("idea") {
        FeedbackKind::Idea
    } else {
        FeedbackKind::Problem
    };
    let link = ibis_engine::about::feedback(kind, None);
    let text = cli("cli-feedback-link", &[("url", link.url.as_str())]);
    ibis_engine::DispatchResult {
        data: json!(link),
        text: Some(text),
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
        // A nested command without library options has none to give.
        for value in scope.try_get_many::<T>(id).ok().flatten().into_iter().flatten() {
            if !values.contains(value) {
                values.push(value.clone());
            }
        }
    }
    values
}

fn preview_library(matches: &ArgMatches) -> Result<Option<String>, EngineError> {
    source_values::<PathBuf>(matches, "file")
        .first()
        .map(|path| {
            std::path::absolute(path)
                .ok()
                .and_then(|file| file.into_os_string().into_string().ok())
                .ok_or_else(|| EngineError::new(ErrorCode::BadInput))
        })
        .transpose()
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
    recovery: Option<(Vec<String>, Vec<String>)>,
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
        failure.recovery = Some((suggestions, next));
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
    for (flag, method) in [("dois", Method::CheckIdentifiers), ("names", Method::SuggestNames)] {
        if !args.get_flag(flag) {
            continue;
        }
        let params = json!({"target": {"scope": "bib", "path": path}});
        if let Response::Engine(Reply::Changes(review)) = dispatch(engine, method, &params, cancel)?.data {
            suggested.extend(review.changes);
        }
    }
    Ok(ibis_engine::online::fixes(&suggested))
}

fn execute<R: BufRead, W: Write + Send, E: Write>(
    engine: &Engine,
    matches: &ArgMatches,
    defaults: Defaults,
    input: &mut R,
    output: &mut W,
    errors: &mut E,
    mode: OutputMode,
) -> Result<Execution, Failure> {
    let (name, args) = matches.subcommand().ok_or(EngineError::new(ErrorCode::Usage))?;
    // `bib export` from the open libraries is the engine's `export-bib`; from a file it is a `bib` change.
    let (name, args) = match args.subcommand() {
        Some(("export", export)) if name == "bib" && export.get_one::<PathBuf>("from").is_none() => {
            (Method::ExportBib.as_str(), export)
        }
        _ => (name, args),
    };
    // `check --online WHAT` is one of the engine's online checks.
    let name = if name == Method::Check.as_str() {
        args.get_one::<Method>("online").map_or(name, |method| method.as_str())
    } else {
        name
    };
    if name == "gdocs" {
        return word::gdocs::run(engine, matches, args, defaults, input, output).map(Execution::Stdio);
    }
    if name == "word" {
        return word::run(engine, matches, args, defaults, input, output).map(Execution::Stdio);
    }
    if name == "obsidian" {
        return obsidian::run(matches, args, output).map(Execution::Stdio);
    }
    if name == "libreoffice" {
        return libreoffice::run(engine, matches, args, defaults, input, output).map(Execution::Stdio);
    }
    let keep_folder = name == "sources" && args.get_one::<String>("action").map(String::as_str) == Some("keep");
    let shared = Method::parse(name).is_ok()
        || name == "mcp"
        || keep_folder
        || name == "settings"
            && args
                .subcommand_matches("import")
                .is_some_and(|args| !args.get_flag("dry-run"))
        || name == "projects" && matches!(args.subcommand_name(), Some("create" | "rename" | "remove" | "update"));
    let backend = Backend::new(engine, defaults == Defaults::App && shared);
    if name == "doctor" {
        return Ok(Execution::Result(
            local(doctor::run(engine, matches, mode, defaults)?),
            None,
        ));
    }
    if name == "feedback" {
        return Ok(Execution::Result(local(feedback(args)), None));
    }
    if name == "settings" {
        return Ok(Execution::Result(local(settings_backup::run(args, &backend)?), None));
    }
    if name == "uninstall" || name == "repair" {
        return Ok(Execution::Result(
            local(uninstall::run(name, args, input, errors, mode.stdin_terminal())?),
            None,
        ));
    }
    if name == "agents" {
        return Ok(Execution::Result(
            local(agents::run(args, input, errors, mode.stdin_terminal())?),
            None,
        ));
    }
    if name == "projects" {
        return Ok(Execution::Result(local(writings::run(engine, args, &backend)?), None));
    }
    if name == "zotero-web" {
        return Ok(Execution::Result(local(zotero_web::run(&backend, args, input)?), None));
    }
    if name == "proposals" {
        return Ok(Execution::Result(local(proposals::run(args)?), None));
    }
    if name == "completions" {
        let shell = args
            .get_one::<String>("shell")
            .ok_or(EngineError::new(ErrorCode::Usage))?;
        let script = completions::generate(command(), shell);
        return Ok(Execution::Result(
            DispatchResult {
                data: Response::Local(json!({"shell":shell, "script":script})),
                text: Some(script),
                source_findings: false,
                exit_code: ibis_core::contract::ExitCode::Ok,
            },
            None,
        ));
    }
    if name == "preview" {
        let target = args
            .get_one::<String>("target")
            .ok_or(EngineError::new(ErrorCode::Usage))?;
        let path = Path::new(target);
        let is_file = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")) || path.is_file();
        let target = if is_file {
            std::path::absolute(path)
                .map_err(|_| EngineError::new(ErrorCode::BadInput))?
                .into_os_string()
                .into_string()
                .map_err(|_| EngineError::new(ErrorCode::BadInput))?
        } else {
            target.clone()
        };
        let printed = args.get_one::<String>("page");
        let find = args.get_one::<String>("find");
        let app = args.get_one::<PathBuf>("app").map(PathBuf::as_path);
        let library_file = preview_library(matches)?;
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
        return Ok(Execution::Result(
            DispatchResult {
                data: Response::Local(json!({"opened":true})),
                text: None,
                source_findings: false,
                exit_code: ibis_core::contract::ExitCode::Ok,
            },
            None,
        ));
    }
    if name == "toggle" {
        explain(
            toggle::run(args.get_one::<PathBuf>("app").map(PathBuf::as_path)),
            |_| cli("cli-toggle-unprepared", &[]),
        )?;
        return Ok(Execution::Result(
            DispatchResult {
                data: Response::Local(json!({"toggled":true})),
                text: None,
                source_findings: false,
                exit_code: ibis_core::contract::ExitCode::Ok,
            },
            None,
        ));
    }
    // A folder is kept before any library opens: until then it has none.
    if keep_folder {
        return Ok(Execution::Result(local(sources::keep(&backend, matches)?), None));
    }
    if name == "mcp" {
        let started = mcp::operation_start();
        if let Backend::Remote(remote) = &backend {
            // A lost relay falls back with a fresh selection in Resume.
            remote.lock().unwrap_or_else(std::sync::PoisonError::into_inner).here = None;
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
    if name == "serve" {
        return serve(engine, matches, args, defaults, input, output);
    }
    let OpenedLibraries { names, tokens, warning } = open_libraries(&backend, matches, name, defaults)?;
    if let Some(warning) = warning {
        write_stream(
            errors,
            format!("ibis: {}\n", terminal_display(&warning.sentence())).as_bytes(),
        )
        .map_err(|error| Failure::new(ErrorCode::Internal, human::write_failure(&error)))?;
    }
    if name == "sources" {
        return Ok(Execution::Result(
            local(sources::run(engine, matches, args, &names, &tokens)?),
            None,
        ));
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
    run_method(&backend, matches, name, args, names, input, mode).map_err(|failure| {
        if backend.lost() {
            Failure::new(ErrorCode::SourceUnavailable, cli("cli-engine-stopped", &[]))
        } else {
            failure
        }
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
    // pane does; the command line otherwise stays English (decision 0080).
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
    warning: Option<Failure>,
    names: std::collections::BTreeMap<String, String>,
    tokens: std::collections::BTreeMap<LibraryId, String>,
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
    let mut named =
        !files.is_empty() || !named_groups.is_empty() || named_personal || !sources.is_empty() || !web.is_empty();
    // A manuscript checked with no library named is checked against the .bib
    // it names itself, as LaTeX, Pandoc or Typst would build it.
    if !named
        && !matches.get_flag("app-libraries")
        && let Some(own) = matches
            .subcommand_matches("check")
            .and_then(|check| check.get_one::<PathBuf>("document"))
            .and_then(|document| ibis_engine::own_bibliography(document))
    {
        files.push(own);
        named = true;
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
            .is_some_and(|args| args.contains_id("collection"))
        || Method::parse(name).is_ok_and(Method::reads_app)
        || (!transient && called.is_some_and(Method::reads_app));
    // Checking references online needs no library, so with none chosen only
    // the online services are asked. Settings that exist but fail still stop it.
    let online_only = matches
        .subcommand_matches("verify")
        .is_some_and(|verify| verify.get_flag("online"));
    let mut saved_only = false;
    let app = if asked || (defaults == Defaults::App && !named && reads_app) {
        match load_app() {
            Ok(app) => Some(app),
            Err(failure)
                if name != "mcp"
                    && failure.engine_error().reason == Some(ErrorReason::NoLibraryChosen)
                    && ibis_engine::library::store::LocalLibrary::last_save().is_some() =>
            {
                saved_only = true;
                None
            }
            Err(failure)
                if online_only && !asked && failure.engine_error().reason == Some(ErrorReason::NoLibraryChosen) =>
            {
                None
            }
            Err(failure) => return Err(failure),
        }
    } else {
        None
    };
    use ibis_engine::settings::LibrarySetting::*;
    let mut selection = app_libraries::Selection {
        chosen: app.as_ref().map(|app| app.source.clone()),
        saved_only,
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
    let explain = |error, id| match &selection.chosen {
        Some(Bibtex(path)) => Failure::explained(
            error,
            cli(
                id,
                &[
                    ("app", ibis_engine::settings::APP),
                    ("reason", &human::file_reason(path, error)),
                ],
            ),
        ),
        Some(Zotero(_)) => zotero_failure(error),
        Some(ZoteroWeb(_)) => zotero_web::open_failure(error),
        None => Failure::from(error),
    };
    let lifetime = match name {
        "mcp" => headless::Lifetime::Session,
        _ if transient || (asked && named) => headless::Lifetime::Transient,
        _ => headless::Lifetime::Shared,
    };
    let mut scope = selection.clone();
    scope.files = headless::selection_paths(&selection.files);
    let warning = engine
        .select(scope, lifetime, reads_attachment_text(matches))
        .map_err(|error| explain(error, "cli-chosen-library-unopened"))?
        .map(|error| explain(error, "cli-chosen-library-saved"));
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
    }
    for path in &selection.files {
        let library = engine
            .open_file(path, &cancel)
            .map_err(|error| Failure::explained(error, human::file_failure(path, error)))?;
        names.insert(library.as_str().to_owned(), path.display().to_string());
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
    if !selection.zotero_web.is_empty() {
        let params = json!({"action":"open-zotero-web","libraries":selection.zotero_web,"reload":reload});
        dispatch(engine, Method::Libraries, &params, &cancel).map_err(zotero_web::open_failure)?;
    }
    Ok(OpenedLibraries { names, tokens, warning })
}

/// Runs an engine method once its libraries are open.
fn run_method<R: BufRead>(
    engine: &Backend<'_>,
    matches: &ArgMatches,
    name: &str,
    args: &ArgMatches,
    names: std::collections::BTreeMap<String, String>,
    input: &mut R,
    mode: OutputMode,
) -> Result<Execution, Failure> {
    let out = out::Out::configured(mode, matches);
    let cancel = Cancellation::default();
    let method = Method::parse(name).map_err(EngineError::new)?;
    let libraries_open = || engine.libraries().is_ok_and(|result| !result.libraries.is_empty());
    let holdings = || match engine.libraries() {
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
    };
    let params = match method {
        Method::Records | Method::Fields | Method::Clues => return Err(EngineError::new(ErrorCode::Usage).into()),
        Method::Libraries => json!({"action":"list"}),
        Method::Search => {
            let query = args.get_one::<String>("query").map_or("", String::as_str);
            let limit = *args
                .get_one::<usize>("limit")
                .ok_or(EngineError::new(ErrorCode::Usage))?;
            let tag = args.get_one::<String>("tag");
            let collection = args.get_one::<String>("collection");
            if query.trim().is_empty() && tag.is_none() && collection.is_none() {
                return Err(Failure::new(ErrorCode::Usage, cli("cli-search-words-needed", &[])));
            }
            let result = explain(
                dispatch(
                    engine,
                    Method::Search,
                    &json!({"query":query,"limit":limit,"tag":tag,"collection":collection,
                        "interpret_locator":args.get_flag("shorthand")}),
                    &cancel,
                ),
                |EngineError { code, .. }| match code {
                    ErrorCode::BadInput if query.len() > 64 * 1024 => cli("cli-search-words-too-long", &[]),
                    code => human::code_sentence(code),
                },
            )?;
            let libraries = engine.libraries().map_err(Failure::from)?;
            let Response::Engine(Reply::Search(search)) = &result.data else {
                return Err(EngineError::new(ErrorCode::Internal).into());
            };
            let complete = search.complete;
            // A failed refresh has its own note below. A library that left entries out gets the
            // general note, which explains the exit status; a field warning stays in `libraries`.
            let left_out = search.source_health.findings.iter().any(|finding| match finding {
                ibis_engine::health::SourceFinding::RefreshFailed { .. } => false,
                ibis_engine::health::SourceFinding::SourceWarnings { library, .. } => {
                    libraries.libraries.iter().any(|info| {
                        &info.id == library
                            && (info.cut_short
                                || !info.duplicate_keys.is_empty()
                                || !info.damaged_keys.is_empty()
                                || info.warnings.iter().any(|warning| {
                                    matches!(
                                        warning.code,
                                        ibis_engine::WarningCode::Syntax
                                            | ibis_engine::WarningCode::DuplicateKey
                                            | ibis_engine::WarningCode::WorkLimit
                                    )
                                }))
                    })
                }
                ibis_engine::health::SourceFinding::Unknown => true,
            });
            let mut notes = human::search_notes(&search.source_health, &libraries.libraries, &names);
            if args.get_flag("explain") {
                notes.push(format!("Parsed query {}", json!(search.parsed_query)));
            }
            notes.extend(
                search
                    .ignored
                    .iter()
                    .map(|issue| format!("{} {}", issue.message(), human::quoted(&issue.token))),
            );

            let mut result = if args.get_flag("keys") {
                notes.extend(search.collections.iter().map(human::collection_match));
                let hits = &search.hits;
                let keys: Vec<_> = hits
                    .iter()
                    .filter_map(|hit| match &hit.item.object {
                        LibraryObject::Record(record) => record
                            .citation_keys
                            .first()
                            .map(|key| key.value.as_str())
                            .filter(|key| !key.is_empty()),
                        _ => None,
                    })
                    .collect();
                let missing = hits.len() - keys.len();
                let mut ambiguous = 0;
                let mut emitted = std::collections::BTreeSet::new();
                let keys: Vec<_> = keys
                    .into_iter()
                    .filter(|key| {
                        if engine
                            .show(&ShowRequest {
                                item: ItemSelector::Key((*key).to_owned()),
                            })
                            .is_err()
                        {
                            ambiguous += 1;
                            false
                        } else {
                            emitted.insert(*key)
                        }
                    })
                    .collect();
                if ambiguous > 0 {
                    notes.push(
                        ibis_engine::catalogue::text(
                            "cli-ambiguous-search-keys",
                            None,
                            &[("count", &ambiguous.to_string())],
                        )
                        .unwrap_or_default(),
                    );
                }
                if missing > 0 {
                    notes.push(cli(
                        "cli-search-keyless",
                        &[
                            ("count", &missing.to_string()),
                            ("plural", if missing == 1 { "one" } else { "other" }),
                            ("query", &human::quoted(query)),
                            ("libraries", &library_options(matches)),
                        ],
                    ));
                }
                let text = keys.join("\n");
                let mut result = result;
                result.text = Some(text);
                result
            } else {
                human::with_summary(result, matches.get_flag("json"), holdings(), &names, out)
            };
            if mode.stderr_terminal() && !complete {
                notes.push(if limit < 1000 {
                    cli(
                        "cli-search-more",
                        &[
                            ("count", &limit.to_string()),
                            ("plural", if limit == 1 { "one" } else { "other" }),
                            ("next", &(limit * 2).min(1000).to_string()),
                        ],
                    )
                } else {
                    cli("cli-search-narrow", &[("count", &limit.to_string())])
                });
            }
            result.source_findings = left_out;
            return Ok(Execution::Noted(result, notes));
        }
        Method::Show | Method::ZoteroLink => {
            let (mut params, key) = match args.get_one::<String>("id") {
                Some(id) => (
                    json!({"item":{"by":"id","value":explain(parse_json(id.as_bytes()), |_| cli("cli-id-help", &[]))?}}),
                    None,
                ),
                None => {
                    let key = args.get_one::<String>("key").cloned().unwrap_or_default();
                    (json!({"item":{"by":"key","value":key}}), Some(key))
                }
            };
            if method == Method::ZoteroLink {
                params["target"] = if args.get_flag("pdf") {
                    json!({"kind":"pdf","page":args.get_one::<u32>("page"),"attachment":args.get_one::<String>("attachment")})
                } else {
                    json!({"kind":"reveal"})
                };
            }
            let result = dispatch(engine, method, &params, &cancel).map_err(|error| match &key {
                _ if matches!(
                    error.reason,
                    Some(
                        ErrorReason::ZoteroReferenceNeeded
                            | ErrorReason::ZoteroPdfMissing
                            | ErrorReason::ZoteroPdfChoiceNeeded
                    )
                ) =>
                {
                    Failure::from(error)
                }
                Some(key) => key_failure(engine, matches, key, error, libraries_open()),
                None if error.code == ErrorCode::NotFound => Failure::explained(error, cli("cli-id-not-found", &[])),
                None if error.code == ErrorCode::BadInput => Failure::explained(error, cli("cli-id-help", &[])),
                None => Failure::from(error),
            })?;
            return Ok(Execution::Result(
                human::with_summary(result, matches.get_flag("json"), holdings(), &names, out),
                None,
            ));
        }
        Method::Cite if args.get_flag("request") => {
            let request_help = cli("cli-request-help", &[]);
            let mut params = explain(stdin_json(input), |_| request_help.clone())?;
            let context = writings::chosen(args)?;
            let destination = context.destination(args, None)?;
            let fields = params
                .as_object_mut()
                .ok_or_else(|| Failure::new(ErrorCode::BadInput, &request_help))?;
            if let Some(destination) = &destination
                && fields.insert("output".into(), json!(destination.output)).is_some()
            {
                return Err(Failure::new(ErrorCode::Usage, cli("cli-request-app-output", &[])));
            }
            if args.get_flag("strict") {
                fields.insert("strict".into(), json!(true));
            }
            let request: CitationRequest =
                serde_json::from_value(params.clone()).map_err(|_| Failure::new(ErrorCode::BadInput, &request_help))?;
            let citing = request_citing(&request);
            let result = if let Some(writing) = &context.writing {
                let answer = engine.cite_writing(&request, writing, &cancel)?;
                finish_citation(
                    headless::Citation::Project(Box::new(answer)),
                    destination,
                    request.items.len(),
                    &request.output,
                )?
            } else {
                let mut result = explain(dispatch(engine, method, &params, &cancel), |error| {
                    if error.code == ErrorCode::BadInput {
                        request_help.clone()
                    } else {
                        human::code_sentence(error.code)
                    }
                })?;
                if let Response::Engine(Reply::Citation(citation)) = &mut result.data {
                    citation.value.destination = destination;
                }
                result
            };
            return Ok(Execution::Result(result, Some(citing)));
        }
        Method::Cite if args.get_flag("records") => {
            let records_help = cli("cli-records-help", &[]);
            let records = explain(stdin_records(input), |error| match error.code {
                ErrorCode::ResourceLimit => cli("cli-records-too-large", &[]),
                _ => records_help.clone(),
            })?;
            let Value::Array(list) = &records else {
                return Err(Failure::new(ErrorCode::BadInput, &records_help));
            };
            let output = chosen_output(args)?;
            let form = chosen_form(args, &output)?;
            let params = json!({
                "records": records,
                "strict": args.get_flag("strict"),
                "output": output,
                "form": form,
                "output_locale": args.get_one::<String>("locale"),
            });
            let result =
                dispatch(engine, Method::Records, &params, &cancel).map_err(|error| records_failure(error, list))?;
            let citing = human::Citing {
                labels: list
                    .iter()
                    .map(|record| match &record["id"] {
                        Value::String(id) => id.clone(),
                        id => id.to_string(),
                    })
                    .collect(),
                flags: vec![],
                output: output_name(&output),
                form,
            };
            return Ok(Execution::Result(result, Some(citing)));
        }
        Method::Cite => {
            let context = writings::chosen(args)?;
            let writing = context.writing.as_ref();
            let output = if let Some(writing) = writing {
                ibis_engine::outputs::resolve(&writing.format)?
            } else {
                chosen_output(args)?
            };
            let form = chosen_form(args, &output)?;
            let named = (args.contains_id("style") || args.contains_id("format")).then_some(&output);
            let destination = context.destination(args, named)?;
            let output = destination
                .as_ref()
                .map_or(output, |destination| destination.output.clone());
            let keys = match args.get_one::<PathBuf>("keys-from") {
                Some(path) if path == Path::new("-") => keys::read(input)?,
                Some(path) => keys::file(path)?,
                None => key_items(args)?,
            };
            let citing = human::Citing {
                labels: keys.iter().map(|item| item.key.clone()).collect(),
                flags: keys
                    .iter()
                    .map(|item| {
                        [
                            (item.locator.is_some(), "--locator"),
                            (!item.prefix.is_empty(), "--prefix"),
                            (!item.suffix.is_empty(), "--suffix"),
                            (item.suppress_author, "--omit-author"),
                        ]
                        .into_iter()
                        .filter_map(|(given, flag)| given.then_some(flag))
                        .collect()
                    })
                    .collect(),
                output: output_name(&output),
                form,
            };
            let request = KeyCitationRequest {
                keys: keys.clone(),
                output: output.clone(),
                form,
                strict: args.get_flag("strict"),
                output_locale: args.get_one::<String>("locale").cloned(),
                keep_order: args.get_flag("keep-order"),
            };
            let answer = engine
                .cite_keys(&request, writing, &cancel)
                .map_err(|error| match error.reason {
                    Some(ErrorReason::UnknownStyle) if writing.is_none() => Failure::explained(
                        error,
                        unknown_style(args.get_one::<String>("style").map_or("", String::as_str)),
                    ),
                    Some(ErrorReason::UnknownLocale) if writing.is_none() => Failure::explained(
                        error,
                        cli(
                            "cli-locale-unknown",
                            &[(
                                "locale",
                                &human::field(args.get_one::<String>("locale").map_or("", String::as_str)),
                            )],
                        ),
                    ),
                    _ => failed_citation_key(engine, matches, &keys, error),
                })?;
            let result = finish_citation(answer, destination, keys.len(), &output)?;
            return Ok(Execution::Result(result, Some(citing)));
        }
        Method::Project => {
            let path = args.get_one::<PathBuf>("bib").cloned().unwrap_or_default();
            let keys: Vec<&String> = args.get_many::<String>("keys").into_iter().flatten().collect();
            let result = dispatch(
                engine,
                method,
                &json!({
                    "path":path,"keys":keys, "append":args.get_flag("append"), "undo":args.get_one::<String>("undo"),
                }),
                &cancel,
            )?;
            return Ok(Execution::Result(
                human::with_summary(result, matches.get_flag("json"), holdings(), &names, out),
                None,
            ));
        }
        Method::Bib => {
            let absolute =
                |path: &PathBuf| std::path::absolute(path).map_err(|_| EngineError::new(ErrorCode::BadInput));
            let (action, args) = args
                .subcommand()
                .map(|(action, args)| (if action == "export" { "extract" } else { action }, args))
                .ok_or(EngineError::new(ErrorCode::Usage))?;
            let path = absolute(
                args.get_one::<PathBuf>(if action == "extract" { "from" } else { "bib" })
                    .ok_or(EngineError::new(ErrorCode::Usage))?,
            )?;
            let other = args.try_get_one::<String>("other").ok().flatten();
            let documents = args
                .try_get_many::<PathBuf>("document")
                .ok()
                .flatten()
                .into_iter()
                .flatten()
                .map(absolute)
                .collect::<Result<Vec<_>, _>>()?;
            // Name the option a bib action is missing.
            let needs = |option: &str| {
                Failure::new(
                    ErrorCode::Usage,
                    cli("cli-bib-needs", &[("action", action), ("option", option)]),
                )
            };
            let mut params = json!({"action": action, "path": path});
            match action {
                "fix" => {
                    params["keys"] = json!(args.get_one::<String>("key-style"));
                    params["documents"] = json!(documents);
                    params["journals"] = json!(args.get_flag("journals"));
                    params["capitals"] = json!(args.get_flag("protect-capitals"));
                    params["sort"] = json!(args.get_flag("sort"));
                    params["files"] = json!(args.get_flag("rename-files"));
                    params["pdfs"] = json!(args.get_flag("free-pdfs"));
                    params["set"] = json!(suggested_fixes(engine, &path, args, &cancel)?);
                }
                "replace" => {
                    params["find"] = json!(args.get_one::<String>("find").ok_or_else(|| needs("--find"))?);
                    params["replace"] = json!(args.get_one::<String>("replace").ok_or_else(|| needs("--replace"))?);
                    params["fields"] = json!(
                        args.get_many::<String>("field")
                            .ok_or_else(|| needs("--field"))?
                            .collect::<Vec<_>>()
                    );
                }
                "add" => {
                    let entries = args
                        .get_many::<String>("entries")
                        .ok_or_else(|| needs("CITED=SOURCE"))?
                        .map(|pair| {
                            let (key, source) = pair
                                .split_once('=')
                                .filter(|(key, source)| !key.trim().is_empty() && !source.trim().is_empty())?;
                            Some(json!({"key": key.trim(), "item": {"by": "key", "value": source.trim()}}))
                        })
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(|| needs("CITED=SOURCE"))?;
                    params["entries"] = json!(entries);
                }
                "merge" => {
                    params["other"] = json!(absolute(&PathBuf::from(other.ok_or_else(|| needs("OTHER.bib"))?))?);
                }
                "extract" => {
                    let [document] = documents.as_slice() else {
                        return Err(needs("--document"));
                    };
                    params["document"] = json!(document);
                    params["to"] = json!(absolute(args.get_one::<PathBuf>("to").ok_or_else(|| needs("--to"))?)?);
                }
                "undo" => params["token"] = json!(other.ok_or_else(|| needs("TOKEN"))?),
                _ => {}
            }
            let json = matches.get_flag("json");
            let explain = |error: EngineError| match error.reason {
                Some(ErrorReason::MissingFile) => Failure::explained(
                    error,
                    cli(
                        "cli-file-unopened",
                        &[
                            ("path", &human::field(&path.display().to_string())),
                            ("reason", &cli("cli-file-missing", &[])),
                        ],
                    ),
                ),
                // The engine's only other refusal of a replace is its pattern.
                None if action == "replace"
                    && error.code == ErrorCode::BadInput
                    && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) =>
                {
                    Failure::explained(error, cli("cli-bib-pattern-invalid", &[]))
                }
                _ => error.into(),
            };
            let mut result = dispatch(engine, method, &params, &cancel).map_err(explain)?;
            if let Response::Engine(Reply::Bib(bib)) = &result.data
                && let ibis_engine::write::bibtools::BibResult::Preview(change) = bib.as_ref()
                && !change.changes.diff.is_empty()
            {
                let confirm = change.changes.confirm.clone();
                let said_yes = args.try_get_one::<bool>("yes").ok().flatten().copied().unwrap_or(false);
                let asked = !json && !said_yes && mode.stdin_terminal() && mode.stderr_terminal();
                let yes = said_yes
                    || asked && {
                        // Show the change before asking about it.
                        println!("{}", human::bib_preview(change, out));
                        eprint!("{} ", cli("cli-bib-ask", &[("name", &change.changes.file)]));
                        let mut answer = String::new();
                        let _ = std::io::Write::flush(&mut std::io::stderr());
                        input.read_line(&mut answer).is_ok() && matches!(answer.trim(), "y" | "Y" | "yes")
                    };
                if yes {
                    params["apply"] = json!(confirm);
                    result = dispatch(engine, method, &params, &cancel).map_err(explain)?;
                } else if asked {
                    result.text = Some(cli("cli-bib-not-written", &[]));
                    return Ok(Execution::Result(result, None));
                }
            }
            return Ok(Execution::Result(
                human::with_summary(result, json, holdings(), &names, out),
                None,
            ));
        }
        Method::Check => {
            // The engine reads only absolute paths; these are the shell's.
            let path = |name| {
                args.get_one::<PathBuf>(name)
                    .map(|path| std::path::absolute(path).unwrap_or_else(|_| path.clone()))
            };
            let mut params = json!({"document": path("document").unwrap_or_default()});
            if let Some(set) = path("set") {
                params["set"] = json!(set);
            }
            if args.get_flag("quotes") {
                params["quotes"] = json!(true);
            }
            let result = dispatch(engine, method, &params, &cancel)?;
            return Ok(Execution::Result(
                human::with_summary(result, matches.get_flag("json"), holdings(), &names, out),
                None,
            ));
        }
        Method::Verify => {
            let text = match args.get_one::<String>("text") {
                // A file name reads that file: a reference list kept as text.
                Some(name) if !name.contains('\n') && Path::new(name).is_file() => {
                    let mut bytes = Vec::new();
                    std::fs::File::open(name)
                        .and_then(|file| {
                            file.take((ibis_engine::MAX_VERIFY_BYTES + 1) as u64)
                                .read_to_end(&mut bytes)
                        })
                        .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
                    String::from_utf8(bytes).map_err(|_| {
                        Failure::new(
                            ErrorCode::BadInput,
                            cli("cli-verify-not-text", &[("path", &human::field(name))]),
                        )
                    })?
                }
                Some(text) => text.clone(),
                None => {
                    let mut text = String::new();
                    input
                        .take((ibis_engine::MAX_VERIFY_BYTES + 1) as u64)
                        .read_to_string(&mut text)
                        .map_err(|_| EngineError::new(ErrorCode::BadInput))?;
                    text
                }
            };
            json!({"text":text,"online":args.get_flag("online"),"search":args.get_flag("search"),"related":args.get_one::<String>("related")})
        }
        Method::ImportPreflight => {
            let path = args
                .get_one::<PathBuf>("input")
                .ok_or_else(|| EngineError::new(ErrorCode::Usage))?;
            let file = std::path::absolute(path).map_err(|_| EngineError::new(ErrorCode::BadInput))?;
            json!({"file":file})
        }
        Method::Authorities => json!({
            "document": args.get_one::<PathBuf>("document").map(std::path::absolute).transpose().map_err(|_| EngineError::new(ErrorCode::BadInput))?,
            "output": args.get_one::<PathBuf>("to").map(std::path::absolute).transpose().map_err(|_| EngineError::new(ErrorCode::BadInput))?,
        }),
        Method::Trials => json!({
            "document": args.get_one::<PathBuf>("document").map(std::path::absolute).transpose().map_err(|_| EngineError::new(ErrorCode::BadInput))?,
        }),
        Method::Format => json!({
            "document": args.get_one::<PathBuf>("document").map(std::path::absolute).transpose().map_err(|_| EngineError::new(ErrorCode::BadInput))?,
            "output": args.get_one::<PathBuf>("to").map(std::path::absolute).transpose().map_err(|_| EngineError::new(ErrorCode::BadInput))?,
            "style": args.get_one::<String>("style"),
            "output_locale": args.get_one::<String>("locale"),
        }),
        Method::ReferenceSet => {
            let absolute = |name| {
                args.get_one::<PathBuf>(name)
                    .map(std::path::absolute)
                    .transpose()
                    .map_err(|_| EngineError::new(ErrorCode::BadInput))
            };
            let edit = if let Some(library) = args.get_one::<String>("collection") {
                ibis_engine::ReferenceSetEdit::ZoteroCollection {
                    library: LibraryId::new(library).map_err(|_| EngineError::new(ErrorCode::BadInput))?,
                    confirm: serde_json::from_value(json!(args.get_one::<String>("confirm")))
                        .map_err(|_| EngineError::new(ErrorCode::BadInput))?,
                }
            } else if let Some(key) = args.get_one::<String>("forget") {
                ibis_engine::ReferenceSetEdit::Forget { key: key.clone() }
            } else {
                let items = if let Some(ids) = args.get_many::<String>("id") {
                    ids.map(|id| {
                        serde_json::from_str(id)
                            .map(ItemSelector::Id)
                            .map_err(|_| EngineError::new(ErrorCode::BadInput))
                    })
                    .collect::<Result<_, _>>()?
                } else {
                    args.get_many::<String>("mint")
                        .into_iter()
                        .flatten()
                        .cloned()
                        .map(ItemSelector::Key)
                        .collect()
                };
                ibis_engine::ReferenceSetEdit::Mint {
                    items,
                    bibliography: absolute("bibliography")?,
                }
            };
            json!({"path": absolute("set")?, "edit": edit})
        }
        Method::Entry => {
            let key = args.get_one::<String>("key").cloned().unwrap_or_default();
            let result = dispatch(engine, method, &json!({"item":{"by":"key","value":key}}), &cancel)
                .map_err(|error| key_failure(engine, matches, &key, error, libraries_open()))?;
            return Ok(Execution::Result(
                human::with_summary(result, matches.get_flag("json"), holdings(), &names, out),
                None,
            ));
        }
        Method::Outline | Method::IndexPdfs | Method::Highlights => {
            let (mut params, key) = match args.get_one::<String>("id") {
                Some(id) => (
                    json!({"item":{"by":"id","value":explain(parse_json(id.as_bytes()), |_| cli("cli-id-help", &[]))?}}),
                    None,
                ),
                None => {
                    let key = args.get_one::<String>("key").cloned().unwrap_or_default();
                    (json!({"item":{"by":"key","value":key}}), Some(key))
                }
            };
            if method == Method::Highlights {
                params["style"] = json!(args.get_one::<String>("style"));
                params["from"] = json!(args.get_one::<u32>("from"));
            }
            let result = dispatch(engine, method, &params, &cancel).map_err(|error| match &key {
                Some(key) => key_failure(engine, matches, key, error, libraries_open()),
                None if error.code == ErrorCode::NotFound => Failure::explained(error, cli("cli-id-not-found", &[])),
                None if error.code == ErrorCode::BadInput => Failure::explained(error, cli("cli-id-help", &[])),
                None => Failure::from(error),
            })?;
            return Ok(Execution::Result(
                human::with_summary(result, matches.get_flag("json"), holdings(), &names, out),
                None,
            ));
        }
        Method::Share => {
            let keys = match args.get_one::<PathBuf>("keys-from") {
                Some(path) if path == Path::new("-") => keys::read(input)?,
                Some(path) => keys::file(path)?,
                None => args
                    .get_many::<String>("keys")
                    .into_iter()
                    .flatten()
                    .map(|key| KeyItem::from(key.as_str()))
                    .collect(),
            };
            let destination = args
                .get_one::<PathBuf>("to")
                .map(std::path::absolute)
                .transpose()
                .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable))?;
            let document = args
                .get_one::<PathBuf>("document")
                .map(std::path::absolute)
                .transpose()
                .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations))?;
            let mut params = json!({
                "style": args.get_one::<String>("style"),
                "output_locale": args.get_one::<String>("locale"),
                "pdfs": args.get_flag("pdfs"),
                "numbered": args.get_flag("numbered"),
                "folder": args.get_flag("folder"),
                "sources": args.get_flag("sources"),
                "destination": destination,
                "dialect": bib_dialect(args),
            });
            if let Some(document) = document {
                params["document"] = json!(document);
            } else {
                params["items"] = json!(
                    keys.iter()
                        .map(|item| json!({"by":"key","value":item.key}))
                        .collect::<Vec<_>>()
                );
            }
            let result = dispatch(engine, method, &params, &cancel).map_err(|error| match error.reason {
                Some(ErrorReason::UnknownStyle) => Failure::explained(
                    error,
                    unknown_style(args.get_one::<String>("style").map_or("", String::as_str)),
                ),
                Some(ErrorReason::UnknownLocale) => Failure::explained(
                    error,
                    cli(
                        "cli-locale-unknown",
                        &[(
                            "locale",
                            &human::field(args.get_one::<String>("locale").map_or("", String::as_str)),
                        )],
                    ),
                ),
                Some(ErrorReason::DestinationExists | ErrorReason::DestinationUnwritable) => Failure::from(error),
                _ => failed_citation_key(engine, matches, &keys, error),
            })?;
            let Response::Engine(Reply::Share(share)) = &result.data else {
                return Err(EngineError::new(ErrorCode::Internal).into());
            };
            let labels: Vec<&str> = if share.value.document_keys.is_empty() {
                keys.iter().map(|item| item.key.as_str()).collect()
            } else {
                share.value.document_keys.iter().map(String::as_str).collect()
            };
            let (text, notes) = human::share_report(&share.value, &labels, destination.as_deref());
            let mut result = result;
            if !matches.get_flag("json") {
                result.text = Some(text);
            }
            return Ok(Execution::Noted(result, notes));
        }
        Method::ExportBib => {
            let keys = match args.get_one::<PathBuf>("keys-from") {
                Some(path) if path == Path::new("-") => keys::read(input)?,
                Some(path) => keys::file(path)?,
                None => args
                    .get_many::<String>("keys")
                    .into_iter()
                    .flatten()
                    .map(|key| KeyItem::from(key.as_str()))
                    .collect(),
            };
            let destination = args
                .get_one::<PathBuf>("to")
                .map(std::path::absolute)
                .transpose()
                .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable))?;
            let document = args
                .get_one::<PathBuf>("document")
                .map(std::path::absolute)
                .transpose()
                .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations))?;
            let mut params = json!({"destination": destination, "dialect": bib_dialect(args)});
            if args.try_get_one::<bool>("ibis-entries").ok().flatten() == Some(&true) {
                params["exporter"] = json!("ibis");
            }
            if let Some(document) = document {
                params["document"] = json!(document);
            } else if args.get_flag("all") {
                params["library"] = json!(true);
            } else {
                params["items"] = json!(
                    keys.iter()
                        .map(|item| json!({"by":"key","value":item.key}))
                        .collect::<Vec<_>>()
                );
            }
            let result = dispatch(engine, method, &params, &cancel).map_err(|error| match error.reason {
                Some(ErrorReason::DestinationExists | ErrorReason::DestinationUnwritable) => Failure::from(error),
                _ => failed_citation_key(engine, matches, &keys, error),
            })?;
            let Response::Engine(Reply::ExportBib(export)) = &result.data else {
                return Err(EngineError::new(ErrorCode::Internal).into());
            };
            let mut notes = Vec::new();
            let text = match &destination {
                Some(path) => {
                    let shown = human::quoted(&path.display().to_string());
                    let labels: Vec<&str> = export
                        .value
                        .left_out
                        .iter()
                        .filter_map(|at| keys.get(*at))
                        .map(|item| item.key.as_str())
                        .collect();
                    if !labels.is_empty() {
                        notes.push(cli(
                            "cli-export-bib-left-out",
                            &[("keys", &human::field(&labels.join(", ")))],
                        ));
                    }
                    if export.value.written {
                        cli(
                            "cli-export-bib-written",
                            &[("count", &export.value.keys.len().to_string()), ("path", &shown)],
                        )
                    } else {
                        cli("cli-export-bib-unchanged", &[("path", &shown)])
                    }
                }
                None => export.value.bibtex.clone(),
            };
            let mut result = result;
            if !matches.get_flag("json") {
                result.text = Some(text);
            }
            return Ok(Execution::Noted(result, notes));
        }
        Method::Read | Method::FindIn => {
            let attachment = args.get_one::<String>("attachment").cloned().unwrap_or_default();
            let params = if method == Method::Read {
                let pages = args.get_one::<(u32, u32)>("pages");
                json!({
                    "attachment": attachment,
                    "first_page": pages.map(|pages| pages.0),
                    "last_page": pages.map(|pages| pages.1),
                    "offset": args.get_one::<usize>("offset"),
                })
            } else {
                json!({"attachment": attachment, "query": args.get_one::<String>("query")})
            };
            let result = explain(dispatch(engine, method, &params, &cancel), |error| match error.code {
                ErrorCode::NotFound => cli("cli-attachment-not-found", &[]),
                ErrorCode::BadInput if method == Method::FindIn => cli("cli-find-in-words", &[]),
                code => human::code_sentence(code),
            })?;
            return Ok(Execution::Result(
                human::with_summary(result, matches.get_flag("json"), holdings(), &names, out),
                None,
            ));
        }
        Method::Quote => json!({
            "attachment": args.get_one::<String>("attachment"),
            "quote": args.get_one::<String>("quote"),
            "pdf_page": args.get_one::<u32>("pdf-page"),
            "page": args.get_one::<String>("page"),
            "style": args.get_one::<String>("style"),
        }),
        Method::PageImage => json!({
            "attachment": args.get_one::<String>("attachment"),
            "pdf_page": args.get_one::<u32>("pdf-page"),
            "width": args.get_one::<u32>("width"),
        }),
        Method::Lookup => {
            json!({"identifier": args.get_one::<String>("identifier").map_or("", String::as_str),
                "pdf": args.get_one::<PathBuf>("pdf"), "style": args.get_one::<String>("style")})
        }
        Method::RetractionCheck
        | Method::DeadLinkCheck
        | Method::OpenAccess
        | Method::CheckIdentifiers
        | Method::SuggestNames => {
            let target = if let Some(value) = args.get_one::<String>("item") {
                json!({"scope":"one", "value":value})
            } else if let Some(document) = args.get_one::<PathBuf>("document") {
                // The engine reads only absolute paths; this one is the shell's.
                let document = std::path::absolute(document).map_err(|_| EngineError::new(ErrorCode::BadInput))?;
                json!({"scope":"manuscript", "document":document})
            } else {
                json!({"scope":"library"})
            };
            json!({"target":target})
        }
        Method::ArchiveLink => json!({"url": args.get_one::<String>("url"), "save": args.get_flag("save")}),
        Method::AddLookup => {
            let destination = args.get_one::<PathBuf>("bib").map_or_else(
                || json!({"kind":"zotero", "library":args.get_one::<String>("library")}),
                |path| json!({"kind":"bibtex", "path":path}),
            );
            json!({"record":stdin_json(input)?, "destination":destination,
                "pdf":args.get_one::<PathBuf>("pdf"), "confirm":args.get_one::<String>("confirm")})
        }
        Method::UndoLookup => json!({"undo":stdin_json(input)?}),
        Method::Styles => {
            let words: Vec<&str> = args
                .get_many::<String>("query")
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect();
            json!({
                "query": (!words.is_empty()).then(|| words.join(" ")),
                "limit": args.get_one::<usize>("limit"),
                "offset": args.get_one::<usize>("offset"),
            })
        }
        Method::Outputs | Method::IndexStatus => json!({}),
        Method::Schema => {
            json!({"method":args.get_one::<Method>("method")})
        }
        Method::Call => {
            let called = *args
                .get_one::<Method>("method")
                .ok_or(EngineError::new(ErrorCode::Usage))?;
            let params_help = || cli("cli-params-help", &[("method", called.as_str())]);
            let params = if args.get_flag("stdin") {
                explain(stdin_json(input), |_| params_help())?
            } else {
                args.get_one::<String>("params")
                    .map(|params| explain(parse_json(params.as_bytes()), |_| params_help()))
                    .transpose()?
                    .unwrap_or(Value::Null)
            };
            let result =
                dispatch(engine, method, &json!({"method":called,"params":params}), &cancel).map_err(|error| {
                    if matches!(called, Method::Show | Method::Entry)
                        && params.pointer("/item/by") == Some(&json!("key"))
                        && let Some(key) = params.pointer("/item/value").and_then(Value::as_str)
                    {
                        return key_failure(engine, matches, key, error, libraries_open());
                    }
                    if error.reason.is_some() || error.citation_error.is_some() || error.refusal.is_some() {
                        Failure::from(error)
                    } else {
                        Failure::explained(
                            error,
                            if error.code == ErrorCode::BadInput {
                                params_help()
                            } else {
                                human::code_sentence(error.code)
                            },
                        )
                    }
                })?;
            let citing = if called == Method::Cite {
                serde_json::from_value::<CitationRequest>(params)
                    .ok()
                    .as_ref()
                    .map(request_citing)
            } else {
                None
            };
            return Ok(Execution::Result(result, citing));
        }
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
    if method == Method::Styles && args.get_flag("locales") && !matches.get_flag("json") {
        return Ok(Execution::Result(human::locale_list(result), None));
    }
    Ok(Execution::Result(
        human::with_summary(result, matches.get_flag("json"), holdings(), &names, out),
        None,
    ))
}

/// What a canonical CitationRequest asked for, so its findings read as sentences.
fn request_citing(request: &CitationRequest) -> human::Citing {
    human::Citing {
        labels: vec![],
        flags: vec![],
        output: output_name(&request.output),
        form: request.form,
    }
}

fn finish_citation(
    answer: headless::Citation,
    destination: Option<ibis_core::destination::Destination>,
    count: usize,
    output: &OutputSpec,
) -> Result<DispatchResult, Failure> {
    let (mut result, writing_result) = match answer {
        headless::Citation::Project(mut writing) => {
            writing.citation.destination = destination.clone();
            (
                ibis_engine::health::Checked {
                    value: writing.citation.clone(),
                    source_health: writing.source_health.clone(),
                },
                Some(*writing),
            )
        }
        headless::Citation::Plain(result) => (*result, None),
    };
    result.value.destination = destination;
    let result = ibis_engine::DispatchResult::citation(result, count, output)?
        .map_data(|result| Response::Engine(Reply::Citation(Box::new(result))));
    writings::with_check(result, writing_result)
}

/// The output `--style` or `--format` names, or the default.
fn chosen_output(args: &ArgMatches) -> Result<OutputSpec, Failure> {
    let output = match (args.get_one::<String>("style"), args.get_one::<String>("format")) {
        (Some(style), _) => OutputSpec::Csl { style: style.clone() },
        (None, format) => {
            ibis_engine::outputs::find(format.map_or(ibis_engine::outputs::DEFAULT_STYLE, String::as_str))
                .map(|output| output.output.clone())
                .ok_or_else(|| EngineError::new(ErrorCode::Internal))?
        }
    };
    // `--bibtex` or `--biblatex` names the dialect of BibTeX output.
    Ok(match (&output, bib_dialect(args)) {
        (OutputSpec::Key { syntax, .. }, Some(dialect)) if syntax == "bibtex" => OutputSpec::Key {
            syntax: syntax.clone(),
            command: Some(dialect.into()),
        },
        _ => output,
    })
}
/// The form `--form` or `--bibliography` asks for; a bibliography needs a style.
fn chosen_form(args: &ArgMatches, output: &OutputSpec) -> Result<CitationForm, Failure> {
    if args.get_flag("bibliography") {
        if !matches!(output, OutputSpec::Csl { .. }) {
            return Err(Failure::new(ErrorCode::Usage, cli("cli-bibliography-needs-style", &[])));
        }
        return Ok(CitationForm::BibliographyOnly);
    }
    serde_json::from_value(json!(
        args.get_one::<String>("form").map(String::as_str).unwrap_or("normal")
    ))
    .map_err(|_| Failure::from(EngineError::new(ErrorCode::Usage)))
}
/// Why records on stdin were refused, naming the first record at fault.
fn records_failure(error: EngineError, records: &[Value]) -> Failure {
    let mut sentence = ibis_engine::catalogue::error(&error, ibis_engine::catalogue::Audience::Cli);
    if error.reason == Some(ErrorReason::RejectedRecord)
        // Only a record-level problem drops a record; a field warning leaves it in.
        && let Some(warning) = Engine::record_problems(records).into_iter().find(|warning| {
            warning.line.is_some()
                && matches!(
                    warning.code,
                    ibis_engine::WarningCode::Syntax | ibis_engine::WarningCode::WorkLimit
                )
        })
    {
        let why = ibis_engine::catalogue::cause(&warning).unwrap_or_default();
        sentence = format!("{sentence}\nrecord {}: {why}", warning.line.unwrap_or_default());
    }
    Failure::explained(error, sentence)
}
/// An output's one name from the engine's list; a style outside it is named by its id.
fn output_name(output: &OutputSpec) -> String {
    match (ibis_engine::outputs::named(output), output) {
        (Some(entry), _) => entry.name.clone(),
        (None, OutputSpec::Csl { style }) => style.clone(),
        (None, OutputSpec::Preset { name } | OutputSpec::Template { name }) => name.clone(),
        (None, OutputSpec::Key { syntax, .. }) => serde_json::to_value(syntax)
            .ok()
            .and_then(|syntax| syntax.as_str().map(str::to_owned))
            .unwrap_or_default(),
    }
}
/// `--format` takes exactly the engine's output ids, each shown by its name.
fn output_ids() -> clap::builder::PossibleValuesParser {
    clap::builder::PossibleValuesParser::new(
        ibis_engine::outputs::choices()
            .into_iter()
            .map(|(id, name)| clap::builder::PossibleValue::new(id).help(name)),
    )
}
/// Keys with the options that follow each one, the way the picker attaches them.
fn key_items(args: &ArgMatches) -> Result<Vec<KeyItem>, Failure> {
    let mut items: Vec<(usize, KeyItem)> = args
        .get_many::<String>("keys")
        .into_iter()
        .flatten()
        .zip(args.indices_of("keys").into_iter().flatten())
        .map(|(key, index)| (index, KeyItem::from(key.as_str())))
        .collect();
    let owner = |flag: &str, index: usize| {
        items
            .iter()
            .rposition(|(start, _)| *start < index)
            .ok_or_else(|| Failure::new(ErrorCode::Usage, cli("cli-key-option-owner", &[("flag", flag)])))
    };
    let mut options: Vec<(usize, &str, Option<&String>)> = vec![];
    for flag in ["locator", "prefix", "suffix"] {
        let values = args.get_many::<String>(flag).into_iter().flatten();
        let indices = args.indices_of(flag).into_iter().flatten();
        options.extend(indices.zip(values).map(|(index, value)| (index, flag, Some(value))));
    }
    options.extend(
        args.indices_of("omit-author")
            .into_iter()
            .flatten()
            .map(|index| (index, "omit-author", None)),
    );
    let mut resolved = vec![];
    for (index, flag, value) in options {
        resolved.push((owner(flag, index)?, flag, value));
    }
    for (position, flag, value) in resolved {
        let item = &mut items[position].1;
        let text = || {
            vec![TextRun {
                text: value.cloned().unwrap_or_default(),
                italic: false,
                bold: false,
                script: Script::Normal,
            }]
        };
        let repeated = match flag {
            "locator" => item
                .locator
                .replace(locator(value.map_or("", String::as_str))?)
                .is_some(),
            "prefix" => !std::mem::replace(&mut item.prefix, text()).is_empty(),
            "suffix" => !std::mem::replace(&mut item.suffix, text()).is_empty(),
            _ => std::mem::replace(&mut item.suppress_author, true),
        };
        if repeated {
            return Err(Failure::new(
                ErrorCode::Usage,
                cli(
                    "cli-key-option-repeated",
                    &[("flag", flag), ("key", &human::field(&item.key))],
                ),
            ));
        }
    }
    Ok(items.into_iter().map(|(_, item)| item).collect())
}
/// The canonical locator reader, applied to the whole value.
fn locator(text: &str) -> Result<Locator, Failure> {
    ibis_core::locator::read_given(text)
        .or_else(|| ibis_core::locator::read_time(text))
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::Usage,
                cli("cli-locator-unreadable", &[("locator", &human::field(text))]),
            )
        })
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
    libraries: &'a str,
    // Only search/libraries: every source field was escaped before styling.
    terminal_summary: bool,
    notes: &'a [String],
    keys_only: bool,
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
    let mut say = |line: &str| {
        let text = terminal_display(line);
        let mut lines = text.split('\n');
        diagnostics.push_str("ibis: ");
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
                if let Some((suggestions, next)) = failure.recovery {
                    envelope["error"]["suggestions"] = json!(suggestions);
                    envelope["error"]["next"] = json!(next);
                }
                (code, envelope, None)
            }
        };
        let encoded = if json {
            serde_json::to_value(&envelope)
                .ok()
                .and_then(|value| ibis_engine::wire::encode(&value, protocol::MAX_RESPONSE_BYTES).ok())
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
                    b"{\"error\":{\"code\":\"internal\"},\"ibis\":1,\"ok\":false}\n".to_vec()
                } else {
                    Vec::new()
                },
            );
        };
        if !json && mode.stdout_terminal() && !presentation.terminal_summary {
            encoded = terminal_display(&String::from_utf8_lossy(&encoded)).into_bytes();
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

/// `--bibtex` and `--biblatex`: the dialect a `.bib` is written in, when not the project's.
fn bib_dialect_args() -> [Arg; 2] {
    [
        Arg::new("bibtex")
            .long("bibtex")
            .action(ArgAction::SetTrue)
            .conflicts_with("biblatex")
            .help("Write classic BibTeX for natbib and pdfLaTeX, whatever the project uses"),
        Arg::new("biblatex")
            .long("biblatex")
            .action(ArgAction::SetTrue)
            .help("Write biblatex fields and Unicode for Biber, whatever the project uses"),
    ]
}

fn bib_dialect(args: &clap::ArgMatches) -> Option<&'static str> {
    let set = |id| args.try_get_one::<bool>(id).ok().flatten().copied().unwrap_or(false);
    if set("biblatex") {
        Some("biblatex")
    } else if set("bibtex") {
        Some("bibtex")
    } else {
        None
    }
}

/// An unknown style's message, naming up to three styles whose titles or ids hold
/// the words typed ("chicago", "harvard"), so the next try can succeed.
fn unknown_style(style: &str) -> String {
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
    fn preview_library_accepts_file_on_either_side_of_the_command() {
        for args in [
            ["ibis", "preview", "paper.pdf", "--file", "references.bib"],
            ["ibis", "--file", "references.bib", "preview", "paper.pdf"],
        ] {
            let matches = command().try_get_matches_from(args).unwrap();
            let expected = std::path::absolute("references.bib").unwrap();
            assert_eq!(preview_library(&matches).unwrap().as_deref(), expected.to_str());
        }
    }

    #[test]
    fn a_startup_timeout_keeps_its_context_and_requires_a_new_session() {
        let failure = Failure::from(EngineError::because(
            ErrorCode::SourceUnavailable,
            ErrorReason::SettingsReadTimeout,
        ));
        let mut session = crate::mcp::Session::without_libraries(failure.refusal());
        let engine = Engine::new().unwrap_or_else(|error| panic!("{error:?}"));
        let reply = crate::mcp::handle(&engine, &mut session, &json!({
            "jsonrpc":"2.0", "id":1, "method":"tools/call", "params":{
                "name":"show", "arguments":{"ref":"invented"},
                "_meta":{"io.modelcontextprotocol/protocolVersion":crate::mcp::PROTOCOL_VERSION, "io.modelcontextprotocol/clientCapabilities":{}}
            }
        })).unwrap_or_default();
        let problem = &reply["result"]["structuredContent"]["error"];
        assert_eq!(problem["code"], "settings-read-timeout");
        assert_eq!(problem["recovery"]["action"], "restart-session");
        let words = reply["result"]["content"][0]["text"].as_str().unwrap_or_default();
        assert!(words.contains("when this session started"), "{reply}");
        assert!(words.contains("start a new MCP session"), "{reply}");
        assert!(words.contains("timed out"), "{reply}");
        assert!(!words.contains("Try again shortly"), "{reply}");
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

    #[test]
    fn every_visible_argument_and_option_explains_itself_in_help() {
        fn check(command: &Command, path: &str) {
            for argument in command.get_arguments().filter(|argument| !argument.is_hide_set()) {
                assert!(
                    argument.get_help().is_some_and(|help| !help.to_string().is_empty()),
                    "{path} {} has no help text",
                    argument.get_id()
                );
            }
            for subcommand in command.get_subcommands() {
                check(subcommand, &format!("{path} {}", subcommand.get_name()));
            }
        }
        let mut root = command();
        root.build();
        check(&root, "ibis");
    }
}
