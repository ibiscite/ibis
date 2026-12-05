//! The online actions' transport. No redirect, proxy, cookie or referrer is
//! implicit. Only the connector route can connect to loopback in production.
use super::{input, service};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::OnceLock;
use std::time::Duration;
use ureq::http::{Response, Uri};
use ureq::unversioned::{
    resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
    transport::{DefaultConnector, NextTimeout},
};
use ureq::{Agent, Body, config::Config};
use url::{Host, Url};

const ZOTERO: &str = "http://127.0.0.1:23119/connector/saveItems";
const MAX_BODY: u64 = 1024 * 1024;
pub(super) const REDIRECTS: usize = 5;

pub(crate) struct Http {
    agent: Agent,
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
            #[cfg(test)]
            local,
        }
    }

    #[cfg(test)]
    pub(super) fn local(url: Url) -> Self {
        Self::new(Some(url))
    }

    pub(super) fn endpoint(&self, base: &str) -> Result<Url, EngineError> {
        let url = Url::parse(base).map_err(|_| service())?;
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
        match url.host() {
            Some(Host::Domain(host)) if host.contains('.') && !host.trim_end_matches('.').ends_with(".localhost") => {}
            Some(Host::Ipv4(ip)) if public_ip(ip.into()) => {}
            Some(Host::Ipv6(ip)) if public_ip(ip.into()) => {}
            _ => return Err(input()),
        }
        Ok(url)
    }

    pub(super) fn get(&self, url: &Url, accept: &str) -> Result<Response<Body>, EngineError> {
        self.agent
            .get(url.as_str())
            .header("Accept", accept)
            .call()
            .map_err(|_| service())
    }

    pub(super) fn probe(&self, url: &Url, get: bool, remaining: Duration) -> Result<Response<Body>, EngineError> {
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

    pub(super) fn zotero(&self, items: &Value) -> Result<(), EngineError> {
        let failed = || EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineZotero);
        let endpoint = self.endpoint(ZOTERO)?;
        let bytes = serde_json::to_vec(items).map_err(|_| failed())?;
        let response = self
            .agent
            .post(endpoint.as_str())
            .header("Content-Type", "application/json")
            .header("X-Zotero-Connector-API-Version", "3")
            .send(bytes.as_slice())
            .map_err(|_| failed())?;
        response.status().is_success().then_some(()).ok_or_else(failed)
    }
}

pub(super) fn json<T: DeserializeOwned>(mut response: Response<Body>) -> Result<T, EngineError> {
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|_| service())?;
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

pub(super) fn link(value: &str) -> Result<Url, EngineError> {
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
        let loopback = uri.host() == Some("127.0.0.1")
            && (uri.port_u16() == Some(23119) && uri.path() == "/connector/saveItems" || {
                #[cfg(test)]
                {
                    self.local.is_some() && uri.port_u16() == self.local
                }
                #[cfg(not(test))]
                {
                    false
                }
            });
        let mut allowed = self.empty();
        for &address in &resolved {
            if public_ip(address.ip()) || loopback && address.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST) {
                allowed.push(address);
            }
        }
        if allowed.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(allowed)
    }
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_documentation()
                || !(1..224).contains(&a)
                || a == 100 && (64..128).contains(&b)
                || a == 192 && b == 0 && matches!(c, 0 | 2)
                || a == 198 && matches!(b, 18 | 19))
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            // Global unicast only; exclude transition, documentation and special-use ranges.
            (0x2000..0x4000).contains(&a) && a != 0x2002 && a != 0x3fff && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
        }
    }
}
