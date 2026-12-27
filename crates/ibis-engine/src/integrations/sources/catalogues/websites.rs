use super::*;
#[path = "../../../online/web/html.rs"]
mod html;
use ibis_core::contract::{EngineError, Fingerprint, added_date, utc_minute};
use serde_json::{Map, Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
use url::Url;

pub(super) const SOURCE: Catalogue = Catalogue::service(ID, OnlineService::Websites, &[]);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Page,
    Blog,
    Forum,
    Newspaper,
    Journal,
    Video,
    Television,
    Audio,
    Podcast,
}

impl Kind {
    fn csl(self) -> &'static str {
        match self {
            Self::Page => "webpage",
            Self::Blog => "post-weblog",
            Self::Forum => "post",
            Self::Newspaper => "article-newspaper",
            Self::Journal => "article-journal",
            Self::Video => "motion_picture",
            Self::Television | Self::Podcast => "broadcast",
            Self::Audio => "song",
        }
    }

    fn medium(self) -> Option<&'static str> {
        match self {
            Self::Video | Self::Television => Some("Video"),
            Self::Audio => Some("Audio"),
            Self::Podcast => Some("Podcast"),
            _ => None,
        }
    }

    fn schema(node: &Value) -> Option<Self> {
        let kind = |label: &str| match label.rsplit('/').next().unwrap_or(label) {
            "NewsArticle"
            | "AnalysisNewsArticle"
            | "OpinionNewsArticle"
            | "ReportageNewsArticle"
            | "ReviewNewsArticle"
            | "BackgroundNewsArticle" => Some(Self::Newspaper),
            "ScholarlyArticle" | "MedicalScholarlyArticle" => Some(Self::Journal),
            "BlogPosting" | "LiveBlogPosting" => Some(Self::Blog),
            "DiscussionForumPosting" | "SocialMediaPosting" | "QAPage" | "Question" => Some(Self::Forum),
            "Movie" | "VideoObject" | "Clip" => Some(Self::Video),
            "TVEpisode" | "TVSeries" | "BroadcastEvent" => Some(Self::Television),
            "PodcastEpisode" | "PodcastSeries" | "RadioEpisode" | "RadioSeries" => Some(Self::Podcast),
            "AudioObject" | "MusicRecording" => Some(Self::Audio),
            "Article" | "WebPage" => Some(Self::Page),
            _ => None,
        };
        items(&node["@type"])
            .filter_map(Value::as_str)
            .filter_map(kind)
            .max_by_key(|kind| *kind != Self::Page)
    }
}

struct Provider {
    kind: Kind,
    endpoint: &'static str,
}

impl Provider {
    fn of(url: &Url) -> Option<Self> {
        if url.port().is_some() {
            return None;
        }
        let path = url.path();
        let (kind, endpoint) = match url.host_str()? {
            "youtube.com" | "www.youtube.com" | "m.youtube.com" if youtube_video(url) => {
                (Kind::Video, "https://www.youtube.com/oembed")
            }
            "youtu.be" if path.len() > 1 => (Kind::Video, "https://www.youtube.com/oembed"),
            "vimeo.com" | "www.vimeo.com" | "player.vimeo.com"
                if url
                    .path_segments()?
                    .any(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())) =>
            {
                (Kind::Video, "https://vimeo.com/api/oembed.json")
            }
            "open.spotify.com" if url.path_segments()?.any(|part| matches!(part, "episode" | "show")) => {
                (Kind::Podcast, "https://open.spotify.com/oembed")
            }
            "podcasts.apple.com" if url.path_segments()?.any(|part| matches!(part, "podcast" | "episode")) => {
                (Kind::Podcast, "https://podcasts.apple.com/api/oembed")
            }
            _ => return None,
        };
        Some(Self { kind, endpoint })
    }

    fn metadata(&self, http: &Http, page: &Url) -> Option<Value> {
        let mut endpoint = Url::parse(self.endpoint).ok()?;
        endpoint.query_pairs_mut().append_pair("url", page.as_str());
        if endpoint.host_str() == Some("www.youtube.com") {
            endpoint.query_pairs_mut().append_pair("format", "json");
        }
        let response = http.page(&endpoint, JSON).ok()?;
        response
            .status()
            .is_success()
            .then(|| http::json(response).ok())
            .flatten()
    }
}

fn youtube_video(url: &Url) -> bool {
    url.path() == "/watch" && url.query_pairs().any(|(key, value)| key == "v" && !value.is_empty())
        || ["/shorts/", "/live/", "/embed/", "/v/"]
            .iter()
            .any(|prefix| url.path().strip_prefix(prefix).is_some_and(|path| !path.is_empty()))
}

