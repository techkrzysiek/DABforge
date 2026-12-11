//! What one encoder output sends as PAD: the label (song title with DL Plus, other texts in rotation
//! with the DL Plus "stop"), the slide (cover card, notices, station slide). The rules:
//! a new song shows its title at once and holds it, a notice never cuts in during the first
//! seconds of a song, jingles without an artist do not change the slide.

pub mod covers;
pub mod journaline;
pub mod nowplaying;
pub mod radiodns;
pub mod spi;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

use dabforge_config::{Dls, Sls};
use dabforge_pad::dls::content;
use dabforge_pad::{Label, PadEncoder, Slide, SlideParams};
use dabforge_script::{Cron, Engine, Fetcher, When};
use dabforge_sls::{Assets, Style};
use parking_lot::Mutex;
use serde_json::{json, Value};

pub use nowplaying::{Item, PushSlot, Source, Upcoming, UpcomingSlot};

/// What the output sends now (for the web UI).
#[derive(Debug, Clone, Default)]
pub struct Status {
    pub item: Option<Item>,
    pub label: String,
    pub label_running: bool,
    /// "song", "notice", "station", "silence" or ""
    pub slide_kind: String,
    pub slide: Option<Arc<Vec<u8>>>,
    pub cover_found: bool,
    /// the cover of the current song (for previews in the slide editor)
    pub cover: Option<Arc<image::RgbImage>>,
    /// why the station's own text does not come (its address does not answer)
    pub error: Option<String>,
    /// the texts read from `dls.texts_file` now (they take turns with the texts of the config)
    pub file_texts: Vec<String>,
    /// labels sent (unix seconds, text), newest last, at most 200
    pub label_history: std::collections::VecDeque<(u64, String)>,
    /// slides sent (unix seconds, kind, JPEG), newest last, at most 30
    pub slide_history: std::collections::VecDeque<(u64, String, Arc<Vec<u8>>)>,
    /// the song the playout says comes next, and how far its slide is: "waiting" (to be sent),
    /// "sending", "ready" (all of it but its end went out: it shows when the song starts)
    pub next_slide: Option<(Item, &'static str)>,
    /// seconds from the start of a song at the playout to its start on air (measured)
    pub air_after_s: Option<f32>,
    /// the last slide sent ahead was whole so many seconds before its song started (negative: after)
    pub ahead_s: Option<f32>,
    /// why the station's script gives no text now (the text made here goes out then)
    pub script_error: Option<String>,
    /// what the script wrote with console.log and what it was refused, newest last, at most 50
    pub script_log: std::collections::VecDeque<String>,
    /// the addresses the script reads and how each answered last (address, HTTP status or 0, error)
    pub script_reads: Vec<(String, u16, Option<String>)>,
    /// when the script asked to be called besides the changes ("every 5 s", "cron 0 * * * *")
    pub script_plan: Vec<String>,
    /// what a script would be told now (`ctx`), for trying one out in the web UI; once a second
    pub ctx: Option<Value>,
}

/// A slide sent ahead of its song is whole about so many seconds before the song starts.
const AHEAD_MARGIN_S: f32 = 4.0;
/// A song the playout said comes next and that did not start so long after its time is given up.
const NEXT_GIVE_UP: Duration = Duration::from_secs(30);
/// A song said to come next is on its way to the air this long before its time at the playout.
const IN_FLIGHT: Duration = Duration::from_secs(5);

/// The station's script (`dls.script`) as it runs.
struct Script {
    source: String,
    /// started at its first call, from the programme's own thread
    engine: Option<Engine>,
    started: bool,
    fetcher: Fetcher,
    /// the texts it gave last, each with how long it stays; None: the text made here goes out
    texts: Option<Vec<(Label, Option<u32>)>>,
    /// the next song it was told of last: a change calls it again
    next_seen: Option<(String, String)>,
    /// a call every so often, as it asked (`schedule.every`), and when the next one is
    every: Option<Duration>,
    every_next: Instant,
    /// its cron lines as it gave them (line, name), and those read
    cron_specs: Vec<(String, String)>,
    cron: Vec<(Cron, String, String)>,
    /// the local minute its cron lines were looked at last
    cron_minute: Option<(i32, i32, i32, i32)>,
}

impl Script {
    fn new(source: String) -> Script {
        Script {
            source,
            engine: None,
            started: false,
            fetcher: Fetcher::new(),
            texts: None,
            next_seen: None,
            every: None,
            every_next: Instant::now(),
            cron_specs: Vec::new(),
            cron: Vec::new(),
            cron_minute: None,
        }
    }

    /// The names of its cron jobs due in this minute; each minute once, not the one it started in.
    fn cron_due(&mut self, when: When, minute: (i32, i32, i32, i32)) -> Vec<String> {
        if self.cron_minute == Some(minute) {
            return Vec::new();
        }
        let first = self.cron_minute.replace(minute).is_none();
        if first {
            return Vec::new();
        }
        self.cron.iter().filter(|(c, _, _)| c.matches(&when)).map(|(_, _, name)| name.clone()).collect()
    }

    /// What it asks for after a call: a call every so often, cron jobs. Says what does not read.
    fn plan(&mut self, schedule: &dabforge_script::Schedule, now: Instant) -> Vec<String> {
        let every = (schedule.every_s > 0.0).then(|| Duration::from_secs_f64(schedule.every_s.clamp(1.0, 86_400.0)));
        if every != self.every {
            self.every = every;
            self.every_next = now + every.unwrap_or_default();
        }
        let mut refused = Vec::new();
        if schedule.cron != self.cron_specs {
            self.cron_specs = schedule.cron.clone();
            self.cron.clear();
            for (spec, name) in schedule.cron.iter().take(20) {
                match Cron::parse(spec) {
                    Ok(c) => self.cron.push((c, spec.clone(), name.clone())),
                    Err(e) => refused.push(format!("schedule.cron: {e}")),
                }
            }
        }
        refused
    }

    /// What it asks for, in words (for the web UI).
    fn plan_text(&self) -> Vec<String> {
        let every = self.every.map(|e| format!("every {} s", e.as_secs_f64()));
        let cron = self.cron.iter().map(|(_, spec, name)| if name == spec { format!("cron {spec}") } else { format!("cron {spec} ({name})") });
        every.into_iter().chain(cron).collect()
    }
}

/// Actions pushed for the script of a station (`POST /api/nowplaying/<source>/action`): every
/// output of the station takes each one once, by its number.
#[derive(Debug, Default)]
pub struct Actions {
    last: u64,
    list: std::collections::VecDeque<(u64, Value)>,
}

pub type ActionSlot = Arc<Mutex<Actions>>;

impl Actions {
    pub fn push(&mut self, action: Value) {
        self.last += 1;
        self.list.push_back((self.last, action));
        while self.list.len() > 20 {
            self.list.pop_front();
        }
    }

    fn after(&self, seen: u64) -> Vec<(u64, Value)> {
        self.list.iter().filter(|(n, _)| *n > seen).cloned().collect()
    }
}

/// The names a script gives the parts of its text (`tags: { host: "Anna" }`), and their DL Plus
/// content types.
const TAGS: [(&str, u8); 12] = [
    ("artist", content::ITEM_ARTIST),
    ("title", content::ITEM_TITLE),
    ("album", content::ITEM_ALBUM),
    ("station", content::STATIONNAME_LONG),
    ("station_short", content::STATIONNAME_SHORT),
    ("programme", content::PROGRAMME_NOW),
    ("host", content::PROGRAMME_HOST),
    ("url", content::INFO_URL),
    ("phone", content::PHONE_HOTLINE),
    ("studio_phone", content::PHONE_STUDIO),
    ("sms", content::SMS_STUDIO),
    ("email", content::EMAIL_HOTLINE),
];

fn tag_type(name: &str) -> Option<u8> {
    TAGS.iter().find(|(n, _)| *n == name).map(|(_, ct)| *ct)
}

fn tag_name(content_type: u8) -> &'static str {
    TAGS.iter().find(|(_, ct)| *ct == content_type).map(|(n, _)| *n).unwrap_or("other")
}

/// The texts of what a script returned: a text, a list of them (`"text"` or `{ text, hold_s,
/// tags }`), or null for the text made here. `song`: the song playing, tagged where a text names it.
fn script_texts_of(out: &Value, song: Option<&Item>, dl_plus: bool, toggle: bool) -> Option<Vec<(Label, Option<u32>)>> {
    let one = |v: &Value| -> Option<(Label, Option<u32>)> {
        let (text, stays, tags) = match v {
            Value::Null => return None,
            Value::String(s) => (s.clone(), None, None),
            Value::Object(o) => (
                match o.get("text") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                },
                o.get("hold_s").and_then(Value::as_f64).map(|s| s.clamp(2.0, 3600.0) as u32),
                o.get("tags"),
            ),
            other => (other.to_string(), None, None),
        };
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then(|| (script_label(&text, tags, song, dl_plus, toggle), stays))
    };
    match out {
        Value::Null => None,
        Value::Array(a) => Some(a.iter().filter_map(one).collect()),
        v => Some(one(v).into_iter().collect()),
    }
}

