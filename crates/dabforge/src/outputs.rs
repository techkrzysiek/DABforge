//! PAD of encoder outputs: label and slides of the programme. External odr-audioenc processes get it
//! over their PAD socket (instead of odr-padenc); encoders inside DABforge take it directly.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dabforge_config::Config;
use dabforge_content::{ActionSlot, Programme, PushSlot, Source, Status, UpcomingSlot};
use dabforge_pad::PadEncoder;
use parking_lot::Mutex;

#[derive(Clone)]
pub struct OutputRt {
    pub source: String,
    pub output: String,
    pub pad_socket: Option<String>,
    pub status: Arc<Mutex<Status>>,
    pub push: PushSlot,
    /// the song the playout says comes next (its slide goes ahead)
    pub upcoming: UpcomingSlot,
    /// actions pushed for the station's script
    pub actions: ActionSlot,
    pub pad: Arc<Mutex<PadEncoder>>,
    /// seconds of silence of the source, for the silence text of the DLS
    pub silence: Arc<std::sync::atomic::AtomicU32>,
    /// what its programme was made of: where the titles come from, the text, the slides
    made_of: (Option<dabforge_config::NowPlaying>, Option<dabforge_config::Dls>, Option<dabforge_config::Sls>, std::collections::BTreeMap<String, String>),
    pad_len: u16,
    /// ends the programme
    stop: Arc<AtomicBool>,
    /// ends the PAD socket
    socket_stop: Arc<AtomicBool>,
    thread: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
}

impl OutputRt {
    /// Its text comes from a script of the station.
    pub fn has_script(&self) -> bool {
        self.made_of.1.as_ref().and_then(|d| d.script.as_deref()).is_some_and(|s| !s.trim().is_empty())
    }

    /// Its text goes out with DL Plus.
    pub fn dl_plus(&self) -> bool {
        self.made_of.1.as_ref().is_none_or(|d| d.dl_plus)
    }

