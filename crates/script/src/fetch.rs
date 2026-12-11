//! The web addresses a script reads (`http.get`): fetched in a thread of their own, so that a call
//! of the script never waits for the network. The script gets the last answer of each.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::Want;

/// Addresses one script reads at most.
pub const MAX_ADDRESSES: usize = 8;
/// The most of an answer that is read.
pub const MAX_BYTES: u64 = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(10);
/// An address the script has not read for so long is no longer fetched.
const FORGOTTEN: Duration = Duration::from_secs(600);
const EVERY_MIN_S: u32 = 5;
const EVERY_MAX_S: u32 = 86_400;

#[derive(Debug, Clone)]
struct Answer {
    /// the HTTP status, 0 when none came
    status: u16,
    text: String,
    error: Option<String>,
    at: Instant,
}

struct Address {
    every: Duration,
    headers: Vec<(String, String)>,
    /// when the script read it last
    read_at: Instant,
    /// when it is fetched next
    due: Instant,
}

#[derive(Default)]
struct Shared {
    addresses: BTreeMap<String, Address>,
    answers: BTreeMap<String, Answer>,
    /// an answer changed since the script was told last
    changed: bool,
    thread: bool,
}

/// The addresses of one script and their answers. Its thread starts with the first address and
/// ends when the fetcher is dropped.
#[derive(Clone, Default)]
pub struct Fetcher {
    shared: Arc<Mutex<Shared>>,
}

fn lock(m: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Fetcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// What one call of the script read: a new address is fetched at once, the others when due.
    /// Says what is refused.
    pub fn want(&self, wanted: &[Want], now: Instant) -> Vec<String> {
        let mut refused = Vec::new();
        let mut guard = lock(&self.shared);
        let sh = &mut *guard;
        for w in wanted {
            let url = w.url.trim();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                refused.push(format!("http.get: {url} is no http:// or https:// address"));
                continue;
            }
            let every = Duration::from_secs(u64::from(w.every_s.clamp(EVERY_MIN_S, EVERY_MAX_S)));
            let full = sh.addresses.len() >= MAX_ADDRESSES;
            match sh.addresses.get_mut(url) {
                Some(a) => {
                    a.read_at = now;
                    if a.every != every || a.headers != w.headers {
                        a.due = a.due.min(now + every);
                        a.every = every;
                        a.headers = w.headers.clone();
                    }
                }
                None if full => refused.push(format!("http.get: {url} is not read, a script reads at most {MAX_ADDRESSES} addresses")),
                None => {
                    sh.addresses.insert(url.to_string(), Address { every, headers: w.headers.clone(), read_at: now, due: now });
                }
            }
        }
        if !sh.addresses.is_empty() && !sh.thread {
            sh.thread = true;
            spawn(Arc::downgrade(&self.shared));
        }
        refused
    }

    /// The last answer of each address, as the script gets it: `{ status, ok, text, error, age_s }`.
    pub fn answers(&self, now: Instant) -> Value {
        let sh = lock(&self.shared);
        Value::Object(
            sh.answers
                .iter()
                .map(|(url, a)| {
                    let ok = a.error.is_none() && (200..300).contains(&a.status);
                    (url.clone(), json!({ "status": a.status, "ok": ok, "text": a.text, "error": a.error, "age_s": now.saturating_duration_since(a.at).as_secs() }))
                })
                .collect(),
        )
    }

    /// Whether an answer changed since this was asked last.
    pub fn take_changed(&self) -> bool {
        std::mem::take(&mut lock(&self.shared).changed)
    }

    /// The addresses read now and how each answered last: (address, HTTP status or 0, error).
    pub fn report(&self) -> Vec<(String, u16, Option<String>)> {
        let sh = lock(&self.shared);
        sh.addresses.keys().map(|url| sh.answers.get(url).map(|a| (url.clone(), a.status, a.error.clone())).unwrap_or((url.clone(), 0, None))).collect()
    }
}

/// The addresses of one call read at once (to try a script out): the answers as the script gets
/// them, and how each answered (address, HTTP status or 0, error).
pub fn fetch_now(wanted: &[Want]) -> (Value, Vec<(String, u16, Option<String>)>) {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(5)).build();
    let mut answers = serde_json::Map::new();
    let mut report = Vec::new();
    for w in wanted.iter().filter(|w| w.url.starts_with("http://") || w.url.starts_with("https://")).take(MAX_ADDRESSES) {
        let (status, text, error) = fetch(&agent, &w.url, &w.headers);
        let ok = error.is_none() && (200..300).contains(&status);
        answers.insert(w.url.clone(), json!({ "status": status, "ok": ok, "text": text, "error": error, "age_s": 0 }));
        report.push((w.url.clone(), status, error));
    }
    (Value::Object(answers), report)
}

fn spawn(shared: Weak<Mutex<Shared>>) {
    let agent = ureq::AgentBuilder::new().timeout(TIMEOUT).build();
    let _ = std::thread::Builder::new().name("script-http".into()).spawn(move || loop {
        let Some(sh) = shared.upgrade() else { return };
        let now = Instant::now();
        let job = {
            let mut guard = lock(&sh);
            let g = &mut *guard;
            // what the script no longer reads goes, with its answer
            g.addresses.retain(|_, a| now.saturating_duration_since(a.read_at) < FORGOTTEN);
            let addresses = &g.addresses;
            g.answers.retain(|url, _| addresses.contains_key(url));
            g.addresses.iter_mut().filter(|(_, a)| a.due <= now).min_by_key(|(_, a)| a.due).map(|(url, a)| {
                a.due = now + a.every;
                (url.clone(), a.headers.clone())
            })
        };
        drop(sh);
        let Some((url, headers)) = job else {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        };
        let (status, text, error) = fetch(&agent, &url, &headers);
        let Some(sh) = shared.upgrade() else { return };
        let mut g = lock(&sh);
        if !g.addresses.contains_key(&url) {
            continue;
        }
        let same = g.answers.get(&url).is_some_and(|a| a.status == status && a.text == text && a.error == error);
        g.changed |= !same;
        g.answers.insert(url, Answer { status, text, error, at: Instant::now() });
    });
}

/// One GET: (status, body, error). A body is read up to `MAX_BYTES`.
fn fetch(agent: &ureq::Agent, url: &str, headers: &[(String, String)]) -> (u16, String, Option<String>) {
    let mut req = agent.get(url).set("User-Agent", "DABforge");
    for (k, v) in headers {
        req = req.set(k, v);
    }
    let body = |r: ureq::Response| {
        let mut buf = Vec::new();
        let _ = r.into_reader().take(MAX_BYTES).read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    };
    match req.call() {
        Ok(r) => (r.status(), body(r), None),
        Err(ureq::Error::Status(code, r)) => (code, body(r), Some(format!("HTTP {code}"))),
        // the address is the script's own: said without it (it may hold a login)
        Err(e) => {
            let e = e.to_string();
            (0, String::new(), Some(e.strip_prefix(&format!("{url}: ")).unwrap_or(&e).to_string()))
        }
    }
}
