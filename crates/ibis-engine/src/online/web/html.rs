use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use html5ever::tokenizer::{BufferQueue, Tag, Token, TokenSink, TokenSinkResult, Tokenizer, states::RawKind};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Html {
    pub(super) title: String,
    pub(super) meta: BTreeMap<String, Vec<String>>,
    pub(super) schema: Vec<Value>,
    encoding: Option<&'static Encoding>,
    template_depth: usize,
    capture: Option<Capture>,
}

struct Capture {
    tag: html5ever::LocalName,
    text: String,
}

pub(super) fn parse(bytes: &[u8], content_type: &str) -> Html {
    if let Some((encoding, _)) = Encoding::for_bom(bytes) {
        return tokenize(&encoding.decode(bytes).0);
    }
    if let Some(encoding) = charset(content_type) {
        return tokenize(&encoding.decode(bytes).0);
    }
    let page = tokenize(&String::from_utf8_lossy(bytes));
    match page.encoding {
        Some(encoding) if encoding != UTF_8 => tokenize(&encoding.decode(bytes).0),
        None if std::str::from_utf8(bytes).is_err() => tokenize(&WINDOWS_1252.decode(bytes).0),
        _ => page,
    }
}

fn charset(content_type: &str) -> Option<&'static Encoding> {
    content_type.split(';').skip(1).find_map(|part| {
        let (name, label) = part.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| label.trim().trim_matches(['\'', '"']))
            .and_then(|label| Encoding::for_label(label.as_bytes()))
    })
}

fn tokenize(text: &str) -> Html {
    let tokenizer = Tokenizer::new(Sink(RefCell::new(Html::default())), Default::default());
    let input = BufferQueue::default();
    input.push_back(text.into());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.into_inner()
}

struct Sink(RefCell<Html>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut page = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) if tag.kind == html5ever::tokenizer::StartTag => {
                let active = page.template_depth == 0;
                match tag.name.as_ref() {
                    "meta" if active => page.meta(&tag),
                    "title" | "script" => {
                        let title = tag.name.as_ref() == "title";
                        if active
                            && (title
                                || attr(&tag, "type").is_some_and(|v| v.eq_ignore_ascii_case("application/ld+json")))
                        {
                            page.capture = Some(Capture {
                                tag: tag.name,
                                text: String::new(),
                            });
                        }
                        return TokenSinkResult::RawData(if title { RawKind::Rcdata } else { RawKind::ScriptData });
                    }
                    "textarea" => return TokenSinkResult::RawData(RawKind::Rcdata),
                    "style" | "noscript" | "iframe" | "xmp" | "noembed" | "noframes" => {
                        return TokenSinkResult::RawData(RawKind::Rawtext);
                    }
                    "plaintext" => return TokenSinkResult::Plaintext,
                    "template" => page.template_depth += 1,
                    _ => {}
                }
            }
            Token::TagToken(tag) if tag.name.as_ref() == "template" => {
                page.template_depth = page.template_depth.saturating_sub(1);
            }
            Token::TagToken(tag) if page.capture.as_ref().is_some_and(|capture| capture.tag == tag.name) => {
                if let Some(capture) = page.capture.take() {
                    if tag.name.as_ref() == "title" && page.title.is_empty() {
                        page.title = capture.text;
                    } else if tag.name.as_ref() == "script"
                        && let Ok(value) = serde_json::from_str(&capture.text)
                    {
                        page.schema.push(value);
                    }
                }
            }
            Token::CharacterTokens(text) => {
                if let Some(capture) = &mut page.capture {
                    capture.text.push_str(&text);
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

impl Html {
    fn meta(&mut self, tag: &Tag) {
        if self.encoding.is_none() {
            self.encoding = attr(tag, "charset")
                .and_then(|label| Encoding::for_label(label.as_bytes()))
                .or_else(|| {
                    attr(tag, "http-equiv")?
                        .eq_ignore_ascii_case("content-type")
                        .then(|| charset(attr(tag, "content")?))
                        .flatten()
                });
        }
        if let Some(name) = attr(tag, "name")
            .or_else(|| attr(tag, "property"))
            .or_else(|| attr(tag, "itemprop"))
            && let Some(value) = attr(tag, "content").map(str::trim).filter(|v| !v.is_empty())
        {
            let mut name = name.to_ascii_lowercase();
            if let Some((prefix @ ("dc" | "dcterms"), _)) = name.split_once(':') {
                name.replace_range(prefix.len()..=prefix.len(), ".");
            }
            self.meta.entry(name).or_default().push(value.to_owned());
        }
    }

    pub(super) fn values<'a>(&'a self, names: &'a [&str]) -> impl Iterator<Item = &'a str> {
        names
            .iter()
            .filter_map(|name| self.meta.get(*name))
            .flatten()
            .filter_map(|value| super::clean(value))
    }
}

fn attr<'a>(tag: &'a Tag, name: &str) -> Option<&'a str> {
    tag.attrs
        .iter()
        .find(|attr| attr.name.local.as_ref() == name)
        .map(|attr| attr.value.as_ref())
}
