//! The online actions' transport. No redirect, cookie or referrer is
//! implicit. Nothing connects to loopback in production, except a proxy the
//! system names. Certificates are checked against the system's own, so a
//! company proxy that inspects TLS works as it does for the browser.
use super::{input, offline, service};
use ibis_core::citable::{PublicUrl, is_global_address};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;
use std::io::Read;
use std::net::ToSocketAddrs;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::OnceLock;
use std::time::Duration;
use ureq::http::{Response, Uri};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::{
    resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
    transport::{DefaultConnector, NextTimeout},
};
use ureq::{Agent, Body, Proxy, ProxyProtocol, config::Config};
use url::Url;

const MAX_BODY: u64 = 1024 * 1024;
/// One page of zotero.org items: 50 full items, with room for long notes and abstracts.
const ZOTERO_WEB_BODY: u64 = 16 * 1024 * 1024;
pub(crate) const REDIRECTS: usize = 5;

#[derive(Clone)]
pub(crate) struct Http {
    agent: Agent,
    cancel: crate::Cancellation,
    /// The proxy `agent` goes through, as its URI; `None` connects directly.
    proxy: Option<String>,
    /// The services switched on for this request; [`Http::endpoint`] refuses the rest.
    services: BTreeSet<OnlineService>,
    /// The email Unpaywall asks for, when one is set.
    email: Option<String>,
    #[cfg(test)]
    local: Option<Url>,
}

