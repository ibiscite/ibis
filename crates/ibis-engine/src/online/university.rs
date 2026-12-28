//! Local suggestions and browser handoffs. No HTTP client, account lookup or
//! cache: each result reflects the current resolver and this device's choice.
use super::CopyLink;
use crate::catalogue::say;
use crate::settings::{Device, Settings};
use ibis_core::citable::PublicUrl;
use ibis_core::contract::{Fingerprint, Language};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use url::Url;

// Public OpenURL endpoints listed at https://www.zotero.org/openurl_resolvers.
// Match only known domains and their subdomains. Never guess a library host.
const DIRECTORY: &[(&str, &str, &str)] = &[
    (
        "berkeley.edu",
        "University of California, Berkeley",
        "https://search.library.berkeley.edu/openurl/01UCS_BER/01UCS_BER:UCB",
    ),
    (
        "cam.ac.uk",
        "University of Cambridge",
        "https://idiscover.lib.cam.ac.uk/discovery/openurl?institution=44CAM_INST&vid=44CAM_INST:44CAM_PROD",
    ),
    (
        "cornell.edu",
        "Cornell University",
        "https://resolver.library.cornell.edu/net/openurl/",
    ),
    (
        "ed.ac.uk",
        "University of Edinburgh",
        "https://libkey.io/libraries/665/openurl",
    ),
    (
        "harvard.edu",
        "Harvard University",
        "https://libkey.io/libraries/215/openurl",
    ),
    (
        "imperial.ac.uk",
        "Imperial College London",
        "https://library-search.imperial.ac.uk/openurl/44IMP_INST/44IMP_INST:ICL_VU1",
    ),
    (
        "ox.ac.uk",
        "University of Oxford",
        "https://solo.bodleian.ox.ac.uk/openurl/44OXF_INST/44OXF_INST:SOLO",
    ),
    (
        "princeton.edu",
        "Princeton University",
        "https://princeton.alma.exlibrisgroup.com/discovery/openurl?institution=01PRI_INST&vid=01PRI_INST:Services",
    ),
    (
        "stanford.edu",
        "Stanford University",
        "https://library.stanford.edu/sfx",
    ),
    (
        "utoronto.ca",
        "University of Toronto",
        "https://librarysearch.library.utoronto.ca/openurl/01UTORONTO_INST/01UTORONTO_INST:UTORONTO",
    ),
    #[cfg(test)]
    (
        "lantern.example",
        "Lantern University",
        "https://library.lantern.example/find?vid=lamp:one",
    ),
];