    pub fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.socket_stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Copies the silence of every source to its outputs (once a second).
pub fn link_silence(outputs: &[OutputRt], sources: &[crate::encoders::SourceRt]) {
    for o in outputs {
        let Some(src) = sources.iter().find(|s| s.id == o.source) else { continue };
        let s = src.stats.lock().clone();
        // nothing known (no stream yet): no silence text
        let v = if s.level_db.is_some() { s.silent_s } else { 0 };
        o.silence.store(v, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Encoder outputs that are encoded here: taken by a mux DABforge runs, or given to partners.
pub fn encoded_here(cfg: &Config) -> std::collections::HashSet<String> {
    let mut used: std::collections::HashSet<String> = cfg
        .muxes
        .iter()
        .filter(|m| m.active)
        .flat_map(|m| m.subchannels.iter())
        .filter_map(|s| match &s.input {
            dabforge_config::Input::Encoder { output, external_zmq: None } => Some(output.clone()),
            _ => None,
        })
        .collect();
    for p in &cfg.partners {
        used.extend(p.gives.iter().map(|g| format!("{}/{}", g.station, dabforge_config::Give::output_id(&p.id))));
    }
    used
}

/// The programme (text, slides) of every encoder output that has PAD. One that `prev` has with
/// the same settings goes on; one whose text or slides changed gets a new programme on the same
/// PAD encoder, so the sound encoder that reads it is not touched.
pub fn start(cfg: &Config, prev: &[OutputRt], w: &mut crate::runtime::Wiring, later: &mut crate::runtime::Later, lines: &mut Vec<String>) -> Vec<OutputRt> {
    use std::sync::atomic::Ordering;
    let mut out: Vec<OutputRt> = Vec::new();
    let used = encoded_here(cfg);
    for src in &cfg.sources {
        // what the playout pushes stays with the station
        let push: PushSlot = prev.iter().find(|o| o.source == src.id).map(|o| o.push.clone()).unwrap_or_default();
        let upcoming: UpcomingSlot = prev.iter().find(|o| o.source == src.id).map(|o| o.upcoming.clone()).unwrap_or_default();
        let actions: ActionSlot = prev.iter().find(|o| o.source == src.id).map(|o| o.actions.clone()).unwrap_or_default();
        let mut changed = false;
        for o in &src.outputs {
            // PAD only for outputs encoded here or answered over a PAD socket
            if o.pad_len == 0 || (o.pad_socket.is_none() && !used.contains(&format!("{}/{}", src.id, o.id))) {
                continue;
            }
            let name = format!("{}/{}", src.id, o.id);
            let made_of = (src.now_playing.clone(), o.dls.clone(), o.sls.clone(), o.vars.clone());
            let old = prev.iter().find(|r| r.source == src.id && r.output == o.id);
            let same_pad = old.filter(|r| r.pad_len == o.pad_len && r.pad_socket == o.pad_socket);
            if let Some(r) = same_pad.filter(|r| r.made_of == made_of) {
                out.push(r.clone());
                continue;
            }
            let pad = match same_pad {
                Some(r) => r.pad.clone(),
                None => match PadEncoder::new(usize::from(o.pad_len)) {
                    Ok(p) => Arc::new(Mutex::new(p)),
                    Err(e) => {
                        w.problem(format!("output {name}: {e}"));
                        continue;
                    }
                },
            };
            // the programme before this one ends first
            let before = old.and_then(|r| {
                r.stop.store(true, Ordering::Relaxed);
                if same_pad.is_none() {
                    r.socket_stop.store(true, Ordering::Relaxed);
                }
                r.thread.lock().take()
            });
            changed |= old.is_some();
            let socket_stop = match same_pad {
                Some(r) => r.socket_stop.clone(),
                None => {
                    let stop = Arc::new(AtomicBool::new(false));
                    #[cfg(unix)]
                    if let Some(ident) = o.pad_socket.clone() {
                        let (p, st, n) = (pad.clone(), stop.clone(), name.clone());
                        let made = std::thread::Builder::new().name(format!("pad-{n}")).spawn(move || {
                            if let Err(e) = dabforge_pad::socket::serve(&ident, p, st) {
                                eprintln!("PAD {n}: socket {ident}: {e}");
                            }
                        });
                        if let Err(e) = made {
                            w.problem(format!("output {name}: {e}"));
                        }
                    }
                    stop
                }
            };
            let source = src.now_playing.as_ref().map(|np| Source::new(np, push.clone()));
            let mut prog = Programme::new(o.dls.clone(), o.sls.clone(), source, pad.clone());
            prog.text_vars(o.vars.clone());
            prog.pad_frames_per_second(dabforge_config::frames_per_second(o.codec.resolved(o.bitrate), o.sample_rate) as f32);
            if matches!(src.now_playing, Some(dabforge_config::NowPlaying::Text)) {
                prog.titles_from_text();
            }
            // a first guess of the time from the playout to the air: the delay here and a second or
            // two of the stream's way (measured on the first song that comes as said)
            prog.upcoming(upcoming.clone(), src.delay_ms.unwrap_or(5000) as f32 / 1000.0 + 1.5);
            prog.actions(actions.clone());
            let status = prog.status.clone();
            let silence = prog.silence();
            let stop = Arc::new(AtomicBool::new(false));
            let st = stop.clone();
            let made = std::thread::Builder::new().name(format!("prog-{name}")).spawn(move || {
                if let Some(h) = before {
                    let _ = h.join();
                }
                while !st.load(Ordering::Relaxed) {
                    prog.tick(Instant::now());
                    std::thread::sleep(Duration::from_millis(200));
                }
            });
            let thread = match made {
                Ok(h) => Arc::new(Mutex::new(Some(h))),
                Err(e) => {
                    w.problem(format!("output {name}: {e}"));
                    continue;
                }
            };
            match &o.pad_socket {
                Some(s) => eprintln!("output {name}: PAD {} bytes over socket {s}", o.pad_len),
                None => eprintln!("output {name}: PAD {} bytes", o.pad_len),
            }
            out.push(OutputRt {
                source: src.id.clone(),
                output: o.id.clone(),
                pad_socket: o.pad_socket.clone(),
                status,
                push: push.clone(),
                upcoming: upcoming.clone(),
                actions: actions.clone(),
                pad,
                silence,
                made_of,
                pad_len: o.pad_len,
                stop,
                socket_stop,
                thread,
            });
        }
        if changed {
            lines.push(format!("{}: text and slides are made anew, the sound plays on", src.id));
        }
    }
    // those of outputs that are no longer made: until the stations that go have gone
    for r in prev {
        if !out.iter().any(|o| o.source == r.source && o.output == r.output) {
            let r = r.clone();
            later.push(move || r.stop());
        }
    }
    out
}