impl Http {
    pub(crate) fn shared() -> &'static Self {
        static CLIENT: OnceLock<Http> = OnceLock::new();
        CLIENT.get_or_init(|| {
            Self::new(
                #[cfg(test)]
                None,
            )
        })
    }

    fn new(#[cfg(test)] local: Option<Url>) -> Self {
        #[cfg(test)]
        let proxy = None;
        #[cfg(not(test))]
        let proxy = system_proxy();
        Self {
            cancel: crate::Cancellation::default(),
            agent: agent(
                proxy.clone(),
                #[cfg(test)]
                local.as_ref().and_then(Url::port),
            ),
            proxy: proxy.map(|proxy| proxy.uri().to_string()),
            services: BTreeSet::new(),
            email: None,
            #[cfg(test)]
            local,
        }
    }

    /// This client, allowed to reach only `services`, through the proxy the
    /// system names now: it can change while the app runs.
    pub(crate) fn allowing(
        &self,
        cancel: &crate::Cancellation,
        services: BTreeSet<OnlineService>,
        email: Option<String>,
    ) -> Self {
        #[cfg(not(test))]
        if let proxy = system_proxy()
            && proxy.as_ref().map(|proxy| proxy.uri().to_string()) != self.proxy
        {
            return Self {
                agent: agent(proxy.clone()),
                proxy: proxy.map(|proxy| proxy.uri().to_string()),
                cancel: cancel.clone(),
                services,
                email,
            };
        }
        Self {
            cancel: cancel.clone(),
            services,
            email,
            ..self.clone()
        }
    }

    /// Refuse when `service` is switched off.
    pub(crate) fn require(&self, service: OnlineService) -> Result<(), EngineError> {
        if self.services.contains(&service) {
            Ok(())
        } else {
            Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::OnlineServiceOff,
            ))
        }
    }

    pub(crate) fn allows(&self, service: OnlineService) -> bool {
        self.services.contains(&service)
    }

    pub(super) fn email(&self) -> Option<&str> {
        self.email.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn local(url: Url) -> Self {
        Self::new(Some(url))
    }

    #[cfg(test)]
    pub(super) fn fixture(url: Url, connector: impl ureq::unversioned::transport::Connector) -> Self {
        let mut http = Self::local(url.clone());
        http.agent = make_agent(None, connector, url.port());
        http
    }

    pub(super) fn endpoint(&self, base: &str) -> Result<Url, EngineError> {
        let url = Url::parse(base).map_err(|_| service())?;
        self.check_catalogue(&url)?;
        Ok(url)
    }

    fn check_catalogue(&self, url: &Url) -> Result<(), EngineError> {
        if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
            return Err(service());
        }
        match url.host_str() {
            // Naming a software package is explicit consent under Online actions.
            Some(
                "pypi.org"
                | "crandb.r-pkg.org"
                | "registry.npmjs.org"
                | "zenodo.org"
                | "api.github.com"
                | "raw.githubusercontent.com",
            ) => Ok(()),
            host => self.require(host_service(host).ok_or_else(service)?),
        }
    }

    // Only substitute a fixture after validating the real destination. Apply
    // the offline gate to every method, including probes and PDF downloads.
    fn target(&self, url: &Url) -> Result<Url, EngineError> {
        self.cancel.check()?;
        #[cfg(test)]
        let target = if let Some(local) = &self.local {
            let mut target = local.clone();
            target.set_path(url.path());
            target.set_query(url.query());
            target
        } else {
            url.clone()
        };
        #[cfg(not(test))]
        let target = url.clone();
        offline_in_tests(&target)?;
        Ok(target)
    }

    pub(super) fn link(&self, value: &str) -> Result<Url, EngineError> {
        let url = link(value)?;
        #[cfg(test)]
        if self.local.as_ref().is_some_and(|local| url.origin() == local.origin()) {
            return Ok(url);
        }
        PublicUrl::new(value).ok_or_else(input)?;
        // A proxy looks up the name itself, so the resolver never sees it. Look
        // it up here too and refuse a name this computer knows as private.
        if self.proxy.is_some() {
            offline_in_tests(&url)?;
        }
        if self.proxy.is_some()
            && let Some(host) = url.host_str()
            && let Ok(addresses) = (host, url.port_or_known_default().unwrap_or(443)).to_socket_addrs()
        {
            let addresses: Vec<_> = addresses.collect();
            if !addresses.is_empty() && !addresses.iter().any(|address| is_global_address(address.ip())) {
                return Err(input());
            }
        }
        Ok(url)
    }

    /// Send `body` with a bearer `token`, for an upload the person asked
    /// for. Only to `url`'s own host, never following a redirect, and with
    /// up to ten minutes for a large file.
    pub(super) fn send(
        &self,
        method: &str,
        url: &Url,
        token: &str,
        content_type: &str,
        body: impl ureq::AsSendBody,
    ) -> Result<Response<Body>, EngineError> {
        let url = self.target(url)?;
        let authorization = format!("Bearer {token}");
        let request = match method {
            "POST" => self.agent.post(url.as_str()),
            "PUT" => self.agent.put(url.as_str()),
            _ => return Err(service()),
        };
        request
            .header("Authorization", authorization.as_str())
            .header("Content-Type", content_type)
            .header("Accept", "application/json")
            .config()
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .send(body)
            .map_err(unreached)
    }

    pub(super) fn get(&self, url: &Url, accept: &str) -> Result<Response<Body>, EngineError> {
        self.check_catalogue(url)?;
        self.fetch(url, accept)
    }

    /// The page the person pasted or its provider's fixed oEmbed URL. This
    /// is separate from permission to probe all links in a bibliography.
    pub(super) fn page(&self, url: &Url, accept: &str) -> Result<Response<Body>, EngineError> {
        self.fetch(url, accept)
    }

    fn fetch(&self, url: &Url, accept: &str) -> Result<Response<Body>, EngineError> {
        let target = self.target(url)?;
        let request = self.agent.get(target.as_str()).header("Accept", accept);
        // The Wayback Machine often takes 4-8 seconds to answer the first time.
        let request = match url.host_str() {
            Some("archive.org" | "web.archive.org") => {
                request.config().timeout_global(Some(Duration::from_secs(25))).build()
            }
            Some("www.wikidata.org") => request.header(
                "User-Agent",
                concat!("Ibis/", env!("CARGO_PKG_VERSION"), " (https://ibiscite.org)"),
            ),
            _ => request,
        };
        request.call().map_err(unreached)
    }

    /// Fetch a file the person asked to save: [`Http::get`] with time for a large one.
    pub(super) fn download(&self, url: &Url) -> Result<Response<Body>, EngineError> {
        let url = self.target(url)?;
        self.agent
            .get(url.as_str())
            .header("Accept", "application/pdf")
            .config()
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .call()
            .map_err(unreached)
    }

    /// One GET to zotero.org's Web API with the person's key, for a
    /// zotero.org library they added. `known` asks for "not modified" when
    /// the library is still at that version. Never follows a redirect.
    pub(crate) fn zotero_web(
        &self,
        path: &str,
        key: &str,
        known: Option<u64>,
    ) -> Result<ibis_sources::zotero_local::api::Response, ibis_sources::zotero_local::api::TransportError> {
        use ibis_sources::zotero_local::api::{Response as Answer, TransportError};
        let url = Url::parse("https://api.zotero.org/")
            .and_then(|base| base.join(path))
            .map_err(|_| TransportError::Malformed)?;
        let url = self.target(&url).map_err(|_| TransportError::Unreachable)?;
        let mut request = self
            .agent
            .get(url.as_str())
            .header("Zotero-API-Key", key)
            .header("Zotero-API-Version", "3")
            .header("Accept", "application/json");
        if let Some(known) = known {
            request = request.header("If-Modified-Since-Version", known.to_string());
        }
        let mut response = request
            .config()
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .call()
            .map_err(|error| match error {
                ureq::Error::Timeout(_) => TransportError::TimedOut,
                ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
                    TransportError::Unreachable
                }
                _ => TransportError::Malformed,
            })?;
        let headers = ["Last-Modified-Version", "Total-Results", "Backoff", "Retry-After"]
            .into_iter()
            .filter_map(|name| {
                let value = response.headers().get(name)?.to_str().ok()?;
                Some((name.to_owned(), value.to_owned()))
            })
            .collect();
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(ZOTERO_WEB_BODY)
            .read_to_vec()
            .map_err(|error| match error {
                ureq::Error::BodyExceedsLimit(_) => TransportError::TooLarge,
                ureq::Error::Timeout(_) => TransportError::TimedOut,
                _ => TransportError::Unreachable,
            })?;
        Ok(Answer { status, headers, body })
    }

    pub(super) fn probe(&self, url: &Url, get: bool, remaining: Duration) -> Result<Response<Body>, EngineError> {
        self.require(OnlineService::Websites)?;
        let url = self.target(url)?;
        let request = if get {
            self.agent.get(url.as_str())
        } else {
            self.agent.head(url.as_str())
        };
        request
            .config()
            .timeout_global(Some(remaining.min(Duration::from_secs(8))))
            .build()
            .call()
            .map_err(|_| service())
    }
}

