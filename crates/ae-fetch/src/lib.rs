#![forbid(unsafe_code)]
//! Safe HTTP fetch layer with cache, rate limits, robots handling, and SSRF guards.
//!
//! This crate provides [`FetchClient`], a small HTTP client wrapper intended for
//! source adapters. It enforces request budgets, per-host throttling, response
//! size limits, content-type checks, and basic SSRF protections.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use governor::clock::DefaultClock;
use governor::state::keyed::DefaultKeyedStateStore;
use governor::{Quota, RateLimiter};
use redb::{Database, ReadableTable, TableDefinition};
use reqwest::header::{CONTENT_TYPE, RETRY_AFTER, USER_AGENT};
use reqwest::redirect::Policy;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tracing::warn;
use url::Url;

const ACCESS: TableDefinition<&str, u64> = TableDefinition::new("access");
const CACHE_LIMIT: usize = 200 * 1024 * 1024;
const CACHE_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("CACHE");
const ROBOTS_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("ROBOTS");
const DEFAULT_USER_AGENT: &str = "ae-fetch/0.1 (+https://github.com/PolymathAE/PolymathAIE)";
const DEFAULT_TIMEOUT_SECS: u64 = 6;
const DEFAULT_MAX_RETRIES: u32 = 3;
const DEFAULT_MAX_BYTES: usize = 2 * 1024 * 1024;
const DEFAULT_REQUEST_BUDGET: usize = 12;
const DEFAULT_RPS_PER_HOST: u32 = 2;
const DEFAULT_CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const DEFAULT_ROBOTS_TTL_SECS: u64 = 24 * 60 * 60;
const MAX_REDIRECTS: usize = 5;

/// Configuration for [`FetchClient`].
#[derive(Debug, Clone)]
pub struct FetchConfig {
    /// User-Agent header sent with requests.
    pub user_agent: String,
    /// Per-request timeout.
    pub timeout: Duration,
    /// Maximum number of retries for retryable responses.
    pub max_retries: u32,
    /// Maximum response body size in bytes.
    pub max_bytes: usize,
    /// Per-host request rate limit in requests per second.
    pub requests_per_second_per_host: u32,
    /// Global request budget for this client instance.
    pub request_budget: usize,
    /// Optional cache directory. When `None`, caching is disabled.
    pub cache_dir: Option<PathBuf>,
    /// Cache time-to-live for successful responses.
    pub cache_ttl: Duration,
    /// Whether private/loopback hosts are allowed. Must be `false` in production.
    pub allow_private_hosts: bool,
    /// Whether to honor `robots.txt` for non-API hosts.
    pub robots: bool,
}

impl Default for FetchConfig {
    fn default() -> Self {
        let user_agent =
            std::env::var("AE_USER_AGENT").unwrap_or_else(|_| DEFAULT_USER_AGENT.to_string());
        let cache_dir = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(".ae-cache")));
        Self {
            user_agent,
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
            max_retries: DEFAULT_MAX_RETRIES,
            max_bytes: DEFAULT_MAX_BYTES,
            requests_per_second_per_host: DEFAULT_RPS_PER_HOST,
            request_budget: DEFAULT_REQUEST_BUDGET,
            cache_dir,
            cache_ttl: Duration::from_secs(DEFAULT_CACHE_TTL_SECS),
            allow_private_hosts: false,
            robots: true,
        }
    }
}

/// Request passed to [`FetchClient::get`].
#[derive(Debug, Clone)]
pub struct FetchRequest {
    /// Absolute HTTP(S) URL to fetch.
    pub url: String,
}

impl FetchRequest {
    /// Creates a new fetch request.
    pub fn new(url: impl Into<String>) -> Self {
        Self { url: url.into() }
    }
}

/// Successful fetch response.
#[derive(Debug, Clone)]
pub struct FetchResponse {
    /// Final URL after redirects.
    pub url: String,
    /// HTTP status code.
    pub status: u16,
    /// Response body bytes.
    pub body: Vec<u8>,
    /// Response content type, if provided.
    pub content_type: Option<String>,
    /// Whether the response was served from cache.
    pub from_cache: bool,
}

impl FetchResponse {
    /// Returns the body as UTF-8 text when possible.
    pub fn text(&self) -> Option<&str> {
        std::str::from_utf8(&self.body).ok()
    }
}

/// Errors returned by the fetch layer.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// The request URL was invalid.
    #[error("invalid url: {0}")]
    InvalidUrl(String),
    /// The URL scheme is not allowed.
    #[error("unsupported url scheme: {0}")]
    UnsupportedScheme(String),
    /// URLs with embedded credentials are not allowed.
    #[error("url credentials are not allowed")]
    CredentialsNotAllowed,
    /// The host was missing or invalid.
    #[error("missing or invalid host")]
    InvalidHost,
    /// The target host is blocked by SSRF policy.
    #[error("host is not allowed: {0}")]
    PrivateHost(String),
    /// DNS resolution failed.
    #[error("dns resolution failed: {0}")]
    Dns(String),
    /// The request was blocked by robots.txt.
    #[error("blocked by robots.txt: {0}")]
    RobotsDisallowed(String),
    /// The global request budget was exhausted.
    #[error("request budget exhausted")]
    BudgetExhausted,
    /// The response content type was not allowed.
    #[error("unsupported content type: {0}")]
    ContentType(String),
    /// The response exceeded the configured maximum size.
    #[error("response exceeded max bytes ({0})")]
    TooLarge(usize),
    /// Too many redirects were encountered.
    #[error("too many redirects")]
    TooManyRedirects,
    /// The HTTP client returned an error.
    #[error("http error: {0}")]
    Http(String),
    /// The server returned a non-success status after retries.
    #[error("http status {status} for {url}")]
    HttpStatus {
        /// HTTP status code.
        status: u16,
        /// Request URL.
        url: String,
    },
    /// Cache operation failed.
    #[error("cache error: {0}")]
    Cache(String),
    /// An internal IO error occurred.
    #[error("io error: {0}")]
    Io(String),
}

