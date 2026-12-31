//! The online actions' transport. No redirect, cookie or referrer is
//! implicit. Nothing connects to loopback in production, except a proxy the
//! system names. Certificates are checked against the system's own, so a
//! company proxy that inspects TLS works as it does for the browser.
use super::{catalogue_search::Search, input, offline, service};
use crate::settings::agent_access;
use ibis_core::citable::{PublicUrl, is_global_address};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant};
use ureq::http::{Response, Uri};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::{
    resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
    transport::{DefaultConnector, NextTimeout},
};
use ureq::{Agent, Body, Proxy, config::Config};
use url::Url;

pub(super) const MAX_BODY: u64 = 2 * 1024 * 1024;
const CONNECT: Duration = Duration::from_secs(5);
const REQUEST: Duration = Duration::from_secs(15);
/// One page of zotero.org items: 50 full items, with room for long notes and abstracts.
const ZOTERO_WEB_BODY: u64 = 16 * 1024 * 1024;
/// How long a transfer goes on before it looks again whether it still may.
const ASK_AGAIN: Duration = Duration::from_millis(200);
pub(crate) const REDIRECTS: usize = 5;

/// Dynamic addresses are accepted only as part of a checked, typed search.
#[derive(Clone, Copy)]
enum CatalogueTarget<'a> {
    Registered(&'a Url),
    Search(&'a Search),
}

impl<'a> CatalogueTarget<'a> {
    fn url(self) -> &'a Url {
        match self {
            Self::Registered(url) => url,
            Self::Search(query) => query.url(),
        }
    }
}

/// Shared by every action on the same client, keyed only by validated hosts.
#[derive(Default)]
struct Providers(Mutex<BTreeMap<String, Arc<Mutex<Provider>>>>);

impl Providers {
    fn get(&self, host: &str) -> Result<Arc<Mutex<Provider>>, EngineError> {
        let mut providers = self.0.lock().map_err(|_| service())?;
        Ok(providers.entry(host.to_owned()).or_default().clone())
    }
}

#[derive(Default)]
struct Provider {
    next: Option<Instant>,
    retry: Option<Instant>,
}

fn retry_after(response: &Response<Body>) -> Option<Duration> {
    let value = response.headers().get("retry-after")?.to_str().ok()?;
    let seconds = value.parse::<u64>().ok().or_else(|| {
        let date = jiff::fmt::rfc2822::DateTimeParser::new().parse_timestamp(value).ok()?;
        (date.as_second() - jiff::Timestamp::now().as_second()).try_into().ok()
    })?;
    Some(Duration::from_secs(seconds.min(86400)))
}

// Respect tighter provider quotas without letting an untrusted interval
// cause an overflow or a sleep beyond the request deadline.
fn advertised_spacing(response: &Response<Body>) -> Option<Duration> {
    let header = |name| response.headers().get(name)?.to_str().ok();
    let requests = header("x-rate-limit-limit")?.parse::<u32>().ok()?;
    let seconds = header("x-rate-limit-interval")?
        .strip_suffix('s')?
        .parse::<u64>()
        .ok()?;
    Duration::from_secs(seconds.min(86400)).checked_div(requests)
}

fn spacing(url: &Url) -> Duration {
    match url.host_str() {
        Some("api.crossref.org") if url.path() == "/works" => Duration::from_millis(1100),
        Some("api.crossref.org") => Duration::from_millis(210),
        Some("api.openalex.org") => Duration::from_millis(110),
        _ => Duration::ZERO,
    }
}

/// Reads on only while the person allows it, so a long upload or download
/// stops soon after they turn it off, wherever it is.
pub(super) struct Allowed<'a, R> {
    http: &'a Http,
    body: R,
    asked: Option<Instant>,
}

impl<R: Read> Read for Allowed<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.asked.is_none_or(|at| at.elapsed() >= ASK_AGAIN) {
            if self.http.stopped().is_some() {
                return Err(std::io::Error::other("stopped"));
            }
            self.asked = Some(Instant::now());
        }
        self.body.read(out)
    }
}

/// The AI app a request is made for, and whether it could search then.
#[derive(Clone)]
struct AiApp {
    name: Option<String>,
    searched: bool,
}

