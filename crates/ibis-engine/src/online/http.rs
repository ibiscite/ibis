//! The online actions' transport. No redirect, proxy, cookie or referrer is
//! implicit. Nothing connects to loopback in production.
use super::{input, offline, service};
use ibis_core::citable::{PublicUrl, is_global_address};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::OnceLock;
use std::time::Duration;
use ureq::http::{Response, Uri};
use ureq::unversioned::{
    resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
    transport::{DefaultConnector, NextTimeout},
};
use ureq::{Agent, Body, config::Config};
use url::Url;

const MAX_BODY: u64 = 1024 * 1024;
pub(super) const REDIRECTS: usize = 5;

#[derive(Clone)]
pub(crate) struct Http {
    agent: Agent,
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
        let config = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .timeout_connect(Some(Duration::from_secs(3)))
            .max_redirects(0)
            .http_status_as_error(false)
            .proxy(None)
            .user_agent("Ibis")
            .build();
        let agent = Agent::with_parts(
            config,
            DefaultConnector::default(),
            PublicResolver {
                #[cfg(test)]
                local: local.as_ref().and_then(Url::port),
            },
        );
        Self {
            agent,
            services: BTreeSet::new(),
            email: None,
            #[cfg(test)]
            local,
        }
    }

    /// This client, allowed to reach only `services`.
    pub(crate) fn allowing(&self, services: BTreeSet<OnlineService>, email: Option<String>) -> Self {
        Self {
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
    pub(super) fn local(url: Url) -> Self {
        Self::new(Some(url))
    }

    pub(super) fn endpoint(&self, base: &str) -> Result<Url, EngineError> {
        let url = Url::parse(base).map_err(|_| service())?;
        if let Some(service) = host_service(url.host_str()) {
            self.require(service)?;
        }
        #[cfg(test)]
        if let Some(local) = &self.local {
            return local.join(url.path()).map_err(|_| service());
        }
        Ok(url)
    }

    pub(super) fn link(&self, value: &str) -> Result<Url, EngineError> {
        let url = link(value)?;
        #[cfg(test)]
        if self.local.as_ref().is_some_and(|local| url.origin() == local.origin()) {
            return Ok(url);
        }
        PublicUrl::new(value).map(|_| url).ok_or_else(input)
    }

    pub(super) fn get(&self, url: &Url, accept: &str) -> Result<Response<Body>, EngineError> {
        #[cfg(test)]
        let local = self.local.as_ref().map(|local| {
            let mut local = local.clone();
            local.set_path(url.path());
            local.set_query(url.query());
            local
        });
        #[cfg(test)]
        let url = local.as_ref().unwrap_or(url);
        self.agent
            .get(url.as_str())
            .header("Accept", accept)
            .call()
            .map_err(unreached)
    }

    pub(super) fn probe(&self, url: &Url, get: bool, remaining: Duration) -> Result<Response<Body>, EngineError> {
        self.require(OnlineService::Websites)?;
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

fn host_service(host: Option<&str>) -> Option<OnlineService> {
    Some(match host? {
        "doi.org" | "api.crossref.org" | "data.crosscite.org" | "api.datacite.org" => OnlineService::Crossref,
        "api.ncbi.nlm.nih.gov" | "eutils.ncbi.nlm.nih.gov" => OnlineService::Pubmed,
        "export.arxiv.org" => OnlineService::Arxiv,
        "openlibrary.org" => OnlineService::OpenLibrary,
        "api.openalex.org" => OnlineService::Openalex,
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
