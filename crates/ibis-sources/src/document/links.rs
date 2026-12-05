//! Extract only web URLs and DOIs from a manuscript. Office readers call
//! this in the document child when asked for links.
use super::Refusal;
use ibis_core::identifier::{dois_in, public_doi};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_LINK_BYTES: usize = 8192;
const MAX_TOTAL_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectLinks {
    pub urls: BTreeSet<String>,
    pub dois: BTreeSet<String>,
    #[serde(skip)]
    bytes: usize,
}

impl DirectLinks {
    pub fn text(&mut self, text: &str) -> Result<(), Refusal> {
        for word in text.split_whitespace() {
            let mut rest = word;
            while let Some((at, _)) = rest.match_indices("http").find(|(at, _)| web(&rest[*at..])) {
                self.dois(&rest[..at])?;
                rest = &rest[at..];
                let end = link_end(rest);
                self.url(&rest[..end])?;
                rest = &rest[end..];
            }
            self.dois(rest)?;
        }
        Ok(())
    }

    fn dois(&mut self, text: &str) -> Result<(), Refusal> {
        for doi in dois_in(text).iter().filter_map(|doi| public_doi(doi)) {
            insert(&mut self.dois, &mut self.bytes, doi)?;
        }
        Ok(())
    }

    pub fn url(&mut self, url: &str) -> Result<(), Refusal> {
        if web(url) {
            if let Some(doi) = public_doi(url) {
                insert(&mut self.dois, &mut self.bytes, doi)?;
            }
            insert(&mut self.urls, &mut self.bytes, url.to_owned())?;
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.urls.is_empty() && self.dois.is_empty()
    }

    pub(super) fn bounded(&self) -> bool {
        self.urls.iter().chain(&self.dois).map(String::len).sum::<usize>() <= MAX_TOTAL_BYTES
            && self
                .urls
                .iter()
                .chain(&self.dois)
                .all(|value| value.len() <= MAX_LINK_BYTES)
    }
}

fn insert(values: &mut BTreeSet<String>, bytes: &mut usize, value: String) -> Result<(), Refusal> {
    if value.len() > MAX_LINK_BYTES {
        return Err(Refusal::TooLarge);
    }
    let size = value.len();
    if values.insert(value) {
        *bytes += size;
    }
    if *bytes > MAX_TOTAL_BYTES {
        return Err(Refusal::TooLarge);
    }
    Ok(())
}

fn web(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

fn link_end(text: &str) -> usize {
    let (mut parentheses, mut brackets, mut braces) = (0, 0, 0);
    let mut end = text.len();
    for (at, ch) in text.char_indices() {
        match ch {
            '(' => parentheses += 1,
            '[' => brackets += 1,
            '{' => braces += 1,
            ')' if parentheses > 0 => parentheses -= 1,
            ']' if brackets > 0 => brackets -= 1,
            '}' if braces > 0 => braces -= 1,
            ')' | ']' | '}' | '<' | '>' | '"' | '\\' | '`' => {
                end = at;
                break;
            }
            _ => {}
        }
    }
    text[..end].trim_end_matches(['.', ',', ';']).len()
}