type HostLimiter = RateLimiter<String, DefaultKeyedStateStore<String>, DefaultClock>;

#[derive(Debug, Serialize, Deserialize)]
struct CacheEntry {
    status: u16,
    url: String,
    body: Vec<u8>,
    content_type: Option<String>,
    cached_at_secs: u64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct RobotsEntry {
    rules: Vec<RobotsRule>,
    fetched_at_secs: u64,
    allow_all: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct RobotsRule {
    allow: bool,
    path: String,
}

/// HTTP fetch client implementing caching, rate limiting, retries, and safety checks.
pub struct FetchClient {
    config: FetchConfig,
    http: reqwest::Client,
    budget_used: AtomicUsize,
    minute: Arc<Mutex<std::collections::VecDeque<std::time::Instant>>>,
    cooldown: Arc<Mutex<HashMap<String, tokio::time::Instant>>>,
    slots: Arc<Mutex<HashMap<String, Arc<Semaphore>>>>,
    host_limiters: Arc<Mutex<HashMap<String, Arc<HostLimiter>>>>,
    cache_db: Option<Arc<Database>>,
}

impl std::fmt::Debug for FetchClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchClient")
            .field("config", &self.config)
            .field("budget_used", &self.budget_used.load(Ordering::Relaxed))
            .field("cache_enabled", &self.cache_db.is_some())
            .finish()
    }
}
// Resolve again at connect time to prevent a DNS change bypassing preflight.
struct PublicDns {
    proxies: Vec<String>,
}
impl reqwest::dns::Resolve for PublicDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        // The transport proxy is configured by the operator. Target hosts
        // (including redirects) must still pass independent public-IP checks.
        let proxy = self.proxies.iter().any(|h| h == name.as_str());
        Box::pin(async move {
            let addresses: Vec<_> = tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if addresses.is_empty()
                || (!proxy && addresses.iter().any(|a| is_disallowed_ip(a.ip())))
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "non-public destination",
                )
                .into());
            }
            Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

impl FetchClient {
    /// Creates a new fetch client with the given configuration.
    pub fn new(config: FetchConfig) -> Result<Self, FetchError> {
        let mut builder = reqwest::Client::builder();
        if !config.allow_private_hosts {
            let proxies = [
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
                "http_proxy",
                "https_proxy",
                "all_proxy",
            ]
            .into_iter()
            .filter_map(|key| {
                let url = Url::parse(&std::env::var(key).ok()?).ok()?;
                Some(url.host_str()?.to_owned())
            })
            .collect();
            builder = builder.dns_resolver(Arc::new(PublicDns { proxies }));
        }
        // Allow managed networks to supply their trusted roots without disabling TLS verification.
        if let Some(path) = std::env::var_os("SSL_CERT_FILE") {
            let pem = std::fs::read(path).map_err(|e| FetchError::Io(e.to_string()))?;
            let roots = reqwest::Certificate::from_pem_bundle(&pem)
                .map_err(|e| FetchError::Http(e.to_string()))?;
            for root in roots {
                builder = builder.add_root_certificate(root);
            }
        }
        let http = builder
            .timeout(config.timeout)
            .redirect(Policy::none())
            .user_agent(config.user_agent.clone())
            .build()
            .map_err(|e| FetchError::Http(e.to_string()))?;
        Ok(Self::with_http_client(config, http))
    }

    /// Creates a fetch client using a preconfigured [`reqwest::Client`].
    pub fn with_http_client(config: FetchConfig, http: reqwest::Client) -> Self {
        let cache_db = config.cache_dir.as_ref().and_then(|dir| open_cache_db(dir));
        Self {
            config,
            http,
            budget_used: AtomicUsize::new(0),
            minute: Arc::default(),
            slots: Arc::default(),
            cooldown: Arc::default(),
            host_limiters: Arc::default(),
            cache_db,
        }
    }

    /// Start a question with a fresh request budget. Keep the connection pool,
    /// cache and host limits shared across concurrent questions.
    pub fn for_question(&self) -> Self {
        Self {
            config: self.config.clone(),
            http: self.http.clone(),
            budget_used: AtomicUsize::new(0),
            minute: self.minute.clone(),
            slots: self.slots.clone(),
            cooldown: self.cooldown.clone(),
            host_limiters: self.host_limiters.clone(),
            cache_db: self.cache_db.clone(),
        }
    }

    /// Returns the effective configuration.
    pub fn config(&self) -> &FetchConfig {
        &self.config
    }

    /// Fetches a URL, applying cache, safety checks, rate limits, and retries.
    pub async fn get(&self, req: FetchRequest) -> Result<FetchResponse, FetchError> {
        self.accepted(req, None).await
    }

    async fn accepted(
        &self,
        req: FetchRequest,
        accept: Option<String>,
    ) -> Result<FetchResponse, FetchError> {
        tokio::time::timeout(self.config.timeout, self.fetch(req, accept))
            .await
            .map_err(|_| FetchError::Http("request deadline exceeded".into()))?
    }

