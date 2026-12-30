//! What a person reads when a command was not typed the way Ibis expects:
//! what is missing, one example to copy and where the rest is.
use super::cli;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, Command};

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
    fn example(&self) -> Option<String> {
        let start = format!("{} ", self.typed);
        // The first one is the simplest.
        let examples = self
            .help
            .split_once("Examples:")
            .map_or(self.help.as_str(), |(_, after)| after);
        let line = examples.lines().map(str::trim).find(|line| line.starts_with(&start))?;
        Some(cli("cli-usage-example", &[("command", line)]))
    }
    /// `ibis help` names a command of the first level.
    fn more(&self) -> String {
        let command = match self.typed.split(' ').collect::<Vec<_>>()[..] {
            [program] => format!("{program} help"),
            [program, name] => format!("{program} help {name}"),
            _ => format!("{} --help", self.typed),
        };
        cli("cli-usage-more", &[("command", &command)])
    }
    /// Each thing a missing place takes, with its line from the help.
    fn needs(&self, missing: &[String]) -> Vec<(String, String)> {
        // The same place is written <KEY>... where it is needed and [KEY]... in the help.
        let bare = |text: &str| text.replace(['<', '>', '[', ']', '.'], "");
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
    let mut lines = match error.kind() {
        ErrorKind::MissingRequiredArgument => {
            let needs = meant.needs(&texts(error, ContextKind::InvalidArg));
            let wide = needs.iter().map(|(name, _)| name.chars().count()).max()?;
            let mut lines = vec![cli("cli-usage-needs", &[("command", typed)])];
            lines.extend(
                needs
                    .iter()
                    .map(|(name, help)| format!("    {name:wide$}  {help}").trim_end().to_owned()),
            );
            lines
        }
        // With no word at all, the list of commands is the answer.
        ErrorKind::MissingSubcommand | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand if typed != program => {
            vec![
                cli("cli-usage-choose", &[("command", typed)]),
                cli("cli-usage-choices", &[("choices", &choices(&meant.command))]),
            ]
        }
        ErrorKind::InvalidSubcommand => {
            let word = texts(error, ContextKind::InvalidSubcommand).pop()?;
            let mut lines = vec![cli("cli-usage-unknown-command", &[("command", typed), ("word", &word)])];
            // clap puts the closest last. Several words are what someone looks for.
            let near = texts(error, ContextKind::SuggestedSubcommand).pop();
            if let Some(near) = near.filter(|_| !word.contains(char::is_whitespace)) {
                let words = words.iter().map(|one| quoted(if *one == word { &near } else { one }));
                let whole = format!("{program} {}", words.collect::<Vec<_>>().join(" "));
                lines.push(cli("cli-usage-near", &[("near", &whole)]));
            } else if typed == program {
                let whole = format!("{program} search {}", quoted(&word));
                lines.push(cli("cli-usage-search", &[("command", &whole)]));
            } else {
                lines.push(cli("cli-usage-choices", &[("choices", &choices(&meant.command))]));
            }
            lines
        }
        ErrorKind::UnknownArgument => {
            let word = texts(error, ContextKind::InvalidArg).pop()?;
            let mut lines = vec![cli("cli-usage-unknown-option", &[("command", typed), ("word", &word)])];
            if let Some(near) = texts(error, ContextKind::SuggestedArg).pop() {
                lines.push(cli("cli-usage-near", &[("near", &near)]));
            }
            lines
        }
        _ => return None,
    };
    if error.kind() != ErrorKind::InvalidSubcommand {
        lines.extend(meant.example());
    }
    lines.push(meant.more());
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