/// The proxy the environment, Windows Internet Options or macOS System
/// Settings name, in that order.
#[cfg_attr(test, allow(dead_code))]
fn system_proxy() -> Option<Proxy> {
    Proxy::try_from_env().or_else(|| {
        let proxy = ibis_os::proxy::system_proxy()?;
        Proxy::builder(ProxyProtocol::Http)
            .host(&proxy.host)
            .port(proxy.port)
            .build()
            .ok()
    })
}

/// Tests never reach a real server, whatever a test's settings allow: unit
/// tests, and any engine started with `IBIS_TEST_PROFILE=1`, as every
/// shell's test fixture does. Loopback servers stand in for real ones.
pub(crate) fn offline_in_tests(url: &Url) -> Result<(), EngineError> {
    if !cfg!(test) && !crate::settings::test_profile() {
        return Ok(());
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) if ip.is_loopback() => Ok(()),
        Some(url::Host::Ipv6(ip)) if ip.is_loopback() => Ok(()),
        Some(url::Host::Domain("localhost")) => Ok(()),
        _ => Err(super::offline()),
    }
}

pub(super) fn agent(proxy: Option<Proxy>, #[cfg(test)] local: Option<u16>) -> Agent {
    make_agent(
        proxy,
        DefaultConnector::default(),
        #[cfg(test)]
        local,
    )
}

pub(super) fn make_agent(
    proxy: Option<Proxy>,
    connector: impl ureq::unversioned::transport::Connector,
    #[cfg(test)] local: Option<u16>,
) -> Agent {
    let config = Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .timeout_connect(Some(Duration::from_secs(3)))
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(proxy)
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .user_agent("Ibis")
        .build();
    Agent::with_parts(
        config,
        connector,
        PublicResolver {
            #[cfg(test)]
            local,
        },
    )
}

/// The updater's agent: the same certificate checks, system proxy and
/// public-address rule as online actions, and no redirect of its own.
pub(crate) fn updates_agent() -> Agent {
    #[cfg(not(test))]
    let proxy = system_proxy();
    #[cfg(test)]
    let proxy = None;
    agent(
        proxy,
        #[cfg(test)]
        None,
    )
}

