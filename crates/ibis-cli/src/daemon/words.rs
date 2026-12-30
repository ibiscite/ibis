//! The words of changes made while Citation history is off. A writing app's
//! command hands them to the background process and asks for them back.
use super::*;
use ibis_engine::held::{Here, Keeper};
use ibis_link::Deadline;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A frame holds 1 MB, and a line break or a quotation mark takes two bytes in it.
const PART: usize = 256 * 1024;
/// More than any change of a document whose words Ibis keeps.
const MOST: usize = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Ask {
    Names(PathBuf),
    /// The words from this byte on.
    Words(PathBuf, usize),
    Part(String),
    /// Keep the parts sent before this, or let the words go if there are none.
    Keep(PathBuf),
}

/// The background process, for a command beside it.
pub(crate) struct Kept;

fn part(text: &str, from: usize) -> &str {
    let text = text.get(from..).unwrap_or_default();
    let mut end = text.len().min(PART);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn session() -> io::Result<Connection> {
    Endpoint::running(Mode::Words)
}

impl Keeper for Kept {
    fn names(&self, folder: &Path) -> io::Result<Vec<PathBuf>> {
        session()?.exchange(Ask::Names(folder.to_owned()), Deadline::Read)
    }

    fn words(&self, name: &Path) -> io::Result<Option<String>> {
        let mut session = session()?;
        let mut words = String::new();
        loop {
            let ask = Ask::Words(name.to_owned(), words.len());
            let Some(more) = session.exchange::<Option<String>>(ask, Deadline::Read)? else {
                return Ok(None);
            };
            if more.is_empty() {
                return Ok(Some(words));
            }
            words.push_str(&more);
        }
    }

    fn keep(&self, name: &Path, words: Option<String>) -> io::Result<()> {
        let mut session = session()?;
        let words = words.unwrap_or_default();
        let mut sent = 0;
        while sent < words.len() {
            let part = part(&words, sent);
            session.exchange::<()>(Ask::Part(part.to_owned()), Deadline::Read)?;
            sent += part.len();
        }
        session.exchange(Ask::Keep(name.to_owned()), Deadline::Read)
    }
}

pub(super) fn serve(mut framed: Framed) -> io::Result<()> {
    let mut parts = String::new();
    let mut asked: Option<(PathBuf, Option<String>)> = None;
    while let Some(ask) = read_started(&mut framed.reader)? {
        match ask {
            Ask::Names(folder) => framed.send(&Here.names(&folder)?)?,
            Ask::Words(name, from) => {
                if asked.as_ref().is_none_or(|(held, _)| *held != name) {
                    let words = Here.words(&name)?;
                    asked = Some((name, words));
                }
                let words = asked.as_ref().and_then(|(_, words)| words.as_deref());
                framed.send(&words.map(|words| part(words, from)))?;
            }
            Ask::Part(more) => {
                if parts.len() + more.len() > MOST {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                parts.push_str(&more);
                framed.send(&())?;
            }
            Ask::Keep(name) => {
                let words = std::mem::take(&mut parts);
                Here.keep(&name, (!words.is_empty()).then_some(words))?;
                framed.send(&())?;
            }
        }
    }
    Ok(())
}
