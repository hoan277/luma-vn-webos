use super::{
    data::{self, Cached, Data, FuelPrice, FxRate, GoldPrice, Snapshot, StockQuote},
    rss::{self, Feed, FeedGroup, Item},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::Digest;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WORKERS: usize = 3;
const RESPONSE_LIMIT: usize = 512 * 1024;
const FIRST_RETRY: Duration = Duration::from_secs(30);
const SECOND_RETRY: Duration = Duration::from_secs(60);

enum Job {
    Gold,
    Fuel,
    Fx,
    Stocks(Vec<String>),
    Feed(Feed, crate::i18n::Language),
}

enum Completion {
    Gold(Result<Vec<GoldPrice>, String>),
    Fuel(Result<Vec<FuelPrice>, String>),
    Fx(Result<Vec<FxRate>, String>),
    Stocks(Result<Vec<StockQuote>, String>),
    Feed(String, String, Result<Vec<Item>, String>),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct FeedCache {
    items: Vec<Item>,
    fetched_at: u64,
    source: String,
    #[serde(default)]
    feed_url: String,
}

#[derive(Clone, Copy)]
struct RetryState {
    failures: u8,
    next_at: Instant,
}

pub struct Service {
    cache_dir: PathBuf,
    jobs: mpsc::Sender<Job>,
    results: mpsc::Receiver<Completion>,
    retries: HashMap<String, RetryState>,
    feeds_in_flight: Vec<String>,
    loaded_feeds: HashSet<String>,
}

impl Service {
    pub fn new(preferences_path: &Path) -> Self {
        let cache_dir = preferences_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("cache");
        let (jobs, receiver) = mpsc::channel::<Job>();
        let (sender, results) = mpsc::channel::<Completion>();
        let receiver = Arc::new(Mutex::new(receiver));
        for _ in 0..WORKERS {
            let receiver = Arc::clone(&receiver);
            let sender = sender.clone();
            let cache_dir = cache_dir.clone();
            thread::spawn(move || {
                let agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(rss::FEED_TIMEOUT_SECS)))
                    .max_redirects(2)
                    .proxy(None)
                    .build()
                    .new_agent();
                loop {
                    let job = match receiver.lock().unwrap().recv() {
                        Ok(job) => job,
                        Err(_) => break,
                    };
                    let result = execute(&agent, job, &cache_dir);
                    if let Err(error) = persist_completion(&cache_dir, &result) {
                        eprintln!("Luma VN widget cache write failed: {error}");
                    }
                    if sender.send(result).is_err() {
                        break;
                    }
                }
            });
        }
        Self {
            cache_dir,
            jobs,
            results,
            retries: HashMap::new(),
            feeds_in_flight: Vec::new(),
            loaded_feeds: HashSet::new(),
        }
    }

    pub fn load_cache(&self) -> Data {
        Data {
            gold: load_cache::<Vec<GoldPrice>>(&self.cache_dir.join("gold.json")).map_or_else(
                Snapshot::default,
                |cached| Snapshot {
                    cached: Some(cached),
                    ..Snapshot::default()
                },
            ),
            fuel: load_cache::<Vec<FuelPrice>>(&self.cache_dir.join("fuel.json")).map_or_else(
                Snapshot::default,
                |cached| Snapshot {
                    cached: Some(cached),
                    ..Snapshot::default()
                },
            ),
            fx: load_cache::<Vec<FxRate>>(&self.cache_dir.join("fx.json")).map_or_else(
                Snapshot::default,
                |cached| Snapshot {
                    cached: Some(cached),
                    ..Snapshot::default()
                },
            ),
            stocks: load_cache::<Vec<StockQuote>>(&self.cache_dir.join("stocks.json")).map_or_else(
                Snapshot::default,
                |cached| Snapshot {
                    cached: Some(cached),
                    ..Snapshot::default()
                },
            ),
            feeds: HashMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        data: &mut Data,
        active: bool,
        refresh_all: bool,
        refresh_news: bool,
        news_interval_seconds: u64,
        watchlist: &[String],
        feeds: &[Feed],
        language: crate::i18n::Language,
        now: u64,
    ) -> bool {
        let mut changed = false;
        while let Ok(completion) = self.results.try_recv() {
            changed = true;
            match completion {
                Completion::Gold(result) => {
                    accept("gold", result, &mut data.gold, &mut self.retries, now)
                }
                Completion::Fuel(result) => {
                    accept("fuel", result, &mut data.fuel, &mut self.retries, now)
                }
                Completion::Fx(result) => {
                    accept("fx", result, &mut data.fx, &mut self.retries, now)
                }
                Completion::Stocks(result) => {
                    accept("stocks", result, &mut data.stocks, &mut self.retries, now)
                }
                Completion::Feed(id, url, result) => {
                    self.feeds_in_flight.retain(|in_flight| in_flight != &id);
                    match feeds.iter().find(|feed| feed.id == id) {
                        Some(feed) if feed.url == url => {
                            let snapshot = data.feeds.entry(id.clone()).or_default();
                            accept(
                                &format!("feed:{id}"),
                                result,
                                snapshot,
                                &mut self.retries,
                                now,
                            );
                        }
                        Some(_) => {
                            self.retries.remove(&format!("feed:{id}"));
                        }
                        None => {
                            data.feeds.remove(&id);
                            self.loaded_feeds.remove(&id);
                            self.retries.remove(&format!("feed:{id}"));
                            remove_feed_cache(&self.cache_dir, &id);
                        }
                    }
                }
            }
        }
        if !active {
            return changed;
        }

        schedule(
            "gold",
            &mut data.gold,
            data::GOLD_TTL,
            refresh_all,
            &mut self.retries,
            || self.jobs.send(Job::Gold).is_ok(),
            now,
        );
        schedule(
            "fuel",
            &mut data.fuel,
            data::FUEL_TTL,
            refresh_all,
            &mut self.retries,
            || self.jobs.send(Job::Fuel).is_ok(),
            now,
        );
        schedule(
            "fx",
            &mut data.fx,
            data::FX_TTL,
            refresh_all,
            &mut self.retries,
            || self.jobs.send(Job::Fx).is_ok(),
            now,
        );
        schedule(
            "stocks",
            &mut data.stocks,
            data::stock_ttl(now),
            refresh_all,
            &mut self.retries,
            || {
                let symbols = clean_watchlist(watchlist);
                !symbols.is_empty() && self.jobs.send(Job::Stocks(symbols)).is_ok()
            },
            now,
        );
        for feed in feeds.iter().filter(|feed| feed.enabled) {
            let snapshot = data.feeds.entry(feed.id.clone()).or_default();
            if self.loaded_feeds.insert(feed.id.clone())
                && let Some(cache) = load_feed_cache(&self.cache_dir, &feed.id, &feed.url)
            {
                snapshot.cached = Some(Cached {
                    value: cache.items,
                    fetched_at: cache.fetched_at,
                    source: cache.source,
                });
            }
            // News feeds honour the Home module period; the market refresh
            // button forces everything, while the news button forces only News.
            let news = feed.group == FeedGroup::News;
            let force = refresh_all || (refresh_news && news);
            let ttl = if news {
                Duration::from_secs(news_interval_seconds.max(60))
            } else {
                Duration::from_secs(20 * 60)
            };
            schedule(
                &format!("feed:{}", feed.id),
                snapshot,
                ttl,
                force,
                &mut self.retries,
                || {
                    if self.feeds_in_flight.contains(&feed.id) {
                        return false;
                    }
                    if self.jobs
                        .send(Job::Feed(feed.clone(), language))
                        .is_ok() {
                        self.feeds_in_flight.push(feed.id.clone());
                        true
                    } else {
                        false
                    }
                },
                now,
            );
        }
        changed
    }
}

fn schedule<T>(
    key: &str,
    snapshot: &mut Snapshot<T>,
    ttl: Duration,
    force: bool,
    retries: &mut HashMap<String, RetryState>,
    send: impl FnOnce() -> bool,
    now: u64,
) {
    if snapshot.loading {
        return;
    }
    if force {
        retries.remove(key);
    } else if let Some(retry) = retries.get(key).copied() {
        if Instant::now() < retry.next_at {
            return;
        }
        if retry.failures >= 3 {
            retries.remove(key);
        }
    }
    let stale = force
        || snapshot
            .cached
            .as_ref()
            .is_none_or(|cache| now.saturating_sub(cache.fetched_at) >= ttl.as_secs());
    if !stale {
        return;
    }
    if send() {
        snapshot.loading = true;
        snapshot.error = None;
    } else {
        let failures = retries.get(key).map_or(0, |retry| retry.failures);
        retries.insert(
            key.to_owned(),
            RetryState {
                failures,
                next_at: Instant::now() + FIRST_RETRY,
            },
        );
    }
}

fn accept<T>(
    key: &str,
    result: Result<Vec<T>, String>,
    snapshot: &mut Snapshot<Vec<T>>,
    retries: &mut HashMap<String, RetryState>,
    now: u64,
) where
    T: Serialize + DeserializeOwned,
{
    snapshot.loading = false;
    match result {
        Ok(value) if !value.is_empty() => {
            let source = source_for(key);
            snapshot.cached = Some(Cached {
                value,
                fetched_at: now,
                source: source.into(),
            });
            snapshot.error = None;
            retries.remove(key);
        }
        Ok(_) => {
            snapshot.error = Some("The service returned no usable data".into());
            record_failure(key, retries, now);
        }
        Err(error) => {
            snapshot.error = Some(error);
            record_failure(key, retries, now);
        }
    }
}

fn record_failure(key: &str, retries: &mut HashMap<String, RetryState>, now: u64) {
    let failures = retries
        .get(key)
        .map_or(1, |retry| retry.failures.saturating_add(1));
    let delay = match failures {
        1 => FIRST_RETRY,
        2 => SECOND_RETRY,
        _ => normal_ttl(key, now),
    };
    retries.insert(
        key.to_owned(),
        RetryState {
            failures,
            next_at: Instant::now() + delay,
        },
    );
}

fn normal_ttl(key: &str, now: u64) -> Duration {
    if key.starts_with("feed:") {
        Duration::from_secs(20 * 60)
    } else {
        match key {
            "gold" => data::GOLD_TTL,
            "fuel" => data::FUEL_TTL,
            "fx" => data::FX_TTL,
            "stocks" => data::stock_ttl(now),
            _ => Duration::from_secs(20 * 60),
        }
    }
}

fn source_for(key: &str) -> &'static str {
    if key.starts_with("feed:") {
        "RSS"
    } else {
        match key {
            "gold" => "vang.today",
            "fuel" => "xangdau.nhatkhanhtech.com",
            "fx" => "Vietcombank / ER-API",
            "stocks" => "Yahoo Finance",
            _ => "unknown",
        }
    }
}