#[derive(Clone)]
pub(crate) struct Http {
    agent: Agent,
    pub(super) cancel: crate::Cancellation,
    providers: Arc<Providers>,
    deadline: Option<Instant>,
    /// The services switched on for this request; [`Http::endpoint`] refuses the rest.
    services: BTreeSet<OnlineService>,
    /// A batch cannot keep a permission after the person withdraws it.
    settings: Option<std::path::PathBuf>,
    ai_app: Option<AiApp>,
    /// For a one-off PDF check, never substitute a new address after consent.
    shown_email: Option<String>,
    #[cfg(test)]
    local: Option<Url>,
    #[cfg(test)]
    pub(super) sent: Arc<std::sync::Mutex<Vec<Url>>>,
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
                proxy,
                #[cfg(test)]
                local.as_ref().and_then(Url::port),
            ),
            providers: Arc::default(),
            deadline: None,
            services: BTreeSet::new(),
            settings: None,
            ai_app: None,
            shown_email: None,
            #[cfg(test)]
            local,
            #[cfg(test)]
            sent: Arc::default(),
        }
    }

    /// This client, allowed to reach only `services`, through the proxy the
    /// system names now: it can change while the app runs.
    pub(crate) fn allowing(
        &self,
        cancel: &crate::Cancellation,
        services: BTreeSet<OnlineService>,
        settings: Option<&std::path::Path>,
    ) -> Self {
        Self {
            #[cfg(not(test))]
            agent: match system_proxy() {
                proxy if proxy.as_ref() == self.agent.config().proxy() => self.agent.clone(),
                proxy => agent(proxy),
            },
            cancel: cancel.clone(),
            services,
            settings: settings.map(std::path::Path::to_owned),
            ..self.clone()
        }
    }

    pub(crate) fn until(mut self, deadline: Instant) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// This client, for as long as the person lets the AI app `name` work.
    pub(crate) fn for_ai_app(mut self, name: Option<&str>) -> Self {
        let searched = name.is_none_or(|name| {
            self.settings.as_deref().is_some_and(|path| {
                crate::settings::load(path)
                    .cites()
                    .is_ok_and(|saved| agent_access::search_enabled(saved, name))
            })
        });
        self.ai_app = Some(AiApp {
            name: name.map(str::to_owned),
            searched,
        });
        self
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

    pub(crate) fn pin_unpaywall_email(&mut self) -> Result<String, EngineError> {
        let email = self
            .permission(Some(OnlineService::Unpaywall))?
            .ok_or_else(|| EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::UnpaywallEmailMissing))?;
        self.shown_email = Some(email.clone());
        Ok(email)
    }

    fn permission(&self, service: Option<OnlineService>) -> Result<Option<String>, EngineError> {
        self.cancel.check()?;
        let Some(path) = &self.settings else {
            return Ok(None);
        };
        let saved = crate::settings::load(path);
        let saved = saved.cites().map_err(|_| super::off())?;
        let settings = &saved.portable;
        if !settings.online_actions() {
            return Err(super::off());
        }
        if let Some(app) = &self.ai_app {
            let name = app.name.as_deref();
            let searches = || name.is_none_or(|name| agent_access::search_enabled(saved, name));
            if agent_access::block(saved, name).is_some() || app.searched && !searches() {
                return Err(super::off());
            }
        }
        if let Some(service) = service
            && !settings.online_service(service)
        {
            return Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::OnlineServiceOff,
            ));
        }
        if let Some(shown) = &self.shown_email
            && (!settings.online_service(OnlineService::Unpaywall) || settings.unpaywall_email.as_ref() != Some(shown))
        {
            return Err(super::off());
        }
        Ok(if service == Some(OnlineService::Unpaywall) {
            settings.unpaywall_email.clone()
        } else {
            None
        })
    }

    /// `body`, for as long as this client may go online.
    pub(super) fn allowed<R: Read>(&self, body: R) -> Allowed<'_, R> {
        Allowed {
            http: self,
            body,
            asked: None,
        }
    }

    /// Why this client may no longer go online. A transfer that broke off then
    /// was stopped, whatever the connection says.
    pub(crate) fn stopped(&self) -> Option<EngineError> {
        self.permission(None).err()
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

    fn check_catalogue(&self, url: &Url) -> Result<Option<OnlineService>, EngineError> {
        if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
            return Err(service());
        }
        let host = url.host_str().ok_or_else(service)?;
        let catalogue = super::catalogues()
            .find(|source| source.hosts.contains(&host))
            .ok_or_else(service)?;
        if let Some(service) = catalogue.switch() {
            self.require(service)?;
        }
        Ok(catalogue.switch())
    }

    // Only substitute a fixture after validating the real destination. Apply
    // the offline gate to every method, including probes and PDF downloads.
    fn target(&self, url: &Url, service: Option<OnlineService>) -> Result<Url, EngineError> {
        let email = self.permission(service)?;
        #[cfg(test)]
        let target = if let Some(local) = &self.local {
            self.sent.lock().unwrap().push(url.clone());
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
        let mut target = target;
        if service == Some(OnlineService::Unpaywall) {
            let email = email.ok_or_else(|| {
                EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::UnpaywallEmailMissing)
            })?;
            target.query_pairs_mut().append_pair("email", &email);
        }
        Ok(target)
    }

    pub(super) fn link(&self, value: &str) -> Result<Url, EngineError> {
        self.public_link(value, false)
    }

    /// A link to name to another service. Ibis doesn't open it itself, so a
    /// name that is private on this network must be caught here.
    pub(crate) fn link_to_name(&self, value: &str) -> Result<Url, EngineError> {
        let url = self.link(value)?;
        #[cfg(test)]
        if self.local.is_some() {
            return Ok(url);
        }
        self.check_public(&url, false)?;
        Ok(url)
    }

    fn public_link(&self, value: &str, configured_catalogue: bool) -> Result<Url, EngineError> {
        let url = link(value)?;
        #[cfg(test)]
        if self.local.as_ref().is_some_and(|local| url.origin() == local.origin()) {
            return Ok(url);
        }
        PublicUrl::new(value).ok_or_else(input)?;
        // A proxy looks up the name itself, so the resolver never sees it. Look
        // it up here too and refuse a name this computer knows as private.
        self.cancel.check()?;
        let uri: Uri = url.as_str().parse().map_err(|_| input())?;
        if self.agent.config().proxy().is_none_or(|proxy| proxy.is_no_proxy(&uri)) {
            return Ok(url);
        }
        self.check_public(&url, configured_catalogue)?;
        Ok(url)
    }

    fn check_public(&self, url: &Url, configured_catalogue: bool) -> Result<(), EngineError> {
        let uri: Uri = url.as_str().parse().map_err(|_| input())?;
        self.permission(None)?;
        offline_in_tests(url)?;
        let connect = if configured_catalogue && let Some(end) = self.deadline {
            CONNECT.min(end.checked_duration_since(Instant::now()).ok_or(ErrorCode::TimedOut)?)
        } else {
            CONNECT
        };
        let timeout = NextTimeout {
            after: connect.into(),
            ..NextTimeout::default()
        };
        match DefaultResolver::default().resolve(&uri, self.agent.config(), timeout) {
            Ok(addresses)
                if !addresses.iter().any(|addr| is_global_address(addr.ip()))
                    || configured_catalogue && addresses.iter().any(|addr| !is_global_address(addr.ip())) =>
            {
                return Err(input());
            }
            Err(_) if configured_catalogue => return Err(offline()),
            _ => {}
        }
        self.cancel.check()
    }

    /// Send `size` bytes of `body` with a bearer `token`, for what the person asked
    /// for. Only to `url`'s own host, never following a redirect, and with
    /// up to ten minutes for a large file, unless the person stops it.
    pub(crate) fn send(
        &self,
        method: &str,
        url: &Url,
        token: &str,
        content_type: &str,
        body: impl Read,
        size: u64,
    ) -> Result<Response<Body>, EngineError> {
        let url = self.target(url, None)?;
        let authorization = format!("Bearer {token}");
        let request = match method {
            "POST" => self.agent.post(url.as_str()),
            "PUT" => self.agent.put(url.as_str()),
            _ => return Err(service()),
        };
        let request = request
            .header("Authorization", authorization.as_str())
            .header("Content-Type", content_type)
            .header("Accept", "application/json");
        self.upload(request, body, size, Duration::from_secs(600))
    }

    /// Send `body` with a request made elsewhere, for as long as the person allows it.
    pub(crate) fn upload(
        &self,
        request: ureq::RequestBuilder<ureq::typestate::WithBody>,
        body: impl Read,
        size: u64,
        within: Duration,
    ) -> Result<Response<Body>, EngineError> {
        request
            .header("Content-Length", size)
            .config()
            .timeout_global(Some(within))
            .build()
            .send(ureq::SendBody::from_reader(&mut self.allowed(body)))
            .map_err(|error| self.stopped().unwrap_or_else(|| unreached(error)))
    }

    /// Only send the printed reporter triples, never names or the pasted reference list.
    /// This fixed endpoint alone receives the engine's CourtListener credential.
    pub(super) fn court_listener(
        &self,
        citations: &str,
        token: &str,
        cancel: &crate::Cancellation,
    ) -> Result<Response<Body>, EngineError> {
        let url = self.endpoint("https://www.courtlistener.com/api/rest/v4/citation-lookup/")?;
        cancel.check()?;
        self.catalogue_request(CatalogueTarget::Registered(&url), |target, remaining| {
            self.agent
                .post(target.as_str())
                .header("Authorization", format!("Token {token}"))
                .header("Accept", "application/json")
                .config()
                .timeout_global(Some(remaining))
                .build()
                .send_form([("text", citations)])
        })
    }

    pub(super) fn get(&self, url: &Url, accept: &str) -> Result<Response<Body>, EngineError> {
        // Whatever is asked of a catalogue passes here, a title from a library too.
        for (_, asked) in url.query_pairs() {
            super::place::may_leave(&asked)?;
        }
        self.catalogue_get(CatalogueTarget::Registered(url), accept)
    }

    /// Search checks the literal terms before CQL adds its own backslashes.
    /// A private configuration authorizes only this typed search, never
    /// ordinary catalogue GETs, page loads, authentication or redirects.
    pub(super) fn search(&self, query: &Search) -> Result<Vec<u8>, EngineError> {
        let response = self.catalogue_get(CatalogueTarget::Search(query), query.accept())?;
        if response.status().as_u16() == 429 {
            return Err(super::limited());
        }
        if !response.status().is_success() {
            return Err(service());
        }
        body(response)
    }

    fn catalogue_get(&self, catalogue: CatalogueTarget<'_>, accept: &str) -> Result<Response<Body>, EngineError> {
        self.catalogue_request(catalogue, |target, remaining| {
            let mut request = self.agent.get(target.as_str()).header("Accept", accept);
            if catalogue.url().host_str() == Some("www.wikidata.org") {
                request = request.header(
                    "User-Agent",
                    concat!("Ibis/", env!("CARGO_PKG_VERSION"), " (https://ibiscite.org)"),
                );
            }
            request.config().timeout_global(Some(remaining)).build().call()
        })
    }

    fn catalogue_request(
        &self,
        request: CatalogueTarget<'_>,
        send: impl FnOnce(&Url, Duration) -> Result<Response<Body>, ureq::Error>,
    ) -> Result<Response<Body>, EngineError> {
        let url = request.url();
        let check_destination = || {
            let CatalogueTarget::Search(query) = request else {
                return self.check_catalogue(url).map(|owner| (owner, false));
            };
            let owner = query.service();
            self.require(owner)?;
            if matches!(owner, OnlineService::Lab | OnlineService::Bnf) {
                let saved = crate::settings::load(self.settings.as_deref().ok_or_else(super::off)?);
                let settings = saved.cites().map_err(|_| super::off())?;
                if query.check_destination(&settings.device)? {
                    return Ok((Some(owner), true));
                }
            }
            if self.check_catalogue(url)? != Some(owner) {
                return Err(service());
            }
            Ok((Some(owner), false))
        };
        let (destination, configured) = check_destination()?;
        let host = url.host_str().ok_or_else(service)?;
        let state = self.providers.get(host)?;
        let limit = match host {
            "archive.org" | "web.archive.org" => Duration::from_secs(25),
            _ => REQUEST,
        };
        let mut end = Instant::now() + limit;
        if let Some(deadline) = self.deadline {
            end = end.min(deadline);
        }
        // Do not queue retries during provider backoff. Wait only for the
        // normal spacing between calls, with cancellation and a deadline.
        let mut provider = loop {
            self.cancel.check()?;
            let now = Instant::now();
            if now >= end {
                return Err(ErrorCode::TimedOut.into());
            }
            let mut wait = Duration::from_millis(25).min(end - now);
            match state.try_lock() {
                Ok(state) => {
                    if state.retry.is_some_and(|retry| retry > now) {
                        return Err(super::limited());
                    }
                    let Some(left) = state.next.and_then(|next| next.checked_duration_since(now)) else {
                        break state;
                    };
                    wait = wait.min(left);
                }
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Poisoned(_)) => return Err(service()),
            }
            std::thread::sleep(wait);
        };
        if configured {
            self.permission(destination)?;
            self.public_link(url.as_str(), true)?;
        }
        // Provider waits and proxy DNS can outlive an address change, even
        // when the user has already switched the replacement service on.
        if matches!(destination, Some(OnlineService::Lab | OnlineService::Bnf)) {
            check_destination()?;
        }
        let target = self.target(url, destination)?;
        let started = Instant::now();
        let remaining = end.checked_duration_since(started).ok_or(ErrorCode::TimedOut)?;
        if !cfg!(test) {
            provider.next = Some(started + spacing(url));
        }
        self.cancel.check()?;
        let response = send(&target, remaining);
        self.cancel.check()?;
        let mut response = response.map_err(unreached)?;
        if let Some(delay) = advertised_spacing(&response) {
            provider.next = provider.next.max(Some(started + delay));
        }
        if matches!(response.status().as_u16(), 429 | 503) {
            let pause = retry_after(&response)
                .or_else(|| (response.status().as_u16() == 429).then_some(Duration::from_secs(60)));
            provider.retry = pause.map(|delay| Instant::now() + delay);
        }
        // Crossref's public pool permits one outstanding response, including its body.
        if host == "api.crossref.org" && response.status().is_success() {
            let bytes = read_body(response.body_mut())?;
            *response.body_mut() = Body::builder().data(bytes);
            self.cancel.check()?;
        }
        Ok(response)
    }

    /// The page the person pasted or its provider's fixed oEmbed URL. This
    /// is separate from permission to probe all links in a bibliography.
    pub(super) fn page(&self, url: &Url, accept: &str) -> Result<Response<Body>, EngineError> {
        let wayback = url.host_str() == Some("web.archive.org")
            && url.path().starts_with("/web/")
            && crate::resting::service_offered(OnlineService::Wayback);
        let target = self.target(url, wayback.then_some(OnlineService::Wayback))?;
        self.agent
            .get(target.as_str())
            .header("Accept", accept)
            .call()
            .map_err(unreached)
    }

    /// Fetch a file the person asked to save: [`Http::get`] with time for a large one.
    pub(super) fn download(&self, url: &Url) -> Result<Response<Body>, EngineError> {
        let url = self.target(url, None)?;
        self.agent
            .get(url.as_str())
            .header("Accept", "application/pdf")
            .config()
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .call()
            .map_err(unreached)
    }

    /// One GET for the shared `.bib` at an address the person chose. It
    /// carries nothing else: no key, e-mail address or search.
    pub(super) fn bibliography(&self, url: &Url) -> Result<Response<Body>, EngineError> {
        let url = self.target(url, None)?;
        self.agent
            .get(url.as_str())
            .header(
                "Accept",
                "application/x-bibtex, text/x-bibtex, text/plain;q=0.9, */*;q=0.1",
            )
            .config()
            .timeout_global(Some(Duration::from_secs(60)))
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
        let url = self.target(&url, None).map_err(|_| TransportError::Unreachable)?;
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
        let url = self.target(url, Some(OnlineService::Websites))?;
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
#[cfg(not(test))]
pub(super) fn system_proxy() -> Option<Proxy> {
    Proxy::try_from_env().or_else(|| {
        let proxy = ibis_os::proxy::system_proxy()?;
        Proxy::builder(ureq::ProxyProtocol::Http)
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
        .timeout_connect(Some(CONNECT))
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

pub(super) fn body(mut response: Response<Body>) -> Result<Vec<u8>, EngineError> {
    read_body(response.body_mut())
}

fn read_body(body: &mut Body) -> Result<Vec<u8>, EngineError> {
    body.with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => EngineError {
                code: ErrorCode::ResourceLimit,
                ..service()
            },
            _ => service(),
        })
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

pub(crate) fn json<T: DeserializeOwned>(response: Response<Body>) -> Result<T, EngineError> {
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
        if config.proxy().is_some_and(|proxy| uri == proxy.uri()) {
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

    proptest::proptest! {}
}
