//! Web server: JSON API for the UI and the UI itself (static files built into the binary).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Json, Router};
use dabforge_config::{validate::cu_used, Config};
use dabforge_monitor::{diff, LiveMux};

use crate::auth::{IsAdmin, LoginName};
use crate::runtime::Running;
use serde::Serialize;

pub struct App {
    /// what runs now; a changed config puts another in its place
    pub running: parking_lot::RwLock<Arc<Running>>,
    /// one change of the config at a time
    pub applying: tokio::sync::Mutex<()>,
    /// whether a newer version is out
    pub update: crate::update::Shared,
    pub auth: crate::auth::Auth,
    /// the config file (edits are saved there, the files they replace are kept next to it)
    pub config_path: std::path::PathBuf,
    /// set when the program ends: every task stops
    pub stop: Arc<std::sync::atomic::AtomicBool>,
    /// who edits the config now, who saved it last
    pub editing: crate::editing::Editing,
}

impl App {
    /// What runs now. Held for one request or one round of a task, not longer: what a changed
    /// config no longer needs ends when no one holds it.
    pub fn run(&self) -> Arc<Running> {
        self.running.read().clone()
    }
}

/// The config without secrets (password hashes, token hashes, alert keys, the secret shared with
/// the receiver). For a login that is no admin also without the logins inside addresses (streams,
/// texts fetched from a URL): an admin has to see those to change them, no one else has.
fn redacted(c: &Config, admin: bool) -> Config {
    let mut c = if admin { c.clone() } else { without_logins(c) };
    if let Some(p) = &mut c.preview {
        if p.token.is_some() {
            p.token = Some("***".into());
        }
    }
    for u in &mut c.web.users {
        u.password = "***".into();
    }
    for t in &mut c.web.tokens {
        t.sha256 = "***".into();
    }
    if let Some(a) = &mut c.alerts {
        if a.telegram_token.is_some() {
            a.telegram_token = Some("***".into());
        }
        for w in [&mut a.slack_webhook, &mut a.discord_webhook] {
            if w.is_some() {
                *w = Some("***".into());
            }
        }
    }
    c
}

/// Every text of the config with the logins inside its addresses left out. The config goes
/// through its JSON form, so a setting added later is covered without being named here.
fn without_logins(c: &Config) -> Config {
    fn walk(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::String(s) => {
                let hidden = dabforge_config::hide_logins(s);
                if hidden != *s {
                    *s = hidden;
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(walk),
            serde_json::Value::Object(o) => o.iter_mut().for_each(|(k, v)| {
                // a script may hold the keys of the addresses it reads
                if k == "script" && v.is_string() {
                    *v = serde_json::Value::String("***".into());
                } else {
                    walk(v)
                }
            }),
            _ => {}
        }
    }
    // a config that does not come back from its JSON form is not shown at all
    let Ok(mut v) = serde_json::to_value(c) else { return Config::default() };
    walk(&mut v);
    serde_json::from_value(v).unwrap_or_default()
}

/// Secrets sent back as "***" keep their saved value.
fn restore_secrets(new: &mut Config, old: &Config) {
    if let Some(p) = &mut new.preview {
        if p.token.as_deref() == Some("***") {
            p.token = old.preview.as_ref().and_then(|o| o.token.clone());
        }
    }
    for u in &mut new.web.users {
        if u.password == "***" {
            u.password = old.web.users.iter().find(|o| o.name == u.name).map(|o| o.password.clone()).unwrap_or_default();
        }
    }
    for t in &mut new.web.tokens {
        if t.sha256 == "***" {
            t.sha256 = old.web.tokens.iter().find(|o| o.name == t.name).map(|o| o.sha256.clone()).unwrap_or_default();
        }
    }
    if let (Some(a), Some(oa)) = (&mut new.alerts, &old.alerts) {
        if a.telegram_token.as_deref() == Some("***") {
            a.telegram_token = oa.telegram_token.clone();
        }
        if a.slack_webhook.as_deref() == Some("***") {
            a.slack_webhook = oa.slack_webhook.clone();
        }
        if a.discord_webhook.as_deref() == Some("***") {
            a.discord_webhook = oa.discord_webhook.clone();
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckView {
    issues: Vec<IssueView>,
    cu: Vec<(String, u32)>,
}

#[derive(Serialize)]
struct IssueView {
    level: &'static str,
    place: String,
    message: String,
}

fn check_view(c: &Config) -> CheckView {
    CheckView {
        issues: dabforge_config::validate::validate(c)
            .into_iter()
            .chain(dabforge_config::validate::missing_files(c))
            .chain(crate::scripts::issues(c))
            .map(|i| IssueView { level: if i.level == dabforge_config::validate::Level::Error { "error" } else { "warning" }, place: i.place, message: i.message })
            .collect(),
        cu: c.lowered().muxes.iter().map(|m| (m.id.clone(), cu_used(m))).collect(),
    }
}

/// The config as saved on disk (the editor may have changed it since the start), else the running one.
pub(crate) fn saved_config(app: &App) -> Config {
    let run = app.run();
    std::fs::read_to_string(&app.config_path).ok().and_then(|t| Config::from_toml(&t).ok()).unwrap_or_else(|| run.config.clone())
}

/// The editor works on stations: a config of the detailed form comes upgraded where it can.
/// The version of the file comes along (`x-config-rev`): the editor knows when it changes.
async fn get_config(State(app): State<Arc<App>>, Extension(IsAdmin(admin)): Extension<IsAdmin>) -> Response {
    let rev = crate::editing::revision(&app.config_path);
    ([("x-config-rev", rev.to_string())], Json(redacted(&saved_config(&app).upgraded(), admin))).into_response()
}

#[derive(serde::Deserialize)]
struct EditingReport {
    /// the page (made up by it when it opens)
    tab: String,
    /// its changes not saved yet, in words; none: it has none, or it closes
    #[serde(default)]
    changes: Vec<String>,
}

/// A page that edits the config says what it has changed and not saved, and hears who else is
/// editing, who saved last and the version of the saved config.
async fn config_editing(State(app): State<Arc<App>>, login: Option<Extension<LoginName>>, Json(r): Json<EditingReport>) -> Json<serde_json::Value> {
    let who = login.map(|Extension(LoginName(n))| n).unwrap_or_default();
    app.editing.report(&r.tab, &who, r.changes);
    Json(serde_json::json!({
        "editors": app.editing.others(&r.tab),
        "saved": app.editing.last_save(),
        "rev": crate::editing::revision(&app.config_path),
    }))
}

#[derive(serde::Deserialize, Default)]
struct SaveFrom {
    /// the page the save comes from
    #[serde(default)]
    tab: String,
}

/// Whether the saved config differs from the running one (applying moves to it), and whether a
/// mux is still telling receivers about the last change.
async fn config_status(State(app): State<Arc<App>>) -> Json<serde_json::Value> {
    let run = app.run();
    Json(serde_json::json!({ "pending": saved_config(&app).lowered() != run.config, "changing_s": run.changing(), "path": app.config_path.display().to_string() }))
}

fn saved_checked(app: &App) -> Result<Config, (StatusCode, String)> {
    let saved = std::fs::read_to_string(&app.config_path)
        .map_err(|e| e.to_string())
        .and_then(|t| Config::from_toml(&t).map_err(|e| e.to_string()))
        .map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, format!("the saved config does not read: {e}")))?;
    if check_view(&saved).issues.iter().any(|i| i.level == "error") {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "the saved config has errors".into()));
    }
    Ok(saved)
}