fn execute(agent: &ureq::Agent, job: Job, cache_dir: &Path) -> Completion {
    match job {
        Job::Gold => Completion::Gold(
            fetch_json(agent, "https://www.vang.today/api/prices")
                .and_then(|value| data::parse_gold(&value)),
        ),
        Job::Fuel => Completion::Fuel(fetch_fuel(agent)),
        Job::Fx => Completion::Fx(fetch_fx(agent)),
        Job::Stocks(symbols) => Completion::Stocks(fetch_stocks(agent, &symbols)),
        Job::Feed(feed, language) => {
            let id = feed.id.clone();
            let url = feed.url.clone();
            let result = fetch_feed(agent, &feed, cache_dir, &language);
            Completion::Feed(id, url, result)
        }
    }
}

fn fetch_fuel(agent: &ureq::Agent) -> Result<Vec<FuelPrice>, String> {
    let url = "https://xangdau.nhatkhanhtech.com/api/fuel-prices";
    fetch_json(agent, url).and_then(|value| data::parse_fuel(&value))
}

fn fetch_fx(agent: &ureq::Agent) -> Result<Vec<FxRate>, String> {
    let url = "https://portal.vietcombank.com.vn/Usercontrols/TVPortal.TyGia/pXML.aspx?b=68";
    match fetch_bytes(agent, url, "application/xml, text/xml") {
        Ok(bytes) => {
            let xml = String::from_utf8(bytes)
                .map_err(|_| "Vietcombank exchange-rate response is not UTF-8")?;
            if let Ok(rates) = data::parse_fx_xml(&xml) {
                return Ok(rates);
            }
        }
        Err(_) => {}
    }
    fetch_json(agent, "https://open.er-api.com/v6/latest/USD")
        .and_then(|value| data::parse_fx_fallback(&value))
}

