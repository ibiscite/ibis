//! Public locations come from an explicit choice and the record's own URL.
//! Never infer one from a printed locator, a local file, a note or a search hit.
use crate::contract::{Fingerprint, Record};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use std::num::NonZeroU32;
use url::Url;

fn hidden(c: char) -> bool {
    c.is_control()
        || crate::model::is_hidden(c)
        || crate::citable::text::bidi_control(c)
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}')
}

fn source(record: &Record) -> Option<Url> {
    let raw = record.csl.get("URL")?.as_str()?;
    let url = public_source(raw)?;
    (!matches!(
        url.host_str()?.trim_end_matches('.'),
        "doi.org" | "dx.doi.org" | "www.doi.org"
    ))
    .then_some(url)
}

fn public_source(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?.trim_end_matches('.');
    // A query can be a signed access grant or part of the identity. Neither
    // copying it nor silently removing it is safe for an arbitrary website.
    if url.scheme() != "https"
        || url.port().is_some()
        || url.query().is_some()
        // Vimeo can put an unlisted video's access hash in its path.
        // Only share Vimeo through the recording-specific allowlist.
        || host == "vimeo.com"
        || host.ends_with(".vimeo.com")
        || super::PublicUrl::new(raw).is_none()
        || raw.chars().any(hidden)
    {
        return None;
    }
    let path = percent_decode_str(url.path()).decode_utf8().ok()?;
    if path.chars().any(hidden) || path.contains(['%', ';', '=', '@', '\\']) {
        return None;
    }
    Some(url)
}

/// A transient equality check for the local index. A PDF fragment names
/// a physical leaf, never a printed page.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserPage {
    address: Fingerprint,
    work: Option<super::Identifier>,
    pub physical: Option<NonZeroU32>,
}

impl BrowserPage {
    fn page_number(fragment: &str) -> Option<NonZeroU32> {
        let value = fragment.strip_prefix("page=")?;
        if !value.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        value.parse().ok()
    }

    pub fn read(raw: &str) -> Option<Self> {
        if raw.len() > 2048 {
            return None;
        }
        let mut url = public_source(raw)?;
        let physical = match url.fragment() {
            None => None,
            Some(fragment) if pdf(&url) => Some(Self::page_number(fragment)?),
            Some(_) => return None,
        };
        url.set_fragment(None);
        let work = super::parse_lookup(url.as_str())
            .or_else(|| super::parse_query(url.as_str()).filter(|id| id.kind != "url"));
        Some(Self {
            address: Fingerprint::of_bytes(url.as_str().as_bytes()),
            work,
            physical,
        })
    }

    pub(crate) fn matches(&self, addresses: &[Fingerprint], ids: &[super::Identifier]) -> bool {
        addresses.contains(&self.address) || self.work.as_ref().is_some_and(|id| ids.contains(id))
    }

    pub(crate) fn addresses(ids: &[super::Identifier]) -> Box<[Fingerprint]> {
        ids.iter()
            .filter(|id| id.kind == "url")
            .filter_map(|id| {
                // Indexed URLs are already canonical. Only a physical page
                // fragment may differ between the library and the open tab.
                let base = match id.value.split_once('#') {
                    Some((base, fragment)) => {
                        if !pdf(&Url::parse(base).ok()?) {
                            return None;
                        }
                        Self::page_number(fragment)?;
                        base
                    }
                    None => &id.value,
                };
                Some(Fingerprint::of_bytes(base.as_bytes()))
            })
            .collect()
    }
}

fn pdf(url: &Url) -> bool {
    url.path()
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("pdf"))
}

/// The user supplies just the words to include. A text directive is one
/// exact match, never a range or another directive embedded in the words.
pub fn text_link(record: &Record, words: &str) -> Option<String> {
    let mut url = source(record)?;
    if !matches!(
        record.csl.get("type")?.as_str()?,
        "webpage" | "post" | "post-weblog" | "article-newspaper" | "article-magazine"
    ) || pdf(&url)
        || url.fragment().is_some()
        || words.len() > 2048
        || words
            .chars()
            .any(|c| hidden(c) && !matches!(c, '\u{200c}' | '\u{200d}'))
        || !words.chars().any(char::is_alphanumeric)
        || words.contains("://")
        || crate::citable::points_to_device(words)
    {
        return None;
    }
    let text = utf8_percent_encode(words.trim(), NON_ALPHANUMERIC);
    url.set_fragment(Some(&format!(":~:text={text}")));
    Some(url.into())
}

