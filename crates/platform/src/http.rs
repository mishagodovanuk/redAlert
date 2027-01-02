use osint_engine::{
    Http, HttpReply, HttpRequest, LibraryError, Network, Pending, Route, SourceError, is_local_name,
    is_public,
};
use osint_model::{InvalidValue, Problem, RequestMethod};
use reqwest::{
    Client, Method, Proxy, Response,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{
        AGE, CACHE_CONTROL, DATE, ETAG, EXPIRES, HeaderMap, HeaderName, HeaderValue, LAST_MODIFIED, LOCATION,
        RETRY_AFTER,
    },
    redirect::Policy,
};
use std::{
    error::Error,
    fmt,
    net::SocketAddr,
    sync::{Arc, PoisonError, RwLock},
    time::{Duration, SystemTime},
};
use url::{Host, Url};

/// Error bodies are only used for messages.
const FAILURE_SHOWN: usize = 64 << 10;

/// Generic user agent, nothing about the user.
const USER_AGENT: &str = concat!("osint-graph/", env!("CARGO_PKG_VERSION"));

/// HTTP and DNS adapter.
#[derive(Debug)]
pub struct Web {
    way: RwLock<Option<Arc<Way>>>,
}

/// Current route.
///
/// Two clients, because connections are pooled: one opened for an approved local address must not be reused
/// by a source without approval. With a proxy both are the same, since it resolves names and opens the
/// connections.
#[derive(Debug)]
pub(crate) struct Way {
    public: Client,
    pub(crate) any: Client,
    pub(crate) names: Names,
}

#[derive(Debug)]
pub(crate) enum Names {
    Direct,
    /// DoH server, used through the proxy. Plain DNS can't be proxied.
    OverHttps(Url),
    Nobody,
}

/// The name only resolves to local addresses.
#[derive(Debug)]
struct OnlyLocal;

impl fmt::Display for OnlyLocal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the name leads into the local network")
    }
}

impl Error for OnlyLocal {}

