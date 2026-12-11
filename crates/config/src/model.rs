//! The config file. One file describes the whole instance: web UI, muxes and audio sources with
//! their encoder outputs. Ids are free-form names used to refer to things inside the file.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Hex, Protection};

fn is_false(b: &bool) -> bool {
    !*b
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

fn default_pad_len() -> u16 {
    40
}

/// Local only until logins exist.
fn default_web_listen() -> String {
    "127.0.0.1:9090".into()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The folder of the looks made of a web page (`<folder>/<look>/index.html`, see docs/LOOKS.md);
    /// `looks` beside the config file when not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looks_dir: Option<String>,
    #[serde(default)]
    pub web: Web,
    /// Stations: name, SId, sound, text and slides, whichever mux carries them.
    #[serde(default, rename = "station", skip_serializing_if = "Vec::is_empty")]
    pub stations: Vec<Station>,
    #[serde(default, rename = "mux", skip_serializing_if = "Vec::is_empty")]
    pub muxes: Vec<Mux>,
    /// Audio sources with their encoder outputs written out (the detailed form; stations become
    /// these when the config is run).
    #[serde(default, rename = "source", skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    #[serde(default, rename = "monitor", skip_serializing_if = "Vec::is_empty")]
    pub monitors: Vec<MonitorCfg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alerts: Option<Alerts>,
    /// Operators stations are exchanged with: ours for their mux, theirs for ours.
    #[serde(default, rename = "partner", skip_serializing_if = "Vec::is_empty")]
    pub partners: Vec<Partner>,
    /// A link between DABforge instances written as `[exchange]`: read so that a config with it
    /// loads, not used and not written back (`[[partner]]` is the link).
    #[serde(default, skip_serializing)]
    pub exchange: Option<serde::de::IgnoredAny>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<Preview>,
    /// How the stations with `loudness_auto` are brought to one loudness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loudness: Option<Loudness>,
    /// Muxes of other operators that carry stations of this config: named once, a station lists
    /// the ones it is on (`also_on`).
    #[serde(default, rename = "other_mux", skip_serializing_if = "Vec::is_empty")]
    pub other_muxes: Vec<OtherMux>,
}

/// The slow loudness normalisation of the stations that have `loudness_auto`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Loudness {
    /// The loudness every station with `loudness_auto` is brought to (LUFS, EBU R128): on air,
    /// with the station's own `gain_db`.
    #[serde(default = "default_target_lufs")]
    pub target_lufs: f32,
    /// The gain stays within +- this (dB).
    #[serde(default = "default_loudness_max_db")]
    pub max_db: f32,
    /// The most the gain moves in a minute (dB): slow enough not to be heard as a change.
    #[serde(default = "default_loudness_rate")]
    pub rate_db_per_min: f32,
    /// The loudness is taken over this many seconds (pauses and silence left out).
    #[serde(default = "default_loudness_window")]
    pub window_s: u32,
}

impl Default for Loudness {
    fn default() -> Self {
        Self { target_lufs: default_target_lufs(), max_db: default_loudness_max_db(), rate_db_per_min: default_loudness_rate(), window_s: default_loudness_window() }
    }
}

fn default_target_lufs() -> f32 {
    -14.0
}
fn default_loudness_max_db() -> f32 {
    6.0
}
fn default_loudness_rate() -> f32 {
    0.5
}
fn default_loudness_window() -> u32 {
    300
}

/// A mux this config does not describe (another operator's), for linking and the programme guide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OtherMux {
    pub id: String,
    pub label: String,
    pub eid: Hex,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecc: Option<Hex>,
    /// Band III channel, e.g. "11C"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

/// MagicDAB started next to DABforge to listen to what goes on air (our muxes and the monitored ones).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    #[serde(default = "default_magicdab")]
    pub magicdab: String,
    #[serde(default = "default_preview_listen")]
    pub listen: String,
    #[serde(default = "default_preview_dir")]
    pub data_dir: String,
    /// Address of it for the browser (link in the UI), e.g. "http://radio.example:9091"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_url: Option<String>,
    /// A MagicDAB that runs by itself (another container): its address, e.g. "http://magicdab:3222".
    /// DABforge then starts none and shows this one under /listen/.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The secret both sides know (its MAGICDAB_PROXY_TOKEN, 32 characters or more); made up at
    /// each start when DABforge starts MagicDAB itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The host MagicDAB reaches the EDI outputs of DABforge at (127.0.0.1 when left out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edi_host: Option<String>,
}

fn default_magicdab() -> String {
    "/usr/local/bin/magicdab".into()
}

fn default_preview_listen() -> String {
    "127.0.0.1:9091".into()
}

fn default_preview_dir() -> String {
    "/data/magicdab".into()
}

/// An operator stations are exchanged with. Everything goes in forms every DAB multiplexer reads:
/// the encoded sub-channel over EDI (STI-D, as ODR-AudioEnc sends it) or ZeroMQ, or a service cut
/// out of the EDI of a whole mux.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Partner {
    pub id: String,
    /// the name shown
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Addresses the partner comes from ("203.0.113.7", "203.0.113.0/24"), for what listens here;
    /// empty: any address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow: Vec<String>,
    /// stations of ours for the partner's mux
    #[serde(default, rename = "give", skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<Give>,
    /// stations of the partner for our muxes
    #[serde(default, rename = "take", skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<Take>,
}

fn default_give_bitrate() -> u32 {
    96
}

/// A station of ours for the partner's mux: an encoder output of its own (the bitrate and codec
/// the partner asked for, our text and slides inside), sent as the encoded sub-channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Give {
    pub station: String,
    #[serde(default = "default_give_bitrate")]
    pub bitrate: u32,
    #[serde(default)]
    pub codec: Codec,
    /// PAD bytes per AU (default 40)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_len: Option<u16>,
    /// "edi" (default) or "zmq"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    /// Their mux listens here ("host:port"), DABforge connects: the way of an ODR-DabMux input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Or DABforge listens here ("0.0.0.0:port") and their mux connects (another DABforge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<String>,
    /// Text and slides for their mux; the station's own when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dls: Option<Dls>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sls: Option<Sls>,
}

impl Give {
    /// The encoder output of the station that is made for this partner.
    pub fn output_id(partner: &str) -> String {
        format!("to-{partner}")
    }

    pub fn is_zmq(&self) -> bool {
        self.protocol.as_deref() == Some("zmq")
    }
}