/// Moves to the saved config while everything runs: what it leaves as it is plays on, a mux that
/// changes tells receivers six seconds ahead (EN 300 401 clause 6.5) and moves without stopping.
/// Says what happens on air. Refused when the saved config has errors, and while a mux is still
/// telling receivers about the change before.
async fn apply(State(app): State<Arc<App>>) -> Response {
    let _one = app.applying.lock().await;
    let saved = match saved_checked(&app) {
        Ok(c) => c,
        Err(e) => return e.into_response(),
    };
    let old = app.run();
    if let Some(s) = old.changing() {
        return (StatusCode::CONFLICT, format!("Receivers are still being told about the last change. Apply again in {s} s.")).into_response();
    }
    let cfg = saved.lowered();
    if cfg == old.config {
        return Json(crate::runtime::Report { lines: vec!["Nothing to change: this config runs already.".into()], ..Default::default() }).into_response();
    }
    let started = tokio::task::spawn_blocking(move || {
        let r = Running::start(Some(&old), &cfg);
        drop(old);
        r
    })
    .await;
    let Ok((run, report)) = started else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "applying failed; what ran before runs on").into_response();
    };
    *app.running.write() = Arc::new(run);
    for l in &report.lines {
        crate::events::log("config", format!("applied: {l}"));
    }
    for p in &report.problems {
        crate::events::log("config", format!("not started: {p}"));
    }
    if report.lines.is_empty() && report.problems.is_empty() {
        crate::events::log("config", "applied, nothing on air changed");
    }
    Json(report).into_response()
}

/// Start again with the saved config: everything stops, then the program replaces itself. Every
/// mux run here is silent for a few seconds; for a changed config `apply` is the way. Refused
/// when the saved config has errors (the program would not come back).
async fn restart(State(app): State<Arc<App>>) -> (StatusCode, String) {
    if let Err(e) = saved_checked(&app) {
        return e;
    }
    restart_soon(&app);
    (StatusCode::ACCEPTED, "restarting".into())
}

/// Starts the program anew in a moment, with the file that is in its place then.
pub fn restart_soon(app: &Arc<App>) {
    let (stop, run) = (app.stop.clone(), app.run());
    std::thread::spawn(move || {
        // the answer goes out, the tasks see the flag and end what they started (the preview program)
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        run.stop_all();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let err = start_again();
        eprintln!("restart: {err}");
        std::process::exit(1);
    });
}

/// Replaces this process by a new one with the same arguments; returns only when that failed.
#[cfg(unix)]
fn start_again() -> std::io::Error {
    use std::os::unix::process::CommandExt;
    match std::env::current_exe() {
        Ok(exe) => std::process::Command::new(exe).args(std::env::args_os().skip(1)).exec(),
        Err(e) => e,
    }
}

/// Without exec the new process is started next to this one, which then ends.
#[cfg(not(unix))]
fn start_again() -> std::io::Error {
    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn()) {
        Ok(_) => std::process::exit(0),
        Err(e) => e,
    }
}

/// Validate a config (the editor checks every change).
async fn check_config(State(app): State<Arc<App>>, Json(mut c): Json<Config>) -> Json<CheckView> {
    restore_secrets(&mut c, &saved_config(&app));
    Json(check_view(&c))
}

fn toml_error(e: toml::de::Error) -> CheckView {
    CheckView { issues: vec![IssueView { level: "error", place: "TOML".into(), message: e.to_string() }], cu: vec![] }
}

async fn check_config_toml(State(app): State<Arc<App>>, body: String) -> Json<CheckView> {
    match Config::from_toml(&body) {
        Ok(mut c) => {
            restore_secrets(&mut c, &saved_config(&app));
            Json(check_view(&c))
        }
        Err(e) => Json(toml_error(e)),
    }
}

/// Passwords typed in the editor are stored as bcrypt hashes.
async fn hash_passwords(c: &mut Config) {
    for u in &mut c.web.users {
        if !u.password.starts_with("$2") && u.password != "***" && !u.password.is_empty() {
            let pw = u.password.clone();
            u.password = tokio::task::spawn_blocking(move || bcrypt::hash(pw, 12).unwrap_or_default()).await.unwrap_or_default();
        }
    }
}

async fn get_config_toml(State(app): State<Arc<App>>, Extension(IsAdmin(admin)): Extension<IsAdmin>) -> Response {
    match redacted(&saved_config(&app).upgraded(), admin).to_toml() {
        Ok(t) => ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], t).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Save the config given as TOML text (the text editor).
async fn put_config_toml(State(app): State<Arc<App>>, login: Option<Extension<LoginName>>, axum::extract::Query(from): axum::extract::Query<SaveFrom>, body: String) -> (StatusCode, Json<CheckView>) {
    match Config::from_toml(&body) {
        Ok(c) => put_config(State(app), login, axum::extract::Query(from), Json(c)).await,
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, Json(toml_error(e))),
    }
}

/// Config JSON to TOML text: the text tab of the editor shows the state of the forms.
async fn render_config(Json(c): Json<Config>) -> Response {
    match c.to_toml() {
        Ok(t) => ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], t).into_response(),
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e.to_string()).into_response(),
    }
}

/// TOML text to config JSON: edits in the text tab go back to the forms.
async fn parse_config(body: String) -> Response {
    match Config::from_toml(&body) {
        Ok(c) => Json(c).into_response(),
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e.to_string()).into_response(),
    }
}

/// A new API token: the token itself (shown once) and its SHA-256 for the config.
async fn new_token() -> Json<serde_json::Value> {
    let t = crate::auth::random_hex(24);
    Json(serde_json::json!({ "token": t, "sha256": crate::auth::sha256_hex(&t) }))
}

/// Save a config: refused with errors; the file it replaces goes to <name>.history/ (last 50
/// kept). What is saved runs once it is applied (`apply`), or at the next start.
async fn put_config(
    State(app): State<Arc<App>>,
    login: Option<Extension<LoginName>>,
    axum::extract::Query(from): axum::extract::Query<SaveFrom>,
    Json(c): Json<Config>,
) -> (StatusCode, Json<CheckView>) {
    let who = login.map(|Extension(LoginName(n))| n).unwrap_or_default();
    save_config(&app, c, &who, &from.tab).await
}

async fn save_config(app: &App, mut c: Config, who: &str, tab: &str) -> (StatusCode, Json<CheckView>) {
    restore_secrets(&mut c, &saved_config(app));
    hash_passwords(&mut c).await;
    // the sub-channel numbers the stations have on air are written down: taking one off later
    // does not move the others
    c.pin_subchannels(Some(&app.run().config));
    let view = check_view(&c);
    if view.issues.iter().any(|i| i.level == "error") {
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(view));
    }
    let res = (|| -> anyhow::Result<()> {
        let path = &app.config_path;
        let hist = path.with_extension("history");
        std::fs::create_dir_all(&hist)?;
        if path.exists() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
            std::fs::copy(path, hist.join(format!("{stamp}.toml")))?;
            let mut old: Vec<_> = std::fs::read_dir(&hist)?.filter_map(|e| e.ok().map(|e| e.path())).collect();
            old.sort();
            while old.len() > 50 {
                let _ = std::fs::remove_file(old.remove(0));
            }
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, c.to_toml()?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    })();
    match res {
        Ok(()) => {
            app.editing.saved(who, tab);
            crate::events::log("config", format!("saved to {}{}", app.config_path.display(), if who.is_empty() { String::new() } else { format!(" by {who}") }));
            (StatusCode::OK, Json(view))
        }
        Err(e) => {
            let mut v = view;
            v.issues.push(IssueView { level: "error", place: "save".into(), message: e.to_string() });
            (StatusCode::INTERNAL_SERVER_ERROR, Json(v))
        }
    }
}

