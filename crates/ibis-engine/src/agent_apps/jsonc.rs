//! An AI app's JSON settings belong to the app: only Ibis's member is edited,
//! in the original bytes. Zed's permit comments and trailing commas, so a
//! same-length view with those tokens replaced by whitespace is parsed.
use super::{CHANGED, COMMAND, indent, indent_unit, json_servers, why};
use serde::Deserialize;
use serde_json::{Deserializer, Value, value::RawValue};
use std::ops::Range;

fn invalid() -> String {
    why("ai-apps-why-not-jsonc", &[])
}

pub(super) fn servers(text: &str, key: &str) -> Result<Value, String> {
    let plain = plain(text).ok_or_else(invalid)?;
    json_servers(&plain, key)
}

/// `text` with `entry` under `key` as Ibis's own member, or without it. Every
/// other byte stays as it is.
pub(super) fn edited(text: &str, key: &str, expected: Option<&Value>, entry: Option<&str>) -> Result<String, String> {
    let blank = text.trim().is_empty();
    let text = if blank { "{}\n" } else { text };
    let plain = plain(text).ok_or_else(invalid)?;
    if json_servers(&plain, key)?.get(COMMAND) != expected {
        return Err(CHANGED.into());
    }
    let style = Style::of(text);
    let root = plain.find('{').ok_or_else(invalid)?;
    let top = object(&plain, root).ok_or_else(invalid)?;
    let result = match top.members.iter().find(|member| member.name == key) {
        None => match entry {
            Some(entry) => {
                let servers = format!("{{{}:{entry}}}", Value::from(COMMAND));
                top.with(&style, key, &servers)
            }
            None => text.to_owned(),
        },
        Some(servers) => {
            let servers = object(&plain, servers.value.start).ok_or_else(invalid)?;
            let own = servers.members.iter().position(|member| member.name == COMMAND);
            match (own, entry) {
                (None, Some(entry)) => servers.with(&style, COMMAND, entry),
                (Some(own), Some(entry)) => {
                    let own = &servers.members[own];
                    let entry = if servers.one_line(text) {
                        entry.to_owned()
                    } else {
                        style.value(entry, style.space(own.start).0)
                    };
                    format!("{}{entry}{}", &text[..own.value.start], &text[own.value.end..])
                }
                (Some(own), None) => servers.without(text, &plain, own),
                (None, None) => text.to_owned(),
            }
        }
    };
    // Keep the original bytes unless the result is valid and says the same of everything else.
    let checked = self::servers(&result, key)?;
    let same = others(text, key).is_some_and(|others| self::others(&result, key) == Some(others));
    if checked.get(COMMAND).is_some() != entry.is_some() || !same {
        return Err(invalid());
    }
    Ok(result)
}

/// All that the settings say beside Ibis's own member.
fn others(text: &str, key: &str) -> Option<Value> {
    let mut settings: Value = serde_json::from_str(&plain(text)?).ok()?;
    let top = settings.as_object_mut()?;
    if let Some(servers) = top.get_mut(key).and_then(Value::as_object_mut) {
        servers.remove(COMMAND);
        if servers.is_empty() {
            top.remove(key);
        }
    }
    Some(settings)
}

/// How the file is written.
struct Style<'a> {
    text: &'a str,
    unit: String,
    newline: &'static str,
}

impl<'a> Style<'a> {
    fn of(text: &'a str) -> Self {
        Self {
            text,
            unit: indent_unit(text),
            newline: if text.contains("\r\n") { "\r\n" } else { "\n" },
        }
    }

    /// The space the line that holds `at` starts with, and whether `at` comes
    /// right after it.
    fn space(&self, at: usize) -> (&'a str, bool) {
        let line = &self.text[self.text[..at].rfind('\n').map_or(0, |end| end + 1)..at];
        let space = &line[..line.len() - line.trim_start().len()];
        (space, space.len() == line.len())
    }

    /// Compact JSON as the value of a member whose line starts with `space`.
    fn value(&self, compact: &str, space: &str) -> String {
        indent(compact, &self.unit).replace('\n', &format!("{}{space}", self.newline))
    }
}

/// Where an object and its members are.
struct Object {
    open: usize,
    close: usize,
    members: Vec<Member>,
}

impl Object {
    /// Whether its members share a line.
    fn one_line(&self, text: &str) -> bool {
        !self.members.is_empty() && !text[self.open..self.close].contains('\n')
    }

    /// The text with one more member at the end.
    fn with(&self, style: &Style<'_>, name: &str, compact: &str) -> String {
        let text = style.text;
        let name = Value::from(name);
        let (outer, _) = style.space(self.open);
        let beside = self.members.last().map(|last| style.space(last.start));
        let space = match beside {
            Some((space, true)) => space.to_owned(),
            _ => format!("{outer}{}", style.unit),
        };
        let member = if self.one_line(text) {
            format!("{name}:{compact}")
        } else {
            format!("{}{space}{name}: {}", style.newline, style.value(compact, &space))
        };
        let Some(last) = self.members.last() else {
            // The brackets move apart, and what is between them stays.
            let kept = text[self.open + 1..self.close].trim_end();
            return format!(
                "{}{kept}{member}{}{outer}{}",
                &text[..=self.open],
                style.newline,
                &text[self.close..]
            );
        };
        let at = last.value.end;
        if text[at..self.close].trim().is_empty() {
            return format!("{},{member}{}", &text[..at], &text[at..]);
        }
        // A comma or comment follows the last member and stays with it.
        format!("{}{member},{}", &text[..=self.open], &text[self.open + 1..])
    }