fn fetch_stocks(agent: &ureq::Agent, symbols: &[String]) -> Result<Vec<StockQuote>, String> {
    let mut quotes = Vec::new();
    let mut errors = Vec::new();
    for symbol in symbols {
        let ticker = format!("{}.VN", symbol.to_ascii_uppercase());
        let url = format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{ticker}?range=5d&interval=1d"
        );
        match fetch_json(agent, &url).and_then(|value| data::parse_yahoo_stock(symbol, &value)) {
            Ok(quote) => quotes.push(quote),
            Err(error) => errors.push(error),
        }
    }
    if quotes.is_empty() {
        Err(errors
            .first()
            .cloned()
            .unwrap_or_else(|| "No stock quotes are available".into()))
    } else {
        Ok(quotes)
    }
}

fn fetch_feed(agent: &ureq::Agent, feed: &Feed, cache_dir: &Path, language: &crate::i18n::Language) -> Result<Vec<Item>, String> {
    if !feed.url.starts_with("https://") {
        return Err("RSS feeds must use HTTPS".into());
    }
    let bytes = fetch_limited(
        agent,
        &feed.url,
        "application/rss+xml, application/atom+xml, application/xml, text/xml",
        rss::MAX_FEED_BYTES,
    )?;
    let xml = String::from_utf8(bytes).map_err(|_| "RSS feed is not valid UTF-8")?;
    let mut items = rss::parse_feed(&xml)?;
    let mut thumbnails = rss::ThumbnailCache::new(cache_dir.join("thumbnails"));
    // Two default feeds need 24 each to cover the 48-item Home module.
    let limit = if feed.group == FeedGroup::News {
        24
    } else {
        12
    };
    for item in items.iter_mut().take(limit) {
        let Some(url) = item
            .thumbnail
            .as_deref()
            .filter(|url| url.starts_with("https://"))
        else {
            continue;
        };
        if let Some(path) = thumbnails.get(url) {
            item.cached_thumbnail = Some(path.to_string_lossy().into_owned());
            continue;
        }
        if let Ok(bytes) = fetch_limited(agent, url, "image/*", rss::MAX_IMAGE_BYTES)
            && let Ok(path) = thumbnails.put(url, &bytes)
        {
            item.cached_thumbnail = Some(path.to_string_lossy().into_owned());
        }
    }
    // Fallback: any item still without an image gets a Bing thumbnail built
    // from its headline (and topic keyword when the item carries one). RSS
    // items have no tag field here, so the keyword is left empty.
    for item in items.iter_mut().take(limit) {
        if item.cached_thumbnail.is_some() {
            continue;
        }
        let url = rss::bing_thumb_url(*language, "", &item.title);
        if let Some(path) = thumbnails.get(&url) {
            item.cached_thumbnail = Some(path.to_string_lossy().into_owned());
            continue;
        }
        if let Ok(bytes) = fetch_limited(agent, &url, "image/*", rss::MAX_IMAGE_BYTES)
            && let Ok(path) = thumbnails.put(&url, &bytes)
        {
            item.cached_thumbnail = Some(path.to_string_lossy().into_owned());
        }
    }
    Ok(items)
}