async fn sources(State(app): State<Arc<App>>) -> Json<Vec<crate::encoders::SourceStats>> {
    let run = app.run();
    Json(run.sources.iter().map(|s| s.stats.lock().clone()).collect())
}

#[derive(serde::Deserialize)]
struct Announce {
    /// service id of the mux (its audio carries the announcement)
    service: String,
    /// cluster id; an alarm always goes in cluster 255
    #[serde(default)]
    cluster: u8,
    /// "traffic", "news", ... or "alarm"
    #[serde(rename = "type")]
    kind: String,
    /// seconds until it ends by itself (default 120, at most 1800); 0 ends it now
    #[serde(default)]
    seconds: Option<u64>,
    /// an alarm needs "ALARM" here
    #[serde(default)]
    confirm: String,
}

/// Start one type of announcement in a cluster. Types of one cluster run side by side on one
/// station: a type started on another station ends those of its cluster that ran elsewhere.
async fn announce(State(app): State<Arc<App>>, Path(id): Path<String>, Json(a): Json<Announce>) -> (StatusCode, String) {
    let run = app.run();
    let Some(m) = run.muxes.iter().find(|m| m.id == id) else { return (StatusCode::NOT_FOUND, "no such mux".into()) };
    let Some(flags) = dabforge_mux::plan::ann_bit(&a.kind) else { return (StatusCode::BAD_REQUEST, "unknown announcement type".into()) };
    let alarm = flags == 1;
    let cluster = if alarm { 0xFF } else { a.cluster };
    if a.seconds == Some(0) {
        let n = stop_announcements(m, Some(cluster), Some(flags));
        crate::events::log("announcement", format!("{id}: {} cluster {cluster} stopped", a.kind));
        return (StatusCode::OK, format!("ok, {n} stopped"));
    }
    if cluster == 0 || (cluster == 0xFF) != alarm {
        return (StatusCode::BAD_REQUEST, "cluster 1..254 (255 is the alarm)".into());
    }
    if alarm {
        if !m.alarm {
            return (StatusCode::FORBIDDEN, "alarm announcements are not enabled for this mux".into());
        }
        if a.confirm != "ALARM" {
            return (StatusCode::PRECONDITION_REQUIRED, "an alarm needs confirm: \"ALARM\"".into());
        }
    }
    let Some(subch) = m.service_subch.iter().find(|(s, _)| *s == a.service).map(|(_, c)| *c) else {
        return (StatusCode::BAD_REQUEST, "no such service".into());
    };
    let secs = a.seconds.unwrap_or(120).min(1800);
    let mut list = m.announcements.lock();
    // the same type again starts it anew; the cluster on another station moves there
    list.retain(|x| x.cluster != cluster || (x.flags != flags && x.subch_id == subch));
    list.push(dabforge_mux::Announcement { cluster, flags, subch_id: subch, until: std::time::Instant::now() + std::time::Duration::from_secs(secs), ended_at: None });
    crate::events::log("announcement", format!("{id}: {} cluster {cluster} on {} for {secs} s", a.kind, a.service));
    (StatusCode::OK, "ok".into())
}