    async fn fetch(
        &self,
        req: FetchRequest,
        accept: Option<String>,
    ) -> Result<FetchResponse, FetchError> {
        // A cache hit performs no network I/O. Defer DNS until a connection is needed.
        let mut url = parse_and_validate_url(&req.url, true).await?;
        url.set_fragment(None);
        let canonical = match &accept {
            Some(header) => format!("{url}\naccept:{header}"),
            None => url.to_string(),
        };

        let cache = self.for_question();
        let key = canonical.clone();
        if let Some(hit) = tokio::task::spawn_blocking(move || cache.cache_get(&key))
            .await
            .map_err(|e| FetchError::Cache(e.to_string()))??
        {
            if hit.body.len() <= self.config.max_bytes
                && !is_expired(hit.cached_at_secs, self.config.cache_ttl)
            {
                return Ok(FetchResponse {
                    url: hit.url,
                    status: hit.status,
                    body: hit.body,
                    content_type: hit.content_type,
                    from_cache: true,
                });
            }
        }

        validate_url(&url, self.config.allow_private_hosts).await?;
        let mut redirects = 0usize;
        loop {
            if self.config.robots && !is_api_like_host(&url) {
                self.ensure_robots_allowed(&url).await?;
            }

            let host = url
                .host_str()
                .ok_or(FetchError::InvalidHost)?
                .to_ascii_lowercase();
            let _permit = self.permit(&host).await?;
            let response = self
                .send_with_retries(&url, &host, accept.as_deref())
                .await?;
            if is_redirect(response.status()) {
                if redirects >= MAX_REDIRECTS {
                    return Err(FetchError::TooManyRedirects);
                }
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| FetchError::Http("redirect missing location".to_string()))?;
                let next = url
                    .join(location)
                    .map_err(|e| FetchError::InvalidUrl(e.to_string()))?;
                url =
                    parse_and_validate_url(next.as_str(), self.config.allow_private_hosts).await?;
                redirects += 1;
                continue;
            }

            let status = response.status();
            let final_url = response.url().to_string();
            let content_type = response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());

            if let Some(ct) = &content_type {
                if !is_allowed_content_type(ct) {
                    return Err(FetchError::ContentType(ct.clone()));
                }
            }

            if let Some(len) = response.content_length() {
                if len as usize > self.config.max_bytes {
                    return Err(FetchError::TooLarge(self.config.max_bytes));
                }
            }

            let body = read_body_limited(response, self.config.max_bytes).await?;
            if host == "api.stackexchange.com" {
                if let Ok(data) = serde_json::from_slice::<serde_json::Value>(&body) {
                    if let Some(n) = data["backoff"].as_u64() {
                        self.defer(&host, Duration::from_secs(n));
                    }
                    if data["quota_remaining"].as_u64() == Some(0) {
                        self.defer(&host, Duration::from_secs(86400));
                    }
                }
            }
            if !status.is_success() {
                return Err(FetchError::HttpStatus {
                    status: status.as_u16(),
                    url: final_url,
                });
            }

            let out = FetchResponse {
                url: final_url.clone(),
                status: status.as_u16(),
                body: body.clone(),
                content_type: content_type.clone(),
                from_cache: false,
            };