fn fetch_json(agent: &ureq::Agent, url: &str) -> Result<serde_json::Value, String> {
    let bytes = fetch_bytes(agent, url, "application/json")?;
    serde_json::from_slice(&bytes).map_err(|_| "Data service returned invalid JSON".into())
}

fn fetch_bytes(agent: &ureq::Agent, url: &str, accept: &str) -> Result<Vec<u8>, String> {
    fetch_limited(agent, url, accept, RESPONSE_LIMIT)
}

fn fetch_limited(
    agent: &ureq::Agent,
    url: &str,
    accept: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let mut response = agent
        .get(url)
        .header("Accept", accept)
        .header("User-Agent", "LumaNative/1.0")
        .call()
        .map_err(|_| "Data service is unavailable".to_owned())?;
    if !response.status().is_success() {
        return Err(format!("Data service returned HTTP {}", response.status()));
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Data service response could not be read".to_owned())?;
    if bytes.len() > limit {
        return Err("Data service response exceeds the size limit".into());
    }
    Ok(bytes)
}

fn persist_completion(cache_dir: &Path, completion: &Completion) -> Result<(), String> {
    match completion {
        Completion::Gold(Ok(value)) => persist(cache_dir, "gold", value),
        Completion::Fuel(Ok(value)) => persist(cache_dir, "fuel", value),
        Completion::Fx(Ok(value)) => persist(cache_dir, "fx", value),
        Completion::Stocks(Ok(value)) => persist(cache_dir, "stocks", value),
        Completion::Feed(id, url, Ok(items)) => {
            let cache = FeedCache {
                items: items.clone(),
                fetched_at: now_unix(),
                source: "RSS".into(),
                feed_url: url.clone(),
            };
            let filename = format!("rss-{}.json", safe_key(id));
            save_cache(cache_dir, &filename, &cache)
        }
        _ => Ok(()),
    }
}

fn persist<T: Serialize>(cache_dir: &Path, name: &str, value: &T) -> Result<(), String> {
    let cached = Cached {
        value,
        fetched_at: now_unix(),
        source: source_for(name).into(),
    };
    save_cache(cache_dir, &format!("{name}.json"), &cached)
}

fn save_cache<T: Serialize>(directory: &Path, name: &str, value: &T) -> Result<(), String> {
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let path = directory.join(name);
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    fs::rename(&temporary, &path).map_err(|error| error.to_string())
}

fn load_cache<T: DeserializeOwned>(path: &Path) -> Option<Cached<T>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(RESPONSE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > RESPONSE_LIMIT {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn load_feed_cache(directory: &Path, id: &str, feed_url: &str) -> Option<FeedCache> {
    let path = directory.join(format!("rss-{}.json", safe_key(id)));
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(RESPONSE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > RESPONSE_LIMIT {
        return None;
    }

    let cache: FeedCache = serde_json::from_slice(&bytes).ok()?;
    (cache.feed_url == feed_url).then_some(cache)
}

fn remove_feed_cache(directory: &Path, id: &str) {
    let path = directory.join(format!("rss-{}.json", safe_key(id)));
    if let Err(error) = fs::remove_file(path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("Could not remove RSS cache for {id}: {error}");
    }
}

fn safe_key(value: &str) -> String {
    let digest = sha2::Sha256::digest(value.as_bytes());
    hex::encode(digest)
}

fn clean_watchlist(symbols: &[String]) -> Vec<String> {
    let mut output = Vec::new();
    for symbol in symbols {
        let symbol = symbol.trim().to_ascii_uppercase();
        if (2..=6).contains(&symbol.len())
            && symbol.bytes().all(|byte| byte.is_ascii_alphanumeric())
            && !output.contains(&symbol)
        {
            output.push(symbol);
        }
        if output.len() == 10 {
            break;
        }
    }
    output
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}
