//! Station scripts: JavaScript a station writes in the web UI, run by QuickJS in a sandbox. A
//! script has no files, no processes and no modules. It reads the web only through `http.get`,
//! whose addresses DABforge fetches in the background (`Fetcher`), so that a call never waits for
//! the network. Each call has a time budget and the script a memory limit: a script that loops or
//! grows without end is stopped, and the station goes on with its built-in text.

mod cron;
mod fetch;
#[cfg(test)]
mod tests;

pub use cron::{Cron, When};
pub use fetch::{fetch_now, Fetcher, MAX_ADDRESSES, MAX_BYTES};

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rquickjs::context::EvalOptions;
use rquickjs::{CaughtError, Coerced, Context, Ctx, Function, Runtime};
use serde_json::Value;

/// The longest one call may take.
pub const CALL_BUDGET: Duration = Duration::from_millis(100);
/// The longest the top-level code of a script may take when it loads.
pub const LOAD_BUDGET: Duration = Duration::from_millis(500);
/// The memory of one script.
pub const MEMORY_BYTES: usize = 16 << 20;
const STACK_BYTES: usize = 512 << 10;
/// What a caller waits beyond the budget before it gives the script up as stuck.
const SLACK: Duration = Duration::from_secs(2);
/// The name of the script in its error messages.
const FILE: &str = "script.js";
const PRELUDE: &str = include_str!("prelude.js");

/// An address the script read with `http.get`.
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    pub url: String,
    pub every_s: u32,
    pub headers: Vec<(String, String)>,
}

/// When the script asks to be called besides the changes (`schedule.every`, `schedule.cron`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Schedule {
    /// seconds between calls, 0 for none
    pub every_s: f64,
    /// cron lines and their names
    pub cron: Vec<(String, String)>,
}

/// What one call gave back.
#[derive(Debug, Clone, Default)]
pub struct Reply {
    /// what the function returned (`null` when nothing, or when it failed)
    pub out: Value,
    /// why it failed: the error with its line, or that it was stopped
    pub error: Option<String>,
    /// what it wrote with `console.log`, at most 50 lines a call
    pub log: Vec<String>,
    /// the addresses it read
    pub wanted: Vec<Want>,
    /// what it asks for now; None when the call did not come back (stopped)
    pub schedule: Option<Schedule>,
}

impl Reply {
    fn failed(error: String) -> Reply {
        Reply { error: Some(error), ..Default::default() }
    }
}

/// A loaded script: its top-level code ran, its functions wait to be called. It stays in the
/// thread that loaded it (`Engine` keeps one in a thread of its own).
pub struct Sandbox {
    context: Context,
    _runtime: Runtime,
    /// when the code running now is stopped
    deadline: Rc<Cell<Option<Instant>>>,
}

// EvalOptions is non-exhaustive: no struct expression for it
#[allow(clippy::field_reassign_with_default)]
fn options(filename: &str) -> EvalOptions {
    let mut o = EvalOptions::default();
    // not strict: a script written in haste may assign a name it did not declare
    o.strict = false;
    o.filename = Some(filename.to_string());
    o
}

impl Sandbox {
    /// Loads `source`; what does not load is said with its line.
    pub fn load(source: &str) -> Result<Sandbox, String> {
        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        runtime.set_memory_limit(MEMORY_BYTES);
        runtime.set_max_stack_size(STACK_BYTES);
        let deadline: Rc<Cell<Option<Instant>>> = Rc::default();
        let d = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || d.get().is_some_and(|t| Instant::now() > t))));
        let context = Context::full(&runtime).map_err(|e| e.to_string())?;
        let sandbox = Sandbox { context, _runtime: runtime, deadline };
        sandbox.run(LOAD_BUDGET, |ctx| {
            ctx.eval_with_options::<(), _>(PRELUDE, options("dabforge.js"))?;
            ctx.eval_with_options::<(), _>(source, options(FILE))
        })?;
        Ok(sandbox)
    }

    /// Whether the script has a function of this name.
    pub fn has(&self, function: &str) -> bool {
        is_name(function) && self.run(CALL_BUDGET, |ctx| ctx.eval::<bool, _>(format!("typeof {function} === 'function'"))).unwrap_or(false)
    }

    /// Calls `function(input)`. `answers`: the last answer of each address it reads (`Fetcher`).
    pub fn call(&self, function: &str, input: &Value, answers: &Value) -> Reply {
        if !is_name(function) {
            return Reply::failed(format!("{function} is no name of a function"));
        }
        let (input, answers) = (input.to_string(), answers.to_string());
        let got = self.run(CALL_BUDGET, |ctx| {
            let call: Function = ctx.globals().get("__dabforge_call")?;
            call.call::<_, String>((function, input, answers))
        });
        match got {
            Ok(text) => reply_of(&text),
            Err(e) => Reply::failed(e),
        }
    }

    /// Runs `f` within `budget`; an error comes as text, with the line of the script.
    fn run<T>(&self, budget: Duration, f: impl for<'js> FnOnce(&Ctx<'js>) -> rquickjs::Result<T>) -> Result<T, String> {
        self.deadline.set(Some(Instant::now() + budget));
        let result = self.context.with(|ctx| f(&ctx).map_err(|e| explain(&ctx, e)));
        let late = self.deadline.take().is_some_and(|t| Instant::now() > t);
        result.map_err(|e| if late { format!("stopped: it took longer than {} ms", budget.as_millis()) } else { e })
    }
}