            let entry = CacheEntry {
                status: out.status,
                url: out.url.clone(),
                body,
                content_type,
                cached_at_secs: now_secs(),
            };
            let cache = self.for_question();
            tokio::task::spawn_blocking(move || cache.cache_put(&canonical, &entry))
                .await
                .map_err(|e| FetchError::Cache(e.to_string()))??;
            return Ok(out);
        }
    }

    async fn permit(&self, host: &str) -> Result<OwnedSemaphorePermit, FetchError> {
        let slots = self
            .slots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(host.into())
            .or_insert_with(|| {
                Arc::new(Semaphore::new(
                    if matches!(host, "export.arxiv.org" | "api.stackexchange.com") {
                        1
                    } else {
                        3
                    },
                ))
            })
            .clone();
        slots
            .acquire_owned()
            .await
            .map_err(|_| FetchError::BudgetExhausted)
    }

    fn ensure_budget(&self) -> Result<(), FetchError> {
        let mut minute = self.minute.lock().unwrap_or_else(|e| e.into_inner());
        while minute
            .front()
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(60))
        {
            minute.pop_front();
        }
        if minute.len() >= 120 {
            return Err(FetchError::BudgetExhausted);
        }
        loop {
            let used = self.budget_used.load(Ordering::Relaxed);
            if used >= self.config.request_budget {
                return Err(FetchError::BudgetExhausted);
            }
            if self
                .budget_used
                .compare_exchange(used, used + 1, Ordering::SeqCst, Ordering::Relaxed)
                .is_ok()
            {
                minute.push_back(std::time::Instant::now());
                return Ok(());
            }
        }
    }

    fn defer(&self, host: &str, delay: Duration) {
        let now = tokio::time::Instant::now();
        let until = now
            .checked_add(delay)
            .unwrap_or(now + Duration::from_secs(365 * 86400));
        let mut cooldown = self.cooldown.lock().unwrap_or_else(|e| e.into_inner());
        cooldown.retain(|_, v| *v > now);
        cooldown
            .entry(host.into())
            .and_modify(|v| *v = (*v).max(until))
            .or_insert(until);
    }

    async fn wait_for_host_slot(&self, host: &str) {
        let limiter = self.host_limiter(host);
        loop {
            limiter.until_key_ready(&host.to_string()).await;
            let until = self
                .cooldown
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(host)
                .copied();
            match until {
                Some(t) if t > tokio::time::Instant::now() => tokio::time::sleep_until(t).await,
                _ => return,
            }
        }
    }

    fn host_limiter(&self, host: &str) -> Arc<HostLimiter> {
        let mut guard = self
            .host_limiters
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = guard.get(host) {
            return Arc::clone(existing);
        }
        let rps = NonZeroU32::new(self.config.requests_per_second_per_host.max(1))
            .unwrap_or(NonZeroU32::MIN);
        let quota = match host {
            "export.arxiv.org" => Quota::with_period(Duration::from_secs(3)),
            "api.github.com" => Quota::with_period(Duration::from_secs(6)),
            "crates.io" | "developer.mozilla.org" | "hn.algolia.com" => {
                Quota::with_period(Duration::from_secs(1))
            }
            _ => None,
        }
        .unwrap_or_else(|| Quota::per_second(rps));
        let limiter = Arc::new(RateLimiter::dashmap(quota));
        guard.insert(host.to_string(), Arc::clone(&limiter));
        limiter
    }

    async fn send_with_retries(
        &self,
        url: &Url,
        host: &str,
        accept: Option<&str>,
    ) -> Result<reqwest::Response, FetchError> {
        let mut attempt: u32 = 0;
        loop {
            self.ensure_budget()?;
            self.wait_for_host_slot(host).await;
            let mut request = self
                .http
                .get(url.clone())
                .header(USER_AGENT, &self.config.user_agent);
            if let Some(header) = accept {
                request = request.header(reqwest::header::ACCEPT, header);
            }
            let resp = request
                .send()
                .await
                .map_err(|e| FetchError::Http(e.to_string()))?;

            let status = resp.status();
            let retryable = status == StatusCode::TOO_MANY_REQUESTS
                || status == StatusCode::SERVICE_UNAVAILABLE;
            if retryable {
                let delay = retry_delay(attempt, resp.headers().get(RETRY_AFTER));
                self.defer(host, delay);
                if attempt >= self.config.max_retries || delay >= self.config.timeout {
                    return Ok(resp);
                }
                attempt += 1;
                drop(resp);
                tokio::time::sleep(delay).await;
                continue;
            }
            return Ok(resp);
        }
    }

    fn cache_get(&self, key: &str) -> Result<Option<CacheEntry>, FetchError> {
        let Some(db) = &self.cache_db else {
            return Ok(None);
        };
        let read_txn = db
            .begin_read()
            .map_err(|e| FetchError::Cache(e.to_string()))?;
        let table = match read_txn.open_table(CACHE_TABLE) {
            Ok(t) => t,
            Err(_) => return Ok(None),
        };
        let Some(value) = table
            .get(key)
            .map_err(|e| FetchError::Cache(e.to_string()))?
        else {
            return Ok(None);
        };
        let entry: CacheEntry =
            serde_json::from_slice(value.value()).map_err(|e| FetchError::Cache(e.to_string()))?;
        let mut write = db.begin_write().map_err(cache_error)?;
        write.set_durability(redb::Durability::None);
        write
            .open_table(ACCESS)
            .map_err(cache_error)?
            .insert(key, now_micros())
            .map_err(cache_error)?;
        write.commit().map_err(cache_error)?;
        Ok(Some(entry))
    }

    fn cache_put(&self, key: &str, entry: &CacheEntry) -> Result<(), FetchError> {
        let Some(db) = &self.cache_db else {
            return Ok(());
        };
        let mut write_txn = db
            .begin_write()
            .map_err(|e| FetchError::Cache(e.to_string()))?;
        {
            write_txn.set_durability(redb::Durability::None);
            let mut table = write_txn
                .open_table(CACHE_TABLE)
                .map_err(|e| FetchError::Cache(e.to_string()))?;
            let bytes = serde_json::to_vec(entry).map_err(|e| FetchError::Cache(e.to_string()))?;
            table
                .insert(key, bytes.as_slice())
                .map_err(|e| FetchError::Cache(e.to_string()))?;
        }
        {
            let mut access = write_txn.open_table(ACCESS).map_err(cache_error)?;
            access.insert(key, now_micros()).map_err(cache_error)?;
            let mut table = write_txn.open_table(CACHE_TABLE).map_err(cache_error)?;
            let mut records = Vec::new();
            let mut total = 0;
            for row in table.iter().map_err(cache_error)? {
                let (k, v) = row.map_err(cache_error)?;
                let size = k.value().len() + v.value().len();
                total += size;
                let touched = access
                    .get(k.value())
                    .map_err(cache_error)?
                    .map_or(0, |v| v.value());
                records.push((touched, k.value().to_owned(), size));
            }
            if total > CACHE_LIMIT {
                records.sort_unstable();
                for (_, old, size) in records {
                    table.remove(old.as_str()).map_err(cache_error)?;
                    access.remove(old.as_str()).map_err(cache_error)?;
                    total -= size;
                    if total <= CACHE_LIMIT {
                        break;
                    }
                }
            }
        }
        write_txn
            .commit()
            .map_err(|e| FetchError::Cache(e.to_string()))?;
        Ok(())
    }

    async fn ensure_robots_allowed(&self, url: &Url) -> Result<(), FetchError> {
        let robots_url = format!("{}://{}/robots.txt", url.scheme(), host_port(url));
        let host = format!("{robots_url}\n{}", self.config.user_agent);
        let entry = if let Some(cached) = self.robots_cache_get(&host)? {
            if !is_expired(
                cached.fetched_at_secs,
                Duration::from_secs(DEFAULT_ROBOTS_TTL_SECS),
            ) {
                cached
            } else {
                self.fetch_and_cache_robots(&host, &robots_url).await?
            }
        } else {
            self.fetch_and_cache_robots(&host, &robots_url).await?
        };

        if entry.allow_all {
            return Ok(());
        }
        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        if robots_allows(&entry.rules, path) {
            Ok(())
        } else {
            Err(FetchError::RobotsDisallowed(url.to_string()))
        }
    }

    async fn fetch_and_cache_robots(
        &self,
        host: &str,
        robots_url: &str,
    ) -> Result<RobotsEntry, FetchError> {
        let entry = match self.fetch_robots(robots_url).await {
            Ok(e) => e,
            Err(FetchError::HttpStatus {
                status: 404 | 410, ..
            }) => RobotsEntry {
                rules: vec![],
                fetched_at_secs: now_secs(),
                allow_all: true,
            },
            Err(e) => return Err(e),
        };
        let _ = self.robots_cache_put(host, &entry);
        Ok(entry)
    }

    async fn fetch_robots(&self, robots_url: &str) -> Result<RobotsEntry, FetchError> {
        let mut url = parse_and_validate_url(robots_url, self.config.allow_private_hosts).await?;
        let mut redirects = 0usize;
        loop {
            let host = url
                .host_str()
                .ok_or(FetchError::InvalidHost)?
                .to_ascii_lowercase();
            let _permit = self.permit(&host).await?;
            self.ensure_budget()?;
            self.wait_for_host_slot(&host).await;
            let resp = self
                .http
                .get(url.clone())
                .header(USER_AGENT, &self.config.user_agent)
                .send()
                .await
                .map_err(|e| FetchError::Http(e.to_string()))?;
            if is_redirect(resp.status()) {
                if redirects >= MAX_REDIRECTS {
                    return Err(FetchError::TooManyRedirects);
                }
                let location = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| FetchError::Http("redirect missing location".to_string()))?;
                let next = url
                    .join(location)
                    .map_err(|e| FetchError::InvalidUrl(e.to_string()))?;
                url =
                    parse_and_validate_url(next.as_str(), self.config.allow_private_hosts).await?;
                redirects += 1;
                continue;
            }
            if !resp.status().is_success() {
                return Err(FetchError::HttpStatus {
                    status: resp.status().as_u16(),
                    url: url.to_string(),
                });
            }
            let body = read_body_limited(resp, self.config.max_bytes.min(256 * 1024)).await?;
            let text = String::from_utf8_lossy(&body);
            let rules = parse_robots(&text, &self.config.user_agent);
            return Ok(RobotsEntry {
                rules,
                fetched_at_secs: now_secs(),
                allow_all: false,
            });
        }
    }

    fn robots_cache_get(&self, host: &str) -> Result<Option<RobotsEntry>, FetchError> {
        let Some(db) = &self.cache_db else {
            return Ok(None);
        };
        let read_txn = db
            .begin_read()
            .map_err(|e| FetchError::Cache(e.to_string()))?;
        let table = match read_txn.open_table(ROBOTS_TABLE) {
            Ok(t) => t,
            Err(_) => return Ok(None),
        };
        let Some(value) = table
            .get(host)
            .map_err(|e| FetchError::Cache(e.to_string()))?
        else {
            return Ok(None);
        };
        let entry: RobotsEntry =
            serde_json::from_slice(value.value()).map_err(|e| FetchError::Cache(e.to_string()))?;
        Ok(Some(entry))
    }

    fn robots_cache_put(&self, host: &str, entry: &RobotsEntry) -> Result<(), FetchError> {
        let Some(db) = &self.cache_db else {
            return Ok(());
        };
        let mut write_txn = db
            .begin_write()
            .map_err(|e| FetchError::Cache(e.to_string()))?;
        {
            write_txn.set_durability(redb::Durability::None);
            let mut table = write_txn
                .open_table(ROBOTS_TABLE)
                .map_err(|e| FetchError::Cache(e.to_string()))?;
            let bytes = serde_json::to_vec(entry).map_err(|e| FetchError::Cache(e.to_string()))?;
            table
                .insert(host, bytes.as_slice())
                .map_err(|e| FetchError::Cache(e.to_string()))?;
        }
        write_txn
            .commit()
            .map_err(|e| FetchError::Cache(e.to_string()))?;
        Ok(())
    }
}
/// Clears the on-disk cache directory or cache database file for the given config.
///
/// This is intended for the `ae cache clear` CLI command.
pub async fn clear_cache(config: &FetchConfig) -> Result<(), FetchError> {
    let Some(dir) = &config.cache_dir else {
        return Ok(());
    };
    let path = cache_db_path(dir);
    match tokio::fs::remove_file(&path).await {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(FetchError::Io(err.to_string())),
    }
}