    /// `text` without the member at `index`, and without the comma it needed.
    fn without(&self, text: &str, plain: &str, index: usize) -> String {
        let own = &self.members[index];
        // `plain` has no comma after the last member, but the file may.
        let next = token(text, own.value.end).filter(|at| text.as_bytes()[*at] == b',');
        let comma = own.trailing.or(next);
        let after = comma.map_or(own.value.end, |comma| comma + 1);
        let comment = &text[own.value.end..comma.unwrap_or(after)];
        let comment = if comment.trim().is_empty() { "" } else { comment };
        let rest = format!("{comment}{}", &text[after..]);
        if self.members.len() == 1 && text[self.open + 1..own.start].trim().is_empty() {
            let kept = &rest[..rest.len() - (text.len() - self.close)];
            let kept = if kept.trim().is_empty() { "" } else { kept };
            return format!("{}{kept}{}", &text[..=self.open], &text[self.close..]);
        }
        let end = text[..own.start].trim_end().len();
        let before = match index.checked_sub(1).and_then(|before| self.members[before].trailing) {
            // The last member takes the comma before it along.
            Some(before) if comma.is_none() => format!("{}{}", &text[..before], &text[before + 1..end]),
            _ => text[..end].to_owned(),
        };
        // What follows on this line must not join a comment on the line before.
        let space = &rest[..rest.len() - rest.trim_start().len()];
        if plain.as_bytes()[end - 1] == b' ' && !space.contains('\n') {
            return format!("{before}{}{}", &text[end..own.start], &rest[space.len()..]);
        }
        before + &rest
    }
}

struct Member {
    name: String,
    start: usize,
    value: Range<usize>,
    /// The comma after it, when another member follows.
    trailing: Option<usize>,
}

fn object(plain: &str, open: usize) -> Option<Object> {
    if plain.as_bytes().get(open) != Some(&b'{') {
        return None;
    }
    let mut at = open + 1;
    let mut members = Vec::new();
    loop {
        at = token(plain, at)?;
        if plain.as_bytes()[at] == b'}' {
            return Some(Object {
                open,
                close: at,
                members,
            });
        }
        let start = at;
        let (name, end) = decode(plain, at)?;
        if members.iter().any(|member: &Member| member.name == name) {
            return None;
        }
        let colon = token(plain, end)?;
        if plain.as_bytes()[colon] != b':' {
            return None;
        }
        let at_value = token(plain, colon + 1)?;
        let (_, end) = decode::<Box<RawValue>>(plain, at_value)?;
        let delimiter = token(plain, end)?;
        let trailing = (plain.as_bytes()[delimiter] == b',').then_some(delimiter);
        members.push(Member {
            name,
            start,
            value: at_value..end,
            trailing,
        });
        at = trailing.map_or(delimiter, |at| at + 1);
    }
}

fn token(text: &str, at: usize) -> Option<usize> {
    text.as_bytes()
        .get(at..)?
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|offset| at + offset)
}

fn decode<'a, T: Deserialize<'a>>(text: &'a str, at: usize) -> Option<(T, usize)> {
    let mut stream = Deserializer::from_str(text.get(at..)?).into_iter::<T>();
    let value = stream.next()?.ok()?;
    Some((value, at + stream.byte_offset()))
}

fn plain(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut copy = bytes.to_vec();
    let mut at = 0;
    let mut in_string = false;
    let mut previous = b' ';
    let mut previous_comma = None;
    while let Some(&byte) = bytes.get(at) {
        if in_string {
            if byte == b'\\' {
                at += 2;
                continue;
            }
            in_string = byte != b'"';
        } else if bytes[at..].starts_with(b"//") {
            let end = bytes[at..]
                .iter()
                .position(|b| matches!(b, b'\r' | b'\n'))
                .map_or(bytes.len(), |end| at + end);
            copy[at..end].fill(b' ');
            at = end;
            continue;
        } else if bytes[at..].starts_with(b"/*") {
            let end = bytes[at + 2..].windows(2).position(|pair| pair == b"*/")? + at + 4;
            copy[at..end].fill(b' ');
            at = end;
            continue;
        } else if !byte.is_ascii_whitespace() {
            if matches!(byte, b']' | b'}')
                && let Some(comma) = previous_comma
            {
                copy[comma] = b' ';
            }
            // A comma with no value before it stays, and is refused.
            previous_comma = (byte == b',' && !matches!(previous, b'{' | b'[')).then_some(at);
            previous = byte;
            in_string = byte == b'"';
        }
        at += 1;
    }
    String::from_utf8(copy).ok()
}