fn is_name(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// An error of QuickJS as a line for people: "TypeError: cannot read property 'x' of null (line 3)".
fn explain(ctx: &Ctx<'_>, e: rquickjs::Error) -> String {
    match CaughtError::from_error(ctx, e) {
        CaughtError::Exception(ex) => {
            let name = ex.get::<_, Option<Coerced<String>>>("name").ok().flatten().map(|n| n.0).unwrap_or_else(|| "Error".into());
            with_line(&format!("{name}: {}", ex.message().unwrap_or_default()), &ex.stack().unwrap_or_default())
        }
        CaughtError::Value(v) => format!("it threw a {} that is no error", v.type_name()),
        CaughtError::Error(e) => e.to_string(),
    }
}

/// `text` with the line of the script its stack names first.
fn with_line(text: &str, stack: &str) -> String {
    let line = stack.find(&format!("{FILE}:")).map(|i| stack[i + FILE.len() + 1..].chars().take_while(char::is_ascii_digit).collect::<String>()).filter(|l| !l.is_empty());
    match line {
        Some(l) => format!("{text} (line {l})"),
        None => text.to_string(),
    }
}

/// What the prelude's `__dabforge_call` wrote.
fn reply_of(text: &str) -> Reply {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let error = match &v["error"] {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        e => Some(with_line(e["text"].as_str().unwrap_or("an error"), e["stack"].as_str().unwrap_or_default())),
    };
    let log = v["log"].as_array().map(|a| a.iter().filter_map(|l| l.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let wanted = v["wanted"]
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(url, w)| Want {
                    url: url.clone(),
                    every_s: w["every_s"].as_f64().map(|s| s.clamp(0.0, f64::from(u32::MAX)) as u32).unwrap_or(60),
                    headers: w["headers"].as_object().map(|h| h.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string())).collect()).unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    let schedule = v.get("schedule").map(|p| Schedule {
        every_s: p["every_s"].as_f64().unwrap_or(0.0),
        cron: p["cron"].as_array().map(|a| a.iter().map(|c| (c["spec"].as_str().unwrap_or_default().to_string(), c["name"].as_str().unwrap_or_default().to_string())).collect()).unwrap_or_default(),
    });
    Reply { out: v["out"].clone(), error, log, wanted, schedule }
}

/// Whether `source` loads and has `function`: what the config check says of a script.
pub fn check(source: &str, function: &str) -> Result<(), String> {
    let sandbox = Sandbox::load(source)?;
    if sandbox.has(function) {
        Ok(())
    } else {
        Err(format!("the script has no function {function}(ctx)"))
    }
}

struct Job {
    function: String,
    input: Value,
    answers: Value,
}

/// A script in a thread of its own, called from any thread. A caller waits at most the budget
/// and a little more; a script that did not answer by then is not called again.
pub struct Engine {
    jobs: mpsc::Sender<Job>,
    replies: mpsc::Receiver<Reply>,
    stuck: bool,
}

impl Engine {
    /// Loads `source` in a new thread; what does not load is said with its line.
    pub fn start(source: String) -> Result<Engine, String> {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (reply_tx, replies) = mpsc::channel::<Reply>();
        let (loaded_tx, loaded) = mpsc::channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("script".into())
            .stack_size(8 << 20)
            .spawn(move || {
                let sandbox = match Sandbox::load(&source) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = loaded_tx.send(Err(e));
                        return;
                    }
                };
                let _ = loaded_tx.send(Ok(()));
                // ends when the engine is dropped
                while let Ok(job) = job_rx.recv() {
                    if reply_tx.send(sandbox.call(&job.function, &job.input, &job.answers)).is_err() {
                        return;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        match loaded.recv_timeout(LOAD_BUDGET + SLACK) {
            Ok(Ok(())) => Ok(Engine { jobs, replies, stuck: false }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("the script did not load in time".into()),
        }
    }

    pub fn call(&mut self, function: &str, input: Value, answers: Value) -> Reply {
        let gone = || Reply::failed("the script stopped answering".into());
        if self.stuck || self.jobs.send(Job { function: function.to_string(), input, answers }).is_err() {
            self.stuck = true;
            return gone();
        }
        match self.replies.recv_timeout(CALL_BUDGET + SLACK) {
            Ok(r) => r,
            Err(_) => {
                self.stuck = true;
                gone()
            }
        }
    }
}
