//! How a terminal shows help, messages, one reference and a check. A color only
//! repeats what the words and places already say: cyan can be typed, red is
//! wrong, green is fine, bold is a heading, dim can wait. It is laid on after
//! the text was made safe, and a pipe, a file and JSON never pass through here.
use super::{
    OutputMode, cli,
    out::{self, Out},
};

#[derive(Clone, Copy, Default)]
pub(super) enum Kind {
    #[default]
    Other,
    Help,
    Reference,
    Check,
}

/// The two streams, each with the colors it takes.
#[derive(Clone, Copy, Default)]
pub(super) struct Look {
    pub output: Out,
    pub errors: Out,
}

impl Look {
    /// Also for a command that can't be read, so `--color` is found by hand.
    pub fn of(mode: OutputMode, arguments: &[std::ffi::OsString]) -> Self {
        let words = arguments.iter().filter_map(|word| word.to_str());
        let words: Vec<_> = words.take_while(|word| *word != "--").collect();
        let when = words
            .iter()
            .find_map(|word| word.strip_prefix("--color="))
            .or_else(|| words.windows(2).find(|pair| pair[0] == "--color").map(|pair| pair[1]));
        Self {
            output: Out::new(mode.stdout_terminal()).when(when),
            errors: Out::new(mode.stderr_terminal()).when(when),
        }
    }
}

pub(super) fn dress(kind: Kind, text: &str, out: Out) -> String {
    if out.width.is_none() {
        return text.into();
    }
    match kind {
        Kind::Other => text.into(),
        Kind::Help => help(text, out),
        Kind::Reference => reference(text, out),
        Kind::Check => check(text, out),
    }
}

/// Headings, lines to copy and the first of two columns.
pub(super) fn help(text: &str, out: Out) -> String {
    text.split('\n')
        .map(|line| help_line(line, out))
        .collect::<Vec<_>>()
        .join("\n")
}

fn help_line(line: &str, out: Out) -> String {
    let words = line.trim_start();
    let indent = &line[..line.len() - words.len()];
    // A command stands at the start of an indented line, or after a colon.
    let command = if !indent.is_empty() && words.starts_with("ibis ") {
        Some(indent.len())
    } else {
        line.match_indices(": ").find_map(|(at, _)| {
            let after = &line[at + 1..];
            let skipped = after.len() - after.trim_start().len();
            after.trim_start().starts_with("ibis ").then_some(at + 1 + skipped)
        })
    };
    if let Some(at) = command {
        let (before, typed) = line.split_at(at);
        let end = typed.find("  ").unwrap_or(typed.len());
        return format!("{before}{}{}", out.cyan(&typed[..end]), typed[end..].to_owned());
    }
    if indent.is_empty() {
        return if words.ends_with(':') {
            out.bold(line)
        } else {
            line.into()
        };
    }
    match words.split_once("  ") {
        Some((name, rest)) if out::width(name) <= 32 => format!("{indent}{}  {rest}", out.cyan(name)),
        _ => line.into(),
    }
}

/// The key, then what is known in two columns.
fn reference(text: &str, out: Out) -> String {
    let mut lines = text.split('\n');
    let mut shown = vec![out.cyan(lines.next().unwrap_or_default())];
    let rows: Vec<_> = lines.map(|line| line.split_once(": ").unwrap_or(("", line))).collect();
    let wide = rows
        .iter()
        .map(|(label, _)| out::width(label))
        .max()
        .unwrap_or(0)
        .min(24);
    let room = out.width.unwrap_or(80).saturating_sub(wide + 4).max(24);
    for (at, (label, value)) in rows.into_iter().enumerate() {
        let gap = " ".repeat(wide.saturating_sub(out::width(label)));
        for (row, part) in wrapped(value, room).into_iter().enumerate() {
            let part = if at == 0 { out.bold(&part) } else { part };
            shown.push(match row {
                0 => format!("  {}{gap}  {part}", out.dim(label)),
                _ => format!("{}{part}", " ".repeat(wide + 4)),
            });
        }
    }
    shown.join("\n")
}

fn wrapped(text: &str, room: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(last) if out::width(last) + 1 + out::width(word) <= room => {
                last.push(' ');
                last.push_str(word);
            }
            _ => lines.push(word.into()),
        }
    }
    lines
}

/// Each problem with its place and key in columns, then what was read.
fn check(text: &str, out: Out) -> String {
    let summary = cli("cli-check-summary", &[]);
    let summary = summary.split(':').next().unwrap_or_default();
    let lines: Vec<_> = text.split('\n').collect();
    let read = lines.iter().position(|line| line.starts_with(summary)).unwrap_or(0);
    let (problems, rest) = lines.split_at(read);
    let columns = |line: &&str| {
        let mut parts = line.splitn(3, '\t').map(str::to_owned);
        Some([parts.next()?, parts.next()?, parts.next()?])
    };
    let rows: Vec<_> = problems.iter().map(columns).collect();
    let wide = |at: usize| rows.iter().flatten().map(|row| out::width(&row[at])).max().unwrap_or(0);
    let (place, key) = (wide(0), wide(1));
    let padded = |text: &str, wide: usize| " ".repeat(wide.saturating_sub(out::width(text)));
    let mut shown: Vec<_> = problems
        .iter()
        .zip(&rows)
        .map(|(line, row)| match row {
            Some([at, name, why]) => format!(
                "{at}{}  {}{}  {why}",
                padded(at, place),
                out.red(name),
                padded(name, key)
            ),
            None => (*line).to_owned(),
        })
        .collect();
    if !shown.is_empty() {
        shown.push(String::new());
    }
    let fine = problems.is_empty();
    shown.extend(rest.iter().enumerate().map(|(at, line)| match at {
        0 if fine => out.green(line),
        0 => out.bold(line),
        _ => out.dim(line),
    }));
    shown.join("\n")
}

/// The words without their colors.
#[cfg(test)]
pub(super) fn plain(text: &str) -> String {
    let mut parts = text.split('\x1b');
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |said, part| {
        said + part.split_once('m').map_or(part, |(_, rest)| rest)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TERMINAL: Out = Out {
        width: Some(60),
        color: true,
    };

    #[test]
    fn colors_repeat_what_the_words_say_and_a_pipe_has_none() {
        let help = "Examples:\n  ibis cite vale2024lanterns   write it\n  KEY  The key\nMore: ibis help";
        let shown = dress(Kind::Help, help, TERMINAL);
        assert_eq!(plain(&shown), help);
        assert!(
            shown.contains("\x1b[36mibis cite vale2024lanterns\x1b[0m   write it"),
            "{shown:?}"
        );
        assert!(shown.contains("\x1b[1mExamples:\x1b[0m") && shown.contains("\x1b[36mibis help\x1b[0m"));
        for kind in [Kind::Help, Kind::Reference, Kind::Check] {
            assert_eq!(dress(kind, help, Out::default()), help);
            let bare = dress(
                kind,
                help,
                Out {
                    color: false,
                    ..TERMINAL
                },
            );
            assert!(!bare.contains('\x1b'), "{bare:?}");
        }
    }

    #[test]
    fn a_reference_keeps_every_word_when_it_wraps() {
        let title = "lanterns of the northern caves ".repeat(6);
        let text = format!("vale2024\nTitle: {}\nYear: 2024", title.trim());
        let shown = dress(Kind::Reference, &text, TERMINAL);
        let shown = plain(&shown);
        assert!(shown.lines().all(|line| out::width(line) <= 60), "{shown}");
        let words = |text: &str| {
            text.replace(':', "")
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(words(&shown), words(&text));
    }
}
