//! What a person reads when a command was not typed the way Ibis expects:
//! what is missing, one example to copy and where the rest is.
use super::cli;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, Command};

/// A label with its colon, and what stands beside it.
type Tail = (String, String);

fn tail(label: &str, text: &str) -> Tail {
    (cli(label, &[]), text.to_owned())
}

/// Lines to copy for the commands, at any level, whose own help holds none. A test reads each one.
const EXAMPLES: &[(&str, &[&str])] = &[
    ("libraries", &["ibis libraries --file refs.bib"]),
    ("zotero-link", &["ibis zotero-link vale2024lanterns --zotero"]),
    (
        "lookup",
        &["ibis lookup 10.1234/lanterns", "ibis lookup --pdf paper.pdf"],
    ),
    ("undo", &["ibis undo", "ibis undo ADDITION"]),
    (
        "verify",
        &[
            "ibis verify \"[@vale2024lanterns]\" --file refs.bib",
            "ibis verify references.txt --online",
        ],
    ),
    ("import-preview", &["ibis import-preview refs.bib"]),
    ("format", &["ibis format thesis.docx --to thesis-apa.docx --style apa"]),
    ("correct-pages", &["ibis correct-pages thesis.md --file refs.bib"]),
    (
        "reference-set",
        &["ibis reference-set references.json --mint vale2024lanterns --file refs.bib"],
    ),
    ("index", &["ibis index vale2024lanterns"]),
    ("index-status", &["ibis index-status"]),
    ("outputs", &["ibis outputs"]),
    ("schema", &["ibis schema cite"]),
    ("serve", &["ibis serve --stdio --file refs.bib"]),
    ("mcp", &["ibis mcp --app-libraries"]),
    (
        "preview",
        &["ibis preview paper.pdf --page 12", "ibis preview vale2024lanterns"],
    ),
    ("toggle", &["ibis toggle"]),
    ("doctor", &["ibis doctor"]),
    ("feedback", &["ibis feedback", "ibis feedback --idea"]),
    ("agents", &["ibis agents status", "ibis agents setup"]),
    (
        "settings",
        &["ibis settings get language", "ibis settings export ibis-settings.json"],
    ),
    ("projects", &["ibis projects list"]),
    ("proposals", &["ibis proposals list"]),
    ("gdocs", &["ibis gdocs serve"]),
    ("word", &["ibis word status", "ibis word setup"]),
    ("obsidian", &["ibis obsidian status"]),
    ("libreoffice", &["ibis libreoffice status", "ibis libreoffice setup"]),
    ("uninstall", &["ibis uninstall"]),
    ("repair", &["ibis repair"]),
    ("completions", &["ibis completions zsh"]),
    ("bib check", &["ibis bib check refs.bib"]),
    (
        "bib fix",
        &[
            "ibis bib fix refs.bib --sort",
            "ibis bib fix refs.bib --protect-capitals --journals",
        ],
    ),
    (
        "bib replace",
        &["ibis bib replace refs.bib --find \"J\\. Phys\\.\" --replace \"Journal of Physics\" --field journal"],
    ),
    (
        "bib merge",
        &["ibis bib merge refs.bib theirs.bib --take vale2024lanterns"],
    ),
    ("bib undo", &["ibis bib undo refs.bib TOKEN"]),
    ("agents status", &["ibis agents status"]),
    ("agents setup", &["ibis agents setup --dry-run"]),
    ("agents remove", &["ibis agents remove --dry-run"]),
    ("settings get", &["ibis settings get language"]),
    ("settings set", &["ibis settings set row_year true"]),
    ("settings export", &["ibis settings export ibis-settings.json"]),
    (
        "settings import",
        &["ibis settings import ibis-settings.json --dry-run"],
    ),
    ("projects list", &["ibis projects list"]),
    ("projects schema", &["ibis projects schema"]),
    (
        "projects create",
        &["ibis projects create Thesis --style apa --bibliography refs.bib"],
    ),
    ("projects rename", &["ibis projects rename Thesis Dissertation"]),
    ("projects remove", &["ibis projects remove Thesis"]),
    ("projects update", &["ibis projects update Thesis --style nature"]),
    ("proposals list", &["ibis proposals list"]),
    ("proposals show", &["ibis proposals show ID"]),
    ("proposals reject", &["ibis proposals reject ID"]),
    ("gdocs files", &["ibis gdocs files sidebar"]),
    ("gdocs serve", &["ibis gdocs serve"]),
    ("word status", &["ibis word status"]),
    ("word setup", &["ibis word setup"]),
    ("word remove", &["ibis word remove"]),
    ("word insert", &["ibis word insert vale2024lanterns --page 12"]),
    ("word bibliography", &["ibis word bibliography"]),
    ("word refresh", &["ibis word refresh --style nature"]),
    ("word undo", &["ibis word undo"]),
    ("word serve", &["ibis word serve"]),
    ("obsidian status", &["ibis obsidian status"]),
    ("obsidian setup", &["ibis obsidian setup --vault Notes"]),
    ("obsidian remove", &["ibis obsidian remove --vault Notes"]),
    ("obsidian update", &["ibis obsidian update"]),
    ("libreoffice status", &["ibis libreoffice status"]),
    ("libreoffice setup", &["ibis libreoffice setup"]),
];