/// A station of the partner for our muxes, as they encoded it (their text and slides inside).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Take {
    /// the name muxes of this config take it by
    pub id: String,
    pub label: String,
    pub short_label: String,
    pub sid: Hex,
    /// Its Extended Country Code when it is a station of another country (see `Station::ecc`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecc: Option<Hex>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pty: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<u8>,
    /// kbps, as they encode it
    pub bitrate: u32,
    /// "edi" (default): their encoder sends the station; "zmq": the same over ZeroMQ; "mux": it
    /// is cut out of the EDI of their whole mux
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    /// Their encoder connects to us here ("0.0.0.0:port"): odr-audioenc -e, or a DABforge that
    /// gives the station.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<String>,
    /// Or DABforge connects ("host:port"): to a DABforge that gives the station and listens, or
    /// with "mux" to the EDI output of their mux.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect: Option<String>,
    /// With "mux": the SId the station has there, when it is another than `sid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub their_sid: Option<Hex>,
    /// Off: the station sends no slides (the slideshow is not announced to radios).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slideshow: Option<bool>,
    /// With "mux": what the programme guide (SPI) of their mux says about the station (a
    /// description, the logos) goes into the guide of our muxes that carry it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub spi: bool,
    /// Where else radios find it, as with a station of ours: FM frequencies and muxes of other
    /// operators (their own mux first of all), told to radios so that they can follow it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fm: Vec<FmFrequency>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_on: Vec<AlsoOn>,
}

impl Take {
    pub fn protocol(&self) -> &str {
        self.protocol.as_deref().unwrap_or("edi")
    }
}

/// A multiplex watched through its EDI output (ours, or any ODR-DabMux).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MonitorCfg {
    pub id: String,
    /// EDI over TCP, "host:port"
    pub edi: String,
    /// Mux of this config that should be on air there (differences are reported).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mux: Option<String>,
    /// Decode the audio of every service (levels, silence); PAD is decoded anyway.
    #[serde(default = "yes")]
    pub decode_audio: bool,
    /// Link to a MagicDAB showing this mux.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_url: Option<String>,
}

fn default_silence_s() -> u32 {
    60
}

fn default_disconnect_s() -> u32 {
    30
}

fn default_silence_db() -> f32 {
    -50.0
}

/// Where and when to send alerts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alerts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telegram_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telegram_chat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slack_webhook: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord_webhook: Option<String>,
    /// A service below silence_db this long raises an alert.
    #[serde(default = "default_silence_s")]
    pub silence_s: u32,
    #[serde(default = "default_silence_db")]
    pub silence_db: f32,
    /// No EDI this long raises an alert.
    #[serde(default = "default_disconnect_s")]
    pub disconnect_s: u32,
    /// A mux on air that differs from the config (for a minute) raises an alert.
    #[serde(default, skip_serializing_if = "is_false")]
    pub on_diff: bool,
    /// A station whose radio text has not changed for this many minutes raises an alert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_text_min: Option<u32>,
}

