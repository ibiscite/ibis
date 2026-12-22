//! The words of a web page (`.html`) or an e-book (`.epub`), read only in the
//! document child. A page's tags are dropped, its scripts, styles and head
//! skipped, and its character references decoded; an e-book's pages are read
//! in its spine's order, or in archive order when it names none.

use super::Refusal;
use super::archive::Archive;

/// The most an answer's text may hold, in bytes.
const MAX_TEXT_BYTES: usize = super::MAX_TEXT_BYTES;
/// The most pages one e-book may name.
const MAX_SECTIONS: usize = 10_000;

/// A web page's words.
pub(in crate::document) fn html(bytes: &[u8]) -> Result<Vec<String>, Refusal> {
    let text = String::from_utf8_lossy(bytes);
    let words = page_text(&text);
    if words.len() > MAX_TEXT_BYTES {
        return Err(Refusal::TooLarge);
    }
    Ok(vec![words])
}

/// An e-book's pages, in reading order, each as words.
pub(in crate::document) fn epub(bytes: &[u8]) -> Result<Vec<String>, Refusal> {
    let mut archive = Archive::open(bytes)?;
    let mimetype = archive.text("mimetype")?.ok_or(Refusal::Unsupported)?;
    if mimetype.trim() != "application/epub+zip" {
        return Err(Refusal::Unsupported);
    }
    // Encrypted (DRM) books give no words worth reading.
    if archive.has("META-INF/encryption.xml") {
        return Err(Refusal::Unsupported);
    }
    let names = spine(&mut archive).unwrap_or_else(|| {
        archive
            .names()
            .filter(|name| {
                let lower = name.to_ascii_lowercase();
                lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm")
            })
            .map(str::to_owned)
            .collect()
    });
    if names.len() > MAX_SECTIONS {
        return Err(Refusal::TooLarge);
    }
    let mut sections = Vec::new();
    let mut size = 0;
    for name in names {
        let Some(page) = archive.text(&name)? else { continue };
        let words = page_text(&page);
        size += words.len();
        if size > MAX_TEXT_BYTES {
            return Err(Refusal::TooLarge);
        }
        if !words.is_empty() {
            sections.push(words);
        }
    }
    Ok(sections)
}

/// The spine's pages as archive names, or `None` when the book names none.
fn spine(archive: &mut Archive<'_>) -> Option<Vec<String>> {
    use quick_xml::events::Event;
    let container = archive.text("META-INF/container.xml").ok()??;
    let package = first_attribute(&container, "rootfile", "full-path")?;
    let opf = archive.text(&package).ok()??;
    let folder = package.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut items = Vec::new();
    let mut order = Vec::new();
    let mut reader = quick_xml::Reader::from_str(&opf);
    loop {
        match reader.read_event().ok()? {
            Event::Start(element) | Event::Empty(element) => match element.local_name().as_ref() {
                "item" => {
                    let id = attribute(&element, "id")?;
                    let href = attribute(&element, "href")?;
                    items.push((id, href));
                }
                "itemref" => order.push(attribute(&element, "idref")?),
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
        if items.len() + order.len() > 2 * MAX_SECTIONS {
            return None;
        }
    }
    // A declared spine remains authoritative even if all its paths are unsafe.
    if order.is_empty() {
        return None;
    }
    Some(
        order
            .iter()
            .filter_map(|id| items.iter().find(|(item, _)| item == id))
            .filter_map(|(_, href)| joined(folder, href))
            .collect(),
    )
}

fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|found| found.key.local_name().as_ref() == name)
        .and_then(|found| {
            found
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .map(|value| value.into_owned())
        })
}

fn first_attribute(xml: &str, element: &str, name: &str) -> Option<String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(found) | Event::Empty(found) if found.local_name().as_ref() == element => {
                return attribute(&found, name);
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// `href` read from `folder`, as an archive name; never one that leaves the archive.
fn joined(folder: &str, href: &str) -> Option<String> {
    let href = href.split(['#', '?']).next()?;
    // The decoder leaves malformed escapes in place. EPUB paths require ASCII hex pairs.
    for escape in href.as_bytes().split(|&byte| byte == b'%').skip(1) {
        if !matches!(escape, [high, low, ..] if high.is_ascii_hexdigit() && low.is_ascii_hexdigit()) {
            return None;
        }
    }
    let href = percent_encoding::percent_decode_str(href).decode_utf8().ok()?;
    if href.is_empty() || href.starts_with('/') || href.contains(['\\', ':', '\0']) {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Elements whose content is not words a reader sees.
const SKIPPED: &[&str] = &["head", "script", "style", "noscript", "template", "svg", "math"];
/// Elements that start a new line.
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "br",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "tr",
    "table",
    "section",
    "article",
    "blockquote",
    "pre",
    "hr",
    "dt",
    "dd",
    "figcaption",
    "header",
    "footer",
    "aside",
    "nav",
    "main",
];

/// A page's words: tags dropped, skipped elements left out, references
/// decoded, spaces collapsed and paragraphs kept as lines. Linear in the page.
pub(in crate::document) fn page_text(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    let mut space = false;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            push_words(&mut out, rest, &mut space);
            break;
        };
        push_words(&mut out, &rest[..open], &mut space);
        rest = &rest[open..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let end = after.find("]]>").unwrap_or(after.len());
            push_words(&mut out, &after[..end], &mut space);
            rest = after.get(end + 3..).unwrap_or("");
            continue;
        }
        let Some(close) = rest.find('>') else { break };
        let tag = &rest[1..close];
        rest = &rest[close + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == ':' || *c == '-')
            .collect::<String>()
            .to_ascii_lowercase();
        let local = name.rsplit(':').next().unwrap_or(&name);
        if !closing && !tag.ends_with('/') && SKIPPED.contains(&local) {
            // Skip to the matching end tag, whatever case it is written in.
            let end = format!("</{name}");
            rest = match find_ignoring_case(rest, &end) {
                Some(at) => rest[at..].find('>').map_or("", |close| &rest[at + close + 1..]),
                None => "",
            };
            continue;
        }
        if BLOCKS.contains(&local) {
            new_line(&mut out);
            space = false;
        }
    }
    out.trim().to_owned()
}

