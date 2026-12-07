//! Zed's settings permit comments and trailing commas. Parse a same-length
//! view with those tokens replaced by whitespace, then edit only Ibis's member
//! in the original bytes.
use super::{CHANGED, COMMAND, json_servers};
use serde::Deserialize;
use serde_json::{Deserializer, Value, value::RawValue};
use std::ops::Range;

const INVALID: &str = "its settings file is not valid JSON with comments";

pub(super) fn servers(text: &str, key: &str) -> Result<Value, String> {
    let plain = plain(text).ok_or(INVALID)?;
    json_servers(&plain, key)
}

pub(super) fn edited(text: &str, key: &str, expected: Option<&Value>, entry: Option<&str>) -> Result<String, String> {
    let plain = plain(text).ok_or(INVALID)?;
    if json_servers(&plain, key)?.get(COMMAND) != expected {
        return Err(CHANGED.into());
    }
    let root = plain.find('{').ok_or(INVALID)?;
    let top = members(&plain, root).ok_or(INVALID)?;
    let mut result = text.to_owned();
    let Some(servers) = top.iter().find(|member| member.name == key) else {
        if let Some(entry) = entry {
            insert(
                &mut result,
                root,
                &format!("{:?}: {{\"ibis\": {entry}}}", key),
                !top.is_empty(),
            );
        }
        return Ok(result);
    };
    let rows = members(&plain, servers.value.start).ok_or(INVALID)?;
    let row = rows.iter().position(|member| member.name == COMMAND);
    match (row, entry) {
        (None, Some(entry)) => insert(
            &mut result,
            servers.value.start,
            &format!("\"ibis\": {entry}"),
            !rows.is_empty(),
        ),
        (Some(index), Some(entry)) => result.replace_range(rows[index].value.clone(), entry),
        (Some(index), None) => {
            let row = &rows[index];
            result.replace_range(row.start..row.trailing.map_or(row.value.end, |at| at + 1), "");
        }
        (None, None) => {}
    }
    // Keep the original bytes if an edit failed to produce valid settings.
    let checked = self::servers(&result, key)?;
    if checked.get(COMMAND).is_some() != entry.is_some() {
        return Err(INVALID.into());
    }
    Ok(result)
}

fn insert(text: &mut String, object: usize, member: &str, has_members: bool) {
    let comma = if has_members { "," } else { "" };
    text.insert_str(object + 1, &format!("\n    {member}{comma}\n"));
}

struct Member {
    name: String,
    start: usize,
    value: Range<usize>,
    trailing: Option<usize>,
}

fn members(plain: &str, start: usize) -> Option<Vec<Member>> {
    if plain.as_bytes().get(start) != Some(&b'{') {
        return None;
    }
    let mut at = start + 1;
    let mut rows = Vec::new();
    loop {
        at = token(plain, at)?;
        if plain.as_bytes()[at] == b'}' {
            return Some(rows);
        }
        let start = at;
        let (name, end) = decode(plain, at)?;
        if rows.iter().any(|member: &Member| member.name == name) {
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
        rows.push(Member {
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
            previous_comma = (byte == b',').then_some(at);
            in_string = byte == b'"';
        }
        at += 1;
    }
    String::from_utf8(copy).ok()
}