/// A text of a script with its DL Plus tags: what `tags` names (`{ host: "Anna" }` tags "Anna" in
/// the text), and the artist and the title of the song playing where the text names them
/// (`tags: false`: none).
fn script_label(text: &str, tags: Option<&Value>, song: Option<&Item>, dl_plus: bool, toggle: bool) -> Label {
    if !dl_plus {
        return Label::text(text);
    }
    let mut found = Vec::new();
    if let Some(Value::Object(o)) = tags {
        for (name, value) in o {
            if let (Some(ct), Some(value)) = (tag_type(name), value.as_str()) {
                place_tag(&mut found, text, value, ct);
            }
        }
    }
    if let Some(i) = song.filter(|i| i.is_song() && tags != Some(&Value::Bool(false))) {
        for (value, ct) in [(&i.artist, content::ITEM_ARTIST), (&i.title, content::ITEM_TITLE)] {
            if !found.iter().any(|(_, _, c)| *c == ct) {
                place_tag(&mut found, text, value, ct);
            }
        }
    }
    found.sort_unstable();
    let running = found.iter().any(|(_, _, c)| matches!(*c, content::ITEM_ARTIST | content::ITEM_TITLE | content::ITEM_ALBUM));
    let mut parts: Vec<(&str, Option<u8>)> = Vec::new();
    let mut at = 0;
    for (start, end, ct) in &found {
        parts.push((&text[at..*start], None));
        parts.push((&text[*start..*end], Some(*ct)));
        at = *end;
    }
    parts.push((&text[at..], None));
    Label::from_parts(&parts, toggle, running)
}

/// What a script is told when it is tried out with no station running: a song, the one after it,
/// the time.
pub fn sample_ctx() -> Value {
    let tm = local_tm();
    json!({
        "song": { "artist": "An Artist", "title": "A Song", "duration_s": 215, "playing_s": 40, "cover_url": null },
        "item": { "artist": "An Artist", "title": "A Song", "duration_s": 215, "playing_s": 40, "cover_url": null },
        "next": { "artist": "Another Artist", "title": "Another Song", "in_s": 175.0 },
        "recent": [{ "artist": "Someone", "title": "Before" }],
        "station": { "name": "Radio One", "short": "One", "text": null },
        "vars": { "station": "Radio One", "station_short": "One", "channel": "11C" },
        "texts": [],
        "url_text": null,
        "silent_s": 0,
        "time": time_of(&tm),
    })
}

fn time_of(tm: &libc::tm) -> Value {
    json!({
        "hour": tm.tm_hour, "minute": tm.tm_min, "second": tm.tm_sec,
        "weekday": if tm.tm_wday == 0 { 7 } else { tm.tm_wday },
        "day": tm.tm_mday, "month": tm.tm_mon + 1, "year": tm.tm_year + 1900,
        "clock": format!("{:02}:{:02}", tm.tm_hour, tm.tm_min),
        "date": format!("{:02}.{:02}.{}", tm.tm_mday, tm.tm_mon + 1, tm.tm_year + 1900),
    })
}

/// A script tried out on `ctx` (what a station's programme would tell it now, else
/// `sample_ctx`), for the web UI: the texts as radios get them, with their tags, and the log,
/// the error, what it asks for, what it read. The addresses it reads are read at once, and it is
/// called again with their answers.
pub fn try_script(source: &str, mut ctx: Value, event: &str, more: Value, dl_plus: bool) -> Value {
    if let Value::Object(c) = &mut ctx {
        c.insert("event".into(), json!(event));
        if let Value::Object(m) = more {
            c.extend(m);
        }
    }
    let sandbox = match dabforge_script::Sandbox::load(source) {
        Ok(s) => s,
        Err(e) => return json!({ "error": e, "ctx": ctx }),
    };
    let mut reply = sandbox.call("dls", &ctx, &json!({}));
    let mut reads = Vec::new();
    if reply.error.is_none() && !reply.wanted.is_empty() {
        let (answers, report) = dabforge_script::fetch_now(&reply.wanted);
        reads = report;
        let mut log = std::mem::take(&mut reply.log);
        reply = sandbox.call("dls", &ctx, &answers);
        log.append(&mut reply.log);
        reply.log = log;
    }
    let song = ctx.get("song").filter(|s| s.is_object()).map(|s| Item {
        artist: s["artist"].as_str().unwrap_or_default().into(),
        title: s["title"].as_str().unwrap_or_default().into(),
        ..Default::default()
    });
    let texts = if reply.error.is_none() { script_texts_of(&reply.out, song.as_ref(), dl_plus, false) } else { None };
    let texts = texts.map(|t| {
        t.iter()
            .map(|(l, stays)| {
                let ebu = dabforge_pad::charset::to_ebu_latin(&l.text);
                let max = dabforge_pad::dls::MAX_LEN;
                let tags: Vec<Value> = l.tags.iter().map(|t| json!({ "kind": tag_name(t.content_type), "text": l.text.chars().skip(usize::from(t.start)).take(usize::from(t.length_marker) + 1).collect::<String>() })).collect();
                json!({ "text": l.text, "onAir": dabforge_pad::charset::from_ebu_latin(&ebu[..ebu.len().min(max)]), "bytes": ebu.len(), "cut": ebu.len() > max, "holdS": stays, "song": l.item_running, "tags": tags })
            })
            .collect::<Vec<_>>()
    });
    let mut plan = Script::new(String::new());
    let refused = reply.schedule.as_ref().map(|s| plan.plan(s, Instant::now())).unwrap_or_default();
    let mut log = reply.log;
    log.extend(refused);
    json!({
        "texts": texts,
        "error": reply.error,
        "log": log,
        "plan": plan.plan_text(),
        "reads": reads.iter().map(|(url, status, error)| json!({ "url": url, "status": status, "error": error })).collect::<Vec<_>>(),
        "ctx": ctx,
    })
}

/// Places a DL Plus tag on the first `value` in `text` that no tag holds yet (at most four).
fn place_tag(found: &mut Vec<(usize, usize, u8)>, text: &str, value: &str, content_type: u8) {
    if value.is_empty() || found.len() >= 4 {
        return;
    }
    if let Some(start) = text.find(value) {
        let end = start + value.len();
        if !found.iter().any(|(s, e, _)| start < *e && *s < end) {
            found.push((start, end, content_type));
        }
    }
}