impl Default for Alerts {
    fn default() -> Self {
        Self {
            telegram_token: None,
            telegram_chat: None,
            slack_webhook: None,
            discord_webhook: None,
            silence_s: default_silence_s(),
            silence_db: default_silence_db(),
            disconnect_s: default_disconnect_s(),
            on_diff: false,
            stale_text_min: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Web {
    #[serde(default = "default_web_listen")]
    pub listen: String,
    /// Logins of the web UI; none: no login (keep the UI local then).
    #[serde(default, rename = "user", skip_serializing_if = "Vec::is_empty")]
    pub users: Vec<User>,
    /// API tokens (playouts pushing now playing, scripts).
    #[serde(default, rename = "token", skip_serializing_if = "Vec::is_empty")]
    pub tokens: Vec<ApiToken>,
    /// The browser asks for the login itself (HTTP Basic) and nothing is served without it, the
    /// pages of the web UI included: for a panel reached straight from the internet. Needs
    /// logins. Without TLS in front the password crosses the network unencrypted.
    #[serde(default, skip_serializing_if = "is_false")]
    pub basic_auth: bool,
    /// Off: DABforge does not look whether a newer version is out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_check: Option<bool>,
}

impl Default for Web {
    fn default() -> Self {
        Self { listen: default_web_listen(), users: Vec::new(), tokens: Vec::new(), basic_auth: false, update_check: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// push now playing for its sources only
    Push,
    /// read only
    Viewer,
    /// read, now playing and texts of its sources
    Editor,
    /// everything, also announcements and alarms
    Admin,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct User {
    pub name: String,
    /// bcrypt hash (`dabforge passwd`)
    pub password: String,
    pub role: Role,
    /// sources an editor may change; empty: all
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiToken {
    pub name: String,
    /// SHA-256 of the token, hex (`dabforge token`)
    pub sha256: String,
    pub role: Role,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}

/// TAI - UTC in seconds since the leap second at the end of 2016.
pub const TAI_UTC_S: i32 = 37;

/// One DAB ensemble.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mux {
    pub id: String,
    /// DABforge runs this mux (inputs, FIC, outputs); off: the config only describes it (e.g. an ODR
    /// mux being monitored or imported).
    #[serde(default, skip_serializing_if = "is_false")]
    pub active: bool,
    pub eid: Hex,
    pub ecc: Hex,
    pub label: String,
    pub short_label: String,
    /// Band III channel the mux is transmitted on, e.g. "11C": told to radios by the other muxes
    /// that carry the same stations, and written into the programme guide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// Linking is only what is written out below (`linkage_set`, `frequency_info`,
    /// `other_service`); otherwise it is also made from the stations' frequencies.
    #[serde(default, skip_serializing_if = "is_false")]
    pub manual_linking: bool,
    /// The other muxes do not tell radios that their stations are on this one too (a test mux
    /// that should not draw listeners); this one still names the others.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden_from_linking: bool,
    /// "auto" or hours, e.g. "+1"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_time_offset: Option<String>,
    /// The management port of an imported ODR-DabMux config: kept and checked against the other
    /// ports. Nothing answers on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub management_port: Option<u16>,
    #[serde(default, rename = "service", skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<Service>,
    #[serde(default, rename = "subchannel", skip_serializing_if = "Vec::is_empty")]
    pub subchannels: Vec<Subchannel>,
    #[serde(default, rename = "linkage_set", skip_serializing_if = "Vec::is_empty")]
    pub linkage_sets: Vec<LinkageSet>,
    #[serde(default, rename = "frequency_info", skip_serializing_if = "Vec::is_empty")]
    pub frequency_info: Vec<FrequencyInfo>,
    /// FIG 0/24: services of this mux also carried by other ensembles.
    #[serde(default, rename = "other_service", skip_serializing_if = "Vec::is_empty")]
    pub other_services: Vec<OtherService>,
    #[serde(default, rename = "output", skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<Output>,
    /// FIG 0/18: which services take which announcements, in clusters.
    #[serde(default, rename = "announcement", skip_serializing_if = "Vec::is_empty")]
    pub announcements: Vec<AnnouncementSupport>,
    /// The ensemble may switch receivers to alarm announcements (FIG 0/0 alarm flag, cluster 0xFF).
    #[serde(default, skip_serializing_if = "is_false")]
    pub alarm: bool,
    /// Experimental, not in EN 300 401: the country (ECC) of every station of another country,
    /// beyond the 25 bytes of FIG 0/9, in further FIG 0/9 sent in turn, once a second each.
    /// Without it (the default) FIG 0/9 names as many as fit and the others go as of the mux's
    /// country. Not tested on radios: checked only with the software receivers MagicDAB and
    /// libdabsdr (the library of AbracaDABra), which gather the parts.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fig0_9_carousel: bool,
    /// EDI timestamps (TIST) for transmitters that emit at a set time (SFN, the same programme on
    /// several muxes at the same moment): frame time + `tist_offset_ms`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tist: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tist_offset_ms: Option<i32>,
    /// TAI - UTC in seconds for the time stamps ([`TAI_UTC_S`] when not set). A value of its own,
    /// so a mux with time stamps starts without fetching the leap second list from the internet.
    /// After a leap second it changes, and the mux takes it at its next start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tai_utc_s: Option<i32>,
    /// The programme guide of the mux (SPI): names, descriptions and logos of its stations, made
    /// by DABforge and sent in a packet sub-channel of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spi: Option<Spi>,
    /// Stop the EDI output while the watched sources are silent (the silence guard), start it again
    /// once there is sound: {sources, when, stop_after_s, start_after_s}.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence_guard: Option<SilenceGuard>,
    /// What makes the multiplex: "odr" (ODR-DabMux, run and fed by DABforge; the default when the
    /// odr-dabmux program is there) or "builtin" (DABforge's own multiplexer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnouncementSupport {
    /// cluster id 1..254
    pub cluster: u8,
    /// "traffic", "transport", "warning", "news", "weather", "event", "special", "programme", "sport", "finance"
    pub types: Vec<String>,
    /// service ids of this mux
    pub services: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SilenceGuard {
    /// Sources watched; `source = "x"` (one) is read too.
    #[serde(alias = "source", deserialize_with = "one_or_many")]
    pub sources: Vec<String>,
    /// "all": held while every watched source is silent (default); "any": while any one is.
    #[serde(default, skip_serializing_if = "GuardWhen::is_all")]
    pub when: GuardWhen,
    #[serde(default = "default_guard_stop")]
    pub stop_after_s: u32,
    #[serde(default = "default_guard_start")]
    pub start_after_s: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuardWhen {
    #[default]
    All,
    Any,
}

impl GuardWhen {
    fn is_all(&self) -> bool {
        *self == Self::All
    }
}

fn one_or_many<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match OneOrMany::deserialize(d)? {
        OneOrMany::One(s) => vec![s],
        OneOrMany::Many(v) => v,
    })
}

fn default_guard_stop() -> u32 {
    300
}

fn default_guard_start() -> u32 {
    10
}

/// A station: what it is and what it sends. A mux carries it with a service that names it and sets
/// only the carriage (bitrate, protection, codec).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub id: String,
    /// 16 characters
    pub label: String,
    /// 8 characters of the label, in order
    pub short_label: String,
    /// the same in every mux (a service may set its own)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<Hex>,
    /// The Extended Country Code of a station of another country, when it is not the mux's (ETSI
    /// TS 101 756; the country is this with the first digit of the SId): radios learn it from
    /// FIG 0/9, and the programme guide names it in the station's bearers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecc: Option<Hex>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pty: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<u8>,
    /// main stream first, then backups: Icecast / HTTP streams of MP3, AAC or FLAC, or HLS
    /// playlists (.m3u8; read, with a warning: not a good input for DAB)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub retime: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_playing: Option<NowPlaying>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain_db: Option<f32>,
    /// Brought slowly to the loudness of `[loudness]` (one gain, a fraction of a dB a minute;
    /// the sound itself is not touched).
    #[serde(default, skip_serializing_if = "is_false")]
    pub loudness_auto: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dls: Option<Dls>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sls: Option<Sls>,
    /// A sentence about the station for the programme guide (up to 180 characters).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Logo for the programme guide (square; PNG or JPEG file); the logo of the slides when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    /// Logos made for one size ("32x32", "320x240", ...): sent as they are instead of a scaled one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub logo_sizes: BTreeMap<String, String>,
    /// How large the logo sits in each size: 1 fits it whole, more cuts into it, less leaves a margin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_zoom: Option<f32>,
    /// Colour behind the logo ("#101820"); transparent when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_background: Option<String>,
    /// FM frequencies of the same programme: radios are told to follow it there (linking).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fm: Vec<FmFrequency>,
    /// The sound on FM is in time with the one on DAB (the delay is tuned for it): radios are
    /// told that they may change over without a jump.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fm_aligned: bool,
    /// Number of the station's linkage set, the same on every mux; made from the SId when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lsn: Option<Hex>,
    /// Muxes of other operators that carry the station too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_on: Vec<AlsoOn>,
    /// Public streams of the station, for the programme guide.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub streams: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FmFrequency {
    pub mhz: f32,
    /// RDS PI code there; the station's SId when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pi: Option<Hex>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlsoOn {
    /// id of an `other_mux`
    pub mux: String,
    /// SId there, when it is not the station's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<Hex>,
    /// The sound there is in time with the one here.
    #[serde(default, skip_serializing_if = "is_false")]
    pub aligned: bool,
}

fn is_zero_hex(h: &Hex) -> bool {
    h.0 == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    /// Taken from the station when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// A station of this config: name, SId, PTY, sound, text and slides come from it, the service
    /// sets the carriage below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station: Option<String>,
    /// A station of a partner (the id of a `[[partner.take]]`): name, SId and bitrate come from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take: Option<String>,
    /// Taken from the station when 0 / empty.
    #[serde(default, skip_serializing_if = "is_zero_hex")]
    pub sid: Hex,
    /// Taken from the station (or the partner's station) when not set: see `Station::ecc`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecc: Option<Hex>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub short_label: String,
    /// Carriage of a station: kbps (default 96)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<u32>,
    /// default 3-A
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protection: Option<Protection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<Codec>,
    /// SubChId; the next free one when not set
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subch_id: Option<u8>,
    /// PAD bytes per AU (default 40)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_len: Option<u16>,
    /// PAD as a rate (kbps, e.g. 4, 8 or 16), made into bytes per audio frame for the codec: AAC-LC
    /// has twice as many frames as HE-AAC, so the same bytes cost it twice the rate. `pad_len`
    /// set as well wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_kbps: Option<u16>,
    /// While the station is still encoded by an external odr-audioenc: the ZMQ URI it sends to, and
    /// its PAD socket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_zmq: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_socket: Option<String>,
    /// User applications of a station (default: slideshow when the station sends slides).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_apps: Vec<String>,
    /// Encoding details of a station in this mux (default: from the codec).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bandwidth_hz: Option<u32>,
    /// This mux shows its own text / slides of the station instead of the station's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dls: Option<Dls>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sls: Option<Sls>,
    /// Signalled in the service list; off keeps it in the config (switchable in the UI).
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// Taken off the service list after this many seconds without audio (no data or silence), back
    /// when the audio returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_when_silent_s: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pty: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<u8>,
    #[serde(default, rename = "component", skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<Component>,
}

impl Default for Service {
    fn default() -> Self {
        Self {
            id: String::new(),
            station: None,
            take: None,
            sid: Hex(0),
            ecc: None,
            label: String::new(),
            short_label: String::new(),
            bitrate: None,
            protection: None,
            codec: None,
            subch_id: None,
            pad_len: None,
            pad_kbps: None,
            external_zmq: None,
            pad_socket: None,
            user_apps: Vec::new(),
            sample_rate: None,
            bandwidth_hz: None,
            dls: None,
            sls: None,
            enabled: true,
            hide_when_silent_s: None,
            pty: None,
            language: None,
            components: Vec::new(),
        }
    }
}

/// The extended field of FIG 0/9 (EN 300 401 clause 8.1.3.2): programme services whose ECC is not
/// the ensemble's, as sub-fields of one ECC and up to three SIds, at most 25 bytes: from 6 services
/// (each of another country) to 9 (all of one). `services`: (ECC, SId) in the order of the mux.
/// As many of them as can be signalled, and of each ECC the first ones (ECCs in ascending order);
/// the others come back in the second list: radios take those as of the ensemble's country.
#[allow(clippy::type_complexity)]
pub fn fig0_9_subfields(ensemble_ecc: u8, services: &[(u8, u16)]) -> (Vec<(u8, Vec<u16>)>, Vec<(u8, u16)>) {
    const ROOM: usize = 25;
    let mut by_ecc: BTreeMap<u8, Vec<u16>> = BTreeMap::new();
    for &(ecc, sid) in services {
        if ecc != 0 && ecc != ensemble_ecc {
            by_ecc.entry(ecc).or_default().push(sid);
        }
    }
    let groups: Vec<(u8, Vec<u16>)> = by_ecc.into_iter().collect();
    // bytes of k services of one ECC: a sub-field header for every three, two bytes each
    let cost = |k: usize| 2 * k + 2 * k.div_ceil(3);
    // best[g][b]: the most services of groups g.. in b bytes; a knapsack, the groups are few
    let mut best = vec![vec![0usize; ROOM + 1]; groups.len() + 1];
    for g in (0..groups.len()).rev() {
        for b in 0..=ROOM {
            best[g][b] = (0..=groups[g].1.len()).filter(|&k| cost(k) <= b).map(|k| k + best[g + 1][b - cost(k)]).max().unwrap_or(0);
        }
    }
    let (mut fields, mut left, mut b) = (Vec::new(), Vec::new(), ROOM);
    for (g, (ecc, sids)) in groups.iter().enumerate() {
        // as many of this ECC as still leave the best for the rest
        let k = (0..=sids.len()).rev().find(|&k| cost(k) <= b && k + best[g + 1][b - cost(k)] == best[g][b]).unwrap_or(0);
        b -= cost(k);
        fields.extend(sids[..k].chunks(3).map(|c| (*ecc, c.to_vec())));
        left.extend(sids[k..].iter().map(|s| (*ecc, *s)));
    }
    (fields, left)
}

/// The extended field of FIG 0/9 for the experimental carousel: every sub-field (of one ECC and up
/// to three SIds, ECCs in ascending order), in parts of at most 25 bytes, one part per FIG 0/9 in
/// turn (the same parts as ODR-DabMux of odr-dabmux/ makes). One part: all of them fit.
pub fn fig0_9_parts(ensemble_ecc: u8, services: &[(u8, u16)]) -> Vec<Vec<(u8, Vec<u16>)>> {
    let mut by_ecc: BTreeMap<u8, Vec<u16>> = BTreeMap::new();
    for &(ecc, sid) in services {
        if ecc != 0 && ecc != ensemble_ecc {
            by_ecc.entry(ecc).or_default().push(sid);
        }
    }
    let mut parts: Vec<Vec<(u8, Vec<u16>)>> = Vec::new();
    let mut used = 0usize;
    for (ecc, sids) in by_ecc {
        for chunk in sids.chunks(3) {
            let need = 2 + 2 * chunk.len();
            if parts.is_empty() || used + need > 25 {
                parts.push(Vec::new());
                used = 0;
            }
            used += need;
            parts.last_mut().expect("a part").push((ecc, chunk.to_vec()));
        }
    }
    parts
}

/// Bytes per audio frame that carry `kbps` of PAD with `codec` (resolved): AAC-LC has a frame every
/// 960 samples (20 ms at 48 kHz), HE-AAC every 1920, MP2 every 1152. Within what DAB+ allows (8 to
/// 196 bytes).
pub fn pad_bytes_for(kbps: u16, codec: Codec, sample_rate: Option<u32>) -> u16 {
    ((f64::from(kbps) * 125.0 / frames_per_second(codec, sample_rate)).round() as u16).clamp(8, 196)
}

/// Audio frames a second of `codec` (resolved), each of which carries the PAD: AAC-LC 50 at 48 kHz,
/// HE-AAC 25, MP2 about 42.
pub fn frames_per_second(codec: Codec, sample_rate: Option<u32>) -> f64 {
    let sr = f64::from(sample_rate.unwrap_or(48_000));
    match codec {
        Codec::Mp2 => sr / 1152.0,
        Codec::AacLc => sr / 960.0,
        _ => sr / 1920.0,
    }
}

impl Service {
    /// PAD bytes per audio frame: `pad_len`, else `pad_kbps` for the codec at the bitrate, else 40.
    pub fn pad_bytes(&self, default_bitrate: u32) -> u16 {
        match (self.pad_len, self.pad_kbps) {
            (Some(n), _) => n,
            (None, Some(k)) => pad_bytes_for(k, self.codec.unwrap_or_default().resolved(self.bitrate.unwrap_or(default_bitrate)), self.sample_rate),
            (None, None) => default_pad_len(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    /// Id of a sub-channel of the same mux.
    pub subchannel: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_label: Option<String>,
    /// User applications signalled in FIG 0/13, e.g. "slideshow", "spi", "journaline".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user_apps: Vec<String>,
    /// Data components: DSCTy / component type (e.g. 60 = MOT).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_type: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packet_address: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub data_groups: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubchannelKind {
    #[serde(rename = "dabplus")]
    DabPlus,
    /// DAB (MP2) audio
    #[serde(rename = "dab")]
    Dab,
    #[serde(rename = "packet")]
    Packet,
    #[serde(rename = "enhanced_packet")]
    EnhancedPacket,
    #[serde(rename = "data")]
    Data,
}

impl SubchannelKind {
    pub fn is_audio(self) -> bool {
        matches!(self, Self::DabPlus | Self::Dab)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subchannel {
    pub id: String,
    /// SubChId, 0..63
    pub subch_id: u8,
    pub kind: SubchannelKind,
    /// kbps
    pub bitrate: u32,
    pub protection: Protection,
    pub input: Input,
}

/// Where a sub-channel gets its data from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Input {
    /// An encoder output of this instance, "source/output".
    Encoder {
        output: String,
        /// While encoders still run as external odr-audioenc processes: the ZMQ URI they connect to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        external_zmq: Option<String>,
    },
    /// ZeroMQ from an external odr-audioenc.
    Zmq {
        uri: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        buffer: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prebuffer: Option<u32>,
    },
    /// EDI from an external encoder.
    Edi { uri: String },
    /// Packet data from a file (SPI, Journaline).
    File {
        path: String,
        #[serde(default, skip_serializing_if = "is_false")]
        load_entire_file: bool,
    },
    /// A station of a partner (`[[partner.take]]`), as they encoded it.
    Take { take: String },
    /// The programme guide made by DABforge (packet mode, address `address`).
    Spi {
        #[serde(default = "default_address")]
        address: u16,
        #[serde(default = "default_packet_len")]
        packet_len: u16,
        /// look each station up through RadioDNS first
        #[serde(default, skip_serializing_if = "is_false")]
        radiodns: bool,
        doc: SpiDoc,
    },
    /// Journaline news from RSS feeds (packet mode, address `address`).
    Journaline {
        title: String,
        feeds: Vec<Feed>,
        #[serde(default = "default_refresh")]
        refresh_s: u32,
        #[serde(default = "default_address")]
        address: u16,
        #[serde(default = "default_packet_len")]
        packet_len: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feed {
    /// menu entry
    pub name: String,
    /// RSS / Atom URL
    pub url: String,
}

fn default_refresh() -> u32 {
    600
}

fn default_address() -> u16 {
    1
}

fn default_packet_len() -> u16 {
    96
}

/// FIG 0/6 linkage set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkageSet {
    pub lsn: Hex,
    #[serde(default)]
    pub hard: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub international: bool,
    /// Id of the key service in this mux.
    pub key_service: String,
    #[serde(default, rename = "link", skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Fm,
    Dab,
    Drm,
    Amss,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub kind: LinkKind,
    /// RDS PI for FM, SId for DAB
    pub id: Hex,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecc: Option<Hex>,
}

/// FIG 0/21 frequency information.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrequencyInfo {
    pub id: String,
    /// "fm", "dab", "drm", "amss"
    pub modulation: String,
    #[serde(default)]
    pub other_ensemble: bool,
    /// RDS PI for FM, EId for DAB
    pub ident: Hex,
    #[serde(default)]
    pub continuity: bool,
    /// MHz for FM, channel or MHz for DAB
    pub frequencies: Vec<String>,
}

/// FIG 0/24 entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OtherService {
    pub sid: Hex,
    /// EIds of the other ensembles carrying it.
    pub ensembles: Vec<Hex>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Output {
    /// EDI over TCP, server side (modulators connect to it).
    EdiTcp {
        listen: String,
    },
    EdiUdp {
        destination: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_port: Option<u16>,
        #[serde(default)]
        pft: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fec: Option<u8>,
    },
    EtiTcp {
        listen: String,
    },
    /// ETI over ZeroMQ, as ODR-DabMux's `zmq+tcp://` output: odr-dabmod (input zmq+tcp://host:port)
    /// and EasyDAB connect to it.
    Zmq {
        bind: String,
        /// ODR's metadata after the frames (UTCO, EDI time, DLFC; needs `tist`): SFN with odr-dabmod.
        #[serde(default, skip_serializing_if = "is_false")]
        metadata: bool,
    },
    /// ETI recording.
    File {
        path: String,
    },
}

/// One audio programme: inputs, delay and checks, feeding one or more encoder outputs in lock-step.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    /// Main input first, then backups in order of priority.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    /// Fixed delay counted from the live edge of the stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<u32>,
    /// Re-time the stream to a constant delay from its live edge.
    #[serde(default, skip_serializing_if = "is_false")]
    pub retime: bool,
    /// Where "now playing" comes from (DLS and slides of every output).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_playing: Option<NowPlaying>,
    /// Brought slowly to the loudness of `[loudness]`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub loudness_auto: bool,
    #[serde(default, rename = "output", skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<EncoderOutput>,
}

/// Source of "now playing".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NowPlaying {
    /// A file with "Artist - Title" (the playout or a retimer writes it), read again when it changes.
    File { path: String },
    /// JSON over HTTP, polled. Keys are paths like "data.0.artist"; "a|b" takes b when a is empty.
    Http {
        url: String,
        #[serde(default = "default_poll_s")]
        interval_s: u32,
        artist: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cover: Option<String>,
        /// seconds; the item ends after it
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration: Option<String>,
        /// the song after this one, for looks that show it
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next_artist: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next_title: Option<String>,
    },
    /// Pushed by the playout: POST /api/nowplaying/<source> with {"artist", "title", "cover",
    /// "duration", "next": {"artist", "title"}}. (With any kind, POST /api/nowplaying/<source>/next
    /// with {"artist", "title", "cover", "in_s"} sends the slide of the next song ahead.)
    Push,
    /// The title the stream itself carries (ICY, or the comments of a FLAC stream), at the moment
    /// its audio is played (after the delay).
    Icy,
    /// The song named by the station's own radio text (`dls.url` or `dls.file`): "Artist - Title",
    /// also after a "Name: " and before a " / " or " | ".
    Text,
}

fn default_poll_s() -> u32 {
    5
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    /// Chosen from the bitrate, like odr-audioenc.
    #[default]
    Auto,
    AacLc,
    HeAacV1,
    HeAacV2,
    Mp2,
}

impl Codec {
    /// The codec an encoder uses for it at `bitrate` (Auto: chosen from the bitrate, as
    /// odr-audioenc does for stereo).
    pub fn resolved(self, bitrate: u32) -> Codec {
        match self {
            Codec::Auto if bitrate <= 48 => Codec::HeAacV2,
            Codec::Auto if bitrate <= 80 => Codec::HeAacV1,
            Codec::Auto => Codec::AacLc,
            c => c,
        }
    }
}

/// One encoding of a source: codec, bitrate and its own PAD (DLS/SLS).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncoderOutput {
    pub id: String,
    #[serde(default)]
    pub codec: Codec,
    /// kbps
    pub bitrate: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// PAD bytes per AU
    #[serde(default = "default_pad_len")]
    pub pad_len: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gain_db: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bandwidth_hz: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dls: Option<Dls>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sls: Option<Sls>,
    /// While the encoder is an external odr-audioenc: its --pad-socket ident ("/padenc/dab", or
    /// "../padenc/dab" as odr-audioenc spells it); DABforge answers its PAD requests there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_socket: Option<String>,
    /// The variables of the station on its mux, for texts that come while it runs: from a file
    /// or an address (the texts of the config have them replaced already). Worked out, never
    /// written or read.
    #[serde(skip)]
    pub vars: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dls {
    /// Text before the song title, e.g. "Now playing:"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Further texts in rotation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotate_s: Option<u32>,
    /// File with more texts (one per line), read again when it changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texts_file: Option<String>,
    /// After a new song only its title for this long (s), then the rotation again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_hold_s: Option<u32>,
    /// Shown when nothing is playing (and for jingles / ads without an artist).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station_text: Option<String>,
    /// Clean-ups of artist and title: "explicit" ([Explicit], (Explicit)), "radio_edit"
    /// ((Radio Edit), (Original Mix)), "caps" (ALL CAPS to Title Case), "join_artists" ("A; B"
    /// to "A & B"). None by default. They hold for the slides too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<String>,
    #[serde(default = "yes")]
    pub dl_plus: bool,
    /// The station's own text generator: plain text fetched from this address every `url_every_s`
    /// and sent as it is instead of the song line (e.g. a titler of the playout).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_every_s: Option<u32>,
    /// The whole text from a file (one line, read again when it changes), sent as it is instead of
    /// the song line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Sent instead of everything else while the source is silent `silence_after_s` (default 60).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence_after_s: Option<u32>,
    /// The station's own script (JavaScript): `function dls(ctx)` makes the text, or texts in
    /// turn, out of the song, the next one, the time and what it reads from the web
    /// (docs/CONFIG.md). Instead of the text made here while it gives one. Its braces are its
    /// own: the variables of the texts come to it in `ctx.vars`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Settings an import found and DABforge has no place for: kept as they were.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub legacy: BTreeMap<String, String>,
}

/// The programme guide (SPI) a mux makes from its stations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spi {
    /// Where the names, descriptions and logos come from: "local" (the default: what this config
    /// says about its stations) or "radiodns" (what each station publishes for itself is looked up
    /// through RadioDNS first; a station that publishes nothing gets what this config says).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// kbps of its sub-channel; more sends the logos round faster
    #[serde(default = "default_spi_bitrate")]
    pub bitrate: u32,
    /// The name receivers show as the source of the guide; the mux name when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub originator: Option<String>,
    /// Language of the names and descriptions ("en", "de", ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Logos on air also in 112x32 and 128x128. Off (the default) sends 32x32 and 320x240 only:
    /// more sizes cause trouble in some receivers. 600x600 is never sent on air (the specification
    /// keeps it to the internet): it is in the document served on the web.
    #[serde(default, skip_serializing_if = "is_false")]
    pub all_logos: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protection: Option<Protection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subch_id: Option<u8>,
    /// SId of the data service that carries it; one after the highest of the mux when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<Hex>,
    /// Name of that data service ("Programme Guide" when left out) and its short form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_label: Option<String>,
}

fn default_spi_bitrate() -> u32 {
    16
}

impl Default for Spi {
    fn default() -> Self {
        Self { source: None, bitrate: default_spi_bitrate(), originator: None, language: None, all_logos: false, protection: None, subch_id: None, sid: None, label: None, short_label: None }
    }
}

/// The programme guide as it goes out: written by `Config::lowered` from the stations of a mux.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpiDoc {
    pub originator: String,
    pub language: String,
    pub ecc: u8,
    pub eid: u16,
    pub label: String,
    pub short_label: String,
    #[serde(default)]
    pub all_logos: bool,
    #[serde(default)]
    pub services: Vec<SpiService>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpiService {
    pub sid: u32,
    /// its own ECC when not the mux's (a station of another country)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecc: Option<u8>,
    #[serde(default)]
    pub scids: u8,
    pub label: String,
    pub short_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// square logo file, wide logo file
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_wide: Option<String>,
    /// files made for one size, by "WxH"
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub logo_sizes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_zoom: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_background: Option<String>,
    /// (RDS PI, MHz)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fm: Vec<(u32, f32)>,
    /// the station on other ensembles: (ECC, EId, SId)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dab: Vec<(u8, u16, u32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub streams: Vec<String>,
    /// A station taken from a partner (its id) whose entry in the guide of their mux is merged
    /// in: the description and the logos come from there while DABforge runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take: Option<String>,
}

/// A notice slide: short texts in fixed places, an icon next to the big line.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    /// small spaced capitals at the top
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub headline: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// the large line, e.g. a phone number
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub big: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub footer: String,
    /// "sms", "phone", "facebook", "instagram", "web" or "mail"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// More rows under the big line (up to four in all): an icon, a text, a small note.
    #[serde(default, rename = "row", skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<NoticeRow>,
    /// The look of this notice, when it is not the station's (`notice_look`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<String>,
    /// A picture of its own for the whole slide (320x240, PNG or JPEG), sent in place of the words
    /// drawn in a look: e.g. the logo of the station made for the slides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Seconds this notice shows, when not as long as the others (`notice_hold_s`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold_s: Option<u32>,
    /// kept, not shown
    #[serde(default, skip_serializing_if = "is_false")]
    pub off: bool,
    /// Local hours it may show in: from the first up to (not including) the second, e.g. [6, 22].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<[u8; 2]>,
    /// Days it may show on, 1 = Monday .. 7 = Sunday; empty: every day.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<u8>,
}

/// A row of a notice: an icon, a text and a small note under it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoticeRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// A line ":sms: text" as a row: the icon by its short name, then the text.
fn row_of_line(line: &str) -> Option<NoticeRow> {
    let rest = line.trim().strip_prefix(':')?;
    let (name, rest) = rest.split_once(':')?;
    let icon = match name.trim() {
        "sms" => "sms",
        "tel" | "phone" => "phone",
        "fb" | "facebook" => "facebook",
        "ig" | "instagram" => "instagram",
        "www" | "web" => "web",
        "mail" | "email" => "mail",
        _ => return None,
    };
    Some(NoticeRow { icon: Some(icon.into()), text: rest.trim().to_string(), note: String::new() })
}

impl Notice {
    /// A notice written as lines: five lines in fixed places (label, headline, line,
    /// big line, footer), or a headline followed by rows written ":icon: text" (a line before
    /// the rows is the line under the headline, one after them the footer; "**" in front of a
    /// line asked for bold and is left out).
    pub fn from_lines(lines: &[String]) -> Notice {
        if lines.iter().any(|l| row_of_line(l).is_some()) {
            let mut n = Notice::default();
            for l in lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
                let plain = l.trim_start_matches("**").trim();
                match row_of_line(l) {
                    Some(r) => n.rows.push(r),
                    None if n.headline.is_empty() => n.headline = plain.to_string(),
                    None if n.rows.is_empty() && n.line.is_empty() => n.line = plain.to_string(),
                    None => n.footer = plain.to_string(),
                }
            }
            return n;
        }
        let get = |i: usize| lines.get(i).map(|s| s.trim().to_string()).unwrap_or_default();
        Notice { label: get(0), headline: get(1), line: get(2), big: get(3), footer: get(4), ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        [&self.label, &self.headline, &self.line, &self.big, &self.footer].iter().all(|t| t.trim().is_empty())
            && self.rows.iter().all(|r| r.text.trim().is_empty())
            && self.image.as_deref().is_none_or(|p| p.trim().is_empty())
    }
}

impl Sls {
    /// The notices of this station: the list, or the ones written as lines (`notice_lines`).
    pub fn all_notices(&self) -> Vec<Notice> {
        if !self.notices.is_empty() {
            self.notices.clone()
        } else {
            // written as lines: ";;" in a line ends a notice and starts the next
            let mut all: Vec<Vec<String>> = vec![Vec::new()];
            for l in &self.notice_lines {
                let mut parts = l.split(";;");
                all.last_mut().expect("never empty").push(parts.next().unwrap_or("").to_string());
                for p in parts {
                    all.push(vec![p.to_string()]);
                }
            }
            all.iter().filter(|lines| lines.iter().any(|l| !l.trim().is_empty())).map(|lines| Notice::from_lines(lines)).collect()
        }
    }

    /// What the slides show while the station is silent, if anything: the headline and the line.
    pub fn silence(&self) -> Option<(&str, &str)> {
        let title = self.silence_title.as_deref().map(str::trim).unwrap_or("");
        let text = self.silence_text.as_deref().map(str::trim).unwrap_or("");
        (!title.is_empty() || !text.is_empty()).then_some((title, text))
    }

    /// Kept settings that have a place of their own move there: the silence slide, the wordmark,
    /// the size limit of a slide.
    pub fn adopt_legacy(&mut self) {
        for (key, slot) in [("SILENCE_TITLE", &mut self.silence_title), ("SILENCE_TEXT", &mut self.silence_text)] {
            if let Some(v) = self.legacy.remove(key) {
                slot.get_or_insert(v);
            }
        }
        if let Some(v) = self.legacy.remove("SILENCE_S") {
            if self.silence_after_s.is_none() {
                self.silence_after_s = v.trim().parse().ok();
            }
        }
        self.legacy.remove("SILENCE_FILE");
        if let Some(v) = self.legacy.remove("WORDMARK_FILE") {
            self.wordmark.get_or_insert(v);
        }
        // SLIDE_MAX_BYTES is the limit; a slide generator that names none (OUTPUT_IMAGE alone) made
        // slides of up to 50 kB
        let told = self.legacy.remove("SLIDE_MAX_BYTES").and_then(|v| v.trim().parse().ok());
        if self.max_bytes.is_none() && (told.is_some() || self.legacy.contains_key("OUTPUT_IMAGE")) {
            self.max_bytes = Some(told.unwrap_or(50_000));
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sls {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// colour of the song title
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent2: Option<String>,
    /// "now playing" label text
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_label: Option<String>,
    /// channel name next to the wide logo
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station_tag: Option<String>,
    /// fonts: built-in name or file
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_song: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_label: Option<String>,
    /// cover lookup: "itunes" (default), "deezer", "off"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covers: Option<String>,
    /// largest slide in bytes (default from the PAD size)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<usize>,
    /// Slide designed in the slide editor; replaces `style` for song slides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<SlideTemplate>,
    /// Same for the notice slide (text fields line1..line5 are the notice lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_template: Option<SlideTemplate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_wide: Option<String>,
    /// The name of the station as a picture with transparency, for looks that set it apart from
    /// the logo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wordmark: Option<String>,
    /// Where the colours of a look come from: "cover" (default), "logo" or "own" (`accent`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colours: Option<String>,
    /// A pair of built-in fonts for the name and the title: "modern", "poster", "geometric",
    /// "condensed", "friendly", "elegant". `font_artist` / `font_song` set by hand win.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fonts: Option<String>,
    /// The logo: where the look has it (default), "top", "bottom" or "off".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_at: Option<String>,
    /// Labels of the looks that show the next song and the songs before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_label: Option<String>,
    /// The look of the notice slides: "bar" (default), "banner", "panel", "frame", "poster", "bubble".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_look: Option<String>,
    /// The colour of the notice slides ("#rrggbb"). Without it: the station's own colour, the logo's
    /// when the colours come from the logo, else a warm orange.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_colour: Option<String>,
    /// Notice slides, shown in turn between the song slides.
    #[serde(default, rename = "notice", skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<Notice>,
    /// Notices written as lines: five lines (label, headline, line, big line, footer) each, ";;"
    /// in a line between two of them. `notice` is the form with named parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notice_lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_every_s: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_hold_s: Option<u32>,
    /// A slide of its own while the station is silent, instead of the song and the notices: a
    /// headline and a line under it, in the look of the notices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence_text: Option<String>,
    /// Seconds of silence before it shows (default: `silence_after_s` of the text, else 60).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub silence_after_s: Option<u32>,
    /// Settings an import found and DABforge has no place for: kept as they were.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub legacy: BTreeMap<String, String>,
}

/// A slide as layers, drawn in order on 320x240.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlideTemplate {
    #[serde(default, rename = "layer")]
    pub layers: Vec<SlideLayer>,
}

fn one() -> f32 {
    1.0
}

fn default_blur() -> f32 {
    16.0
}

fn default_brightness() -> f32 {
    0.42
}

fn default_fit() -> String {
    "cover".into()
}

fn default_align() -> String {
    "left".into()
}

fn default_lines() -> u8 {
    1
}

fn default_min_size() -> u32 {
    10
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SlideLayer {
    Fill {
        color: String,
    },
    /// top colour to bottom colour
    Gradient {
        top: String,
        bottom: String,
    },
    /// the cover (or the logo without one) blurred and darkened over the whole slide
    Backdrop {
        #[serde(default = "default_blur")]
        blur: f32,
        #[serde(default = "default_brightness")]
        brightness: f32,
    },
    Image {
        /// "cover", "logo", "logo_wide", "cover_or_logo", "file". A song without a cover gets a
        /// record on a tile in its place ("cover_or_logo": the logo, when it shows whole there).
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        #[serde(default)]
        radius: f32,
        #[serde(default)]
        shadow: bool,
        /// "cover" (fill, crop) or "contain" (whole picture inside)
        #[serde(default = "default_fit")]
        fit: String,
    },
    Rect {
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        #[serde(default)]
        radius: f32,
        color: String,
        #[serde(default = "one")]
        opacity: f32,
    },
    Text {
        /// "artist", "title", "main" (artist, or the title without one), "second" (the title when
        /// there is an artist), "label" (now playing label), "station", "text", "line1".."line5"
        field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// built-in font name or file
        #[serde(default)]
        font: String,
        size: u32,
        #[serde(default = "default_min_size")]
        min_size: u32,
        color: String,
        /// left edge of the box and baseline of the first line
        x: i32,
        y: i32,
        /// width of the box
        w: u32,
        /// "left", "center", "right"
        #[serde(default = "default_align")]
        align: String,
        #[serde(default = "default_lines")]
        lines: u8,
        #[serde(default)]
        upper: bool,
        /// letter spacing in pixels
        #[serde(default)]
        spacing: f32,
        /// `y` counts from the last line of the text drawn before (baseline to baseline), not from
        /// the top: a title stays right under an artist whether that takes one line or two.
        #[serde(default, skip_serializing_if = "is_false")]
        follow: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_of_other_countries_fill_the_extended_field_of_fig_0_9() {
        // ten of one country, two of another, two of the ensemble's own
        let mut services: Vec<(u8, u16)> = (0..10).map(|i| (0xE0, 0xD000 + i)).collect();
        services.extend([(0xE1, 0xC001), (0xE1, 0xC002), (0xE2, 0x3001), (0, 0x3002)]);
        let (fields, left) = fig0_9_subfields(0xE2, &services);
        // three sub-fields of three SIds of E0: 24 of the 25 bytes
        assert_eq!(fields.iter().map(|(e, s)| (*e, s.len())).collect::<Vec<_>>(), [(0xE0, 3), (0xE0, 3), (0xE0, 3)]);
        assert_eq!(left, [(0xE0, 0xD009), (0xE1, 0xC001), (0xE1, 0xC002)]);
        // a few: all of them
        let (fields, left) = fig0_9_subfields(0xE2, &[(0xE0, 0xD001), (0xE1, 0xC001), (0xE3, 0x7001)]);
        assert_eq!((fields.len(), left.len()), (3, 0));
        // seven of one country and two of another: eight fit (taken in sub-field order, seven of
        // the first would leave none of the second; the best is eight of the nine)
        let mut mixed: Vec<(u8, u16)> = (0..7).map(|i| (0xE0, 0xD000 + i)).collect();
        mixed.extend([(0xE1, 0xC001), (0xE1, 0xC002)]);
        let (fields, left) = fig0_9_subfields(0xE2, &mixed);
        assert_eq!((fields.iter().map(|(_, s)| s.len()).sum::<usize>(), left.len()), (8, 1));
        assert!(fields.iter().map(|(_, s)| 2 + 2 * s.len()).sum::<usize>() <= 25);
        // each of another country: six
        let six: Vec<(u8, u16)> = (0..8).map(|i| (0xE3 + i as u8, 0x1000 + i)).collect();
        assert_eq!(fig0_9_subfields(0xE2, &six).1.len(), 2);
    }

    #[test]
    fn pad_as_a_rate_is_bytes_for_the_codec() {
        // AAC-LC: 50 frames a second at 48 kHz, HE-AAC 25, MP2 about 42
        assert_eq!([4, 8, 16].map(|k| pad_bytes_for(k, Codec::AacLc, None)), [10, 20, 40]);
        assert_eq!([4, 8, 16].map(|k| pad_bytes_for(k, Codec::HeAacV1, None)), [20, 40, 80]);
        assert_eq!([4, 8, 16].map(|k| pad_bytes_for(k, Codec::Mp2, None)), [12, 24, 48]);
        assert_eq!(pad_bytes_for(1, Codec::AacLc, None), 8, "never below what DAB+ takes");
        let svc = |bitrate, pad_kbps, pad_len| Service { bitrate: Some(bitrate), pad_kbps, pad_len, ..Default::default() };
        // auto: AAC-LC at 128, HE-AAC at 64
        assert_eq!(svc(128, Some(8), None).pad_bytes(96), 20);
        assert_eq!(svc(64, Some(8), None).pad_bytes(96), 40);
        assert_eq!(svc(128, Some(8), Some(24)).pad_bytes(96), 24, "bytes set win");
        assert_eq!(svc(128, None, None).pad_bytes(96), 40);
    }

    fn lines(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn older_notices_end_at_double_semicolons() {
        let sls = Sls {
            notice_lines: lines(&["How do you hear us?", ":sms: Text us: 123 456 789", "**Test broadcast;;Write to the studio", ":sms: SMS 123 456 789", ":fb: facebook.com/example"]),
            ..Default::default()
        };
        let all = sls.all_notices();
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].headline.as_str(), all[0].rows.len(), all[0].footer.as_str()), ("How do you hear us?", 1, "Test broadcast"));
        assert_eq!(all[0].rows[0], NoticeRow { icon: Some("sms".into()), text: "Text us: 123 456 789".into(), note: String::new() });
        assert_eq!((all[1].headline.as_str(), all[1].rows.len()), ("Write to the studio", 2));
        assert_eq!(all[1].rows[1].icon.as_deref(), Some("facebook"));
        // five lines in fixed places stay one notice
        let five = Sls { notice_lines: lines(&["Label", "Headline", "Line", "123", "Footer"]), ..Default::default() };
        let all = five.all_notices();
        assert_eq!((all.len(), all[0].big.as_str(), all[0].footer.as_str()), (1, "123", "Footer"));
        assert!(Sls::default().all_notices().is_empty());
    }

    #[test]
    fn silence_settings_of_the_old_setup_are_taken_over() {
        let mut sls = Sls::default();
        sls.legacy.insert("SILENCE_TITLE".into(), "A break".into());
        sls.legacy.insert("SILENCE_S".into(), "45".into());
        sls.legacy.insert("OTHER".into(), "x".into());
        sls.legacy.insert("SLIDE_MAX_BYTES".into(), "24000".into());
        sls.adopt_legacy();
        assert_eq!(sls.silence(), Some(("A break", "")));
        assert_eq!(sls.silence_after_s, Some(45));
        assert_eq!(sls.max_bytes, Some(24_000));
        assert_eq!(sls.legacy.keys().collect::<Vec<_>>(), ["OTHER"]);
    }
}