fn host_service(host: Option<&str>) -> Option<OnlineService> {
    Some(match host? {
        "doi.org" | "api.crossref.org" | "data.crosscite.org" | "api.datacite.org" => OnlineService::Crossref,
        "api.ncbi.nlm.nih.gov" | "eutils.ncbi.nlm.nih.gov" => OnlineService::Pubmed,
        "export.arxiv.org" => OnlineService::Arxiv,
        "openlibrary.org" => OnlineService::OpenLibrary,
        "api.openalex.org" => OnlineService::Openalex,
        "www.wikidata.org" => OnlineService::Wikidata,
        "archive.org" | "web.archive.org" => OnlineService::Wayback,
        "api.unpaywall.org" => OnlineService::Unpaywall,
        "pub.orcid.org" => OnlineService::Orcid,
        _ => return None,
    })
}

pub(super) fn body(mut response: Response<Body>) -> Result<Vec<u8>, EngineError> {
    response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|_| service())
}

/// Web metadata normally appears near the beginning, even on large pages.
pub(super) fn page_prefix(mut response: Response<Body>) -> Result<Vec<u8>, EngineError> {
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_BODY)
        .read_to_end(&mut bytes)
        .map_err(|_| service())?;
    Ok(bytes)
}

pub(super) fn json<T: DeserializeOwned>(response: Response<Body>) -> Result<T, EngineError> {
    let bytes = body(response)?;
    if bytes.is_empty() {
        return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::OnlineNotFound));
    }
    serde_json::from_slice(&bytes).map_err(|_| service())
}

pub(super) fn location(response: &Response<Body>, name: &str, base: &Url) -> Option<Url> {
    response
        .headers()
        .get(name)?
        .to_str()
        .ok()
        .and_then(|value| base.join(value).ok())
}

pub(crate) fn link(value: &str) -> Result<Url, EngineError> {
    let value = value.trim();
    if value.len() > 8192 || value.chars().any(char::is_control) {
        return Err(input());
    }
    let mut url = Url::parse(value).map_err(|_| input())?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return Err(input());
    }
    url.set_fragment(None);
    Ok(url)
}

#[derive(Debug)]
struct PublicResolver {
    #[cfg(test)]
    local: Option<u16>,
}

impl Resolver for PublicResolver {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let resolved = DefaultResolver::default().resolve(uri, config, timeout)?;
        // The proxy the system names may be on this computer or the local network.
        if config.proxy().is_some_and(|proxy| uri.host() == Some(proxy.host())) {
            return Ok(resolved);
        }
        #[cfg(test)]
        let loopback = uri.host() == Some("127.0.0.1") && self.local.is_some() && uri.port_u16() == self.local;
        #[cfg(not(test))]
        let loopback = false;
        let mut allowed = self.empty();
        for &address in &resolved {
            if is_global_address(address.ip()) || loopback && address.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST) {
                allowed.push(address);
            }
        }
        if allowed.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(allowed)
    }
}

/// A request that reached no server at all, not even its name, reads as
/// offline; anything the server itself said stays the service's.
fn unreached(error: ureq::Error) -> EngineError {
    match error {
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed => offline(),
        _ => service(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_requests_check_the_final_origin_before_transport() {
        let client = Http::local(Url::parse("http://127.0.0.1:1/").unwrap());
        let disabled = Url::parse("https://api.crossref.org/works").unwrap();
        assert_eq!(
            client.get(&disabled, "application/json").unwrap_err().reason,
            Some(ErrorReason::OnlineServiceOff)
        );
        for url in [
            "https://unknown.example/works",
            "http://api.crossref.org/works",
            "https://api.crossref.org:8443/works",
            "https://reader@api.crossref.org/works",
        ] {
            assert_eq!(
                client
                    .get(&Url::parse(url).unwrap(), "application/json")
                    .unwrap_err()
                    .reason,
                Some(ErrorReason::OnlineService),
                "{url}"
            );
        }
    }

    #[test]
    fn offline_checks_precede_even_a_loopback_proxy() {
        let proxy = Proxy::new("http://127.0.0.1:1").unwrap();
        let mut http = Http::new(None);
        http.agent = agent(Some(proxy), None);
        http.services.insert(OnlineService::Websites);
        let url = Url::parse("http://lanterns.invalid/atlas").unwrap();
        assert_eq!(
            http.probe(&url, false, Duration::from_secs(1)).unwrap_err().reason,
            Some(ErrorReason::OnlineOffline)
        );
    }
}