#[derive(serde::Deserialize, Default)]
struct StopAnnouncement {
    /// only this cluster (else all)
    #[serde(default)]
    cluster: Option<u8>,
    /// only this type (else all of the cluster)
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

/// End announcements that run: receivers are told they ended and go back.
fn stop_announcements(m: &crate::muxrt::MuxRt, cluster: Option<u8>, flags: Option<u16>) -> usize {
    let now = std::time::Instant::now();
    let mut list = m.announcements.lock();
    let mut n = 0;
    for x in list.iter_mut().filter(|x| x.ended_at.is_none() && cluster.is_none_or(|c| x.cluster == c) && flags.is_none_or(|f| x.flags == f)) {
        x.ended_at = Some(now);
        n += 1;
    }
    n
}

/// Stop announcements: all of them, those of a cluster, or one type (`{"type": "alarm"}` ends the
/// alarm). Needs no confirmation.
async fn announce_stop(State(app): State<Arc<App>>, Path(id): Path<String>, body: Option<Json<StopAnnouncement>>) -> (StatusCode, String) {
    let run = app.run();
    let Some(m) = run.muxes.iter().find(|m| m.id == id) else { return (StatusCode::NOT_FOUND, "no such mux".into()) };
    let Json(s) = body.unwrap_or_default();
    let flags = match s.kind.as_deref() {
        Some(k) => match dabforge_mux::plan::ann_bit(k) {
            Some(f) => Some(f),
            None => return (StatusCode::BAD_REQUEST, "unknown announcement type".into()),
        },
        None => None,
    };
    let cluster = if flags == Some(1) { Some(0xFF) } else { s.cluster };
    let n = stop_announcements(m, cluster, flags);
    let what = match (&s.kind, cluster) {
        (Some(k), Some(c)) => format!("{k} cluster {c}"),
        (Some(k), None) => k.clone(),
        (None, Some(c)) => format!("cluster {c}"),
        (None, None) => "all".into(),
    };
    crate::events::log("announcement", format!("{id}: {what} stopped ({n} ran)"));
    (StatusCode::OK, format!("ok, {n} stopped"))
}

/// The announcements that run now on a mux.
async fn announcements(State(app): State<Arc<App>>, Path(id): Path<String>) -> Result<Json<Vec<crate::muxrt::Announcing>>, (StatusCode, String)> {
    let run = app.run();
    let Some(m) = run.muxes.iter().find(|m| m.id == id) else { return Err((StatusCode::NOT_FOUND, "no such mux".into())) };
    Ok(Json(m.announcing()))
}

#[derive(serde::Deserialize)]
struct Enable {
    enabled: bool,
}

/// Switch a service of a running mux on or off the service list (until the next start; the config
/// keeps its `enabled`).
async fn enable_service(State(app): State<Arc<App>>, Path((id, service)): Path<(String, String)>, Json(e): Json<Enable>) -> (StatusCode, String) {
    let run = app.run();
    let Some(m) = run.muxes.iter().find(|m| m.id == id) else { return (StatusCode::NOT_FOUND, "no such mux".into()) };
    let Some(sid) = run.config.muxes.iter().find(|x| x.id == id).and_then(|x| x.services.iter().find(|s| s.id == service)).map(|s| s.sid.0) else {
        return (StatusCode::NOT_FOUND, "no such service".into());
    };
    let mut off = m.manual_off.lock();
    if e.enabled {
        off.remove(&sid);
    } else {
        off.insert(sid);
    }
    crate::events::log("service", format!("{id}: {service} switched {} by hand", if e.enabled { "on" } else { "off" }));
    (StatusCode::OK, "ok".into())
}

#[derive(serde::Deserialize)]
struct RenderReq {
    source: String,
    output: String,
    template: dabforge_config::SlideTemplate,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
    /// render as the notice (text fields line1..line5)
    #[serde(default)]
    notice: bool,
}

/// Preview of a template of the slide editor with the output's logos and the cover of what plays now.
async fn render_slide(State(app): State<Arc<App>>, Json(r): Json<RenderReq>) -> Response {
    let run = app.run();
    let sls = run.config.sources.iter().find(|s| s.id == r.source).and_then(|s| s.outputs.iter().find(|o| o.id == r.output)).and_then(|o| o.sls.clone()).unwrap_or_default();
    let cover = run.outputs.iter().find(|o| o.source == r.source && o.output == r.output).and_then(|o| o.status.lock().cover.clone());
    let jpeg = tokio::task::spawn_blocking(move || {
        let assets = dabforge_sls::Assets::load(&sls);
        let label = dabforge_sls::Style::of(&sls).now_label;
        let d = dabforge_sls::template::Data { artist: if r.notice { "" } else { &r.artist }, title: if r.notice { "" } else { &r.title }, label: &label, station: "", lines: &sls.notice_lines };
        let img = dabforge_sls::template::render(&r.template, &assets, &d, if r.notice { None } else { cover.as_deref() });
        dabforge_sls::encode_jpeg(&img, sls.max_bytes.unwrap_or(50_000))
    })
    .await
    .unwrap_or_default();
    ([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-store")], jpeg).into_response()
}

#[derive(serde::Deserialize)]
struct LookReq {
    /// the station: when it runs, its cover and song of now are shown
    #[serde(default)]
    station: String,
    /// the slide settings as they are being edited (saved or not)
    sls: dabforge_config::Sls,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
    /// the station's name, for looks that write it where there is no logo
    #[serde(default)]
    name: String,
    /// a notice instead of a song
    #[serde(default)]
    notice: Option<dabforge_config::Notice>,
}

/// A slide as the given settings draw it: a song in the chosen look, or a notice. For the gallery of
/// looks and the notice editor.
async fn render_look(State(app): State<Arc<App>>, Json(mut r): Json<LookReq>) -> Response {
    // the variables in its texts as they stand on the first mux that carries the station
    let vars = saved_config(&app).upgraded().vars_of(&r.station);
    r.sls = dabforge_config::vars::expanded(&r.sls, &vars);
    r.notice = r.notice.as_ref().map(|n| dabforge_config::vars::expanded(n, &vars));
    let run = app.run();
    let live = run.outputs.iter().find(|o| o.source == r.station).map(|o| {
        let st = o.status.lock();
        (st.cover.clone(), st.item.clone())
    });
    let (cover, item) = live.unwrap_or((None, None));
    let jpeg = tokio::task::spawn_blocking(move || {
        let style = dabforge_sls::Style::of(&r.sls);
        let assets = dabforge_sls::Assets::load(&r.sls);
        let img = match &r.notice {
            // as on air: its own picture, the station's template of the notices, or its look
            Some(n) => dabforge_sls::notice_slide(&r.sls, &style, &assets, n, &r.name),
            None => {
                let song = item.filter(|i| i.is_song());
                let (artist, title) = match (&song, r.artist.is_empty() && r.title.is_empty()) {
                    (Some(i), true) => (i.artist.clone(), i.title.clone()),
                    (_, true) => ("Artist Name".to_string(), "Song Title".to_string()),
                    _ => (r.artist.clone(), r.title.clone()),
                };
                // something to show in every look: a next song, the cover again as the ones before
                let extra = dabforge_sls::Extra {
                    next: song.as_ref().and_then(|i| i.next.clone()).or_else(|| Some(("Next Artist".into(), "The Song After".into()))),
                    recent: cover.iter().map(|c| c.as_ref().clone()).cycle().take(3).collect(),
                    clock: None,
                    station: r.name.clone(),
                };
                match &r.sls.template {
                    // as on air: the station's own design of the song slide
                    Some(t) => {
                        let d = dabforge_sls::template::Data { artist: &artist, title: &title, label: &style.now_label, station: &r.name, lines: &r.sls.notice_lines };
                        dabforge_sls::template::render(t, &assets, &d, cover.as_deref())
                    }
                    None => dabforge_sls::song_with(&style, &assets, &artist, &title, cover.as_deref(), &extra),
                }
            }
        };
        dabforge_sls::encode_jpeg(&img, r.sls.max_bytes.unwrap_or(50_000))
    })
    .await
    .unwrap_or_default();
    ([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-store")], jpeg).into_response()
}

/// The guide of a mux of the running config, as the web serves it: SI.xml and the logos next to it
/// (for radios with internet, RadioDNS). No login: it is what goes on air anyway.
async fn spi_file(State(app): State<Arc<App>>, Path((mux, file)): Path<(String, String)>) -> Response {
    let run = app.run();
    let doc = run.config.muxes.iter().find(|m| m.id == mux).and_then(|m| {
        m.subchannels.iter().find_map(|s| match &s.input {
            dabforge_config::Input::Spi { doc, .. } => Some(doc.clone()),
            _ => None,
        })
    });
    let Some(doc) = doc else { return StatusCode::NOT_FOUND.into_response() };
    let radiodns = run.config.muxes.iter().find(|m| m.id == mux).is_some_and(|m| m.subchannels.iter().any(|s| matches!(s.input, dabforge_config::Input::Spi { radiodns: true, .. })));
    let guides = run.guides.clone();
    let made = tokio::task::spawn_blocking(move || {
        let mut found = if radiodns { dabforge_content::radiodns::lookup(&doc) } else { Default::default() };
        found.extend(guides.found(&doc));
        dabforge_content::spi::web(&doc, &found, dabforge_monitor::unix_now())
    })
    .await;
    let Ok((xml, logos)) = made else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
    if file == "SI.xml" {
        return ([(header::CONTENT_TYPE, "application/xml; charset=utf-8")], xml).into_response();
    }
    match logos.into_iter().find(|l| l.name == file) {
        Some(l) => ([(header::CONTENT_TYPE, "image/png")], l.png).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Where pictures uploaded in the UI are kept: next to the config file.
fn media_dir(app: &App) -> std::path::PathBuf {
    app.config_path.with_extension("media")
}

/// A name that is safe as a part of a path.
fn safe(name: &str) -> Option<String> {
    (!name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then(|| name.to_string())
}

/// A picture uploaded for a station: its logo, its wide logo, or a logo made for one size
/// ("32x32": it must be that size). Kept as PNG; the answer names the file for the config.
async fn put_media(State(app): State<Arc<App>>, Path((station, slot)): Path<(String, String)>, body: axum::body::Bytes) -> (StatusCode, Json<serde_json::Value>) {
    let err = |text: String| (StatusCode::UNPROCESSABLE_ENTITY, Json(serde_json::json!({ "error": text })));
    let (Some(station), Some(slot)) = (safe(&station), safe(&slot)) else { return err("a name with other characters than letters, digits, - and _".into()) };
    let Ok(img) = image::load_from_memory(&body) else { return err("not a PNG or JPEG picture".into()) };
    if let Some((w, h)) = slot.split_once('x').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))) {
        if (img.width(), img.height()) != (w, h) {
            return err(format!("this picture is {}x{}, the place is for {w}x{h}", img.width(), img.height()));
        }
    }
    let dir = media_dir(&app).join(&station);
    let path = dir.join(format!("{slot}.png"));
    let saved = std::fs::create_dir_all(&dir).and_then(|_| {
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(std::io::Error::other)?;
        std::fs::write(&path, out)
    });
    match saved {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "path": path.display().to_string(), "width": img.width(), "height": img.height() }))),
        Err(e) => err(format!("not saved: {e}")),
    }
}

#[derive(serde::Deserialize)]
struct LogoReq {
    /// the config as it is being edited
    config: Config,
    station: String,
    width: u32,
    height: u32,
}

/// The logo of a station in one size, as the guide would send it with the settings given.
async fn logo_preview(Json(r): Json<LogoReq>) -> Response {
    let Some(st) = r.config.stations.iter().find(|s| s.id == r.station) else { return StatusCode::NOT_FOUND.into_response() };
    let svc = dabforge_config::SpiService {
        logo: st.logo.clone().or_else(|| st.sls.as_ref().and_then(|s| s.logo.clone())).filter(|p| !p.trim().is_empty()),
        logo_wide: st.sls.as_ref().and_then(|s| s.logo_wide.clone()).filter(|p| !p.trim().is_empty()),
        logo_sizes: st.logo_sizes.clone(),
        logo_zoom: st.logo_zoom,
        logo_background: st.logo_background.clone(),
        ..Default::default()
    };
    let (w, h) = (r.width.clamp(8, 600), r.height.clamp(8, 600));
    match tokio::task::spawn_blocking(move || dabforge_content::spi::logo_of(&svc, w, h)).await.ok().flatten() {
        Some(png) => ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-store")], png).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(serde::Deserialize)]
struct SpiPreviewReq {
    /// the config as it is being edited
    config: Config,
    mux: String,
}

/// The guide a mux of the given config (saved or not) would send: the XML, what stations lack, and
/// how long one round of the carousel takes.
async fn spi_preview(State(app): State<Arc<App>>, Json(r): Json<SpiPreviewReq>) -> Response {
    let run = app.run();
    let guides = run.guides.clone();
    let Some(m) = r.config.muxes.iter().find(|m| m.id == r.mux) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(doc) = r.config.spi_doc(m) else { return StatusCode::NOT_FOUND.into_response() };
    let bitrate = m.spi.as_ref().map(|s| s.bitrate).unwrap_or(16);
    let radiodns = m.spi.as_ref().is_some_and(|s| s.source.as_deref() == Some("radiodns"));
    let out = tokio::task::spawn_blocking(move || {
        let now = dabforge_monitor::unix_now();
        let mut found = if radiodns { dabforge_content::radiodns::lookup(&doc) } else { Default::default() };
        found.extend(guides.found(&doc));
        let built = dabforge_content::spi::Carousel::new(1, usize::from(dabforge_config::packet_len_for(bitrate))).with_bitrate(bitrate).build_with(&doc, &found, now);
        serde_json::json!({
            "xml": built.xml,
            "xmlAir": built.xml_air,
            "gaps": dabforge_content::spi::gaps(&built.doc, &found),
            "radiodns": doc.services.iter().map(|s| serde_json::json!({ "label": s.label, "found": found.get(&s.sid).map(|f| f.from.clone()) })).collect::<Vec<_>>(),
            "stations": doc.services.len(),
            "logos": built.logos.iter().map(|l| serde_json::json!({ "name": l.name, "sid": l.sid, "width": l.width, "height": l.height, "bytes": l.png.len() })).collect::<Vec<_>>(),
            "bytes": built.packets.len(),
            "round_s": (built.packets.len() as f64 * 8.0 / (f64::from(bitrate.max(8)) * 1000.0)).ceil(),
        })
    })
    .await
    .unwrap_or_default();
    Json(out).into_response()
}

#[derive(serde::Deserialize)]
struct ProbeReq {
    edi: String,
}

/// What mux answers at an EDI address (before it is added to the watched ones).
async fn probe_edi(Json(r): Json<ProbeReq>) -> Json<crate::watch::Probe> {
    let edi = r.edi.trim().trim_start_matches("tcp://").to_string();
    Json(tokio::task::spawn_blocking(move || crate::watch::probe(&edi, std::time::Duration::from_secs(6))).await.unwrap_or_else(|_| crate::watch::Probe {
        connected: false,
        error: Some("the look failed".into()),
        eid: None,
        label: String::new(),
        services: Vec::new(),
    }))
}

/// A test message to the alert channels of the settings given (saved or not; secrets shown as
/// "***" are the saved ones).
async fn test_alert(State(app): State<Arc<App>>, Json(mut a): Json<dabforge_config::Alerts>) -> Json<serde_json::Value> {
    if let Some(saved) = saved_config(&app).alerts {
        for (mine, theirs) in [(&mut a.telegram_token, saved.telegram_token), (&mut a.slack_webhook, saved.slack_webhook), (&mut a.discord_webhook, saved.discord_webhook)] {
            if mine.as_deref() == Some("***") {
                *mine = theirs;
            }
        }
    }
    let sent = tokio::task::spawn_blocking(move || crate::alerts::send_to_all(&a, "test message: alerts reach this channel")).await.unwrap_or_default();
    Json(serde_json::json!(sent.iter().map(|(ch, r)| serde_json::json!({ "channel": ch, "ok": r.is_ok(), "error": r.as_ref().err() })).collect::<Vec<_>>()))
}

/// The looks, font pairs and notice icons there are.
async fn slide_choices() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "looks": dabforge_sls::all_looks().iter().map(|(id, name, about)| serde_json::json!({ "id": id, "name": name, "about": about, "page": dabforge_sls::html::page(id).is_some() })).collect::<Vec<_>>(),
        "fonts": dabforge_sls::PAIRS.iter().map(|(id, name, _, _)| serde_json::json!({ "id": id, "name": name })).collect::<Vec<_>>(),
        "icons": dabforge_sls::icons::ICONS,
        "notice_looks": dabforge_sls::NOTICE_LOOKS.iter().map(|(id, name, about)| serde_json::json!({ "id": id, "name": name, "about": about })).collect::<Vec<_>>(),
    }))
}