pub(super) fn hosts(page: &str) -> Vec<String> {
    let Ok(url) = http::link(page) else {
        return Vec::new();
    };
    let mut hosts = vec![url.host_str().unwrap_or_default().to_owned()];
    if let Some(provider) = Provider::of(&url)
        && let Ok(endpoint) = Url::parse(provider.endpoint)
        && let Some(host) = endpoint.host_str()
        && host != hosts[0]
    {
        hosts.push(host.to_owned());
    }
    hosts
}

pub(super) fn record(engine: &Engine, text: &str, cancel: &Cancellation) -> Result<Value, EngineError> {
    let http = &engine.online_http(cancel)?;
    let page = http.link(text)?;
    let replay = if page.host_str() == Some("web.archive.org") && page.path().starts_with("/web/") {
        // While its switch rests, the archived page is a page like any other.
        if crate::resting::service_offered(OnlineService::Wayback) {
            http.require(OnlineService::Wayback)?;
        }
        Some(lookup_wayback::Capture::parse(page.clone()).ok_or_else(input)?)
    } else {
        None
    };
    let provider = Provider::of(&page);
    let response = http.page(&page, "text/html, application/xhtml+xml");
    cancel.check()?;
    if response
        .as_ref()
        .is_ok_and(|response| response.status().as_u16() == 429)
    {
        return Err(service());
    }
    let html = response.and_then(page_metadata);
    cancel.check()?;
    // These fixed provider endpoints are the only additional requests. Response
    // URLs, redirects and embed HTML are never followed.
    let embed = provider.as_ref().and_then(|provider| provider.metadata(http, &page));
    cancel.check()?;
    let html = match html {
        Ok(html) => html,
        Err(_) if embed.as_ref().and_then(|embed| text_field(&embed["title"])).is_some() => html::Html::default(),
        Err(error) => return Err(error),
    };
    let millisecond = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let today = utc_minute(u64::try_from(millisecond).unwrap_or_default());
    // Fetch only the pasted page. A replay describes the original, and a
    // live page may already have a matching capture from an explicit check.
    let original = replay.as_ref().map_or(&page, |capture| &capture.original);
    let mut fields = describe(
        original,
        &html,
        provider.as_ref(),
        embed.as_ref().unwrap_or(&Value::Null),
        &today,
    )?;
    let archived = if let Some(capture) = &replay {
        Some((capture.snapshot.to_string(), capture.date.to_string()))
    } else {
        engine.online_status().and_then(|status| {
            let entry = status.links.get(page.as_str())?;
            entry.snapshot_url.clone().zip(entry.snapshot_date.clone())
        })
    };
    if let Some((url, day)) = archived {
        fields.insert("archive-url".into(), json!(url));
        fields.insert("archive-date".into(), date(&day).ok_or_else(service)?);
    }
    if let Some((_, fragment)) = text.split_once('#') {
        let mut citation_url = original.clone();
        citation_url.set_fragment(Some(fragment));
        fields.insert("URL".into(), json!(citation_url.as_str()));
    }
    normalize_record(
        Value::Object(fields),
        Fingerprint::of_bytes(page.as_str().as_bytes()).as_str(),
    )
}