pub(crate) fn domain(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_lowercase();
    if value.len() > 253
        || !value.contains('.')
        || value.split('.').any(|part| {
            part.is_empty()
                || part.len() > 63
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(value)
}

pub(crate) struct Library {
    name: String,
    endpoint: Url,
    pub token: String,
}

impl Library {
    fn new(address: &str, name: Option<&str>) -> Option<Self> {
        PublicUrl::new(address)?;
        let endpoint = Url::parse(address).ok()?;
        let host = endpoint.domain()?;
        // Some resolvers need an institution and view. Do not forward arbitrary
        // profile parameters, fragments, tokens, file names or embedded URLs.
        if endpoint.scheme() != "https"
            || endpoint.port().is_some()
            || endpoint.fragment().is_some()
            || address.len() > 1024
            || super::may_leave(endpoint.path().trim_start_matches('/')).is_err()
            || endpoint
                .path()
                .split('/')
                .any(|segment| matches!(segment.to_ascii_lowercase().as_str(), "users" | "home" | "documents"))
            || !endpoint
                .path()
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/-._:~".contains(&b))
            || endpoint.query_pairs().any(|(key, value)| {
                !matches!(key.as_ref(), "institution" | "vid")
                    || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._:".contains(&b))
            })
        {
            return None;
        }
        let name = name
            .map(str::trim)
            .filter(|name| {
                !name.is_empty()
                    && name.len() <= 160
                    && name.chars().all(|c| c.is_alphanumeric() || " ,.-’'&()–—".contains(c))
            })
            .unwrap_or(host)
            .to_owned();
        let token = Fingerprint::of_bytes(format!("university\0{name}\0{endpoint}").as_bytes())
            .as_str()
            .to_owned();
        Some(Self { name, endpoint, token })
    }

    pub fn offered(device: &Device) -> Option<Self> {
        if let Some(value) = &device.university_domain {
            let value = domain(value)?;
            let (_, name, address) = DIRECTORY.iter().find(|(suffix, _, _)| {
                value == *suffix || value.strip_suffix(suffix).is_some_and(|prefix| prefix.ends_with('.'))
            })?;
            return Self::new(address, Some(name));
        }
        if cfg!(test) || crate::settings::test_profile() {
            return None;
        }
        let (address, name) = ibis_sources::zotero_source::open_url(device.zotero_profile.as_deref())?;
        Self::new(&address, name.as_deref())
    }

    pub fn confirmed(&self, device: &Device) -> bool {
        device.university_library.as_ref() == Some(&self.token)
    }

    pub fn label(&self) -> String {
        let host = self.endpoint.domain().unwrap_or_default();
        if self.name == host {
            self.name.clone()
        } else {
            format!("{} ({host})", self.name)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CopyOptions {
    pub note: Option<String>,
    pub links: Vec<CopyLink>,
}

impl CopyOptions {
    pub fn append_to(&self, text: &mut String) {
        if let Some(note) = &self.note {
            text.push('\n');
            text.push_str(note);
        }
        for link in &self.links {
            text.push_str(&format!("\n{} · {}", link.label, link.url));
        }
    }

    pub(crate) fn for_doi(engine: &crate::Engine, language: Option<Language>, doi: &str) -> Option<Self> {
        let options = Alternatives::read(engine, language)?;
        let links = options.links(doi, language);
        Some(Self {
            note: options.note,
            links,
        })
    }
}

struct Alternatives {
    library: Option<Library>,
    pub note: Option<String>,
}

impl Alternatives {
    pub fn read(engine: &crate::Engine, language: Option<Language>) -> Option<Self> {
        if engine.for_ai_app {
            return None;
        }
        let loaded = crate::settings::load(engine.settings_path()?);
        let Settings { portable, device, .. } = loaded.cites().ok()?;
        if !portable.online_actions() {
            return None;
        }
        if device.university_library.as_deref() == Some("off") {
            return Some(Self {
                library: None,
                note: None,
            });
        }
        let mut library = Library::offered(device);
        let note = if library.as_ref().is_some_and(|l| l.confirmed(device)) {
            None
        } else if let Some(offered) = library.take() {
            Some(say(language, "university-offer", &[("name", &offered.label())]))
        } else {
            Some(say(language, "university-setup", &[]))
        };
        Some(Self { library, note })
    }

    pub fn links(&self, doi: &str, language: Option<Language>) -> Vec<CopyLink> {
        let mut links = Vec::new();
        if let Some(library) = &self.library {
            let mut url = library.endpoint.clone();
            url.query_pairs_mut()
                .append_pair("url_ver", "Z39.88-2004")
                .append_pair("rft_id", &format!("info:doi/{doi}"));
            links.push(CopyLink {
                label: say(language, "university-find", &[("name", &library.label()), ("doi", doi)]),
                url: url.into(),
            });
        }
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("q", doi)
            .finish();
        let url = format!("https://search.worldcat.org/search?{query}");
        links.push(CopyLink {
            label: say(language, "university-worldcat", &[("doi", doi)]),
            url,
        });
        links
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn university_library_directory_offers_each_named_destination_without_consent() {
        let mut device = Device::default();
        for &(domain, name, address) in DIRECTORY {
            device.university_domain = Some(domain.to_owned());
            let library = Library::offered(&device).unwrap();
            assert_eq!(library.name, name);
            assert_eq!(library.endpoint, Url::parse(address).unwrap());
            assert!(!library.confirmed(&device));
        }
    }

    #[test]
    fn university_library_binds_consent_to_a_safe_named_resolver_and_encodes_only_the_doi() {
        for address in [
            "file:///Users/invented/paper.pdf",
            "https://127.0.0.1/find",
            "http://library.example/find",
            "https://reader:pass@library.example/find",
            "https://library.example/find?token=private",
            "https://library.example/Users/reader/private.pdf",
            "https://library.example/find#private",
        ] {
            assert!(Library::new(address, None).is_none());
        }
        let address = "https://library.example/resolve?institution=Lantern&vid=one:two";
        let library = Library::new(address, Some("Lantern University")).unwrap();
        let other = Library::new("https://library.example/other", Some("Lantern University")).unwrap();
        assert_ne!(library.token, other.token);
        assert_eq!(
            Library::new(address, Some("a@b.example")).unwrap().label(),
            "library.example"
        );
        let options = Alternatives {
            library: Some(library),
            note: None,
        };
        let doi = "10.5555/a&b?c#d";
        let links = options.links(doi, Some(Language::English));
        assert_eq!(links.len(), 2);
        let resolver = Url::parse(&links[0].url).unwrap();
        let expected: Vec<(std::borrow::Cow<'_, str>, std::borrow::Cow<'_, str>)> = vec![
            ("institution".into(), "Lantern".into()),
            ("vid".into(), "one:two".into()),
            ("url_ver".into(), "Z39.88-2004".into()),
            ("rft_id".into(), "info:doi/10.5555/a&b?c#d".into()),
        ];
        assert_eq!(resolver.query_pairs().collect::<Vec<_>>(), expected);
        assert_eq!(Url::parse(&links[1].url).unwrap().query_pairs().next().unwrap().1, doi);
    }
}
