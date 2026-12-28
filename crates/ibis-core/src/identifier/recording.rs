use crate::contract::{Locator, Record};
use url::Url;

/// A public link to one moment. Reading or citing a recording never opens it.
pub fn recording_link(record: &Record, locator: &Locator) -> Option<String> {
    if !record.has_playback_time() {
        return None;
    }
    let seconds = crate::locator::playback_seconds(locator)?;
    at_time(record.csl.get("URL")?.as_str()?, seconds)
}

/// Opening a recording can retain the original link's other parameters.
/// Sharing it must not pass on access tokens, tracking IDs or private anchors.
pub fn shared_recording_link(record: &Record, locator: &Locator) -> Option<String> {
    let mut url = Url::parse(&recording_link(record, locator)?).ok()?;
    if matches!(url.host_str()?, "vimeo.com" | "www.vimeo.com" | "player.vimeo.com") {
        if url.query_pairs().any(|(key, _)| key == "h") {
            return None;
        }
        url.set_query(None);
        let time = url.fragment()?.split('&').next()?.to_owned();
        url.set_fragment(Some(&time));
    } else {
        // Playlist and channel embeds identify no individual recording.
        if matches!(url.path(), "/embed/videoseries" | "/embed/live_stream") {
            return None;
        }
        url.set_fragment(None);
        let watch = url.path() == "/watch" && url.host_str()? != "youtu.be";
        let query: Vec<_> = url
            .query_pairs()
            .filter(|(key, _)| matches!(key.as_ref(), "start" | "t") || (watch && key == "v"))
            .map(|pair| (pair.0.into_owned(), pair.1.into_owned()))
            .collect();
        url.set_query(None);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
    }
    Some(url.into())
}

fn at_time(link: &str, seconds: u32) -> Option<String> {
    let mut url = Url::parse(&super::public_url(link)?).ok()?;
    if url.scheme() != "https" || url.port().is_some() {
        return None;
    }
    let id = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let path = url.path();
    let start = match url.host_str()? {
        "youtube.com" | "www.youtube.com" | "m.youtube.com" if path == "/watch" => {
            let mut videos = url.query_pairs().filter(|(name, _)| name == "v");
            if !id(&videos.next()?.1) || videos.next().is_some() {
                return None;
            }
            Some(format!("t={seconds}s"))
        }
        "youtu.be" if id(path.strip_prefix('/')?) => Some(format!("t={seconds}s")),
        "youtube.com" | "www.youtube.com" if id(path.strip_prefix("/embed/")?) => {
            // The embed API takes a positive start. Omission starts at zero.
            (seconds != 0).then(|| format!("start={seconds}"))
        }
        "vimeo.com" | "www.vimeo.com" if number(path.strip_prefix('/')?) => return vimeo(url, seconds),
        "player.vimeo.com" if number(path.strip_prefix("/video/")?) => return vimeo(url, seconds),
        _ => return None,
    };
    let mut query = without_time(url.query())?;
    query.extend(start.as_deref());
    let query = query.join("&");
    let fragment = without_time(url.fragment())?.join("&");
    url.set_query((!query.is_empty()).then_some(&query));
    url.set_fragment((!fragment.is_empty()).then_some(&fragment));
    Some(url.into())
}

fn vimeo(mut url: Url, seconds: u32) -> Option<String> {
    let query = without_time(url.query())?.join("&");
    url.set_query((!query.is_empty()).then_some(&query));
    let start = format!("t={}m{}s", seconds / 60, seconds % 60);
    let mut fragment = without_time(url.fragment())?;
    fragment.insert(0, &start);
    url.set_fragment(Some(&fragment.join("&")));
    Some(url.into())
}

// Keep the original encoding, order and duplicate parameters. A clip with
// its own end may not include the requested moment.
fn without_time(parts: Option<&str>) -> Option<Vec<&str>> {
    let mut kept = Vec::new();
    for part in parts.into_iter().flat_map(|s| s.split('&')) {
        let key = part.split_once('=').map_or(part, |(key, _)| key);
        match percent_encoding::percent_decode_str(key).decode_utf8_lossy().as_ref() {
            "end" => return None,
            "start" | "t" | "time_continue" => {}
            _ => kept.push(part),
        }
    }
    Some(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_links_keep_unrelated_parameters_and_replace_old_times() {
        for (link, expected) in [
            (
                "https://www.youtube.com/watch?v=coast&list=a%20b&t=1&%74=2&list=c+z#notes",
                "https://www.youtube.com/watch?v=coast&list=a%20b&list=c+z&t=3723s#notes",
            ),
            (
                "https://youtu.be/c-1_2?start=10#t=1m&note=4",
                "https://youtu.be/c-1_2?t=3723s#note=4",
            ),
            (
                "https://www.youtube.com/embed/film?cc_load_policy=1&start=20",
                "https://www.youtube.com/embed/film?cc_load_policy=1&start=3723",
            ),
            (
                "https://vimeo.com/7462?share=copy&t=45#t=1s&share=copy",
                "https://vimeo.com/7462?share=copy#t=62m3s&share=copy",
            ),
            (
                "https://player.vimeo.com/video/7462?h=abc",
                "https://player.vimeo.com/video/7462?h=abc#t=62m3s",
            ),
        ] {
            assert_eq!(at_time(link, 3723).as_deref(), Some(expected));
        }
        assert_eq!(
            at_time("https://www.youtube.com/embed/film?start=30", 0).as_deref(),
            Some("https://www.youtube.com/embed/film")
        );
        assert_eq!(
            at_time("https://youtu.be/coast", 0).as_deref(),
            Some("https://youtu.be/coast?t=0s")
        );
    }

    #[test]
    fn recording_links_require_a_supported_video() {
        for link in [
            "https://youtube.com.invalid/watch?v=coast",
            "https://name:secret@youtu.be/coast",
            "file:///film.mp4",
            "https://www.youtube.com/shorts/coast",
            "https://www.youtube.com/embed/",
            "https://www.youtube.com/",
            "https://youtube.com/watch?list=coast",
            "https://youtube.com/watch?v=one&v=two",
            "https://youtu.be/",
            "https://youtu.be/one/two",
            "https://vimeo.com/channels/1",
            "https://vimeo.com/123#t=1s&end=2s",
            "https://vimeo.com/123?end=10",
            "https://example.org/talk.mp4",
            "http://youtu.be/coast",
            "https://youtu.be:8080/coast",
        ] {
            assert!(at_time(link, 62).is_none(), "{link}");
        }
    }
}