fn page_metadata(response: ureq::http::Response<ureq::Body>) -> Result<html::Html, EngineError> {
    if matches!(response.status().as_u16(), 404 | 410) {
        return Err(not_found());
    }
    if !response.status().is_success() {
        return Err(service());
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let media = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !matches!(media.as_str(), "" | "text/html" | "application/xhtml+xml") {
        return Err(not_found());
    }
    let content_type = content_type.to_owned();
    Ok(html::parse(&http::page_prefix(response)?, &content_type))
}

fn describe(
    url: &Url,
    html: &html::Html,
    provider: Option<&Provider>,
    embed: &Value,
    today: &str,
) -> Result<Map<String, Value>, EngineError> {
    let nodes = schema_nodes(&html.schema);
    let described = nodes
        .iter()
        .copied()
        .filter_map(|node| Some((node, Kind::schema(node)?)))
        .max_by_key(|(node, kind)| {
            let own = ["url", "mainEntityOfPage", "@id"].iter().any(|field| {
                let value = &node[field];
                let target = value.as_str().or_else(|| value["@id"].as_str());
                target
                    .and_then(|target| url.join(target).ok())
                    .is_some_and(|target| target == *url)
            });
            (
                provider.is_some_and(|provider| provider.kind == *kind),
                own,
                *kind != Kind::Page,
                json_title(node, None).is_some(),
            )
        });
    let (node, schema_kind) = described.unwrap_or((&Value::Null, Kind::Page));
    let meta = |names| html.values(names).next();
    let kind = if let Some(provider) = provider {
        if provider.kind == Kind::Video && schema_kind == Kind::Television {
            Kind::Television
        } else {
            provider.kind
        }
    } else if schema_kind != Kind::Page {
        schema_kind
    } else if meta(&["citation_journal_title"]).is_some() {
        Kind::Journal
    } else {
        meta_kind(meta(&["og:type", "dc.type", "dcterms.type"]), html)
    };
    let page_title = meta(&["og:title", "twitter:title"]).or_else(|| clean(&html.title));
    let title = meta(&["citation_title"])
        .or_else(|| json_title(node, page_title))
        .or_else(|| meta(&["dc.title", "dcterms.title"]))
        .or_else(|| text_field(&embed["title"]))
        .or_else(|| meta(&["og:title", "twitter:title"]))
        .or_else(|| clean(&html.title))
        .ok_or_else(not_found)?;
    let mut fields = Map::from_iter([
        ("type".into(), json!(kind.csl())),
        ("title".into(), plain(title)),
        ("URL".into(), json!(url.as_str())),
    ]);
    let named = |field| text_field(&resolve(&node[field], &nodes)["name"]);
    let container = match kind {
        Kind::Journal => meta(&["citation_journal_title"]),
        Kind::Podcast | Kind::Television | Kind::Audio => named("partOfSeries").or_else(|| named("partOfTVSeries")),
        _ => None,
    };
    let publisher = named("publisher")
        .or_else(|| named("productionCompany"))
        .or_else(|| meta(&["citation_publisher", "dc.publisher", "dcterms.publisher"]));
    let site = container
        .or_else(|| named("isPartOf"))
        .or_else(|| meta(&["og:site_name", "application-name"]))
        .or_else(|| text_field(&embed["provider_name"]))
        .or(publisher);
    // A site named only by its publisher shows that name once.
    let publisher = publisher.filter(|publisher| site != Some(*publisher));
    for (field, value) in [
        ("container-title", site),
        ("publisher", publisher),
        ("medium", kind.medium()),
        (
            "section",
            text_field(&node["articleSection"]).or_else(|| meta(&["citation_section", "article:section"])),
        ),
        ("DOI", meta(&["citation_doi", "dc.identifier", "dcterms.identifier"])),
        ("volume", meta(&["citation_volume"])),
        ("issue", meta(&["citation_issue"])),
    ] {
        if let Some(value) = value {
            fields.insert(field.into(), plain(value));
        }
    }
    if let Some(first) = meta(&["citation_firstpage"]) {
        let page = match meta(&["citation_lastpage"]).filter(|last| *last != first) {
            Some(last) => format!("{first}-{last}"),
            None => first.to_owned(),
        };
        fields.insert("page".into(), plain(&page));
    }
    let mut authors = items(&node["author"])
        .filter_map(|author| schema_name(resolve(author, &nodes)))
        .collect::<Vec<_>>();
    if authors.is_empty() {
        for name in [
            "citation_author",
            "citation_authors",
            "dc.creator",
            "dcterms.creator",
            "author",
            "article:author",
        ] {
            authors = html
                .values(&[name])
                .flat_map(|value| value.split(';'))
                .filter_map(|value| clean(value).and_then(literal_name))
                .collect();
            if !authors.is_empty() {
                break;
            }
        }
        if authors.is_empty() {
            authors.extend(text_field(&embed["author_name"]).and_then(literal_name));
        }
    }
    if !authors.is_empty() {
        fields.insert("author".into(), json!(authors));
    }
    let dates = html
        .values(&["citation_publication_date", "citation_date", "citation_online_date"])
        .chain(
            ["datePublished", "uploadDate", "dateCreated"]
                .iter()
                .filter_map(|field| text_field(&node[field])),
        )
        .chain(html.values(&[
            "dcterms.issued",
            "dc.date.issued",
            "dc.date",
            "dcterms.date",
            "article:published_time",
            "video:release_date",
            "datepublished",
        ]))
        .chain(text_field(&embed["upload_date"]));
    if let Some(issued) = dates.filter_map(date).next() {
        fields.insert("issued".into(), issued);
    }
    if let Some(accessed) = date(today) {
        fields.insert("accessed".into(), accessed);
    }
    if let Some(duration) = text_field(&node["duration"])
        .and_then(duration)
        .or_else(|| embed["duration"].as_u64())
        .or_else(|| {
            html.values(&["video:duration", "og:video:duration", "music:duration", "duration"])
                .find_map(duration)
        })
    {
        let hours = duration / 3600;
        let minutes = duration % 3600 / 60;
        let seconds = duration % 60;
        let length = if hours == 0 {
            format!("{minutes}:{seconds:02}")
        } else {
            format!("{hours}:{minutes:02}:{seconds:02}")
        };
        fields.insert("dimensions".into(), json!(length));
    }
    Ok(fields)
}

fn meta_kind(value: Option<&str>, html: &html::Html) -> Kind {
    match value.unwrap_or_default().to_ascii_lowercase().as_str() {
        "blog" | "blogpost" => Kind::Blog,
        "forum" | "forum.post" => Kind::Forum,
        "news" | "newsarticle" | "newspaper" => Kind::Newspaper,
        "article" if html.values(&["article:section"]).next().is_some() => Kind::Newspaper,
        "video.episode" | "video.tv_show" => Kind::Television,
        "video" | "video.movie" | "video.other" | "movingimage" => Kind::Video,
        "music.song" | "sound" => Kind::Audio,
        "podcast" | "podcast episode" => Kind::Podcast,
        _ => Kind::Page,
    }
}

fn schema_nodes(roots: &[Value]) -> Vec<&Value> {
    let mut nodes = Vec::new();
    let mut pending: Vec<_> = roots.iter().rev().collect();
    while let Some(value) = pending.pop() {
        if let Some(array) = value.as_array() {
            pending.extend(array.iter().rev());
        } else if value.is_object() {
            nodes.push(value);
            pending.extend([&value["@graph"], &value["mainEntity"]]);
        }
    }
    nodes
}

fn resolve<'a>(value: &'a Value, nodes: &[&'a Value]) -> &'a Value {
    if let Some(id) = value["@id"].as_str()
        && !value.as_object().is_some_and(|obj| obj.len() > 1)
    {
        return nodes
            .iter()
            .copied()
            .find(|node| node["@id"].as_str() == Some(id) && node["name"].is_string())
            .unwrap_or(value);
    }
    value
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice)
        .iter()
}

/// A schema.org headline, else its name. Some sites, Wikipedia among them, put
/// a description in `headline`; then the name the page's own title holds wins.
fn json_title<'a>(value: &'a Value, page_title: Option<&str>) -> Option<&'a str> {
    let headline = text_field(&value["headline"]);
    let name = text_field(&value["name"]);
    let in_page = |text: &str| page_title.is_some_and(|page| page.contains(text));
    match (headline, name) {
        (Some(headline), Some(name)) if !in_page(headline) && in_page(name) => Some(name),
        _ => headline.or(name),
    }
}