async fn starter(Path(style): Path<String>) -> Json<dabforge_config::SlideTemplate> {
    Json(dabforge_sls::template::starter(&style))
}

async fn events() -> Json<Vec<crate::events::Event>> {
    Json(crate::events::recent(300))
}

/// The config as a TOML file (secrets hidden), to keep or to move to another instance.
async fn export_config(State(app): State<Arc<App>>, Extension(IsAdmin(admin)): Extension<IsAdmin>) -> Response {
    match redacted(&saved_config(&app).upgraded(), admin).to_toml() {
        Ok(t) => ([(header::CONTENT_TYPE, "application/toml"), (header::CONTENT_DISPOSITION, "attachment; filename=\"dabforge.toml\"")], t).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Prometheus text format.
async fn metrics(State(app): State<Arc<App>>) -> Response {
    let run = app.run();
    use std::fmt::Write;
    let mut o = String::new();
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    for s in &run.sources {
        let st = s.stats.lock().clone();
        let l = format!("source=\"{}\"", esc(&st.id));
        let _ = writeln!(o, "dabforge_source_connected{{{l}}} {}", u8::from(st.connected));
        if let Some(v) = st.level_db {
            let _ = writeln!(o, "dabforge_source_level_dbfs{{{l}}} {v}");
        }
        if let Some(v) = st.lufs_s {
            let _ = writeln!(o, "dabforge_source_loudness_lufs{{{l}}} {v}");
        }
        let _ = writeln!(o, "dabforge_source_silent_seconds{{{l}}} {}", st.silent_s);
        let _ = writeln!(o, "dabforge_source_noise_seconds{{{l}}} {}", st.noise_s);
        let _ = writeln!(o, "dabforge_source_superframes_total{{{l}}} {}", st.superframes);
    }
    for m in &run.muxes {
        let st = m.stats.lock().clone();
        let l = format!("mux=\"{}\"", esc(&st.id));
        let _ = writeln!(o, "dabforge_mux_frames_total{{{l}}} {}", st.frames);
        let _ = writeln!(o, "dabforge_mux_late_frames_total{{{l}}} {}", st.late);
        let _ = writeln!(o, "dabforge_mux_edi_clients{{{l}}} {}", st.clients.len());
        for sub in &st.subs {
            let _ = writeln!(o, "dabforge_subchannel_underruns_total{{{l},subchannel=\"{}\"}} {}", esc(&sub.id), sub.underruns);
        }
        for sv in &st.services {
            let _ = writeln!(o, "dabforge_service_signalled{{{l},service=\"{}\"}} {}", esc(&sv.id), u8::from(sv.signalled));
        }
    }
    for mon in &run.monitors {
        let live = mon.shared.live.read().clone();
        let l = format!("monitor=\"{}\"", esc(&mon.id));
        let _ = writeln!(o, "dabforge_monitor_connected{{{l}}} {}", u8::from(live.connected));
        for s in &live.services {
            let sl = format!("{l},sid=\"{:X}\",label=\"{}\"", s.sid, esc(&s.label));
            let _ = writeln!(o, "dabforge_monitor_au_errors_total{{{sl}}} {}", s.au_errors);
            if let Some(v) = s.level_db {
                let _ = writeln!(o, "dabforge_monitor_level_dbfs{{{sl}}} {v}");
            }
            let _ = writeln!(o, "dabforge_monitor_service_ok{{{sl}}} {}", u8::from(s.state == dabforge_monitor::ServiceState::Ok));
        }
    }
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], o).into_response()
}