fn open_cache_db(dir: &Path) -> Option<Arc<Database>> {
    if let Err(err) = std::fs::create_dir_all(dir) {
        warn!(path = %dir.display(), error = %err, "failed to create cache dir; disabling cache");
        return None;
    }
    let path = cache_db_path(dir);
    match Database::create(&path) {
        Ok(db) => Some(Arc::new(db)),
        Err(err) => {
            warn!(path = %path.display(), error = %err, "failed to open cache db; disabling cache");
            None
        }
    }
}

fn cache_db_path(dir: &Path) -> PathBuf {
    dir.join("fetch-cache.redb")
}

fn cache_error(e: impl std::fmt::Display) -> FetchError {
    FetchError::Cache(e.to_string())
}
fn now_micros() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_expired(cached_at_secs: u64, ttl: Duration) -> bool {
    let age = now_secs().saturating_sub(cached_at_secs);
    age > ttl.as_secs()
}

async fn parse_and_validate_url(raw: &str, allow_private_hosts: bool) -> Result<Url, FetchError> {
    let url = Url::parse(raw).map_err(|e| FetchError::InvalidUrl(e.to_string()))?;
    validate_url(&url, allow_private_hosts).await?;
    Ok(url)
}

async fn validate_url(url: &Url, allow_private_hosts: bool) -> Result<(), FetchError> {
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(FetchError::UnsupportedScheme(other.to_string())),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FetchError::CredentialsNotAllowed);
    }
    let host = url.host_str().ok_or(FetchError::InvalidHost)?;
    if !allow_private_hosts {
        ensure_public_host(host, url.port_or_known_default()).await?;
    }
    Ok(())
}

async fn ensure_public_host(host: &str, port: Option<u16>) -> Result<(), FetchError> {
    let host = host.trim_matches(['[', ']']);
    let host_lc = host.to_ascii_lowercase();
    if host_lc == "localhost" || host_lc.ends_with(".localhost") {
        return Err(FetchError::PrivateHost(host_lc));
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_disallowed_ip(ip) {
            return Err(FetchError::PrivateHost(host.to_string()));
        }
        return Ok(());
    }

    let port = port.unwrap_or(80);
    let addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| FetchError::Dns(e.to_string()))?;
    let mut saw_any = false;
    for addr in addrs {
        saw_any = true;
        let ip = addr.ip();
        if is_disallowed_ip(ip) {
            return Err(FetchError::PrivateHost(host.to_string()));
        }
    }
    if !saw_any {
        return Err(FetchError::Dns("no addresses resolved".to_string()));
    }
    Ok(())
}

fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_disallowed_ipv4(v4),
        IpAddr::V6(v6) => is_disallowed_ipv6(v6),
    }
}

fn is_disallowed_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_carrier_grade_nat(ip)
        || is_benchmarking(ip)
}

fn is_carrier_grade_nat(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 100 && (64..=127).contains(&b)
}

fn is_benchmarking(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 198 && (18..=19).contains(&b)
}

fn is_disallowed_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_disallowed_ipv4(mapped);
    }
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_unique_local_v6(ip)
        || is_link_local_v6(ip)
}

fn is_unique_local_v6(ip: Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xfe00) == 0xfc00
}

fn is_link_local_v6(ip: Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xffc0) == 0xfe80
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

fn retry_delay(attempt: u32, retry_after: Option<&reqwest::header::HeaderValue>) -> Duration {
    if let Some(value) = retry_after.and_then(|v| v.to_str().ok()) {
        if let Ok(secs) = value.trim().parse::<u64>() {
            return Duration::from_secs(secs);
        }
        if let Ok(date) = httpdate::parse_http_date(value) {
            return date.duration_since(SystemTime::now()).unwrap_or_default();
        }
    }
    let shift = attempt.min(16);
    let factor = 1u64 << shift;
    Duration::from_millis(500u64.saturating_mul(factor))
}

fn is_allowed_content_type(content_type: &str) -> bool {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or(content_type)
        .trim()
        .to_ascii_lowercase();
    mime.starts_with("text/")
        || matches!(
            mime.as_str(),
            "application/json"
                | "application/xml"
                | "application/rss+xml"
                | "application/atom+xml"
                | "application/xhtml+xml"
                | "application/javascript"
                | "application/x-javascript"
        )
}