pub(super) fn with_examples(mut root: Command) -> Command {
    fn add(parent: Command, path: &str, lines: &[&str]) -> Command {
        let (name, inner) = path.split_once(' ').unwrap_or((path, ""));
        parent.mut_subcommand(name, |command| {
            if !inner.is_empty() {
                return add(command, inner, lines);
            }
            let own = command
                .get_after_help()
                .map(|help| format!("{help}\n\n"))
                .unwrap_or_default();
            command.after_help(format!("{own}Examples:\n  {}", lines.join("\n  ")))
        })
    }
    for (path, lines) in EXAMPLES {
        root = add(root, path, lines);
    }
    root
}

/// The command the words name, how it is typed, and the help that holds its examples.
struct Meant {
    command: Command,
    typed: String,
    help: String,
}

fn meant(program: &str, words: &[String]) -> Meant {
    let mut root = super::command().bin_name(program.to_owned());
    root.build();
    let mut found = Meant {
        help: String::new(),
        typed: program.to_owned(),
        command: root,
    };
    for word in words {
        let Some(next) = found.command.find_subcommand(word).cloned() else {
            continue;
        };
        found.typed = format!("{} {word}", found.typed);
        if let Some(help) = next.get_after_help() {
            found.help = help.to_string();
        }
        found.command = next;
    }
    found
}

impl Meant {
    fn example(&self) -> Option<Tail> {
        let start = format!("{} ", self.typed);
        let line = examples(&self.help, &start).next()?;
        Some(tail("cli-usage-example", line))
    }
    /// `ibis help` names a command of the first level.
    fn more(&self) -> Tail {
        let command = match self.typed.split(' ').collect::<Vec<_>>()[..] {
            [program] => format!("{program} help"),
            [program, name] => format!("{program} help {name}"),
            _ => format!("{} --help", self.typed),
        };
        tail("cli-usage-more", &command)
    }
    /// Each thing a missing place takes, with its line from the help.
    fn needs(&self, missing: &[String]) -> Vec<(String, String)> {
        // The same place is written <KEY>... where it is needed and [KEY]... in the help.
        let line = |arg: &Arg| {
            let name = arg.to_string();
            (
                if arg.is_positional() { bare(&name) } else { name },
                arg.get_help().map(ToString::to_string).unwrap_or_default(),
            )
        };
        missing
            .iter()
            .flat_map(|place| {
                let known = self.command.get_arguments().filter(|arg| {
                    let name = bare(&arg.to_string());
                    // One of several is written <--bib <FILE>|--to-zotero>.
                    bare(place).split('|').any(|one| one == name)
                });
                let known: Vec<_> = known.map(line).collect();
                if known.is_empty() {
                    vec![(place.clone(), String::new())]
                } else {
                    known
                }
            })
            .collect()
    }
}

/// A place's name without the signs of the help: `KEY` for `<KEY>...`.
fn bare(text: &str) -> String {
    text.replace(['<', '>', '[', ']', '.'], "")
}

/// The lines to copy that a command's help holds, the simplest first.
fn examples<'a>(help: &'a str, start: &'a str) -> impl Iterator<Item = &'a str> {
    let after = help.split_once("Examples:").map_or(help, |(_, after)| after);
    after.lines().map(str::trim).filter(move |line| line.starts_with(start))
}

fn texts(error: &clap::Error, kind: ContextKind) -> Vec<String> {
    match error.get(kind) {
        Some(ContextValue::String(text)) => vec![text.clone()],
        Some(ContextValue::Strings(texts)) => texts.clone(),
        _ => vec![],
    }
}