/// Where ASCII `needle` first starts in `text`, in any letter case.
fn find_ignoring_case(text: &str, needle: &str) -> Option<usize> {
    let (text, needle) = (text.as_bytes(), needle.as_bytes());
    text.windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}

fn new_line(out: &mut String) {
    let trimmed = out.trim_end_matches(' ').len();
    out.truncate(trimmed);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn push_words(out: &mut String, text: &str, space: &mut bool) {
    let decoded = decoded(text);
    for c in decoded.chars() {
        if c.is_whitespace() {
            *space = true;
            continue;
        }
        if *space && !out.is_empty() && !out.ends_with('\n') {
            out.push(' ');
        }
        *space = false;
        out.push(c);
    }
}

/// Character references decoded; unknown ones are kept as written.
fn decoded(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('&') {
        return text.into();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..].find(';').map(|end| end + 1).filter(|end| *end <= 12);
        let found = end.and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "mdash" => '\u{2014}',
                "ndash" => '\u{2013}',
                "hellip" => '\u{2026}',
                "lsquo" => '\u{2018}',
                "rsquo" => '\u{2019}',
                "ldquo" => '\u{201c}',
                "rdquo" => '\u{201d}',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let value = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(value).filter(|c| !c.is_control() || c.is_whitespace())?
                }
            };
            Some((c, end))
        });
        match found {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epub_percent_escapes_decode_once_inside_the_archive() {
        assert_eq!(
            joined("OPS", "a+b%20caf%C3%A9%252e.xhtml#end").as_deref(),
            Some("OPS/a+b café%2e.xhtml")
        );
        for href in [
            "a%+1.xhtml",
            "a%zz.xhtml",
            "a%2",
            "a%FF.xhtml",
            "%2e%2e/%2e%2e/out.xhtml",
        ] {
            assert_eq!(joined("OPS", href), None, "{href}");
        }
    }

    #[test]
    fn a_page_keeps_its_words_and_paragraphs_and_drops_scripts_styles_and_tags() {
        let page = "<!DOCTYPE html><html><head><title>Tab</title><style>p{}</style></head>\
            <body><h1>Invented  lanterns</h1><!-- note --><p>Light &amp; <b>shade</b>&#x2014;Vale&rsquo;s view.</p>\
            <SCRIPT>alert(1)</script><p>Second<br/>line</p></body></html>";
        assert_eq!(
            page_text(page),
            "Invented lanterns\nLight & shade\u{2014}Vale\u{2019}s view.\nSecond\nline"
        );
        assert_eq!(page_text("a &bogus; b & c"), "a &bogus; b & c");
        assert_eq!(page_text("<p>unclosed <b"), "unclosed");
    }

    #[test]
    fn epub_hrefs_are_strict_utf8_relative_paths_after_one_decode() {
        for (href, expected) in [
            ("dir%2F%C3%A9+%2B%23%3F.xhtml#p", "OPS/dir/é++#?.xhtml"),
            ("%2e%2E/intro.xhtml?x", "intro.xhtml"),
            ("%252e%252e%252fpage.xhtml", "OPS/%2e%2e%2fpage.xhtml"),
        ] {
            assert_eq!(joined("OPS", href).as_deref(), Some(expected), "{href}");
        }
        for href in [
            "%",
            "%0",
            "%zz",
            "%+A",
            "%FF",
            "%C0%AF",
            "%00",
            "%5cpage",
            "C%3a/file",
            "%2Froot",
            "//host/page",
            "https://outside.example/page",
            "%2E%2e%2F..%2Fescape",
        ] {
            assert_eq!(joined("OPS", href), None, "{href}");
        }
    }

    #[test]
    fn an_ebook_is_read_in_spine_order_and_an_encrypted_one_is_refused() {
        use std::io::Write;
        let book = |encrypted: bool, href: &str, second: &str| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default();
            let mut file = |name: &str, text: &str| {
                zip.start_file(name, options).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            };
            file("mimetype", "application/epub+zip");
            file(
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#,
            );
            file(
                "OEBPS/content.opf",
                &format!(
                    r#"<package><manifest><item id="a" href="{href}"/><item id="b" href="{second}"/></manifest>
                <spine><itemref idref="b"/><itemref idref="a"/></spine></package>"#
                ),
            );
            file("OEBPS/text/one.xhtml", "<html><body><p>First page.</p></body></html>");
            file(
                "OEBPS/text/two b.xhtml",
                "<html><body><p>Opening words.</p></body></html>",
            );
            if encrypted {
                file("META-INF/encryption.xml", "<encryption/>");
            }
            zip.finish().unwrap().into_inner()
        };
        assert_eq!(
            epub(&book(false, "text/one.xhtml", "text/two%20b.xhtml")).unwrap(),
            ["Opening words.", "First page."]
        );
        assert_eq!(
            epub(&book(true, "text/one.xhtml", "text/two%20b.xhtml")),
            Err(Refusal::Unsupported)
        );
        assert!(epub(&book(false, "../../escape.xhtml", "%FF")).unwrap().is_empty());
    }
}
