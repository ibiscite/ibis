//! MEDLINE journal abbreviations from the NLM Catalog (public domain, US
//! National Library of Medicine), for styles that print abbreviated journal
//! titles (Vancouver, AMA, NLM and many more) when a reference has no
//! abbreviation of its own, as Zotero does with its MEDLINE list. A reference's
//! own abbreviation always wins. A title alone gets only a short form of itself,
//! never another journal's name; any other title is not in the list, and the
//! style prints it in full.
//! `scripts/nlm-journals.mjs` writes the file; only the block a lookup needs is
//! unpacked, and the last one is kept.
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, LazyLock, Mutex};

const DATA: &[u8] = include_bytes!("../data/nlm-journals.bin");
const MAGIC: &[u8] = b"IBISNLM1";
/// The largest block the script writes, with room to spare.
const MAX_BLOCK_BYTES: u64 = 4 * 1024 * 1024;

struct Block {
    first: &'static str,
    frame: &'static [u8],
}

static BLOCKS: LazyLock<Option<Vec<Block>>> = LazyLock::new(|| blocks(DATA));
static LAST: Mutex<Option<(usize, Arc<str>)>> = Mutex::new(None);
/// Answers so far: a document asks for the same journals at every citation,
/// and each may stand in another block.
static FOUND: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Mutex::default);
const MOST_FOUND: usize = 4096;

fn blocks(data: &'static [u8]) -> Option<Vec<Block>> {
    let mut rest = data.strip_prefix(MAGIC)?;
    let mut take = |n: usize| {
        let (head, tail) = rest.split_at_checked(n)?;
        rest = tail;
        Some(head)
    };
    let count = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
    let mut heads = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let length = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let first = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
        heads.push((length, std::str::from_utf8(take(first)?).ok()?));
    }
    heads
        .into_iter()
        .map(|(length, first)| {
            Some(Block {
                first,
                frame: take(length)?,
            })
        })
        .collect()
}

/// A title as the list keys it: lowercase, "&" as "and", only letters and
/// digits, without a leading "the". `scripts/nlm-journals.mjs` agrees.
fn key(title: &str) -> String {
    let lower = title.trim().trim_end_matches('.').to_lowercase().replace('&', " and ");
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_alphabetic() || c.is_numeric()))
        .filter(|word| !word.is_empty())
        .collect();
    let words = match words.split_first() {
        Some((&"the", rest)) if !rest.is_empty() => rest,
        _ => &words[..],
    };
    words.join(" ")
}

fn block_text(index: usize, frame: &[u8]) -> Option<Arc<str>> {
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((cached, text)) = last.as_ref()
        && *cached == index
    {
        return Some(text.clone());
    }
    let decoder = ruzstd::decoding::StreamingDecoder::new(frame).ok()?;
    let mut text = String::new();
    decoder.take(MAX_BLOCK_BYTES).read_to_string(&mut text).ok()?;
    let text: Arc<str> = text.into();
    *last = Some((index, text.clone()));
    Some(text)
}

fn find(key: &str) -> Option<String> {
    if key.is_empty() {
        return None;
    }
    let found = || FOUND.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(known) = found().get(key) {
        return known.clone();
    }
    let answer = look_up(key);
    let mut found = found();
    if found.len() >= MOST_FOUND {
        found.clear();
    }
    found.insert(key.to_owned(), answer.clone());
    answer
}

fn look_up(key: &str) -> Option<String> {
    let blocks = BLOCKS.as_ref()?;
    let index = blocks.partition_point(|block| block.first <= key).checked_sub(1)?;
    let text = block_text(index, blocks[index].frame)?;
    text.lines()
        .find_map(|line| line.split_once('\t').filter(|(found, _)| *found == key))
        .map(|(_, abbreviation)| abbreviation.to_owned())
}

/// The MEDLINE abbreviation of the journal with one of `issns`, or else
/// titled `title`.
pub fn medline_abbreviation(title: &str, issns: &str) -> Option<String> {
    issns
        .split(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | 'X' | 'x')))
        .filter_map(|issn| {
            let issn = issn.to_ascii_uppercase();
            let plain: String = issn.chars().filter(|c| *c != '-').collect();
            (plain.len() == 8).then(|| format!("#{}-{}", &plain[..4], &plain[4..]))
        })
        .find_map(|issn| find(&issn))
        .or_else(|| find(&key(title)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_issns_find_their_medline_abbreviation() {
        assert_eq!(
            key("The New England Journal of Medicine."),
            "new england journal of medicine"
        );
        assert_eq!(key("Research & Practice"), "research and practice");
        assert_eq!(
            medline_abbreviation("The New England journal of medicine", "").as_deref(),
            Some("N Engl J Med")
        );
        assert_eq!(medline_abbreviation("JAMA", "").as_deref(), Some("JAMA"));
        assert_eq!(
            medline_abbreviation("Journal of Clinical Oncology", "").as_deref(),
            Some("J Clin Oncol")
        );
        assert_eq!(medline_abbreviation("", "1932-6203").as_deref(), Some("PLoS One"));
        assert_eq!(medline_abbreviation("Unlisted invented journal", "").as_deref(), None);
        // The magazine Scientific American Mind is also called Mind.
        assert_eq!(medline_abbreviation("Mind", ""), None);
        assert_eq!(
            medline_abbreviation("Mind", "1555-2284").as_deref(),
            Some("Sci Am Mind")
        );
        // Several journals have this title, and only one is in Millwood.
        assert_eq!(
            medline_abbreviation("Health Affairs", "").as_deref(),
            Some("Health Aff")
        );
        // Every block opens and is in order.
        let blocks = BLOCKS.as_ref().unwrap();
        assert!(blocks.windows(2).all(|pair| pair[0].first < pair[1].first));
        for (index, block) in blocks.iter().enumerate() {
            let text = block_text(index, block.frame).unwrap();
            assert!(text.starts_with(&format!("{}\t", block.first)));
        }
    }

    /// Over the whole list: each word printed starts as a word of the title does,
    /// in the title's order.
    #[test]
    fn a_title_never_gets_another_journals_name() {
        let mut titles = 0;
        for (index, block) in BLOCKS.as_ref().unwrap().iter().enumerate() {
            let text = block_text(index, block.frame).unwrap();
            for (title, short) in text.lines().filter_map(|line| line.split_once('\t')) {
                // Accents and other scripts are the script's work.
                if title.starts_with('#') || !title.is_ascii() || !short.is_ascii() {
                    continue;
                }
                titles += 1;
                let mut words = title.split(' ');
                let own = key(short)
                    .split(' ')
                    .all(|part| words.any(|word| word.as_bytes()[0] == part.as_bytes()[0]));
                assert!(own, "{title}: {short}");
            }
        }
        assert!(titles > 50_000);
    }
}