/// Resolver that filters local addresses. The client connects to exactly the returned addresses, which
/// prevents DNS rebinding.
#[derive(Debug)]
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let all: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            let found = !all.is_empty();
            let public: Vec<SocketAddr> = all.into_iter().filter(|a| is_public(a.ip())).collect();
            if found && public.is_empty() {
                return Err(OnlyLocal.into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

fn client() -> reqwest::ClientBuilder {
    Client::builder()
        .user_agent(USER_AGENT)
        .redirect(Policy::none())
        .referer(false)
        .retry(reqwest::retry::never())
        .no_proxy()
        .connect_timeout(Duration::from_secs(15))
        .pool_idle_timeout(Duration::from_secs(30))
}

impl Way {
    fn new(route: &Route) -> Result<Self, LibraryError> {
        let failed = |e: reqwest::Error| LibraryError::Storage(Box::new(e));
        let route = route.checked()?;
        let Some(proxy) = route.proxy else {
            return Ok(Self {
                public: client().dns_resolver(PublicOnly).build().map_err(failed)?,
                any: client().build().map_err(failed)?,
                names: Names::Direct,
            });
        };
        // `socks5` resolves names locally and would leak them, so use `socks5h`.
        let proxy = match proxy.strip_prefix("socks5://") {
            Some(rest) => format!("socks5h://{rest}"),
            None => proxy,
        };
        let proxy = Proxy::all(proxy).map_err(|_| InvalidValue)?;
        let through = client().proxy(proxy).build().map_err(failed)?;
        let names = match route.dns_over_https {
            Some(a) => Names::OverHttps(a.parse().map_err(|_| InvalidValue)?),
            None => Names::Nobody,
        };
        Ok(Self {
            public: through.clone(),
            any: through,
            names,
        })
    }

    pub(crate) const fn is_direct(&self) -> bool {
        matches!(self.names, Names::Direct)
    }
}

impl Web {
    pub fn new() -> Result<Self, LibraryError> {
        let way = Arc::new(Way::new(&Route::default())?);
        Ok(Self {
            way: RwLock::new(Some(way)),
        })
    }

    pub(crate) fn way(&self) -> Result<Arc<Way>, SourceError> {
        let way = self.way.read().unwrap_or_else(PoisonError::into_inner);
        way.clone().ok_or_else(|| Problem::NotCovered.into())
    }

    fn set(&self, way: Option<Arc<Way>>) {
        *self.way.write().unwrap_or_else(PoisonError::into_inner) = way;
    }
}

impl Network for Web {
    fn follow(&self, route: &Route) -> Result<(), LibraryError> {
        self.set(Some(Arc::new(Way::new(route)?)));
        Ok(())
    }

    fn stop(&self) {
        self.set(None);
    }
}

fn is_only_local(e: &reqwest::Error) -> bool {
    let mut next: Option<&(dyn Error + 'static)> = Some(e);
    while let Some(e) = next {
        if e.is::<OnlyLocal>() {
            return true;
        }
        next = e.source();
    }
    false
}

/// `reqwest` errors contain the full URL, which may include a key. Only keep the host.
pub(crate) fn failed(way: &Way, e: &reqwest::Error, url: &Url) -> SourceError {
    let origin = url.origin().ascii_serialization();
    if is_only_local(e) {
        SourceError::with(Problem::LocalAddress, origin)
    } else if e.is_connect() && !way.is_direct() {
        SourceError::with(Problem::NotCovered, origin)
    } else if e.is_timeout() {
        SourceError::with(Problem::TimedOut, origin)
    } else {
        SourceError::with(Problem::Unavailable, origin)
    }
}

fn retry_after(headers: &HeaderMap, now: SystemTime) -> Option<Duration> {
    let text = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(s) = text.parse() {
        return Some(Duration::from_secs(s));
    }
    let when = httpdate::parse_http_date(text).ok()?;
    Some(when.duration_since(now).unwrap_or_default())
}

fn text(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    headers.get(name)?.to_str().ok().map(str::trim)
}

fn fresh_for(headers: &HeaderMap, now: SystemTime) -> Option<Duration> {
    let control = headers.get_all(CACHE_CONTROL);
    let rules: Vec<String> = control
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|r| r.trim().to_ascii_lowercase())
        .collect();
    if rules.iter().any(|r| r == "no-store" || r.starts_with("no-cache")) {
        return Some(Duration::ZERO);
    }
    let seconds = |t: &str| t.trim_matches('"').parse().ok().map(Duration::from_secs);
    // `max-age` overrides `Expires`.
    if let Some(age) = rules.iter().find_map(|r| seconds(r.strip_prefix("max-age=")?)) {
        let spent = text(headers, AGE).and_then(seconds).unwrap_or_default();
        return Some(age.saturating_sub(spent));
    }
    let date = |name| httpdate::parse_http_date(text(headers, name)?).ok();
    // Measured against the server's clock if it sent one.
    let sent = date(DATE).unwrap_or(now);
    Some(date(EXPIRES)?.duration_since(sent).unwrap_or_default())
}

fn last_modified(headers: &HeaderMap) -> Option<String> {
    let date = text(headers, LAST_MODIFIED)?;
    httpdate::parse_http_date(date).ok().map(|_| date.to_owned())
}

/// For the targets in `fuzz/`.
#[cfg(fuzzing)]
pub fn fuzz_headers(text: &str) {
    let Ok(value) = HeaderValue::from_str(text) else {
        return;
    };
    let names = [RETRY_AFTER, CACHE_CONTROL, AGE, EXPIRES, DATE, LAST_MODIFIED];
    let all = HeaderMap::from_iter(names.map(|n| (n, value.clone())));
    let _ = retry_after(&all, SystemTime::UNIX_EPOCH);
    let _ = fresh_for(&all, SystemTime::UNIX_EPOCH);
    let _ = last_modified(&all);
}

/// Reads a body up to the limit, measured after decompression.
pub(crate) async fn body(
    r: &mut Response,
    largest: usize,
) -> Result<Vec<u8>, Result<Vec<u8>, reqwest::Error>> {
    let mut all = Vec::new();
    loop {
        match r.chunk().await {
            Ok(Some(c)) if all.len() + c.len() > largest => return Err(Ok(all)),
            Ok(Some(c)) => all.extend_from_slice(&c),
            Ok(None) => return Ok(all),
            Err(e) => return Err(Err(e)),
        }
    }
}

async fn send(web: &Web, q: HttpRequest) -> Result<HttpReply, SourceError> {
    let refused = || SourceError::from(Problem::NotAccepted);
    let url = Url::parse(&q.url).map_err(|_| refused())?;
    // Names are checked by the resolver, but IP literals bypass it. Behind a proxy there is no local lookup,
    // so only the name can be checked.
    let way = web.way()?;
    let local = match url.host().ok_or_else(refused)? {
        Host::Domain(n) => !way.is_direct() && is_local_name(n),
        Host::Ipv4(a) => !is_public(a.into()),
        Host::Ipv6(a) => !is_public(a.into()),
    };
    if local && !q.allow_local {
        return Err(SourceError::with(
            Problem::LocalAddress,
            url.origin().ascii_serialization(),
        ));
    }
    let mut headers = HeaderMap::new();
    for (name, value) in &q.headers {
        let name: HeaderName = name.parse().map_err(|_| refused())?;
        let mut value = HeaderValue::from_str(value).map_err(|_| refused())?;
        value.set_sensitive(true);
        headers.insert(name, value);
    }
    let method = match q.method {
        RequestMethod::Get => Method::GET,
        RequestMethod::Post => Method::POST,
    };
    let client = if q.allow_local { &way.any } else { &way.public };
    let mut request = client.request(method, url.clone()).headers(headers);
    if let Some(b) = q.body {
        request = request.body(b);
    }
    let mut reply = request.send().await.map_err(|e| failed(&way, &e, &url))?;
    let status = reply.status();
    let location = reply
        .headers()
        .get(LOCATION)
        .and_then(|l| l.to_str().ok())
        .map(str::to_owned);
    let now = SystemTime::now();
    let wait = retry_after(reply.headers(), now);
    let fresh_for = fresh_for(reply.headers(), now);
    let etag = text(reply.headers(), ETAG).map(str::to_owned);
    let last_modified = last_modified(reply.headers());
    let body = if status.is_success() {
        let too_large = |_| SourceError::with(Problem::ReplyTooLarge, url.origin().ascii_serialization());
        match body(&mut reply, q.largest).await {
            Ok(b) => b,
            Err(Ok(part)) => return Err(too_large(part)),
            Err(Err(e)) => return Err(failed(&way, &e, &url)),
        }
    } else {
        // Some servers reset the connection while sending an error page. The status is enough.
        body(&mut reply, FAILURE_SHOWN.min(q.largest))
            .await
            .unwrap_or_else(|cut| cut.unwrap_or_default())
    };
    Ok(HttpReply {
        status: status.as_u16(),
        location,
        retry_after: wait,
        fresh_for,
        etag,
        last_modified,
        body,
    })
}

impl Http for Web {
    fn send(&self, request: HttpRequest) -> Pending<'_, Result<HttpReply, SourceError>> {
        Box::pin(send(self, request))
    }
}