/// The slide of the song that comes next.
struct NextSlide {
    item: Item,
    /// when it starts at the playout
    at: Instant,
    jpeg: Option<Vec<u8>>,
    /// it went to the PAD encoder, held back for its end
    held: bool,
    /// all of it but its end went out
    ready_at: Option<Instant>,
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The clean-ups of `Dls::filters` on one name.
pub fn filter_text(s: &str, filters: &[String]) -> String {
    let mut t = s.to_string();
    let has = |f: &str| filters.iter().any(|x| x == f);
    let cut = |t: &mut String, words: &[&str]| {
        for w in words {
            for (open, close) in [("(", ")"), ("[", "]")] {
                let pat = format!("{open}{w}{close}").to_lowercase();
                while let Some(i) = t.to_lowercase().find(&pat) {
                    t.replace_range(i..i + pat.len(), "");
                }
            }
        }
    };
    if has("explicit") {
        cut(&mut t, &["explicit", "clean"]);
    }
    if has("radio_edit") {
        cut(&mut t, &["radio edit", "radio version", "original mix", "single version"]);
    }
    if has("caps") && t.chars().any(|c| c.is_alphabetic()) && !t.chars().any(|c| c.is_lowercase()) {
        t = t
            .split(' ')
            .map(|w| {
                let mut c = w.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn read_texts(path: &str) -> Vec<String> {
    std::fs::read_to_string(path).map(|t| dabforge_config::texts_of_file(&t)).unwrap_or_default()
}

pub struct Programme {
    /// the variables of the station on its mux, for texts that come while it runs
    vars: std::collections::BTreeMap<String, String>,
    dls: Dls,
    sls: Option<Sls>,
    style: Style,
    assets: Assets,
    covers: covers::Covers,
    pad: Arc<Mutex<PadEncoder>>,
    /// audio frames a second, each carrying the PAD: how fast slides go out
    pad_frames: f32,
    source: Option<Source>,
    pub status: Arc<Mutex<Status>>,
    item: Option<Item>,
    item_since: Instant,
    item_toggle: bool,
    texts: Vec<String>,
    texts_modified: Option<SystemTime>,
    rotation: usize,
    next_rotate: Instant,
    hold_until: Instant,
    notice_next: Instant,
    notice_until: Option<Instant>,
    song_slide: Option<Vec<u8>>,
    /// covers of the songs before this one (the latest first), for looks that show them
    recent: std::collections::VecDeque<image::RgbImage>,
    /// which notice comes next
    notice_turn: usize,
    /// the minute the clock look was drawn for
    clock_minute: Option<String>,
    /// the song is read out of the station's own text
    titles_from_text: bool,
    /// text from the station's own generator (dls.url or dls.file), kept by its thread
    url_text: Option<Arc<Mutex<Option<String>>>>,
    /// why that text does not come, as its thread found
    url_problem: Arc<Mutex<Option<String>>>,
    shown_url_text: Option<String>,
    /// seconds of silence of the source now (set by whoever measures it)
    silent_s: Arc<AtomicU32>,
    was_silent: bool,
    /// the slide of the silence is the one that goes out
    silence_shown: bool,
    /// the song the playout says comes next (pushed): its slide goes ahead, so that it shows
    /// when the song starts
    upcoming: Option<UpcomingSlot>,
    /// what was in it the last time (a change is acted on)
    upcoming_seen: Option<Upcoming>,
    next: Option<NextSlide>,
    /// the song said to come after the one whose slide is on its way
    following: Option<Upcoming>,
    /// the station's script, when it has one
    script: Option<Script>,
    /// the songs before this one, the latest first (for the script)
    past: std::collections::VecDeque<Item>,
    /// actions pushed for the script, and the number of the last one it was called with
    actions: Option<ActionSlot>,
    actions_seen: u64,
    /// when `status.ctx` was written last
    ctx_at: Option<Instant>,
    /// seconds from the start of a song at the playout to its start on air here: measured on the
    /// songs before, else guessed from the delay of the sound
    air_after_s: f32,
    air_after_measured: bool,
}

/// Fetch the station's text every `every`; the last good text stays on a failure. Ends with the
/// programme.
fn spawn_url_text(url: String, every: Duration, slot: Weak<Mutex<Option<String>>>, problem: Arc<Mutex<Option<String>>>) {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).build();
    let mut failing = false;
    let _ = std::thread::Builder::new().name("dls-url".into()).spawn(move || loop {
        let answer = agent.get(&url).call().map_err(|e| e.to_string()).and_then(|r| r.into_string().map_err(|e| e.to_string()));
        *problem.lock() = answer.as_ref().err().map(|e| format!("no answer from {} ({})", dabforge_config::hide_logins(&url), e.rsplit(": ").next().unwrap_or(e)));
        let text = answer.ok().map(|t| t.replace("\\/", "/").replace("\\:", ":").split_whitespace().collect::<Vec<_>>().join(" "));
        let Some(slot) = slot.upgrade() else { return };
        // said once when it stops answering and once when it answers again
        if text.is_none() != failing {
            failing = text.is_none();
            eprintln!("DLS text from {}: {}", dabforge_config::hide_logins(&url), if failing { "no answer, the last text stays" } else { "answers again" });
        }
        match text {
            Some(t) if !t.is_empty() => *slot.lock() = Some(t),
            Some(_) => *slot.lock() = None,
            None => {}
        }
        drop(slot);
        std::thread::sleep(every);
    });
}

/// The station's text from a file: read again when the file changes. Ends with the programme.
fn spawn_file_text(path: String, slot: Weak<Mutex<Option<String>>>) {
    let _ = std::thread::Builder::new().name("dls-file".into()).spawn(move || {
        let mut seen: Option<SystemTime> = None;
        let mut first = true;
        loop {
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let Some(slot) = slot.upgrade() else { return };
            if first || modified != seen {
                first = false;
                seen = modified;
                let text = std::fs::read_to_string(&path).ok().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
                *slot.lock() = text;
            }
            drop(slot);
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// Local time as the slides show it ("14:27", "30.11.2026").
pub fn local_clock() -> (String, String) {
    let tm = local_tm();
    (format!("{:02}:{:02}", tm.tm_hour, tm.tm_min), format!("{:02}.{:02}.{}", tm.tm_mday, tm.tm_mon + 1, tm.tm_year + 1900))
}

/// Local hour (0..23) and day of the week (1 = Monday .. 7 = Sunday).
fn local_hour_weekday() -> (u8, u8) {
    let tm = local_tm();
    (tm.tm_hour as u8, if tm.tm_wday == 0 { 7 } else { tm.tm_wday as u8 })
}

fn local_tm() -> libc::tm {
    let t = SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as libc::time_t;
    // SAFETY: localtime_r fills the struct it is given and keeps no pointer to it
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

impl Programme {
    pub fn new(dls: Option<Dls>, sls: Option<Sls>, source: Option<Source>, pad: Arc<Mutex<PadEncoder>>) -> Self {
        let dls = dls.unwrap_or_default();
        let style = sls.as_ref().map(Style::of).unwrap_or_default();
        let assets = sls.as_ref().map(Assets::load).unwrap_or_default();
        let covers = covers::Covers::new(sls.as_ref().and_then(|s| s.covers.as_deref()).unwrap_or("itunes"));
        let now = Instant::now();
        // the first notice after its time, not at once: the song or the station comes first
        let first_notice = now + Duration::from_secs(u64::from(sls.as_ref().and_then(|s| s.notice_every_s).unwrap_or(180)));
        let url_problem: Arc<Mutex<Option<String>>> = Arc::default();
        let url_text = dls.url.clone().filter(|u| !u.trim().is_empty()).map(|url| {
            let slot = Arc::new(Mutex::new(None));
            spawn_url_text(url, Duration::from_secs(u64::from(dls.url_every_s.unwrap_or(10).max(2))), Arc::downgrade(&slot), url_problem.clone());
            slot
        });
        let url_text = url_text.or_else(|| {
            dls.file.clone().filter(|f| !f.trim().is_empty()).map(|file| {
                let slot = Arc::new(Mutex::new(None));
                spawn_file_text(file, Arc::downgrade(&slot));
                slot
            })
        });
        let script = dls.script.clone().filter(|s| !s.trim().is_empty()).map(Script::new);
        Self {
            vars: Default::default(),
            dls,
            sls,
            style,
            assets,
            covers,
            pad,
            pad_frames: 41.7,
            source,
            status: Arc::default(),
            item: None,
            item_since: now,
            item_toggle: false,
            texts: Vec::new(),
            texts_modified: None,
            rotation: 0,
            next_rotate: now,
            hold_until: now,
            notice_next: first_notice,
            notice_until: None,
            song_slide: None,
            recent: Default::default(),
            notice_turn: 0,
            clock_minute: None,
            titles_from_text: false,
            url_text,
            url_problem,
            shown_url_text: None,
            silent_s: Arc::default(),
            was_silent: false,
            silence_shown: false,
            upcoming: None,
            upcoming_seen: None,
            next: None,
            following: None,
            air_after_s: 0.0,
            air_after_measured: false,
            script,
            past: Default::default(),
            actions: None,
            actions_seen: 0,
            ctx_at: None,
        }
    }

    /// Where the playout says which song comes next and when: its slide is sent ahead so that it
    /// shows when the song starts. `air_after_s`: a first guess of the seconds from the start of a
    /// song at the playout to its start on air (the delay of the sound and the way of the stream);
    /// it is measured on every song that came as said.
    pub fn upcoming(&mut self, slot: UpcomingSlot, air_after_s: f32) {
        self.upcoming = Some(slot);
        self.air_after_s = air_after_s.max(0.0);
    }

    /// Where actions for the station's script are pushed: the ones pushed from now on reach it.
    pub fn actions(&mut self, slot: ActionSlot) {
        self.actions_seen = slot.lock().last;
        self.actions = Some(slot);
    }

    /// What `{channel}` and the other variables stand for in texts that come while the station
    /// runs: the lines of the texts file, the text fetched from an address or read from a file.
    /// The texts of the config come with them replaced.
    pub fn text_vars(&mut self, vars: std::collections::BTreeMap<String, String>) {
        self.vars = vars;
    }

    /// The song for the slides is the one the station's own text names.
    pub fn titles_from_text(&mut self) {
        self.titles_from_text = true;
    }

    /// Where the seconds of silence of the source are written (for `dls.silence_text`).
    pub fn silence(&self) -> Arc<AtomicU32> {
        self.silent_s.clone()
    }

    fn silence_now(&self) -> Option<&str> {
        let t = self.dls.silence_text.as_deref().filter(|t| !t.trim().is_empty())?;
        (self.silent_s.load(Ordering::Relaxed) >= self.dls.silence_after_s.unwrap_or(60)).then_some(t)
    }

    /// Whether the slide of the silence is due: the station has one and has been silent for
    /// its time (the one of the slides, else the one of the text, else a minute).
    fn silence_slide_due(&self) -> bool {
        let Some(s) = self.sls.as_ref().filter(|s| s.silence().is_some()) else { return false };
        self.silent_s.load(Ordering::Relaxed) >= s.silence_after_s.or(self.dls.silence_after_s).unwrap_or(60)
    }

    /// The slide while no song plays: the station's own template when it has one (no song in it, no
    /// "now playing" label, the logo or the record where the cover goes), else the station slide of
    /// its look.
    fn station_slide(&self) -> Vec<u8> {
        let img = match self.sls.as_ref().and_then(|s| s.template.as_ref().map(|t| (s, t))) {
            Some((sls, t)) => {
                let d = dabforge_sls::template::Data { artist: "", title: "", label: "", station: self.dls.station_text.as_deref().unwrap_or(""), lines: &sls.notice_lines };
                dabforge_sls::template::render(t, &self.assets, &d, None)
            }
            None => dabforge_sls::station(&self.style, &self.assets, "", &self.extra(None)),
        };
        self.jpeg(&img)
    }

    /// A slide as it goes out: a JPEG of the quality and size its PAD gives it, no larger than the
    /// station's limit (50 kB without one).
    fn jpeg(&self, img: &image::RgbImage) -> Vec<u8> {
        let aim = dabforge_sls::slide_jpeg(self.pad.lock().pad_len(), self.pad_frames);
        dabforge_sls::encode_jpeg_at(img, self.sls.as_ref().and_then(|s| s.max_bytes).unwrap_or(50_000), aim)
    }

    /// How many audio frames a second carry the PAD (AAC-LC 50, HE-AAC 25, MP2 about 42).
    pub fn pad_frames_per_second(&mut self, frames: f32) {
        self.pad_frames = frames;
    }

    fn prefix(&self) -> String {
        match self.dls.prefix.as_deref().map(str::trim) {
            Some(p) if !p.is_empty() => format!("{p} "),
            _ => String::new(),
        }
    }

    fn song_label(&self, item: &Item) -> Label {
        let prefix = self.prefix();
        if !self.dls.dl_plus {
            return Label::text(if item.is_song() { format!("{prefix}{} - {}", item.artist, item.title) } else { item.title.clone() });
        }
        if item.is_song() {
            Label::from_parts(&[(&prefix, None), (&item.artist, Some(content::ITEM_ARTIST)), (" - ", None), (&item.title, Some(content::ITEM_TITLE))], self.item_toggle, true)
        } else {
            Label::from_parts(&[(&item.title, None)], self.item_toggle, false)
        }
    }

    /// The station's own text: when it names the song playing now (artist, then title), they get
    /// their DL Plus tags; any other text is "no item".
    fn own_label(&self, text: &str) -> Label {
        if let (true, Some(i)) = (self.dls.dl_plus, self.item.as_ref().filter(|i| i.is_song())) {
            if let Some(a) = text.find(&i.artist) {
                let after = a + i.artist.len();
                if let Some(t) = text[after..].find(&i.title) {
                    let t = after + t;
                    return Label::from_parts(
                        &[(&text[..a], None), (&i.artist, Some(content::ITEM_ARTIST)), (&text[after..t], None), (&i.title, Some(content::ITEM_TITLE)), (&text[t + i.title.len()..], None)],
                        self.item_toggle,
                        true,
                    );
                }
            }
        }
        self.text_label(text)
    }

    fn text_label(&self, text: &str) -> Label {
        if self.dls.dl_plus {
            Label::from_parts(&[(text, None)], self.item_toggle, false)
        } else {
            Label::text(text)
        }
    }

    /// Labels in rotation now: the item (if any), then the texts.
    fn frames(&self) -> Vec<Label> {
        // the station's script, while it gives texts
        if let Some(texts) = self.script.as_ref().and_then(|s| s.texts.as_ref()) {
            return texts.iter().map(|(l, _)| l.clone()).collect();
        }
        let mut out = Vec::new();
        if let Some(t) = self.silence_now() {
            return vec![self.text_label(t)];
        }
        if let Some(t) = &self.shown_url_text {
            out.push(self.own_label(t));
            for t in self.dls.texts.iter().chain(self.texts.iter()) {
                out.push(self.text_label(t));
            }
            return out;
        }
        // the text is the station's own (from its address or its file) and none has come yet:
        // nothing is sent, not a text made up here in its place. One that came stays when
        // its source stops answering.
        if self.url_text.is_some() {
            return out;
        }
        match &self.item {
            Some(i) if !i.is_empty() => out.push(self.song_label(i)),
            _ => {
                if let Some(t) = self.dls.station_text.as_deref().filter(|t| !t.trim().is_empty()) {
                    out.push(self.text_label(t));
                }
            }
        }
        for t in self.dls.texts.iter().chain(self.texts.iter()) {
            out.push(self.text_label(t));
        }
        out
    }

    /// What a look may show besides the song: the next one, the covers before, the time.
    fn extra(&self, item: Option<&Item>) -> dabforge_sls::Extra {
        dabforge_sls::Extra {
            next: item.and_then(|i| i.next.clone()),
            recent: self.recent.iter().cloned().collect(),
            clock: Some(local_clock()),
            station: self.dls.station_text.clone().unwrap_or_default(),
        }
    }

    fn render_song(&mut self, item: &Item) -> Option<Vec<u8>> {
        self.sls.as_ref()?;
        let cover = self.take_cover(item);
        self.draw_song(item, cover.as_ref(), self.recent.iter().cloned().collect())
    }

    /// The cover of the song that starts now, in the status; the one before joins the covers
    /// shown as "before".
    fn take_cover(&mut self, item: &Item) -> Option<image::RgbImage> {
        let cover = if item.is_song() { self.covers.get(&item.artist, &item.title, item.cover_url.as_deref()) } else { None };
        let mut st = self.status.lock();
        if let Some(old) = st.cover.as_ref().filter(|old| cover.as_ref() != Some(old.as_ref())) {
            self.recent.push_front(old.as_ref().clone());
            self.recent.truncate(3);
        }
        st.cover_found = cover.is_some();
        st.cover = cover.clone().map(Arc::new);
        cover
    }

    /// The slide of a song, with these covers as the ones before it.
    fn draw_song(&self, item: &Item, cover: Option<&image::RgbImage>, recent: Vec<image::RgbImage>) -> Option<Vec<u8>> {
        let sls = self.sls.as_ref()?;
        let img = match &sls.template {
            Some(t) => {
                let d = dabforge_sls::template::Data {
                    artist: &item.artist,
                    title: &item.title,
                    label: &self.style.now_label,
                    station: self.dls.station_text.as_deref().unwrap_or(""),
                    lines: &sls.notice_lines,
                };
                dabforge_sls::template::render(t, &self.assets, &d, cover)
            }
            None => dabforge_sls::song_with(&self.style, &self.assets, &item.artist, &item.title, cover, &dabforge_sls::Extra { recent, ..self.extra(Some(item)) }),
        };
        Some(self.jpeg(&img))
    }

    /// The slide of the song that comes next, drawn before it starts: the cover playing now will
    /// be one of those before it.
    fn draw_ahead(&mut self, item: &Item) -> Option<Vec<u8>> {
        self.sls.as_ref()?;
        let cover = if item.is_song() { self.covers.get(&item.artist, &item.title, item.cover_url.as_deref()) } else { None };
        let mut recent = self.recent.clone();
        if let Some(old) = self.status.lock().cover.clone().filter(|old| cover.as_ref() != Some(old.as_ref())) {
            recent.push_front(old.as_ref().clone());
            recent.truncate(3);
        }
        self.draw_song(item, cover.as_ref(), recent.into_iter().collect())
    }

    /// Bytes a second slides go out at: as measured, else what the PAD gives less the labels; never
    /// more than the X-PAD carries.
    fn slide_rate(&self) -> f32 {
        let pad = self.pad.lock();
        let most = pad.pad_len().saturating_sub(2).max(1) as f32 * self.pad_frames;
        pad.slide_rate().filter(|r| *r > 1.0).unwrap_or(most * 0.75).min(most)
    }

    /// A slide is held back now for the song that comes next.
    fn holding(&self) -> bool {
        self.next.as_ref().is_some_and(|n| n.held)
    }

    /// The song that was to come next is not coming: what went of its slide is dropped.
    fn drop_next(&mut self) {
        if self.next.take().is_some_and(|n| n.held) {
            self.pad.lock().abandon_held();
        }
    }

    /// The song said to come next starts now: its slide shows (its end goes out when it was sent
    /// ahead), and how late after the playout it came is learned.
    fn next_starts(&mut self, now: Instant, item: &Item, n: NextSlide) {
        let after = if now >= n.at { now.duration_since(n.at).as_secs_f32() } else { -n.at.duration_since(now).as_secs_f32() };
        if (-5.0..=120.0).contains(&after) {
            self.air_after_s = if self.air_after_measured { 0.5 * self.air_after_s + 0.5 * after.max(0.0) } else { after.max(0.0) };
            self.air_after_measured = true;
            self.status.lock().air_after_s = Some(self.air_after_s);
        }
        let cover = self.take_cover(item);
        let jpeg = match n.jpeg {
            Some(j) => Some(j),
            None => self.draw_song(item, cover.as_ref(), self.recent.iter().cloned().collect()),
        };
        let Some(jpeg) = jpeg else { return };
        let released = n.held && self.pad.lock().release_held();
        if released {
            let ahead = match n.ready_at {
                Some(t) => now.duration_since(t).as_secs_f32(),
                None => {
                    // what is left of it to go
                    let left = self.pad.lock().queued_bytes() as f32;
                    -(left / self.slide_rate())
                }
            };
            self.status.lock().ahead_s = Some(ahead);
            self.note_slide(Some(jpeg.clone()), "song");
        } else {
            self.set_slide(Some(jpeg.clone()), "song");
        }
        self.song_slide = Some(jpeg);
    }

    /// The song that comes next: what the playout says of it, and its slide on its way so that it
    /// is whole when the song starts (then only its end is left to go).
    fn upcoming_tick(&mut self, now: Instant) {
        let Some(slot) = &self.upcoming else { return };
        let up = slot.lock().clone();
        if up != self.upcoming_seen {
            self.upcoming_seen = up.clone();
            match up {
                // called off: the song said last (the one after the song on its way, if any)
                None => {
                    if self.following.take().is_none() {
                        self.drop_next();
                    }
                }
                Some(u) => {
                    let item = self.filtered(u.item);
                    let playing = self.item.as_ref().is_some_and(|i| i.same_song(&item));
                    // a jingle or the song playing now (a playout telling it again) changes nothing
                    if item.is_song() && !playing {
                        match self.next.as_mut() {
                            // the song on its way to the air (started at the playout, or its slide
                            // going ahead) keeps its slide: a playout names the song after it as
                            // soon as it starts there, seconds before it starts here
                            Some(n) if !n.item.same_song(&item) && (n.held || now + IN_FLIGHT >= n.at) => {
                                self.following = Some(Upcoming { item, at: u.at });
                            }
                            Some(n) if n.item.same_song(&item) => {
                                // its time moved: what went ahead waits for it, unless far longer
                                let later = u.at.saturating_duration_since(n.at);
                                n.at = u.at;
                                if n.held && later > NEXT_GIVE_UP {
                                    n.held = false;
                                    n.ready_at = None;
                                    self.pad.lock().abandon_held();
                                }
                            }
                            _ => {
                                self.drop_next();
                                self.following = None;
                                self.next = Some(NextSlide { item, at: u.at, jpeg: None, held: false, ready_at: None });
                            }
                        }
                    }
                }
            }
        }
        // the song said after the one that was on its way comes next once that one is settled
        if self.next.is_none() {
            if let Some(f) = self.following.take().filter(|f| self.item.as_ref().is_none_or(|i| !i.same_song(&f.item))) {
                self.next = Some(NextSlide { item: f.item, at: f.at, jpeg: None, held: false, ready_at: None });
            }
        }
        if let Some(n) = self.next.as_ref() {
            let air = n.at + Duration::from_secs_f32(self.air_after_s.max(0.0));
            if now > air + NEXT_GIVE_UP {
                self.drop_next();
            } else if !n.held && !self.silence_shown && self.sls.is_some() {
                // sent so long before the song that it is whole a little before it starts: drawn
                // when one of the largest size would have to go, sent when one of its own size has to
                let rate = self.slide_rate();
                let lead = |bytes: usize| Duration::from_secs_f32(bytes as f32 / rate * 1.2 + AHEAD_MARGIN_S);
                if n.jpeg.is_none() {
                    let aim = dabforge_sls::slide_jpeg(self.pad.lock().pad_len(), self.pad_frames).bytes;
                    let largest = aim.min(self.sls.as_ref().and_then(|s| s.max_bytes).unwrap_or(50_000));
                    if now + lead(largest) >= air {
                        let item = n.item.clone();
                        let jpeg = self.draw_ahead(&item);
                        if let Some(n) = self.next.as_mut() {
                            n.jpeg = jpeg;
                        }
                    }
                }
                if let Some(n) = self.next.as_mut() {
                    if let Some(slide) = n.jpeg.as_ref().filter(|j| now + lead(j.len()) >= air).and_then(|j| Slide::new(j.clone(), SlideParams::default())) {
                        self.pad.lock().hold_slide(slide, now);
                        n.held = true;
                        // a notice on show gives way to the song
                        self.notice_until = None;
                    }
                }
            }
        }
        if let Some(n) = self.next.as_mut().filter(|n| n.held && n.ready_at.is_none()) {
            if self.pad.lock().held() == Some(true) {
                n.ready_at = Some(now);
            }
        }
        let state = |n: &NextSlide| match (n.held, n.ready_at) {
            (false, _) => "waiting",
            (true, None) => "sending",
            (true, Some(_)) => "ready",
        };
        self.status.lock().next_slide = self.next.as_ref().map(|n| (n.item.clone(), state(n)));
    }

    /// The song as shown: through the filters of the radio text.
    fn filtered(&self, mut item: Item) -> Item {
        if !self.dls.filters.is_empty() {
            item.artist = filter_text(&item.artist, &self.dls.filters);
            item.title = filter_text(&item.title, &self.dls.filters);
            // "A; B" as streams name several artists: "A & B"
            if self.dls.filters.iter().any(|f| f == "join_artists") {
                item.artist = item.artist.split(';').map(str::trim).filter(|a| !a.is_empty()).collect::<Vec<_>>().join(" & ");
            }
        }
        item
    }

    pub fn assets(&self) -> &Assets {
        &self.assets
    }

    fn set_slide(&self, jpeg: Option<Vec<u8>>, kind: &str) {
        // while the station is silent its slide of the silence stays: what is made meanwhile
        // shows when the sound is back
        if self.silence_shown && kind != "silence" {
            return;
        }
        let slide = jpeg.as_ref().and_then(|j| Slide::new(j.clone(), SlideParams::default()));
        self.pad.lock().set_slide(slide);
        self.note_slide(jpeg, kind);
    }

    /// The slide that goes out now, in the status and its history.
    fn note_slide(&self, jpeg: Option<Vec<u8>>, kind: &str) {
        let mut st = self.status.lock();
        st.slide_kind = if jpeg.is_some() { kind.to_string() } else { String::new() };
        st.slide = jpeg.map(Arc::new);
        if let Some(j) = st.slide.clone() {
            if st.slide_history.back().is_none_or(|(_, _, last)| !Arc::ptr_eq(last, &j) && **last != *j) {
                st.slide_history.push_back((unix_now(), kind.to_string(), j));
                if st.slide_history.len() > 30 {
                    st.slide_history.pop_front();
                }
            }
        }
    }

    /// The next notice that may show now (not switched off, within its hours and days), and how
    /// long it shows when it has a time of its own.
    fn notice(&mut self) -> Option<(Vec<u8>, Option<u32>)> {
        let s = self.sls.as_ref()?;
        let all = s.all_notices();
        let (hour, weekday) = local_hour_weekday();
        let may = |n: &dabforge_config::Notice| {
            let in_hours = n.hours.is_none_or(|[from, to]| if from <= to { (from..to).contains(&hour) } else { hour >= from || hour < to });
            !n.off && !n.is_empty() && in_hours && (n.days.is_empty() || n.days.contains(&weekday))
        };
        let k = (0..all.len()).map(|i| (self.notice_turn + i) % all.len()).find(|i| may(&all[*i]))?;
        self.notice_turn = k + 1;
        let img = dabforge_sls::notice_slide(s, &self.style, &self.assets, &all[k], self.dls.station_text.as_deref().unwrap_or(""));
        Some((self.jpeg(&img), all[k].hold_s))
    }

    /// Call a few times a second.
    pub fn tick(&mut self, now: Instant) {
        // what a script would be told now, for trying one out
        if self.ctx_at.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(1)) {
            self.ctx_at = Some(now);
            let ctx = self.script_input(now, "");
            self.status.lock().ctx = Some(ctx);
        }
        // texts file
        if let Some(f) = &self.dls.texts_file {
            let m = std::fs::metadata(f).and_then(|m| m.modified()).ok();
            if m != self.texts_modified {
                self.texts_modified = m;
                self.texts = read_texts(f).iter().map(|l| dabforge_config::vars::expand(l, &self.vars)).collect();
                self.status.lock().file_texts = self.texts.clone();
            }
        }
        // the station's own text, and the silence text: shown at once when they change
        let problem = self.url_problem.lock().clone();
        if self.status.lock().error != problem {
            self.status.lock().error = problem;
        }
        let url_text = self.url_text.as_ref().and_then(|m| m.lock().clone()).map(|t| dabforge_config::vars::expand(&t, &self.vars));
        // a script is told of the silence also without a text for it
        let silent = self.silence_now().is_some() || (self.script.is_some() && self.silent_s.load(Ordering::Relaxed) >= self.dls.silence_after_s.unwrap_or(60));
        let text_changed = url_text != self.shown_url_text;
        if text_changed || silent != self.was_silent {
            if text_changed {
                self.item_toggle = !self.item_toggle;
            }
            self.shown_url_text = url_text;
            self.was_silent = silent;
            self.rotation = 0;
            self.hold_until = now + Duration::from_secs(u64::from(self.dls.song_hold_s.unwrap_or(0)));
            self.next_rotate = now + Duration::from_secs(u64::from(self.dls.rotate_s.unwrap_or(12).max(2)));
            self.run_script(now, if text_changed { "text" } else { "silence" });
            if let Some(l) = self.frames().into_iter().next() {
                self.show_label(l);
            }
        }
        // the slide of the silence, instead of the song and the notices while it lasts
        let quiet = self.silence_slide_due();
        if quiet && !self.silence_shown {
            // what went ahead for the next song is dropped with the slide on air
            if let Some(n) = self.next.as_mut() {
                n.held = false;
                n.ready_at = None;
            }
            let slide = self.sls.as_ref().and_then(|s| s.silence()).map(|(title, text)| self.jpeg(&dabforge_sls::silence(&self.style, &self.assets, title, text)));
            self.set_slide(slide, "silence");
            self.silence_shown = true;
            self.notice_until = None;
        } else if !quiet && self.silence_shown {
            self.silence_shown = false;
            if self.song_slide.is_none() {
                self.song_slide = Some(self.station_slide());
            }
            let kind = if self.item.as_ref().is_some_and(|i| i.is_song()) { "song" } else { "station" };
            self.set_slide(self.song_slide.clone(), kind);
            let every = self.sls.as_ref().and_then(|s| s.notice_every_s).unwrap_or(180);
            self.notice_next = now + Duration::from_secs(u64::from(every));
        }
        let first = self.status.lock().slide.is_none() && self.song_slide.is_none();
        // new item: from its source, or read out of the station's own text when that changed
        let mut new_item = self.source.as_mut().and_then(|s| s.poll(now));
        if self.titles_from_text && text_changed {
            if let Some(t) = &self.shown_url_text {
                new_item = Some(Item::from_text(t));
            }
        }
        if let Some(item) = new_item {
            let item = self.filtered(item);
            let needs_artist = true;
            let changes_slide = item.is_song() || !needs_artist || first;
            if self.item.as_ref() != Some(&item) {
                self.item_toggle = !self.item_toggle;
            }
            if let Some(before) = self.item.take().filter(|b| b.is_song() && !b.same_song(&item)) {
                self.past.push_front(before);
                self.past.truncate(10);
            }
            self.item = Some(item.clone());
            self.item_since = now;
            self.status.lock().item = Some(item.clone());
            // the title at once, held for song_hold_s
            self.rotation = 0;
            self.hold_until = now + Duration::from_secs(u64::from(self.dls.song_hold_s.unwrap_or(30)));
            self.next_rotate = self.hold_until;
            self.run_script(now, if item.is_song() { "song" } else { "item" });
            if let Some(l) = self.frames().into_iter().next() {
                self.show_label(l);
            }
            if changes_slide {
                match self.next.take() {
                    // its slide went ahead (or was drawn): it shows now
                    Some(n) if n.item.same_song(&item) => self.next_starts(now, &item, n),
                    other => {
                        // another song than the one said to come next: its slide never shows
                        if other.is_some_and(|n| n.held) {
                            self.pad.lock().abandon_held();
                        }
                        // the one said after it came instead: it is no longer to come
                        if self.following.as_ref().is_some_and(|f| f.item.same_song(&item)) {
                            self.following = None;
                        }
                        self.song_slide = self.render_song(&item);
                        if self.song_slide.is_some() {
                            self.set_slide(self.song_slide.clone(), "song");
                        }
                    }
                }
                // a notice never cuts into the start of a song
                self.notice_until = None;
                let every = self.sls.as_ref().and_then(|s| s.notice_every_s).unwrap_or(180);
                self.notice_next = now + Duration::from_secs(u64::from(every));
            }
        }
        self.upcoming_tick(now);
        self.script_on_changes(now);
        // end of the item after its duration (while the next song's slide waits for it, the slide
        // stays)
        if let Some(d) = self.item.as_ref().and_then(|i| i.duration_s).filter(|_| !self.holding()) {
            if now.duration_since(self.item_since) > Duration::from_secs(u64::from(d) + 5) {
                self.item = None;
                self.status.lock().item = None;
                self.rotation = 0;
                self.next_rotate = now;
                if self.sls.is_some() {
                    self.song_slide = Some(self.station_slide());
                    self.set_slide(self.song_slide.clone(), "station");
                }
            }
        }
        // rotation
        if now >= self.next_rotate {
            self.run_script(now, "rotate");
            let frames = self.frames();
            // a text of the script may say how long it stays
            let mut stays = None;
            if frames.is_empty() {
                self.pad.lock().clear_label();
                self.status.lock().label.clear();
            } else {
                self.rotation = (self.rotation + 1) % frames.len();
                let k = if now < self.hold_until { 0 } else { self.rotation };
                stays = self.script.as_ref().and_then(|s| s.texts.as_ref()).and_then(|t| t.get(k)).and_then(|(_, s)| *s);
                self.show_label(frames[k].clone());
            }
            self.next_rotate = now + Duration::from_secs(u64::from(stays.unwrap_or(self.dls.rotate_s.unwrap_or(12)).max(2)));
        }
        // the clock look shows the minute: drawn again when it changes
        if self.style.kind == "clock" && self.sls.as_ref().is_some_and(|s| s.template.is_none()) {
            let minute = local_clock().0;
            if self.clock_minute.as_deref() != Some(minute.as_str()) {
                let had = self.clock_minute.replace(minute).is_some();
                if had && self.notice_until.is_none() && !self.holding() {
                    self.song_slide = match self.item.clone() {
                        Some(item) if !item.is_empty() => self.render_song(&item),
                        _ => Some(self.station_slide()),
                    };
                    let kind = if self.item.is_some() { "song" } else { "station" };
                    self.set_slide(self.song_slide.clone(), kind);
                }
            }
        }
        // notices
        if let Some((hold, every)) =
            self.sls.as_ref().filter(|s| !self.silence_shown && (!s.notices.is_empty() || !s.notice_lines.is_empty())).map(|s| (s.notice_hold_s.unwrap_or(20), s.notice_every_s.unwrap_or(180)))
        {
            let hold = Duration::from_secs(u64::from(hold));
            let every = Duration::from_secs(u64::from(every));
            match self.notice_until {
                Some(t) if now >= t => {
                    self.notice_until = None;
                    self.notice_next = now + every;
                    let kind = if self.item.as_ref().is_some_and(|i| i.is_song()) { "song" } else { "station" };
                    self.set_slide(self.song_slide.clone(), kind);
                }
                None if now >= self.notice_next && !self.holding() => match self.notice() {
                    Some((n, own_hold)) => {
                        self.notice_until = Some(now + own_hold.map(|s| Duration::from_secs(u64::from(s.max(1)))).unwrap_or(hold));
                        self.set_slide(Some(n), "notice");
                    }
                    // none may show now: look again later
                    None => self.notice_next = now + every,
                },
                _ => {}
            }
        }
        // a first slide when nothing came yet
        if first && self.sls.is_some() && self.item.is_none() && self.status.lock().slide.is_none() {
            self.song_slide = Some(self.station_slide());
            self.set_slide(self.song_slide.clone(), "station");
        }
    }

    /// Calls the station's script and keeps what it gave. `event` says why: "start", "song",
    /// "next", "text", "silence", "data" or "rotate".
    fn run_script(&mut self, now: Instant, event: &'static str) {
        self.run_script_with(now, event, Value::Null);
    }

    /// The same, with more in `ctx` (`{ "job": ... }`, `{ "action": ... }`).
    fn run_script_with(&mut self, now: Instant, event: &'static str, more: Value) {
        let Some(mut s) = self.script.take() else { return };
        let event = if s.started { event } else { "start" };
        if !s.started {
            s.started = true;
            match Engine::start(s.source.clone()) {
                Ok(e) => s.engine = Some(e),
                Err(e) => self.script_error(Some(e)),
            }
        }
        if let Some(engine) = s.engine.as_mut() {
            let mut input = self.script_input(now, event);
            if let (Value::Object(i), Value::Object(m)) = (&mut input, more) {
                i.extend(m);
            }
            let reply = engine.call("dls", input, s.fetcher.answers(now));
            let mut refused = s.fetcher.want(&reply.wanted, now);
            if let Some(schedule) = &reply.schedule {
                refused.extend(s.plan(schedule, now));
            }
            s.texts = if reply.error.is_none() { self.script_texts(&reply.out) } else { None };
            self.script_error(reply.error);
            let mut st = self.status.lock();
            let (h, m, sec) = {
                let tm = local_tm();
                (tm.tm_hour, tm.tm_min, tm.tm_sec)
            };
            for line in reply.log.into_iter().chain(refused) {
                st.script_log.push_back(format!("{h:02}:{m:02}:{sec:02} {line}"));
                if st.script_log.len() > 50 {
                    st.script_log.pop_front();
                }
            }
            st.script_reads = s.fetcher.report();
            st.script_plan = s.plan_text();
        }
        self.script = Some(s);
    }

    /// Calls the script again when the next song changed, an address it reads answered anew, an
    /// action came, or its time came (`schedule.every`, `schedule.cron`); a text on air that
    /// changed with it goes out at once.
    fn script_on_changes(&mut self, now: Instant) {
        let Some(s) = self.script.as_mut().filter(|s| s.started) else { return };
        let mut calls: Vec<(&'static str, Value)> = Vec::new();
        let next = self.next.as_ref().map(|n| (n.item.artist.clone(), n.item.title.clone())).or_else(|| self.item.as_ref().and_then(|i| i.next.clone()));
        if next != s.next_seen {
            s.next_seen = next;
            calls.push(("next", Value::Null));
        }
        if s.fetcher.take_changed() {
            calls.push(("data", Value::Null));
        }
        if let Some(slot) = &self.actions {
            for (n, action) in slot.lock().after(self.actions_seen) {
                self.actions_seen = n;
                calls.push(("action", json!({ "action": action })));
            }
        }
        if let Some(every) = s.every.filter(|_| now >= s.every_next) {
            s.every_next = now + every;
            calls.push(("every", Value::Null));
        }
        if !s.cron.is_empty() {
            let tm = local_tm();
            let when = When { minute: tm.tm_min as u32, hour: tm.tm_hour as u32, day: tm.tm_mday as u32, month: (tm.tm_mon + 1) as u32, weekday: tm.tm_wday as u32 };
            for job in s.cron_due(when, (tm.tm_year, tm.tm_yday, tm.tm_hour, tm.tm_min)) {
                calls.push(("cron", json!({ "job": job })));
            }
        }
        if calls.is_empty() {
            return;
        }
        for (event, more) in calls {
            self.run_script_with(now, event, more);
        }
        let frames = self.frames();
        if frames.is_empty() {
            if !self.status.lock().label.is_empty() {
                self.pad.lock().clear_label();
                self.status.lock().label.clear();
            }
            return;
        }
        let k = if now < self.hold_until { 0 } else { self.rotation % frames.len() };
        if self.status.lock().label != frames[k].text {
            self.show_label(frames[k].clone());
        }
    }

    /// Keeps why the script gives no text (None: it gives one again); said once when it changes.
    fn script_error(&self, error: Option<String>) {
        let mut st = self.status.lock();
        if st.script_error != error {
            let station = self.vars.get("station").map(String::as_str).unwrap_or("a station");
            match &error {
                Some(e) => eprintln!("text script of {station}: {e}; the text made here goes out"),
                None => eprintln!("text script of {station}: gives its text again"),
            }
            st.script_error = error;
        }
    }

    /// What the script is told: `ctx` of `dls(ctx)` (docs/CONFIG.md).
    fn script_input(&self, now: Instant, event: &str) -> Value {
        let item = self
            .item
            .as_ref()
            .filter(|i| !i.is_empty())
            .map(|i| json!({ "artist": i.artist, "title": i.title, "duration_s": i.duration_s, "playing_s": now.saturating_duration_since(self.item_since).as_secs(), "cover_url": i.cover_url }));
        let song = item.clone().filter(|_| self.item.as_ref().is_some_and(Item::is_song));
        let next = match (&self.next, self.item.as_ref().and_then(|i| i.next.as_ref())) {
            // when it starts on air: at the playout, then the way to the air
            (Some(n), _) => {
                let at = if n.at >= now { n.at.duration_since(now).as_secs_f32() } else { -now.duration_since(n.at).as_secs_f32() };
                json!({ "artist": n.item.artist, "title": n.item.title, "in_s": ((at + self.air_after_s) * 10.0).round() / 10.0 })
            }
            (None, Some((artist, title))) => json!({ "artist": artist, "title": title, "in_s": null }),
            _ => Value::Null,
        };
        let tm = local_tm();
        json!({
            "event": event,
            "song": song,
            "item": item,
            "next": next,
            "recent": self.past.iter().map(|i| json!({ "artist": i.artist, "title": i.title })).collect::<Vec<_>>(),
            "station": { "name": self.vars.get("station"), "short": self.vars.get("station_short"), "text": self.dls.station_text },
            "vars": self.vars,
            "texts": self.dls.texts.iter().chain(self.texts.iter()).collect::<Vec<_>>(),
            "url_text": self.shown_url_text,
            "silent_s": self.silent_s.load(Ordering::Relaxed),
            "time": time_of(&tm),
        })
    }

    fn script_texts(&self, out: &Value) -> Option<Vec<(Label, Option<u32>)>> {
        script_texts_of(out, self.item.as_ref(), self.dls.dl_plus, self.item_toggle)
    }

    fn show_label(&self, l: Label) {
        {
            let mut st = self.status.lock();
            st.label = l.text.clone();
            st.label_running = l.item_running;
            if st.label_history.back().is_none_or(|(_, t)| *t != l.text) {
                st.label_history.push_back((unix_now(), l.text.clone()));
                if st.label_history.len() > 200 {
                    st.label_history.pop_front();
                }
            }
        }
        self.pad.lock().set_label(l);
    }
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    #[test]
    fn filters() {
        let f: Vec<String> = ["explicit", "radio_edit", "caps"].iter().map(|s| s.to_string()).collect();
        assert_eq!(filter_text("Song [Explicit] (Radio Edit)", &f), "Song");
        assert_eq!(filter_text("ARTIST NAME", &f), "Artist Name");
        assert_eq!(filter_text("Mixed Case", &f), "Mixed Case");
    }
}

#[cfg(test)]
mod dls_tests {
    use super::*;

    fn programme(dls: Dls) -> Programme {
        let pad = Arc::new(Mutex::new(PadEncoder::new(40).unwrap()));
        Programme::new(Some(dls), None, None, pad)
    }

    #[test]
    fn silence_text_replaces_everything_and_goes_away() {
        let mut p = programme(Dls { station_text: Some("Radio".into()), silence_text: Some("Break".into()), silence_after_s: Some(5), dl_plus: true, ..Default::default() });
        let t0 = Instant::now();
        p.tick(t0);
        assert_eq!(p.status.lock().label, "Radio");
        p.silence().store(6, Ordering::Relaxed);
        p.tick(t0 + Duration::from_millis(200));
        assert_eq!(p.status.lock().label, "Break");
        p.silence().store(0, Ordering::Relaxed);
        p.tick(t0 + Duration::from_millis(400));
        assert_eq!(p.status.lock().label, "Radio");
    }

    #[test]
    fn a_silent_station_shows_its_slide_of_the_silence() {
        let pad = Arc::new(Mutex::new(PadEncoder::new(40).unwrap()));
        let sls = Sls {
            silence_title: Some("A break".into()),
            silence_after_s: Some(5),
            notice_lines: vec!["Label".into(), "Headline".into()],
            notice_every_s: Some(10),
            notice_hold_s: Some(5),
            ..Default::default()
        };
        let mut p = Programme::new(None, Some(sls), None, pad);
        let kind = |p: &Programme| p.status.lock().slide_kind.clone();
        let t0 = Instant::now();
        p.notice_next = t0 + Duration::from_secs(20);
        p.tick(t0);
        assert_eq!(kind(&p), "station");
        let station = p.status.lock().slide.clone();
        p.silence().store(5, Ordering::Relaxed);
        p.tick(t0 + Duration::from_secs(1));
        assert_eq!(kind(&p), "silence");
        assert_ne!(p.status.lock().slide, station);
        // no notice cuts in while it lasts
        p.tick(t0 + Duration::from_secs(30));
        assert_eq!(kind(&p), "silence");
        p.silence().store(0, Ordering::Relaxed);
        p.tick(t0 + Duration::from_secs(31));
        assert_eq!(kind(&p), "station");
        assert_eq!(p.status.lock().slide, station);
        // the notices take their turns again, counted from the return of the sound
        p.tick(t0 + Duration::from_secs(42));
        assert_eq!(kind(&p), "notice");
    }

    #[test]
    fn a_station_with_a_template_shows_it_also_without_a_song() {
        let pad = Arc::new(Mutex::new(PadEncoder::new(40).unwrap()));
        let template = dabforge_config::SlideTemplate { layers: vec![dabforge_config::SlideLayer::Fill { color: "#ff0000".into() }] };
        let sls = Sls { template: Some(template), ..Default::default() };
        let mut p = Programme::new(None, Some(sls), None, pad);
        p.notice_next = Instant::now() + Duration::from_secs(60);
        p.tick(Instant::now());
        assert_eq!(p.status.lock().slide_kind, "station");
        let slide = p.status.lock().slide.clone().expect("a first slide");
        // the template's plain red, not the look (compared as made: the image crate cannot read back
        // the optimised tables of a slide, see encode_jpeg_plain)
        let red = p.jpeg(&image::RgbImage::from_pixel(320, 240, image::Rgb([255, 0, 0])));
        assert!(*slide == red, "the station slide is not the template");
    }

    #[test]
    fn a_generator_that_never_answered_sends_nothing() {
        // nothing listens there
        let mut p = programme(Dls { url: Some("http://127.0.0.1:9/dls".into()), station_text: Some("Radio".into()), texts: vec!["More".into()], dl_plus: true, ..Default::default() });
        p.item = Some(Item::from_line("An Artist - A Song"));
        let t0 = Instant::now();
        p.tick(t0);
        p.tick(t0 + Duration::from_secs(30));
        assert!(p.frames().is_empty());
        assert_eq!(p.status.lock().label, "");
    }

    #[test]
    fn text_of_the_station_generator_is_sent_as_it_is() {
        // a local server answering like the titler (escaped slashes)
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                use std::io::{Read, Write};
                let mut s = s;
                let mut b = [0u8; 1024];
                let _ = s.read(&mut b);
                let body = "Radio One: Artist - Title \\/ live";
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let mut p = programme(Dls { url: Some(format!("http://{addr}/dls")), url_every_s: Some(2), dl_plus: true, ..Default::default() });
        let t0 = Instant::now();
        for i in 0..30 {
            p.tick(t0 + Duration::from_millis(100 * i));
            if !p.status.lock().label.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(p.status.lock().label, "Radio One: Artist - Title / live");
    }
}

#[cfg(test)]
mod script_tests {
    use super::*;

    /// A station with a script, its playout pushing the song.
    fn station(dls: Dls) -> (Programme, PushSlot) {
        let pad = Arc::new(Mutex::new(PadEncoder::new(40).unwrap()));
        let slot = PushSlot::default();
        let source = Source::new(&dabforge_config::NowPlaying::Push, slot.clone());
        (Programme::new(Some(Dls { dl_plus: true, ..dls }), None, Some(source), pad), slot)
    }

    fn on_air(p: &Programme) -> Label {
        p.pad.lock().label().cloned().expect("a label")
    }

    #[test]
    fn the_script_writes_the_texts_and_the_song_keeps_its_tags() {
        let script =
            "function dls(ctx) {\n  if (!ctx.song) return 'Radio'\n  return [`Now: ${ctx.song.artist} - ${ctx.song.title}`, { text: 'With Anna until ten', tags: { host: 'Anna' }, hold_s: 20 }]\n}";
        let (mut p, slot) = station(Dls { script: Some(script.into()), song_hold_s: Some(10), rotate_s: Some(5), ..Default::default() });
        let t0 = Instant::now();
        p.tick(t0);
        assert_eq!(p.status.lock().label, "Radio");
        *slot.lock() = Some(Item::from_line("An Artist - A Song"));
        p.tick(t0 + Duration::from_secs(1));
        let l = on_air(&p);
        assert_eq!(l.text, "Now: An Artist - A Song");
        assert!(l.item_running);
        assert_eq!(l.tags.iter().map(|t| (t.content_type, t.start, t.length_marker)).collect::<Vec<_>>(), [(content::ITEM_ARTIST, 5, 8), (content::ITEM_TITLE, 17, 5)]);
        // after the hold of the song its other text, as long as it says
        p.tick(t0 + Duration::from_secs(12));
        let l = on_air(&p);
        assert_eq!(l.text, "With Anna until ten");
        assert!(!l.item_running);
        assert_eq!(l.tags.iter().map(|t| (t.content_type, t.start, t.length_marker)).collect::<Vec<_>>(), [(content::PROGRAMME_HOST, 5, 3)]);
        p.tick(t0 + Duration::from_secs(20));
        assert_eq!(on_air(&p).text, "With Anna until ten");
        p.tick(t0 + Duration::from_secs(32));
        assert_eq!(on_air(&p).text, "Now: An Artist - A Song");
        assert_eq!(p.status.lock().script_error, None);
    }

    #[test]
    fn a_script_that_fails_or_gives_nothing_leaves_the_text_made_here() {
        let (mut p, _) = station(Dls { script: Some("function dls(ctx) {\n  return ctx.song.artist\n}".into()), station_text: Some("Radio".into()), ..Default::default() });
        p.tick(Instant::now());
        assert_eq!(p.status.lock().label, "Radio");
        let e = p.status.lock().script_error.clone().expect("its error");
        assert!(e.starts_with("TypeError") && e.ends_with("(line 2)"), "{e}");
        let (mut p, _) = station(Dls { script: Some("function dls( {".into()), station_text: Some("Radio".into()), ..Default::default() });
        p.tick(Instant::now());
        assert_eq!(p.status.lock().label, "Radio");
        assert!(p.status.lock().script_error.as_deref().is_some_and(|e| e.starts_with("SyntaxError")));
        let (mut p, _) = station(Dls { script: Some("function dls(ctx) { console.log('asked', ctx.event); return null }".into()), station_text: Some("Radio".into()), ..Default::default() });
        p.tick(Instant::now());
        assert_eq!(p.status.lock().label, "Radio");
        assert_eq!(p.status.lock().script_error, None);
        assert!(p.status.lock().script_log.back().is_some_and(|l| l.ends_with(" asked start")));
    }

    #[test]
    fn the_script_is_called_every_so_often_at_its_cron_times_and_on_actions() {
        let script = "schedule.every(2)\nschedule.cron('15 12 31 2 *', 'job')\nlet n = 0\nfunction dls(ctx) {\n  if (ctx.event === 'action') return 'Action: ' + ctx.action.text\n  if (ctx.event === 'every') { n += 1; return 'Every ' + n }\n  return 'Start'\n}";
        let (mut p, _) = station(Dls { script: Some(script.into()), rotate_s: Some(60), ..Default::default() });
        let actions = ActionSlot::default();
        actions.lock().push(json!({"text": "Old"}));
        p.actions(actions.clone());
        let t0 = Instant::now();
        p.tick(t0);
        assert_eq!(p.status.lock().label, "Start");
        assert_eq!(p.status.lock().script_plan, ["every 2 s", "cron 15 12 31 2 * (job)"]);
        p.tick(t0 + Duration::from_secs(1));
        assert_eq!(p.status.lock().label, "Start");
        p.tick(t0 + Duration::from_millis(2100));
        assert_eq!(p.status.lock().label, "Every 1");
        // an action pushed before the programme began is not for it; one pushed now is, at once
        actions.lock().push(json!({"text": "News"}));
        p.tick(t0 + Duration::from_millis(2300));
        assert_eq!(p.status.lock().label, "Action: News");
        // cron: each minute once, not the one the script started in
        let s = p.script.as_mut().unwrap();
        s.cron_minute = None;
        let at = |minute| When { minute, hour: 12, day: 31, month: 2, weekday: 3 };
        assert!(s.cron_due(at(15), (126, 61, 12, 15)).is_empty(), "the minute it started in");
        s.cron_minute = None;
        assert!(s.cron_due(at(14), (126, 61, 12, 14)).is_empty());
        assert_eq!(s.cron_due(at(15), (126, 61, 12, 15)), ["job"]);
        assert!(s.cron_due(at(15), (126, 61, 12, 15)).is_empty(), "once a minute");
        assert!(s.cron_due(at(16), (126, 61, 12, 16)).is_empty());
    }

    #[test]
    fn a_script_is_tried_out_with_what_radios_would_get() {
        let r = try_script("function dls(ctx) {\n  console.log(ctx.event)\n  return [`${ctx.song.artist} - ${ctx.song.title}`, 'x'.repeat(140)]\n}", sample_ctx(), "song", Value::Null, true);
        assert_eq!(r["error"], Value::Null);
        let t = &r["texts"];
        assert_eq!(t[0]["text"], "An Artist - A Song");
        assert_eq!(t[0]["tags"], json!([{ "kind": "artist", "text": "An Artist" }, { "kind": "title", "text": "A Song" }]));
        assert_eq!((t[0]["song"].as_bool(), t[0]["cut"].as_bool()), (Some(true), Some(false)));
        assert_eq!((t[1]["bytes"].as_u64(), t[1]["cut"].as_bool()), (Some(140), Some(true)));
        assert_eq!(t[1]["onAir"].as_str().map(|s| s.chars().count()), Some(128));
        assert_eq!(r["log"], json!(["song"]));
        let r = try_script("schedule.every(30)\nfunction dls(ctx) { return ctx.action.name }", sample_ctx(), "action", json!({ "action": { "name": "news" } }), false);
        assert_eq!((r["texts"][0]["text"].as_str(), r["texts"][0]["tags"].as_array().map(Vec::len)), (Some("news"), Some(0)));
        assert_eq!(r["plan"], json!(["every 30 s"]));
        let r = try_script("function dls( {", sample_ctx(), "song", Value::Null, true);
        assert!(r["error"].as_str().is_some_and(|e| e.starts_with("SyntaxError")), "{r}");
    }

    #[test]
    fn what_the_script_reads_from_the_web_goes_on_air_when_it_comes() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                use std::io::{Read, Write};
                let mut b = [0u8; 1024];
                let _ = s.read(&mut b);
                let body = "{\"now\": \"Sunny, 21 C\"}";
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let script = format!("function dls(ctx) {{\n  const w = http.get('http://{addr}/weather', {{ every_s: 300 }})\n  return w && w.ok ? 'Weather: ' + w.json().now : 'Radio'\n}}");
        let (mut p, _) = station(Dls { script: Some(script), rotate_s: Some(60), ..Default::default() });
        let t0 = Instant::now();
        p.tick(t0);
        assert_eq!(p.status.lock().label, "Radio");
        for i in 1..50 {
            std::thread::sleep(Duration::from_millis(100));
            p.tick(t0 + Duration::from_millis(100 * i));
            if p.status.lock().label != "Radio" {
                break;
            }
        }
        // at once, not at the next turn of the texts a minute later
        assert_eq!(p.status.lock().label, "Weather: Sunny, 21 C");
        assert_eq!(p.status.lock().script_reads, [(format!("http://{addr}/weather"), 200, None)]);
    }
}

#[cfg(test)]
mod ahead_tests {
    use super::*;

    /// A station whose slides name the song, its playout saying which song comes next.
    struct Air {
        p: Programme,
        pad: Arc<Mutex<PadEncoder>>,
        now_slot: PushSlot,
        next_slot: UpcomingSlot,
        t: Instant,
    }

    impl Air {
        fn new() -> Self {
            let template: dabforge_config::SlideTemplate = serde_json::from_value(serde_json::json!({"layer": [
                {"kind": "fill", "color": "#204060"},
                {"kind": "text", "field": "main", "size": 30, "color": "#ffffff", "x": 10, "y": 120, "w": 300}
            ]}))
            .unwrap();
            let sls = Sls { template: Some(template), covers: Some("off".into()), ..Default::default() };
            let pad = Arc::new(Mutex::new(PadEncoder::new(40).unwrap()));
            let now_slot = PushSlot::default();
            let source = Source::new(&dabforge_config::NowPlaying::Push, now_slot.clone());
            let mut p = Programme::new(None, Some(sls), Some(source), pad.clone());
            p.pad_frames_per_second(25.0);
            let next_slot = UpcomingSlot::default();
            p.upcoming(next_slot.clone(), 2.0);
            let t = Instant::now();
            p.notice_next = t + Duration::from_secs(3600);
            Air { p, pad, now_slot, next_slot, t }
        }

        /// So many seconds of air: the programme ticks and the PAD goes out frame by frame.
        fn run(&mut self, s: f32) {
            let frames = (s * 25.0) as usize;
            for i in 0..frames {
                if i % 5 == 0 {
                    self.p.tick(self.t);
                }
                self.pad.lock().next_pad(self.t);
                self.t += Duration::from_millis(40);
            }
        }

        fn now(&mut self, line: &str) {
            *self.now_slot.lock() = Some(Item::from_line(line));
        }

        fn next(&mut self, line: &str, in_s: u64) {
            *self.next_slot.lock() = Some(Upcoming { item: Item::from_line(line), at: self.t + Duration::from_secs(in_s) });
        }

        fn state(&self) -> Option<&'static str> {
            self.p.status.lock().next_slide.as_ref().map(|(_, s)| *s)
        }

        fn slide(&self) -> Arc<Vec<u8>> {
            self.p.status.lock().slide.clone().unwrap()
        }
    }

    #[test]
    fn the_next_songs_slide_goes_ahead_and_shows_when_it_starts() {
        let mut a = Air::new();
        a.now("Artist One - Song One");
        a.run(2.0);
        let one = a.slide();
        // at 2 s: the song after this one starts at the playout at 122 s, on air at about 124 s
        a.next("Artist Two - Song Two", 120);
        a.run(10.0);
        // not before it has to: two minutes ahead nothing goes yet
        assert_eq!(a.state(), Some("waiting"));
        a.run(110.5);
        assert_eq!(a.state(), Some("ready"), "whole but for its end before the song");
        assert_eq!(a.slide(), one, "the slide on air stays until the song starts");
        a.run(1.5);
        a.now("artist two - song two");
        a.run(1.0);
        assert_eq!(a.state(), None);
        assert_eq!(a.p.status.lock().slide_kind, "song");
        assert_ne!(a.slide(), one);
        assert_eq!(a.pad.lock().held(), None);
        let ahead = a.p.status.lock().ahead_s.unwrap();
        assert!(ahead > 0.0 && ahead < 20.0, "whole {ahead} s before");
        let after = a.p.status.lock().air_after_s.unwrap();
        assert!((1.5..3.0).contains(&after), "measured {after} s after the playout");
    }

    #[test]
    fn the_song_after_named_while_one_is_on_its_way_waits_for_it() {
        let mut a = Air::new();
        a.now("Artist One - Song One");
        a.run(2.0);
        // at 2 s: song two starts at the playout at 42 s, on air at about 44 s
        a.next("Artist Two - Song Two", 40);
        a.run(39.0);
        assert_eq!(a.state(), Some("ready"));
        // at 41 s the playout starts song two and names song three at once
        a.run(1.0);
        a.next("Artist Three - Song Three", 200);
        a.run(1.0);
        assert_eq!(a.state(), Some("ready"), "song two's slide stays on its way");
        a.run(1.0);
        a.now("Artist Two - Song Two");
        a.run(1.0);
        assert!(a.p.status.lock().ahead_s.is_some_and(|s| s > 0.0), "song two's slide showed when it started");
        assert_eq!(a.p.next.as_ref().map(|n| n.item.title.clone()).as_deref(), Some("Song Three"));
        assert_eq!(a.state(), Some("waiting"));
    }

    #[test]
    fn another_song_than_said_drops_the_slide_sent_ahead() {
        let mut a = Air::new();
        a.now("Artist One - Song One");
        a.run(2.0);
        a.next("Artist Two - Song Two", 40);
        a.run(40.0);
        assert!(matches!(a.state(), Some("sending" | "ready")));
        let ahead = a.p.next.as_ref().and_then(|n| n.jpeg.clone()).unwrap();
        a.now("Artist Three - Song Three");
        a.run(1.0);
        assert_eq!(a.state(), None);
        assert_eq!(a.pad.lock().held(), None);
        assert_eq!(a.p.status.lock().ahead_s, None);
        assert_ne!(*a.slide(), ahead, "the slide of the song that came");
    }

    #[test]
    fn a_next_song_called_off_gives_the_slide_on_air_back() {
        let mut a = Air::new();
        a.now("Artist One - Song One");
        a.run(2.0);
        let one = a.slide();
        a.next("Artist Two - Song Two", 20);
        for _ in 0..100 {
            a.run(0.2);
            if a.pad.lock().held().is_some() {
                break;
            }
        }
        assert!(a.pad.lock().held().is_some(), "sent ahead");
        *a.next_slot.lock() = None;
        a.run(1.0);
        assert_eq!(a.state(), None);
        assert_eq!(a.pad.lock().held(), None);
        assert_eq!(a.slide(), one);
    }

    #[test]
    fn a_next_song_that_never_comes_is_given_up() {
        let mut a = Air::new();
        a.now("Artist One - Song One");
        a.run(2.0);
        a.next("Artist Two - Song Two", 10);
        a.run(20.0);
        assert!(a.state().is_some());
        a.run(30.0);
        assert_eq!(a.state(), None);
        assert_eq!(a.pad.lock().held(), None);
    }
}