/// The plain sentence for a usage error, or `None` where clap's own says it best.
pub(super) fn sentence(program: &str, words: &[String], error: &clap::Error) -> Option<String> {
    let meant = meant(program, words);
    let typed = meant.typed.as_str();
    let mut more = Vec::new();
    let mut lines = match error.kind() {
        ErrorKind::MissingRequiredArgument => {
            let needs = meant.needs(&texts(error, ContextKind::InvalidArg));
            let wide = needs.iter().map(|(name, _)| name.chars().count()).max()?;
            let mut lines = vec![cli("cli-usage-needs", &[("command", typed)]), String::new()];
            lines.extend(
                needs
                    .iter()
                    .map(|(name, help)| format!("  {name:wide$}  {help}").trim_end().to_owned()),
            );
            lines
        }
        // With no word at all, the list of commands is the answer.
        ErrorKind::MissingSubcommand | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand if typed != program => {
            more.push(tail("cli-usage-choices", &choices(&meant.command)));
            vec![cli("cli-usage-choose", &[("command", typed)])]
        }
        ErrorKind::InvalidSubcommand => {
            let word = texts(error, ContextKind::InvalidSubcommand).pop()?;
            let lines = vec![cli("cli-usage-unknown-command", &[("command", typed), ("word", &word)])];
            // clap puts the closest last. Several words are what someone looks for.
            let near = texts(error, ContextKind::SuggestedSubcommand).pop();
            if typed == program && ibis_core::identifier::public_doi(&word).is_some() {
                let whole = format!("{program} add {word} --bib refs.bib");
                more.push(tail("cli-usage-search", &format!("{program} search {word}")));
                more.push(tail("cli-usage-add", &whole));
            } else if let Some(near) = near.filter(|_| !word.contains(char::is_whitespace)) {
                let words = words.iter().map(|one| quoted(if *one == word { &near } else { one }));
                let whole = format!("{program} {}", words.collect::<Vec<_>>().join(" "));
                more.push(tail("cli-usage-near", &whole));
            } else if typed == program {
                let whole = format!("{program} search {}", quoted(&word));
                more.push(tail("cli-usage-search", &whole));
            } else {
                more.push(tail("cli-usage-choices", &choices(&meant.command)));
            }
            lines
        }
        ErrorKind::UnknownArgument => {
            let word = texts(error, ContextKind::InvalidArg).pop()?;
            let lines = vec![cli("cli-usage-unknown-option", &[("command", typed), ("word", &word)])];
            // A page is one kind of place, and Ibis has one option for all of them.
            let page = matches!(word.as_str(), "--page" | "--pages")
                && meant
                    .command
                    .get_arguments()
                    .any(|arg| arg.get_long() == Some("locator"));
            let near = page.then(|| "--locator".to_owned());
            if let Some(near) = near.or_else(|| texts(error, ContextKind::SuggestedArg).pop()) {
                more.push(tail("cli-usage-near", &near));
            }
            lines
        }
        ErrorKind::InvalidValue => {
            let word = texts(error, ContextKind::InvalidValue).pop()?;
            let format = texts(error, ContextKind::InvalidArg)
                .iter()
                .any(|arg| arg.starts_with("--format"));
            if !format || !matches!(word.to_lowercase().as_str(), "latex" | "tex" | "biblatex") {
                return None;
            }
            vec![cli("cli-output-latex", &[("output", &word)])]
        }
        _ => return None,
    };
    if error.kind() != ErrorKind::InvalidSubcommand {
        more.extend(meant.example());
    }
    more.push(meant.more());
    let wide = more.iter().map(|(label, _)| label.chars().count()).max().unwrap_or(0);
    lines.push(String::new());
    lines.extend(more.iter().map(|(label, text)| format!("{label:wide$}  {text}")));
    Some(lines.join("\n"))
}

fn choices(command: &Command) -> String {
    let shown = command
        .get_subcommands()
        .filter(|c| !c.is_hide_set() && c.get_name() != "help");
    shown.map(Command::get_name).collect::<Vec<_>>().join(", ")
}

/// A word as it can be typed again.
fn quoted(word: &str) -> String {
    if word.contains(char::is_whitespace) {
        format!("\"{word}\"")
    } else {
        word.to_owned()
    }
}

/// What an everyday command does, what it takes and lines to copy. Its many
/// options are one step further, in `ibis <command> --help`.
pub(super) fn short_help(program: &str, command: &Command) -> String {
    let name = command.get_name();
    let whole = command.get_after_help().map(ToString::to_string).unwrap_or_default();
    let mut lines = vec![cli(&format!("cli-everyday-{name}"), &[]), String::new()];
    let row = |name: &str, help: Option<String>| (name.to_owned(), help.unwrap_or_default());
    let mut rows: Vec<_> = command
        .get_positionals()
        .filter(|arg| !arg.is_hide_set())
        .map(|arg| row(&bare(&arg.to_string()), arg.get_help().map(ToString::to_string)))
        .collect();
    let actions = command
        .get_subcommands()
        .filter(|c| !c.is_hide_set() && c.get_name() != "help");
    rows.extend(actions.map(|c| row(c.get_name(), c.get_about().map(ToString::to_string))));
    let wide = rows.iter().map(|(name, _)| name.chars().count()).max().unwrap_or(0);
    lines.extend(rows.iter().map(|(name, help)| format!("  {name:wide$}  {help}")));
    let start = format!("{program} {name} ");
    // The first are the simplest, and nobody starts with JSON.
    let examples = examples(&whole, &start).filter(|line| !line.contains("--json"));
    let examples: Vec<_> = examples.take(3).map(|line| format!("  {line}")).collect();
    if !examples.is_empty() {
        lines.extend([String::new(), cli("cli-usage-examples", &[])]);
        lines.extend(examples);
    }
    let command = format!("{start}--help");
    lines.extend([String::new(), cli("cli-usage-options", &[("command", &command)])]);
    lines.join("\n")
}