async fn muxes(State(app): State<Arc<App>>) -> Json<Vec<crate::muxrt::MuxStats>> {
    let run = app.run();
    Json(
        run.muxes
            .iter()
            .map(|m| {
                let mut st = m.stats.lock().clone();
                st.announcing = m.announcing();
                st
            })
            .collect(),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutputView {
    source: String,
    output: String,
    pad_socket: String,
    artist: String,
    title: String,
    label: String,
    label_running: bool,
    slide_kind: String,
    slide_bytes: usize,
    cover_found: bool,
    /// why the station's own text does not come
    text_error: Option<String>,
    /// the texts read from the texts file now
    file_texts: Vec<String>,
    /// the song the playout says comes next, and how far its slide is: "waiting", "sending",
    /// "ready" (it shows when the song starts)
    next_artist: String,
    next_title: String,
    next_slide: String,
    /// seconds from the start of a song at the playout to its start on air (measured)
    air_after_s: Option<f32>,
    /// the last slide sent ahead was whole so many seconds before its song (negative: after)
    ahead_s: Option<f32>,
    /// why the station's script gives no text now (the text made here goes out then)
    script_error: Option<String>,
    /// what the script wrote with console.log, newest last
    script_log: Vec<String>,
    /// the addresses the script reads: (address, HTTP status or 0, error)
    script_reads: Vec<(String, u16, Option<String>)>,
    /// when the script asked to be called besides the changes
    script_plan: Vec<String>,
}

async fn outputs(State(app): State<Arc<App>>) -> Json<Vec<OutputView>> {
    let run = app.run();
    Json(
        run.outputs
            .iter()
            .map(|o| {
                let st = o.status.lock();
                OutputView {
                    source: o.source.clone(),
                    output: o.output.clone(),
                    pad_socket: o.pad_socket.clone().unwrap_or_default(),
                    artist: st.item.as_ref().map(|i| i.artist.clone()).unwrap_or_default(),
                    title: st.item.as_ref().map(|i| i.title.clone()).unwrap_or_default(),
                    label: st.label.clone(),
                    label_running: st.label_running,
                    slide_kind: st.slide_kind.clone(),
                    slide_bytes: st.slide.as_ref().map(|s| s.len()).unwrap_or(0),
                    cover_found: st.cover_found,
                    text_error: st.error.clone(),
                    file_texts: st.file_texts.clone(),
                    next_artist: st.next_slide.as_ref().map(|(i, _)| i.artist.clone()).unwrap_or_default(),
                    next_title: st.next_slide.as_ref().map(|(i, _)| i.title.clone()).unwrap_or_default(),
                    next_slide: st.next_slide.as_ref().map(|(_, s)| s.to_string()).unwrap_or_default(),
                    air_after_s: st.air_after_s,
                    ahead_s: st.ahead_s,
                    script_error: st.script_error.clone(),
                    script_log: st.script_log.iter().cloned().collect(),
                    script_reads: st.script_reads.clone(),
                    script_plan: st.script_plan.clone(),
                }
            })
            .collect(),
    )
}

async fn output_slide(State(app): State<Arc<App>>, Path((source, output)): Path<(String, String)>) -> Response {
    let run = app.run();
    let slide = run.outputs.iter().find(|o| o.source == source && o.output == output).and_then(|o| o.status.lock().slide.clone());
    match slide {
        Some(s) => ([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-store")], s.as_ref().clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Serialize)]
struct History {
    labels: Vec<(u64, String)>,
    /// (unix seconds, kind, bytes); the picture at /api/output/<s>/<o>/history/<index>
    slides: Vec<(u64, String, usize)>,
}

async fn output_history(State(app): State<Arc<App>>, Path((source, output)): Path<(String, String)>) -> Response {
    let run = app.run();
    let Some(o) = run.outputs.iter().find(|o| o.source == source && o.output == output) else { return StatusCode::NOT_FOUND.into_response() };
    let st = o.status.lock();
    Json(History { labels: st.label_history.iter().rev().cloned().collect(), slides: st.slide_history.iter().rev().map(|(t, k, j)| (*t, k.clone(), j.len())).collect() }).into_response()
}

async fn history_slide(State(app): State<Arc<App>>, Path((source, output, i)): Path<(String, String, usize)>) -> Response {
    let run = app.run();
    let j = run.outputs.iter().find(|o| o.source == source && o.output == output).and_then(|o| o.status.lock().slide_history.iter().rev().nth(i).map(|(_, _, j)| j.clone()));
    match j {
        Some(j) => ([(header::CONTENT_TYPE, "image/jpeg")], j.as_ref().clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(serde::Deserialize)]
struct Push {
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    duration: Option<f32>,
    /// the song after this one
    #[serde(default)]
    next: Option<PushNext>,
}

#[derive(serde::Deserialize)]
struct PushNext {
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
}

/// Now playing pushed by a playout.
async fn push_now_playing(State(app): State<Arc<App>>, Path(source): Path<String>, Json(p): Json<Push>) -> StatusCode {
    let run = app.run();
    let mut found = false;
    for o in run.outputs.iter().filter(|o| o.source == source) {
        *o.push.lock() = Some(dabforge_content::Item {
            artist: p.artist.trim().to_string(),
            title: p.title.trim().to_string(),
            cover_url: p.cover.clone(),
            duration_s: p.duration.map(|d| d as u32),
            next: p.next.as_ref().map(|n| (n.artist.trim().to_string(), n.title.trim().to_string())).filter(|(a, t)| !a.is_empty() || !t.is_empty()),
        });
        found = true;
    }
    if found {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

#[derive(serde::Deserialize)]
struct PushUpcoming {
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    cover: Option<String>,
    /// seconds until it starts at the playout
    in_s: f32,
}

/// The song that comes next, pushed by a playout with the seconds until it starts there: its slide
/// is sent ahead, so that it shows on radios when the song starts. Pushed again when that changes.
async fn push_upcoming(State(app): State<Arc<App>>, Path(source): Path<String>, Json(p): Json<PushUpcoming>) -> Response {
    if !p.in_s.is_finite() || !(-60.0..=3600.0).contains(&p.in_s) {
        return (StatusCode::BAD_REQUEST, "in_s: seconds until it starts, -60 to 3600").into_response();
    }
    let now = std::time::Instant::now();
    let at = if p.in_s >= 0.0 { now + std::time::Duration::from_secs_f32(p.in_s) } else { now.checked_sub(std::time::Duration::from_secs_f32(-p.in_s)).unwrap_or(now) };
    let item = dabforge_content::Item { artist: p.artist.trim().to_string(), title: p.title.trim().to_string(), cover_url: p.cover.clone(), ..Default::default() };
    let up = dabforge_content::Upcoming { item, at };
    set_upcoming(&app, &source, Some(up))
}

/// The song said to come next does not come: what went ahead of its slide is dropped, the slide on
/// air goes on.
async fn call_off_upcoming(State(app): State<Arc<App>>, Path(source): Path<String>) -> Response {
    set_upcoming(&app, &source, None)
}

/// An action for the station's script: its `dls(ctx)` is called at once with `ctx.event` "action"
/// and `ctx.action` what was sent (any JSON: a name, a text, ...).
async fn push_action(State(app): State<Arc<App>>, Path(source): Path<String>, Json(action): Json<serde_json::Value>) -> Response {
    if action.to_string().len() > 16_384 {
        return (StatusCode::PAYLOAD_TOO_LARGE, "an action is 16 kB at most").into_response();
    }
    let run = app.run();
    let Some(o) = run.outputs.iter().find(|o| o.source == source) else { return StatusCode::NOT_FOUND.into_response() };
    if !run.outputs.iter().any(|o| o.source == source && o.has_script()) {
        return (StatusCode::CONFLICT, format!("{source} has no text script")).into_response();
    }
    // the outputs of a station share it: each takes the action once
    o.actions.lock().push(action);
    StatusCode::ACCEPTED.into_response()
}

#[derive(serde::Deserialize)]
struct ScriptTry {
    /// the station whose `ctx` it gets (a made-up one when it does not run)
    #[serde(default)]
    source: String,
    script: String,
    /// the event it is called for ("song" when left out)
    #[serde(default)]
    event: Option<String>,
    /// for "cron": the name of the job
    #[serde(default)]
    job: Option<String>,
    /// for "action": what was pushed
    #[serde(default)]
    action: Option<serde_json::Value>,
}

const SCRIPT_EVENTS: [&str; 11] = ["start", "song", "item", "next", "text", "silence", "data", "rotate", "every", "cron", "action"];

/// A script tried out on what its station has now: what would go on air, its log and its errors.
/// For admins only (it may read the web).
async fn try_script(State(app): State<Arc<App>>, Json(t): Json<ScriptTry>) -> Response {
    let event = t.event.clone().unwrap_or_else(|| "song".into());
    if !SCRIPT_EVENTS.contains(&event.as_str()) {
        return (StatusCode::BAD_REQUEST, format!("event: one of {}", SCRIPT_EVENTS.join(", "))).into_response();
    }
    let (ctx, dl_plus) = {
        let run = app.run();
        let out = run.outputs.iter().find(|o| o.source == t.source);
        (out.and_then(|o| o.status.lock().ctx.clone()).unwrap_or_else(dabforge_content::sample_ctx), out.is_none_or(|o| o.dl_plus()))
    };
    let more = match event.as_str() {
        "cron" => serde_json::json!({ "job": t.job.clone().unwrap_or_default() }),
        "action" => serde_json::json!({ "action": t.action.clone().unwrap_or(serde_json::Value::Null) }),
        _ => serde_json::Value::Null,
    };
    match tokio::task::spawn_blocking(move || dabforge_content::try_script(&t.script, ctx, &event, more, dl_plus)).await {
        Ok(v) => Json(v).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "the try failed").into_response(),
    }
}

fn set_upcoming(app: &App, source: &str, up: Option<dabforge_content::Upcoming>) -> Response {
    let run = app.run();
    let mut found = false;
    for o in run.outputs.iter().filter(|o| o.source == source) {
        *o.upcoming.lock() = up.clone();
        found = true;
    }
    if found {
        StatusCode::NO_CONTENT.into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MuxView {
    #[serde(flatten)]
    live: LiveMux,
    /// EDI frames are coming in (the last one at most 5 s ago)
    on_air: bool,
    /// differences between the config and the air
    diff: Vec<String>,
    config_mux: Option<String>,
    planned_cu: Option<u32>,
    preview_url: Option<String>,
    /// watched because it runs here, not because the config names it
    own: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateView {
    version: &'static str,
    muxes: Vec<MuxView>,
}

async fn state(State(app): State<Arc<App>>) -> Json<StateView> {
    let run = app.run();
    let muxes = run
        .monitors
        .iter()
        .zip(run.monitor_cfgs.iter().zip(&run.monitor_own))
        .map(|(m, (cfg, own))| {
            let live = m.shared.live.read().clone();
            let planned = cfg.mux.as_ref().and_then(|id| run.planned(id));
            let planned = planned.as_ref();
            let on_air = live.connected && live.last_frame.is_some_and(|t| dabforge_monitor::unix_now().saturating_sub(t) < 5);
            MuxView {
                on_air,
                diff: planned.map(|p| diff(p, &live)).unwrap_or_default(),
                planned_cu: planned.map(cu_used),
                config_mux: cfg.mux.clone(),
                own: *own,
                preview_url: cfg.preview_url.clone().or_else(|| run.config.preview.as_ref().and_then(|p| p.public_url.clone())),
                live,
            }
        })
        .collect();
    Json(StateView { version: env!("CARGO_PKG_VERSION"), muxes })
}

/// Live data for the UI over a WebSocket: once a second the parts (state, outputs, muxes, sources,
/// events) that changed since the last message, as one JSON object.
async fn live(State(app): State<Arc<App>>, ws: axum::extract::ws::WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| live_loop(app, socket))
}

async fn live_loop(app: Arc<App>, mut socket: axum::extract::ws::WebSocket) {
    use axum::extract::ws::Message;
    let mut last: std::collections::HashMap<&'static str, String> = std::collections::HashMap::new();
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            m = socket.recv() => match m {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                _ => continue,
            },
        }
        let parts = [
            ("state", serde_json::to_value(state(State(app.clone())).await.0)),
            ("outputs", serde_json::to_value(outputs(State(app.clone())).await.0)),
            ("muxes", serde_json::to_value(muxes(State(app.clone())).await.0)),
            ("sources", serde_json::to_value(sources(State(app.clone())).await.0)),
            ("events", serde_json::to_value(events().await.0)),
        ];
        let mut changed = serde_json::Map::new();
        for (k, v) in parts {
            let Ok(v) = v else { continue };
            let text = v.to_string();
            if last.get(k) != Some(&text) {
                last.insert(k, text);
                changed.insert(k.into(), v);
            }
        }
        if changed.is_empty() {
            continue;
        }
        if socket.send(Message::Text(serde_json::Value::Object(changed).to_string().into())).await.is_err() {
            return;
        }
    }
}

async fn slide(State(app): State<Arc<App>>, Path((id, sid)): Path<(String, String)>) -> Response {
    let run = app.run();
    let sid = u32::from_str_radix(sid.trim_start_matches("0x"), 16).ok();
    let slide = run.monitors.iter().find(|m| m.id == id).and_then(|m| sid.and_then(|sid| m.shared.slides.read().get(&sid).cloned()));
    match slide {
        Some(s) => ([(header::CONTENT_TYPE, s.mime.clone()), (header::CACHE_CONTROL, "no-store".to_string())], s.data.as_ref().clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(rust_embed::RustEmbed)]
#[folder = "../../web/dist/"]
#[allow_missing = true]
struct Assets;

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "json" => "application/json",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

async fn assets(uri: Uri) -> Response {
    let mut path = uri.path().trim_start_matches('/').to_string();
    // an address of the API that is not there: not the page, which the UI would take for an answer
    if path.starts_with("api/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if path.is_empty() || (!path.contains('.') && Assets::get(&path).is_none()) {
        path = "index.html".into();
    }
    match Assets::get(&path) {
        Some(f) => ([(header::CONTENT_TYPE, mime(&path))], f.data.into_owned()).into_response(),
        None if path == "index.html" => {
            ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], "<!doctype html><title>DABforge</title><p>The web UI was not built into this binary. API: <a href=/api/state>/api/state</a>")
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = term => {}
    }
}

pub async fn serve(app: Arc<App>) -> anyhow::Result<()> {
    let addr = app.run().config.web.listen.clone();
    let router = Router::new()
        .route("/api/state", get(state))
        // not "/api/live": a browser opens a WebSocket without a Referer, and a GET of exactly that
        // address without one is what an intrusion prevention rule takes for a known piece of
        // malware calling home, so the browser of the panel was blocked
        .route("/api/live/ws", get(live))
        .route("/api/mux/{id}/slide/{sid}", get(slide))
        .route("/api/outputs", get(outputs))
        .route("/api/slide/render", axum::routing::post(render_slide))
        .route("/api/slide/look", axum::routing::post(render_look))
        .route("/api/slide/choices", get(slide_choices))
        .route("/api/monitor/probe", axum::routing::post(probe_edi))
        .route("/api/spi/preview", axum::routing::post(spi_preview))
        .route("/api/spi/logo", axum::routing::post(logo_preview))
        .route("/api/media/{station}/{slot}", axum::routing::put(put_media).layer(axum::extract::DefaultBodyLimit::max(8 << 20)))
        .route("/api/listen/status", get(crate::listen::status))
        .route("/api/update", get(crate::update::status))
        .route("/api/update/check", axum::routing::post(crate::update::check))
        .route("/api/update/install", axum::routing::post(crate::update::install_now))
        .route("/api/exchange/status", get(crate::exchange::status))
        .route("/api/exchange/look", axum::routing::post(crate::exchange::look))
        .route("/listen", axum::routing::any(crate::listen::redirect))
        .route("/listen/", axum::routing::any(crate::listen::proxy))
        .route("/listen/{*rest}", axum::routing::any(crate::listen::proxy))
        .route("/spi/{mux}/{file}", get(spi_file))
        .route("/api/alerts/test", axum::routing::post(test_alert))
        .route("/api/slide/starter/{style}", get(starter))
        // the look editor: the files of the folder of looks, and slides drawn from them unsaved
        .route("/api/looks", get(crate::looks_edit::list))
        .route(
            "/api/looks/file/{*path}",
            get(crate::looks_edit::get_file).put(crate::looks_edit::put_file).delete(crate::looks_edit::delete_file).layer(axum::extract::DefaultBodyLimit::max(crate::looks_edit::MAX_BYTES + 4096)),
        )
        .route("/api/looks/folder/{name}", axum::routing::delete(crate::looks_edit::delete_folder))
        .route("/api/looks/new", axum::routing::post(crate::looks_edit::new_look))
        .route("/api/looks/history", get(crate::looks_edit::history))
        .route("/api/looks/preview", axum::routing::post(crate::looks_edit::preview).layer(axum::extract::DefaultBodyLimit::max(crate::looks_edit::MAX_BYTES)))
        .route("/api/muxes", get(muxes))
        .route("/api/events", get(events))
        .route("/api/config/export", get(export_config))
        .route("/metrics", get(metrics))
        .route("/api/mux/{id}/announce", get(announcements).post(announce))
        .route("/api/mux/{id}/announce/stop", axum::routing::post(announce_stop))
        .route("/api/mux/{id}/service/{service}", axum::routing::post(enable_service))
        .route("/api/sources", get(sources))
        .route("/api/output/{source}/{output}/slide", get(output_slide))
        .route("/api/output/{source}/{output}/history", get(output_history))
        .route("/api/output/{source}/{output}/history/{i}", get(history_slide))
        .route("/api/nowplaying/{source}", axum::routing::post(push_now_playing))
        .route("/api/nowplaying/{source}/next", axum::routing::post(push_upcoming).delete(call_off_upcoming))
        .route("/api/nowplaying/{source}/action", axum::routing::post(push_action))
        .route("/api/script/try", axum::routing::post(try_script))
        .route("/api/config", get(get_config).put(put_config))
        .route("/api/config/check", axum::routing::post(check_config))
        .route("/api/config/toml", get(get_config_toml).put(put_config_toml))
        .route("/api/config/toml/check", axum::routing::post(check_config_toml))
        .route("/api/config/status", get(config_status))
        .route("/api/config/editing", axum::routing::post(config_editing))
        .route("/api/apply", axum::routing::post(apply))
        .route("/api/restart", axum::routing::post(restart))
        .route("/api/config/render", axum::routing::post(render_config))
        .route("/api/config/parse", axum::routing::post(parse_config))
        .route("/api/token/new", axum::routing::post(new_token))
        .route("/api/login", axum::routing::post(crate::auth::login))
        .route("/api/logout", axum::routing::post(crate::auth::logout))
        .route("/api/me", get(crate::auth::me))
        .fallback(assets)
        .layer(axum::middleware::from_fn_with_state(app.clone(), crate::auth::guard))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    eprintln!("web UI on http://{addr}");
    axum::serve(listener, router.into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WITH_SECRETS: &str = r#"
[[web.user]]
name = "ann"
password = "$2b$12$abcdefghijklmnopqrstuv"
role = "admin"

[preview]
url = "http://receiver.example:3222"
token = "0123456789abcdef0123456789abcdef"

[[station]]
id = "one"
label = "Radio One"
short_label = "One"
sid = "0x4001"
inputs = ["https://user:secret@stream.example/one", "https://backup.example/one"]

[station.dls]
url = "https://titles:secret@titler.example/dls"
script = "function dls(ctx) { return http.get('https://api.example/now', { headers: { 'X-Key': 'secret' } }) ? 'a' : 'b' }"
"#;

    #[test]
    fn secrets_are_for_admins_and_come_back_when_saved() {
        let saved = Config::from_toml(WITH_SECRETS).unwrap();
        let text = |c: &Config| c.to_toml().unwrap();

        // an admin sees the addresses whole, to change them; the receiver's secret is hidden
        let for_admin = redacted(&saved, true);
        assert!(text(&for_admin).contains("https://user:secret@stream.example/one"));
        assert!(!text(&for_admin).contains("0123456789abcdef"));
        assert!(!text(&for_admin).contains("$2b$12$"));

        // any other login: nothing of the secrets, the addresses without their logins
        let for_others = redacted(&saved, false);
        let shown = format!("{}\n{}", text(&for_others), serde_json::to_string(&for_others).unwrap());
        for secret in ["secret", "user:", "titles:", "0123456789abcdef", "$2b$12$"] {
            assert!(!shown.contains(secret), "{secret} in {shown}");
        }
        assert!(shown.contains("https://***@stream.example/one") && shown.contains("https://backup.example/one"));
        assert!(shown.contains("https://***@titler.example/dls"));
        assert_eq!(for_others.stations[0].dls.as_ref().and_then(|d| d.script.as_deref()), Some("***"));
        assert_eq!(for_others.stations.len(), 1, "the rest of the config is as it was");

        // what an admin saves keeps the secrets that came back as "***"
        let mut sent = for_admin.clone();
        restore_secrets(&mut sent, &saved);
        assert_eq!(sent, saved);
    }
}
