//! Variables in the texts of a station: `{channel}` in a radio text or on a notice stands for the
//! channel of the mux the station is on, so the text need not be changed when the mux moves, and
//! one station says the right thing on each of its muxes.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::{band, Mux, Service};

/// The variables there are, with what they stand for.
pub const TEXT_VARS: &[(&str, &str)] = &[
    ("channel", "the channel of the mux, e.g. 11C"),
    ("frequency", "the frequency of that channel in MHz, e.g. 220.352"),
    ("mux", "the name of the mux"),
    ("mux_short", "the short name of the mux"),
    ("eid", "the ensemble id of the mux, e.g. 4ABC"),
    ("station", "the name of the station on this mux"),
    ("station_short", "its short name"),
    ("sid", "the service id of the station, e.g. 4001"),
    ("bitrate", "kbps of the station on this mux"),
];

/// Those that differ from mux to mux: a station whose texts name one of them says something else
/// on each of its muxes.
const OF_THE_MUX: [&str; 5] = ["channel", "frequency", "mux", "mux_short", "eid"];

/// Values of the variables for one station on one mux.
pub type Vars = BTreeMap<String, String>;

/// The names in braces a text holds (`{channel}` gives "channel"), variables or not.
pub fn named(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        let after = &rest[i + 1..];
        let len = after.bytes().take_while(|b| b.is_ascii_lowercase() || *b == b'_').count();
        if len > 0 && after[len..].starts_with('}') {
            out.push(&after[..len]);
            rest = &after[len + 1..];
        } else {
            rest = after;
        }
    }
    out
}

/// `text` with every `{name}` that is a variable replaced by its value. What is no variable
/// stays as it is written.
pub fn expand(text: &str, vars: &Vars) -> String {
    if vars.is_empty() || !text.contains('{') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let len = after.bytes().take_while(|b| b.is_ascii_lowercase() || *b == b'_').count();
        match vars.get(&after[..len]).filter(|_| len > 0 && after[len..].starts_with('}')) {
            Some(value) => {
                out.push_str(value);
                rest = &after[len + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The variables of a mux.
pub fn of_mux(m: &Mux) -> Vars {
    let channel = m.channel.as_deref().map(|c| c.trim().to_uppercase()).unwrap_or_default();
    let frequency = band::channel_khz(&channel).map(|khz| format!("{}.{:03}", khz / 1000, khz % 1000)).unwrap_or_default();
    [("channel", channel), ("frequency", frequency), ("mux", m.label.trim().to_string()), ("mux_short", m.short_label.trim().to_string()), ("eid", format!("{:04X}", m.eid.0))]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
}

/// The variables of a mux where none is meant (a station on a partner's mux): all empty.
pub fn of_no_mux() -> Vars {
    OF_THE_MUX.iter().map(|k| (k.to_string(), String::new())).collect()
}

/// The variables of a station on a mux: those of the mux, and the names, the id and the bitrate
/// the station has there.
pub fn of_station(mux: &Vars, label: &str, short_label: &str, sid: u32, bitrate: u32) -> Vars {
    let mut v = mux.clone();
    for (k, value) in [("station", label.trim().to_string()), ("station_short", short_label.trim().to_string()), ("sid", format!("{sid:04X}")), ("bitrate", bitrate.to_string())] {
        v.insert(k.to_string(), value);
    }
    v
}

/// The same for a service whose names and id are filled in.
pub fn of_service(mux: &Vars, svc: &Service, bitrate: u32) -> Vars {
    of_station(mux, &svc.label, &svc.short_label, svc.sid.0, bitrate)
}

fn walk(v: &mut toml::Value, f: &mut impl FnMut(&mut String)) {
    match v {
        toml::Value::String(s) => f(s),
        toml::Value::Array(a) => a.iter_mut().for_each(|x| walk(x, f)),
        // a script has braces of its own (JavaScript): the variables come to it in its ctx
        toml::Value::Table(t) => t.iter_mut().filter(|(k, _)| k.as_str() != "script").for_each(|(_, x)| walk(x, f)),
        _ => {}
    }
}

/// Every name in braces in the texts of `settings` (the text or slide settings of a station).
pub fn named_in<T: Serialize>(settings: &T) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(mut v) = toml::Value::try_from(settings) {
        walk(&mut v, &mut |s| out.extend(named(s).into_iter().map(str::to_string)));
    }
    out
}

/// Whether the texts of `settings` name a variable that differs from mux to mux.
pub fn differ_by_mux<T: Serialize>(settings: &T) -> bool {
    named_in(settings).iter().any(|n| OF_THE_MUX.contains(&n.as_str()))
}

/// `settings` with the variables in all its texts replaced. Every text of the settings is looked
/// at, so one added later needs no line here.
pub fn expanded<T: Serialize + DeserializeOwned + Clone>(settings: &T, vars: &Vars) -> T {
    if vars.is_empty() {
        return settings.clone();
    }
    let Ok(mut v) = toml::Value::try_from(settings) else { return settings.clone() };
    let mut changed = false;
    walk(&mut v, &mut |s| {
        let e = expand(s, vars);
        if e != *s {
            *s = e;
            changed = true;
        }
    });
    if !changed {
        return settings.clone();
    }
    v.try_into().unwrap_or_else(|_| settings.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Vars {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn variables_are_replaced_and_the_rest_stays() {
        let v = vars(&[("channel", "11C"), ("mux", "City Mux"), ("bitrate", "96")]);
        assert_eq!(expand("Test on DAB+ {channel}", &v), "Test on DAB+ 11C");
        assert_eq!(expand("{mux}, channel {channel}, {bitrate} kbps", &v), "City Mux, channel 11C, 96 kbps");
        // what is no variable is not touched
        assert_eq!(expand("{unknown} {Channel} { channel } {channel", &v), "{unknown} {Channel} { channel } {channel");
        assert_eq!(expand("{{channel}}", &v), "{11C}");
        assert_eq!(expand("no braces", &v), "no braces");
        assert_eq!(named("a {channel} b {x_y} {Z} {} {9}"), ["channel", "x_y"]);
    }

    #[test]
    fn every_text_of_the_settings_is_looked_at() {
        let dls = crate::Dls { prefix: Some("On {channel}:".into()), texts: vec!["{mux}".into(), "plain".into()], song_hold_s: Some(20), ..Default::default() };
        assert!(differ_by_mux(&dls));
        assert_eq!(named_in(&dls), ["channel", "mux"]);
        let e = expanded(&dls, &vars(&[("channel", "5A"), ("mux", "One")]));
        assert_eq!((e.prefix.as_deref(), e.texts.as_slice(), e.song_hold_s), (Some("On 5A:"), ["One".to_string(), "plain".to_string()].as_slice(), Some(20)));
        let plain = crate::Dls { station_text: Some("{station}, {bitrate} kbps".into()), ..Default::default() };
        assert!(!differ_by_mux(&plain), "the station's own variables are the same on every mux");
    }

    #[test]
    fn a_script_keeps_its_braces() {
        let script = "function dls(ctx) { const station = 'x'; return `${station} on {channel}` }";
        let dls = crate::Dls { script: Some(script.into()), texts: vec!["{channel}".into()], ..Default::default() };
        assert_eq!(named_in(&dls), ["channel"]);
        let e = expanded(&dls, &vars(&[("channel", "5A"), ("station", "One")]));
        assert_eq!((e.script.as_deref(), e.texts.as_slice()), (Some(script), ["5A".to_string()].as_slice()));
    }
}