async fn read_body_limited(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    let mut out: Vec<u8> = Vec::new();
    let mut stream = response;
    while let Some(chunk) = stream
        .chunk()
        .await
        .map_err(|e| FetchError::Http(e.to_string()))?
    {
        if out.len() + chunk.len() > max_bytes {
            return Err(FetchError::TooLarge(max_bytes));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn is_api_like_host(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    (host == "en.wikipedia.org" && url.path() == "/w/api.php")
        || (host == "www.wikidata.org" && url.path() == "/w/api.php")
        || host == "api.stackexchange.com"
        || host == "api.github.com"
        || (host == "export.arxiv.org" && url.path() == "/api/query")
        || (host == "crates.io" && url.path() == "/api/v1/crates")
        || (host == "hn.algolia.com" && url.path() == "/api/v1/search")
        || (host == "developer.mozilla.org" && url.path() == "/api/v1/search")
}

fn host_port(url: &Url) -> String {
    match url.port() {
        Some(port) => format!("{}:{}", url.host_str().unwrap_or_default(), port),
        None => url.host_str().unwrap_or_default().to_string(),
    }
}

fn parse_robots(text: &str, user_agent: &str) -> Vec<RobotsRule> {
    let agent = user_agent.split(['/', ' ']).next().unwrap_or_default();
    let (mut specific, mut wildcard, mut has_rules, mut matched) = (false, false, false, false);
    let (mut targeted, mut all) = (Vec::new(), Vec::new());
    for line in text.lines() {
        let Some((key, value)) = line.split('#').next().unwrap_or_default().split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        match key.as_str() {
            "user-agent" => {
                if has_rules {
                    specific = false;
                    wildcard = false;
                    has_rules = false;
                }
                specific |= !value.is_empty() && value.eq_ignore_ascii_case(agent);
                wildcard |= value == "*";
                matched |= specific;
            }
            "allow" | "disallow" => {
                has_rules = true;
                if value.is_empty() {
                    continue;
                }
                let r = RobotsRule {
                    allow: key == "allow",
                    path: value.into(),
                };
                if specific {
                    targeted.push(r);
                } else if wildcard {
                    all.push(r);
                }
            }
            _ => {}
        }
    }
    if matched {
        targeted
    } else {
        all
    }
}

fn path_matches(pattern: &str, path: &str) -> bool {
    let exact = pattern.ends_with('$');
    let pattern = pattern.strip_suffix('$').unwrap_or(pattern);
    let Some((prefix, tail)) = pattern.split_once('*') else {
        return if exact {
            path == pattern
        } else {
            path.starts_with(pattern)
        };
    };
    let Some(mut remaining) = path.strip_prefix(prefix) else {
        return false;
    };
    let mut parts = tail.split('*').peekable();
    while let Some(s) = parts.next() {
        if exact && parts.peek().is_none() {
            return remaining.ends_with(s);
        }
        let Some((_, after)) = remaining.split_once(s) else {
            return false;
        };
        remaining = after;
    }
    true
}
fn robots_allows(rules: &[RobotsRule], path: &str) -> bool {
    let mut best: Option<&RobotsRule> = None;
    for rule in rules {
        if path_matches(&rule.path, path) {
            let replace = match best {
                None => true,
                Some(cur) => {
                    rule.path.len() > cur.path.len()
                        || (rule.path.len() == cur.path.len() && rule.allow && !cur.allow)
                }
            };
            if replace {
                best = Some(rule);
            }
        }
    }
    match best {
        Some(rule) => rule.allow,
        None => true,
    }
}

#[async_trait::async_trait]
impl ae_types::Fetcher for FetchClient {
    async fn get(
        &self,
        req: ae_types::FetchRequest,
    ) -> Result<ae_types::FetchResponse, ae_types::FetchError> {
        use ae_types::FetchError as Error;
        let response = self
            .accepted(FetchRequest::new(req.url), req.accept)
            .await
            .map_err(|e| match e {
                FetchError::HttpStatus { status, .. } => Error::Status(status),
                FetchError::PrivateHost(_)
                | FetchError::RobotsDisallowed(_)
                | FetchError::BudgetExhausted => Error::Denied(e.to_string()),
                FetchError::InvalidUrl(_)
                | FetchError::InvalidHost
                | FetchError::CredentialsNotAllowed
                | FetchError::UnsupportedScheme(_) => Error::Invalid(e.to_string()),
                _ => Error::Network(e.to_string()),
            })?;
        Ok(ae_types::FetchResponse {
            url: response.url,
            status: response.status,
            content_type: response.content_type,
            body: response.body,
        })
    }
}

/// Stream a pinned model file to a temporary destination. This separate path
/// never caches weights, accepts arbitrary web pages, or exposes signed URLs.
pub async fn model_file(raw: &str, size: u64, out: &mut tokio::fs::File) -> Result<(), FetchError> {
    use tokio::io::AsyncWriteExt;
    if size > 2_000_000_000 {
        return Err(FetchError::TooLarge(2_000_000_000));
    }
    let timeout = Duration::from_secs(1800);
    let client = FetchClient::new(FetchConfig {
        cache_dir: None,
        timeout,
        ..FetchConfig::default()
    })?;
    tokio::time::timeout(timeout, async {
        let mut url = Url::parse(raw).map_err(|e| FetchError::InvalidUrl(e.to_string()))?;
        for hop in 0..=MAX_REDIRECTS {
            let host = url.host_str().ok_or(FetchError::InvalidHost)?;
            if url.scheme() != "https"
                || url.port().is_some()
                || !(host == "huggingface.co"
                    || (hop > 0 && (host.ends_with(".hf.co") || host.ends_with(".huggingface.co"))))
            {
                return Err(FetchError::InvalidHost);
            }
            validate_url(&url, false).await?;
            let _slot = client.permit(host).await?;
            let mut response = client
                .send_with_retries(&url, host, None)
                .await
                .map_err(|_| FetchError::Http("model transfer failed".into()))?;
            if is_redirect(response.status()) {
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or(FetchError::InvalidHost)?;
                url = url.join(location).map_err(|_| FetchError::InvalidHost)?;
                continue;
            }
            if response.status() != StatusCode::OK {
                return Err(FetchError::HttpStatus {
                    status: response.status().as_u16(),
                    url: raw.into(),
                });
            }
            let mut remaining = size;
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| FetchError::Http("model transfer interrupted".into()))?
            {
                remaining = remaining
                    .checked_sub(chunk.len() as u64)
                    .ok_or(FetchError::TooLarge(size as usize))?;
                out.write_all(&chunk)
                    .await
                    .map_err(|e| FetchError::Io(e.to_string()))?;
            }
            if remaining != 0 {
                return Err(FetchError::Http("incomplete model artifact".into()));
            }
            return out.flush().await.map_err(|e| FetchError::Io(e.to_string()));
        }
        Err(FetchError::TooManyRedirects)
    })
    .await
    .map_err(|_| FetchError::Http("model download timed out".into()))?
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tempfile::tempdir;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    fn test_config(server_uri: &str, cache_dir: Option<PathBuf>) -> FetchConfig {
        let _ = server_uri;
        FetchConfig {
            user_agent: "ae-fetch-test/0.1".to_string(),
            timeout: Duration::from_secs(2),
            max_retries: 3,
            max_bytes: 1024,
            requests_per_second_per_host: 100,
            request_budget: 10,
            cache_dir,
            cache_ttl: Duration::from_secs(60),
            allow_private_hosts: true,
            robots: false,
        }
    }

    #[tokio::test]
    async fn fetches_200_body() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/ok"))
            .respond_with(ResponseTemplate::new(200).set_body_string("hello"))
            .mount(&server)
            .await;

        let client = FetchClient::new(test_config(&server.uri(), None)).unwrap();
        let resp = client
            .get(FetchRequest::new(format!("{}/ok", server.uri())))
            .await
            .unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.text(), Some("hello"));
        assert!(!resp.from_cache);
    }

    #[tokio::test]
    async fn cache_hit_avoids_second_request() {
        let server = MockServer::start().await;
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);
        let responder = move |_req: &Request| {
            hits_clone.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(200).set_body_string("cached")
        };
        Mock::given(method("GET"))
            .and(path("/cache"))
            .respond_with(ResponderFn(responder))
            .mount(&server)
            .await;

        let dir = tempdir().unwrap();
        let mut cfg = test_config(&server.uri(), Some(dir.path().to_path_buf()));
        cfg.cache_ttl = Duration::from_secs(3600);
        let client = FetchClient::new(cfg).unwrap();
        let url = format!("{}/cache", server.uri());
        let r1 = client.get(FetchRequest::new(url.clone())).await.unwrap();
        let r2 = client.get(FetchRequest::new(url)).await.unwrap();
        assert!(!r1.from_cache);
        assert!(r2.from_cache);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    struct ResponderFn<F>(F);
    impl<F> Respond for ResponderFn<F>
    where
        F: Fn(&Request) -> ResponseTemplate + Send + Sync,
    {
        fn respond(&self, request: &Request) -> ResponseTemplate {
            (self.0)(request)
        }
    }

    #[tokio::test]
    async fn retries_429_with_retry_after_zero() {
        let server = MockServer::start().await;
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);
        let responder = move |_req: &Request| {
            let n = hits_clone.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                ResponseTemplate::new(429).insert_header("Retry-After", "0")
            } else {
                ResponseTemplate::new(200).set_body_string("ok")
            }
        };
        Mock::given(method("GET"))
            .and(path("/retry429"))
            .respond_with(ResponderFn(responder))
            .mount(&server)
            .await;

        let client = FetchClient::new(test_config(&server.uri(), None)).unwrap();
        let resp = client
            .get(FetchRequest::new(format!("{}/retry429", server.uri())))
            .await
            .unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn retries_503() {
        let server = MockServer::start().await;
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);
        let responder = move |_req: &Request| {
            let n = hits_clone.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                ResponseTemplate::new(503).insert_header("Retry-After", "0")
            } else {
                ResponseTemplate::new(200).set_body_string("recovered")
            }
        };
        Mock::given(method("GET"))
            .and(path("/retry503"))
            .respond_with(ResponderFn(responder))
            .mount(&server)
            .await;

        let client = FetchClient::new(test_config(&server.uri(), None)).unwrap();
        let resp = client
            .get(FetchRequest::new(format!("{}/retry503", server.uri())))
            .await
            .unwrap();
        assert_eq!(resp.text(), Some("recovered"));
    }

    #[tokio::test]
    async fn blocks_private_ip_when_disallowed() {
        let mut cfg = test_config("http://127.0.0.1", None);
        cfg.allow_private_hosts = false;
        let client = FetchClient::new(cfg).unwrap();
        let err = client
            .get(FetchRequest::new("http://127.0.0.1:8080/secret"))
            .await
            .unwrap_err();
        match err {
            FetchError::PrivateHost(_) => {}
            other => panic!("expected PrivateHost, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn enforces_size_cap() {
        let server = MockServer::start().await;
        let body = "x".repeat(2048);
        Mock::given(method("GET"))
            .and(path("/big"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;

        let mut cfg = test_config(&server.uri(), None);
        cfg.max_bytes = 128;
        let client = FetchClient::new(cfg).unwrap();
        let err = client
            .get(FetchRequest::new(format!("{}/big", server.uri())))
            .await
            .unwrap_err();
        match err {
            FetchError::TooLarge(_) => {}
            other => panic!("expected TooLarge, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn enforces_budget() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/b"))
            .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
            .mount(&server)
            .await;

        let mut cfg = test_config(&server.uri(), None);
        cfg.request_budget = 1;
        let client = FetchClient::new(cfg).unwrap();
        let _ = client
            .get(FetchRequest::new(format!("{}/b", server.uri())))
            .await
            .unwrap();
        let err = client
            .get(FetchRequest::new(format!("{}/b?2", server.uri())))
            .await
            .unwrap_err();
        let next = client.for_question();
        assert!(Arc::ptr_eq(
            &next.host_limiter("test"),
            &client.host_limiter("test")
        ));
        next.ensure_budget().unwrap();
        assert!(client.ensure_budget().is_err());
        match err {
            FetchError::BudgetExhausted => {}
            other => panic!("expected BudgetExhausted, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn rejects_disallowed_content_type() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/bin"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("content-type", "application/octet-stream")
                    .set_body_bytes(vec![1, 2, 3]),
            )
            .mount(&server)
            .await;

        let client = FetchClient::new(test_config(&server.uri(), None)).unwrap();
        let err = client
            .get(FetchRequest::new(format!("{}/bin", server.uri())))
            .await
            .unwrap_err();
        match err {
            FetchError::ContentType(_) => {}
            other => panic!("expected ContentType, got {other:?}"),
        }
    }

    #[test]
    fn only_the_mediawiki_api_is_an_api() {
        assert!(is_api_like_host(
            &Url::parse("https://en.wikipedia.org/w/api.php?action=query").unwrap()
        ));
        assert!(!is_api_like_host(
            &Url::parse("https://en.wikipedia.org/wiki/Page").unwrap()
        ));
    }

    #[tokio::test]
    async fn honors_robots_disallow() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/robots.txt"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string("User-agent: *\nDisallow: /private\n"),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/private/page"))
            .respond_with(ResponseTemplate::new(200).set_body_string("secret"))
            .mount(&server)
            .await;

        let mut cfg = test_config(&server.uri(), None);
        cfg.robots = true;
        let client = FetchClient::new(cfg).unwrap();
        let err = client
            .get(FetchRequest::new(format!("{}/private/page", server.uri())))
            .await
            .unwrap_err();
        match err {
            FetchError::RobotsDisallowed(_) => {}
            other => panic!("expected RobotsDisallowed, got {other:?}"),
        }
    }

    #[test]
    fn minute_limit_shared_by_questions() {
        let c = FetchClient::new(test_config("", None)).unwrap();
        for _ in 0..120 {
            c.for_question().ensure_budget().unwrap();
        }
        assert!(matches!(
            c.for_question().ensure_budget(),
            Err(FetchError::BudgetExhausted)
        ));
    }
    #[tokio::test]
    async fn rejects_ipv6_loopback_and_mapped_private() {
        for url in ["https://[::1]/", "http://[::ffff:10.0.0.1]/"] {
            assert!(matches!(
                parse_and_validate_url(url, false).await,
                Err(FetchError::PrivateHost(_))
            ));
        }
    }

    #[tokio::test]
    async fn provider_limits_cross_question_boundaries() {
        let c = FetchClient::new(test_config("", None)).unwrap();
        let q = c.for_question();
        let host = "export.arxiv.org";
        let _one = c.permit(host).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(10), q.permit(host))
                .await
                .is_err()
        );
        c.wait_for_host_slot(host).await;
        assert!(
            tokio::time::timeout(Duration::from_millis(20), q.wait_for_host_slot(host))
                .await
                .is_err()
        );
        c.defer("example.org", Duration::from_secs(90));
        assert!(tokio::time::timeout(
            Duration::from_millis(20),
            q.wait_for_host_slot("example.org")
        )
        .await
        .is_err());
        assert_eq!(
            retry_delay(0, Some(&"120".parse().unwrap())),
            Duration::from_secs(120)
        );
    }
    #[test]
    fn robots_groups_and_wildcards() {
        let rules=parse_robots("User-Agent: *\nDisallow: /\nUser-agent: Agent\nDisallow: /*.pdf$\nAllow: /public/test.pdf","Agent/0.1");
        assert!(robots_allows(&rules, "/abc"));
        assert!(!robots_allows(&rules, "/foo/private.pdf"));
        assert!(robots_allows(&rules, "/public/test.pdf"));
        assert!(robots_allows(&rules, "/test.pdf/help"));
    }
}