/// The file's one-based physical page, supplied specifically for this PDF.
pub fn pdf_page_link(record: &Record, page: NonZeroU32) -> Option<String> {
    let mut url = source(record)?;
    if !pdf(&url)
        || url.fragment().is_some_and(|old| {
            old.strip_prefix("page=")
                .and_then(|p| p.parse::<NonZeroU32>().ok())
                .is_none()
        })
    {
        return None;
    }
    url.set_fragment(Some(&format!("page={page}")));
    Some(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identifier::shared_recording_link;
    use serde_json::json;

    fn item(kind: &str, url: &str) -> Record {
        serde_json::from_value(json!({
            "id":{"library":"invented","key":"private"},
            "csl":{"type":kind,"URL":url,"note":"URL: https://example.org/private.pdf"}
        }))
        .unwrap()
    }

    #[test]
    fn browser_page_checks_the_whole_address_before_extracting_identifiers() {
        for url in [
            "file:///tmp/tides.pdf#page=8",
            "https://127.0.0.1/10.1234/tides",
            "https://example.local/10.1234/tides",
            "https://user:secret@example.org/tides.pdf",
            "https://example.org/10.1234/tides?X-Amz-Signature=private#page=8",
            "https://doi.org/10.1234/tides?token=private",
            "https://example.org/token%3Dsecret/tides.pdf",
            "https://vimeo.com/42/private",
            "https://example.org/reader.html#page=17",
            "https://example.org/tides.pdf#page=0",
            "https://example.org/tides.pdf#page=+8",
            "https://example.org/tides.pdf#page=4294967296",
            "https://example.org/tides.pdf#page=8&token=secret",
            "https://example.org/tides.pdf#page=8#page=9",
            "https://example.org/tides.pdf#access_token=secret",
        ] {
            assert!(BrowserPage::read(url).is_none(), "{url}");
        }
        let paper = BrowserPage::read("https://arxiv.org/pdf/2101.00001.pdf#page=19").unwrap();
        assert_eq!(paper.physical.unwrap().get(), 19);
        assert_eq!(paper.work, crate::identifier::parse_query("2101.00001"));
    }

    #[test]
    fn location_requires_a_public_source_and_visible_text() {
        for address in [
            "file:///home/reader/tides",
            "https://example.local/tides",
            "https://127.0.0.1/tides",
            "https://a:secret@example.org/tides",
            "https://example.org/tides?token=secret",
            "https://example.org/tides#private",
            "https://example.org/tides%E2%80%AE",
            "https://doi.org/10.5555/tides",
            "https://www.vimeo.com./42/private",
            "https://player.vimeo.com/video/42/private",
        ] {
            assert!(text_link(&item("webpage", address), "tides").is_none(), "{address}");
            assert!(
                pdf_page_link(&item("report", &format!("{address}.pdf")), NonZeroU32::MIN).is_none(),
                "{address}"
            );
        }
        for kind in ["article-newspaper", "article-magazine"] {
            let article = item(kind, "https://example.org/story");
            assert!(text_link(&article, "می\u{200c}خواهد").is_some());
            assert!(text_link(&article, "Sea 👩\u{200d}🔬").is_some());
        }
        let web = item("webpage", "https://example.org/tides");
        for text in [
            "/home/reader/tides.pdf",
            "file:///secret",
            "hidden\u{200b}text",
            "line\nbreak",
            &"a".repeat(2049),
        ] {
            assert!(text_link(&web, text).is_none());
        }
        assert!(text_link(&item("book", "https://example.org/book"), "a passage").is_none());
        assert!(text_link(&item("webpage", "https://example.org/book.pdf"), "a passage").is_none());
        assert_eq!(
            text_link(&web, "a&text=b").as_deref(),
            Some("https://example.org/tides#:~:text=a%26text%3Db")
        );
    }

    #[test]
    fn sharing_a_recording_drops_unrelated_parameters_and_refuses_unlisted_vimeo() {
        let time = crate::locator::read_time("1:02").unwrap();
        let share = |url| shared_recording_link(&item("broadcast", url), &time);
        assert_eq!(
            share("https://vimeo.com/42?token=secret#private").as_deref(),
            Some("https://vimeo.com/42#t=1m2s")
        );
        assert_eq!(
            share("https://youtu.be/film?si=secret&list=private&t=4#notes").as_deref(),
            Some("https://youtu.be/film?t=62s")
        );
        assert!(share("https://player.vimeo.com/video/42?h=secret").is_none());
        assert!(share("https://www.youtube.com/embed/live_stream?channel=coast").is_none());
    }
}
