mod alerts;
mod auth;
mod bridge;
mod browser;
mod editing;
mod encoders;
mod events;
mod exchange;
mod listen;
mod looks_edit;
mod meter;
mod muxrt;
mod outputs;
mod preview;
mod runtime;
mod scripts;
mod server;
mod update;
mod watch;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use dabforge_config::validate::{self, Level};
use dabforge_config::{cu, Config};

#[derive(Parser)]
#[command(name = "dabforge", version, about = "DAB+ multiplexer, encoders and station exchange")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

// read once at the start: the size of the largest command does not matter
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
enum Cmd {
    /// Run: monitors, alerts and the web UI.
    Run { config: PathBuf },
    /// Render one slide to a JPEG file (to check styles, fonts and logos).
    Slide {
        /// a look (split, diagonal, caption, band, circle, triptych, type, duotone, lower, frame,
        /// polaroid, nownext, recent, clock, mesh, logo) or "notice"
        #[arg(long, default_value = "split")]
        style: String,
        /// where the colours come from: cover, logo or own (with --accent)
        #[arg(long)]
        colours: Option<String>,
        /// the station's own colour, e.g. "#e2501a"
        #[arg(long)]
        accent: Option<String>,
        /// a font pair: modern, poster, geometric, condensed, friendly, elegant
        #[arg(long)]
        fonts: Option<String>,
        /// the logo at the top, at the bottom, or off
        #[arg(long)]
        logo_at: Option<String>,
        /// an icon of the notice: sms, phone, facebook, instagram, web, mail
        #[arg(long)]
        icon: Option<String>,
        #[arg(long, default_value = "")]
        artist: String,
        #[arg(long, default_value = "")]
        title: String,
        /// cover image (JPEG/PNG)
        #[arg(long)]
        cover: Option<PathBuf>,
        #[arg(long)]
        logo: Option<PathBuf>,
        /// wide logo with transparency (PNG)
        #[arg(long)]
        logo_wide: Option<PathBuf>,
        /// colour of the title, e.g. "#36c2a0"
        #[arg(long)]
        accent2: Option<String>,
        /// channel name next to the wide logo
        #[arg(long)]
        tag: Option<String>,
        /// notice lines "label|headline|line|BIG|footer" (with --style notice, or "notice:<look>"
        /// for the notice of a look made of a web page)
        #[arg(long)]
        notice: Option<String>,
        /// a wordmark some looks put under the cover (PNG)
        #[arg(long)]
        wordmark: Option<PathBuf>,
        /// the folder of the looks made of a web page (docs/LOOKS.md): --style takes them too
        #[arg(long)]
        looks: Option<PathBuf>,
        /// the font of the name (a font of DABforge, e.g. "anton")
        #[arg(long)]
        font_artist: Option<String>,
        /// the "now playing" label of the looks that have one
        #[arg(long)]
        now_label: Option<String>,
        /// the station's slide without a song, --title as its line
        #[arg(long)]
        station: bool,
        #[arg(long, default_value_t = 50_000)]
        max_bytes: usize,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Hash a password for a [[web.user]] of the config (reads it from stdin).
    Passwd,
    /// Make an API token: prints the token (give it to the playout) and its SHA-256 for [[web.token]].
    Token,
    /// Validate a config file and show the capacity used per mux.
    Check { config: PathBuf },
    /// Convert an ODR-DabMux config, optionally with the docker-compose file of its encoders,
    /// to a DABforge config. Notes about what was not imported go to stderr.
    Import {
        /// ODR-DabMux config file
        #[arg(long)]
        mux_conf: PathBuf,
        /// docker-compose file with odr-audioenc and slideshow services
        #[arg(long)]
        compose: Option<PathBuf>,
        /// id of the mux in the new config
        #[arg(long, default_value = "main")]
        mux_id: String,
        /// add the mux to this existing config (taken source ids get the mux id as prefix)
        #[arg(long)]
        into: Option<PathBuf>,
        /// write the config here instead of stdout
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Write a first config: the web UI on every address of this machine, an administrator with a
    /// password made up here and shown once. Does nothing when the file is there.
    Init {
        config: PathBuf,
        /// the address the web UI listens on
        #[arg(long, default_value = "0.0.0.0:9090")]
        listen: String,
    },
    /// The bridge at a transmitter: the multiplex in as EDI (over UDP with PFT and FEC, or TCP),
    /// out as ETI over ZeroMQ for a modulator that connects (odr-dabmod, EasyDAB), with a buffer
    /// between. Needs no config file.
    Bridge {
        /// where the multiplex comes from: udp://:9000, udp://@239.1.2.3:9000 (multicast),
        /// udp://192.168.1.2@239.1.2.3:9000 (on that interface) or tcp://host:9000
        #[arg(long)]
        edi: String,
        /// where modulators connect
        #[arg(long, default_value = "0.0.0.0:9100")]
        zmq: String,
        /// how much of the multiplex waits here before it goes on
        #[arg(long, default_value_t = 3000)]
        buffer_ms: u32,
        /// address of the status page, e.g. 0.0.0.0:9101
        #[arg(long)]
        status: Option<String>,
        /// leave ODR's metadata (the time of each frame) off the ZeroMQ messages
        #[arg(long)]
        no_metadata: bool,
        /// take datagrams from this address only (the mux), or "first": from the first sender
        /// heard, until it is silent for 5 s (default: from anyone)
        #[arg(long)]
        from: Option<String>,
    },
}

fn main() -> ExitCode {
    // an MP2 encoder: a process of its own for each (see dabforge_mp2)
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("mp2-encode") {
        return ExitCode::from(dabforge_mp2::child_main(&args[2..]).clamp(0, 255) as u8);
    }
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn read_bytes(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("reading {}", path.display()))
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.cmd {
        Cmd::Run { config } => {
            let cfg = Config::from_toml(&read(&config)?).with_context(|| format!("parsing {}", config.display()))?;
            if report(&cfg) > 0 {
                anyhow::bail!("the config has errors");
            }
            // looks made of a web page: their folder, and the browser that draws them
            let looks = cfg.looks_dir.as_deref().filter(|d| !d.trim().is_empty()).map(PathBuf::from).unwrap_or_else(|| config.parent().unwrap_or(Path::new(".")).join("looks"));
            dabforge_sls::html::set_dir(looks.clone());
            muxrt::odr::fig07::keep_in(config.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")));
            match browser::program() {
                Some(p) => browser::install(p),
                None if !dabforge_sls::html::looks().is_empty() => eprintln!("looks in {}: no Chromium here to draw them, the built-in looks draw their slides", looks.display()),
                None => {}
            }
            let cfg_update_check = cfg.web.update_check != Some(false);
            // stations become sources, encoder outputs, sub-channels and services
            let cfg = cfg.lowered();
            let (running, report) = runtime::Running::start(None, &cfg);
            if !report.problems.is_empty() {
                running.stop_all();
                anyhow::bail!("{} part(s) could not be started (see above)", report.problems.len());
            }
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let app = Arc::new(server::App {
                running: parking_lot::RwLock::new(Arc::new(running)),
                applying: Default::default(),
                update: update::spawn(cfg_update_check, stop.clone()),
                auth: Default::default(),
                config_path: config.clone(),
                stop: stop.clone(),
                editing: Default::default(),
            });
            runtime::spawn_housekeeping(app.clone());
            listen::keep_sources(app.clone());
            alerts::spawn(app.clone());
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
            rt.block_on(server::serve(app.clone()))?;
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            app.run().stop_all();
            // the receiver beside is ended by the task that started it
            std::thread::sleep(std::time::Duration::from_millis(400));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Slide {
            style,
            colours,
            accent,
            fonts,
            logo_at,
            icon,
            artist,
            title,
            cover,
            logo,
            logo_wide,
            accent2,
            tag,
            notice,
            wordmark,
            looks,
            font_artist,
            now_label,
            station,
            max_bytes,
            output,
        } => {
            if let Some(dir) = looks {
                dabforge_sls::html::set_dir(dir);
                if let Some(p) = browser::program() {
                    browser::install(p);
                }
            }
            let rd = |p: &Option<PathBuf>| p.as_ref().map(|p| read_bytes(p)).transpose();
            let assets = dabforge_sls::Assets {
                logo: rd(&logo)?.and_then(|b| dabforge_sls::load_rgb(&b)),
                logo_wide: rd(&logo_wide)?.and_then(|b| dabforge_sls::load_rgba(&b)),
                wordmark: rd(&wordmark)?.and_then(|b| dabforge_sls::load_rgba(&b)),
            };
            // "notice:<look>": the notice slide of that look
            let (style, notice_of) = match style.split_once(':') {
                Some(("notice", look)) => ("notice".to_string(), Some(look.to_string())),
                _ => (style, None),
            };
            let cover = rd(&cover)?.and_then(|b| dabforge_sls::load_rgb(&b));
            let st = dabforge_sls::Style::of(&dabforge_config::Sls {
                style: notice_of.clone().or_else(|| Some(style.clone()).filter(|s| s != "notice")),
                colours,
                accent,
                accent2,
                fonts,
                logo_at,
                station_tag: tag,
                font_artist,
                now_label,
                ..Default::default()
            });
            let img = if style == "notice" {
                let lines: Vec<String> = notice.unwrap_or_default().split('|').map(str::to_string).collect();
                dabforge_sls::notice(&st, &assets, &dabforge_config::Notice { icon, ..dabforge_config::Notice::from_lines(&lines) })
            } else {
                // every look gets something to show: a next song, the same cover as the ones before
                let extra =
                    dabforge_sls::Extra { next: Some(("Next Artist".into(), "The Song After".into())), recent: cover.iter().cloned().cycle().take(3).collect(), clock: None, station: String::new() };
                if station {
                    dabforge_sls::station(&st, &assets, &title, &extra)
                } else {
                    dabforge_sls::song_with(&st, &assets, &artist, &title, cover.as_ref(), &extra)
                }
            };
            let jpeg = dabforge_sls::encode_jpeg(&img, max_bytes);
            std::fs::write(&output, &jpeg).with_context(|| format!("writing {}", output.display()))?;
            eprintln!("{} bytes", jpeg.len());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Passwd => {
            eprint!("password: ");
            let mut pw = String::new();
            std::io::stdin().read_line(&mut pw)?;
            let pw = pw.trim_end_matches(['\n', '\r']);
            if pw.len() < 8 {
                anyhow::bail!("at least 8 characters");
            }
            println!("{}", bcrypt::hash(pw, 12)?);
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Token => {
            let t = auth::random_hex(24);
            println!("token:  {t}\nsha256: {}", auth::sha256_hex(&t));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Init { config, listen } => {
            if config.exists() {
                eprintln!("{} is there already: left as it is", config.display());
                return Ok(ExitCode::SUCCESS);
            }
            let password = auth::random_hex(8);
            let mut cfg = Config::default();
            cfg.web.listen = listen.clone();
            cfg.web.users.push(dabforge_config::User { name: "admin".into(), password: bcrypt::hash(&password, 10)?, role: dabforge_config::Role::Admin, sources: Vec::new() });
            if let Some(dir) = config.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&config, cfg.to_toml()?)?;
            println!("A first config is in {}.", config.display());
            println!("The web UI will listen on {listen}. Log in as  admin  with the password  {password}");
            println!("(shown this once; change it in Settings, Logins)");
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Bridge { edi, zmq, buffer_ms, status, no_metadata, from } => {
            bridge::run(dabforge_bridge::Options { edi, zmq, buffer_ms, metadata: !no_metadata, from }, status)?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Check { config } => {
            let cfg = Config::from_toml(&read(&config)?).with_context(|| format!("parsing {}", config.display()))?;
            Ok(exit(report(&cfg)))
        }
        Cmd::Import { mux_conf, compose, mux_id, into, output } => {
            let mux_text = read(&mux_conf)?;
            let compose_text = compose.as_deref().map(read).transpose()?;
            let mut imported = dabforge_odr::import(&mux_text, compose_text.as_deref(), &mux_id).map_err(anyhow::Error::msg)?;
            // logos and text files lie next to the compose file
            if let Some(dir) = compose.as_deref().and_then(|c| std::fs::canonicalize(c).ok()).as_deref().and_then(|c| c.parent()) {
                dabforge_odr::rebase_files(&mut imported.config, dir);
            }
            if let Some(path) = &into {
                // in the detailed form: a station the config has already and the same stream
                // in the imported mux become one station again below
                let mut base = Config::from_toml(&read(path)?).with_context(|| format!("parsing {}", path.display()))?.lowered();
                dabforge_odr::merge(&mut base, imported.config, &mut imported.notes).map_err(anyhow::Error::msg)?;
                imported.config = base;
            }
            // stations wherever the imported setup allows
            imported.config = imported.config.upgraded();
            // what the old setup kept in its own folders comes along: it can be switched off after
            match &output {
                Some(path) => dabforge_odr::take_in_files(&mut imported.config, &path.with_extension("media"), &mut imported.notes),
                None => imported.notes.push("the logos and texts files stay where the old setup keeps them: with -o they are taken in next to the config".into()),
            }
            let toml = imported.config.to_toml()?;
            match &output {
                Some(path) => std::fs::write(path, &toml).with_context(|| format!("writing {}", path.display()))?,
                None => print!("{toml}"),
            }
            let mut err = std::io::stderr().lock();
            for note in &imported.notes {
                let _ = writeln!(err, "note: {note}");
            }
            drop(err);
            Ok(exit(report(&imported.config)))
        }
    }
}

fn exit(errors: usize) -> ExitCode {
    if errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Summary and issues on stderr; returns the number of errors.
fn report(cfg: &Config) -> usize {
    let mut err = std::io::stderr().lock();
    // the muxes as they run: the stations a mux carries are its sub-channels then
    let low = cfg.lowered();
    for m in &low.muxes {
        let _ = writeln!(err, "mux {} (EId {}): {} services, {} sub-channels, {}/{} CU", m.id, m.eid, m.services.len(), m.subchannels.len(), validate::cu_used(m), cu::CU_PER_CIF);
    }
    for s in &low.sources {
        let _ = writeln!(err, "source {}: {} encoder output(s)", s.id, s.outputs.len());
    }
    let mut issues = validate::validate(cfg);
    issues.extend(validate::missing_files(cfg));
    issues.extend(scripts::issues(cfg));
    let errors = issues.iter().filter(|i| i.level == Level::Error).count();
    for i in &issues {
        let tag = match i.level {
            Level::Error => "error",
            Level::Warning => "warning",
        };
        let _ = writeln!(err, "{tag}: {}: {}", i.place, i.message);
    }
    let _ = writeln!(err, "{errors} error(s), {} warning(s)", issues.len() - errors);
    errors
}