fn schema_name(value: &Value) -> Option<Value> {
    if let Some(family) = text_field(&value["familyName"]) {
        let mut name = json!({"family": plain(family)});
        if let Some(given) = text_field(&value["givenName"]) {
            name["given"] = plain(given);
        }
        return Some(name);
    }
    text_field(&value["name"])
        .or_else(|| text_field(value))
        .and_then(literal_name)
}

fn literal_name(name: &str) -> Option<Value> {
    (!name.contains("://")).then(|| json!({"literal": plain(name)}))
}

fn text_field(value: &Value) -> Option<&str> {
    items(value).filter_map(Value::as_str).find_map(clean)
}

fn clean(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty() && value.len() <= 8192).then_some(value)
}

fn plain(text: &str) -> Value {
    // Inputs from the tokenizer and JSON are plain text, including angle brackets.
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    json!(quick_xml::escape::partial_escape(text))
}

pub(super) fn date(value: &str) -> Option<Value> {
    let day = value.trim().split(['T', ' ']).next()?.replace('/', "-");
    let mut parts = day.split('-');
    let year = parts.next().filter(|year| year.len() == 4)?.parse::<u16>().ok()?;
    if year == 0 {
        return None;
    }
    let mut date = vec![year];
    if let Some(month) = parts.next() {
        let month = month.parse::<u16>().ok().filter(|month| (1..=12).contains(month))?;
        date.push(month);
        if let Some(day) = parts.next() {
            let day = day.parse::<u16>().ok()?;
            added_date(&format!("{year:04}-{month:02}-{day:02}"))?;
            date.push(day);
        }
    }
    parts.next().is_none().then(|| json!({"date-parts": [date]}))
}

fn duration(value: &str) -> Option<u64> {
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(seconds);
    }
    let mut value = value.strip_prefix("PT")?;
    let mut seconds = 0u64;
    for (unit, multiplier) in [('H', 3600), ('M', 60), ('S', 1)] {
        if let Some((number, rest)) = value.split_once(unit) {
            let number = number
                .split_once('.')
                .filter(|_| unit == 'S')
                .map_or(number, |(whole, _)| whole);
            seconds = seconds.checked_add(number.parse::<u64>().ok()?.checked_mul(multiplier)?)?;
            value = rest;
        }
    }
    (seconds > 0 && value.is_empty()).then_some(seconds)
}
