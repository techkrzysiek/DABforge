//! The station scripts of a config: each has to load and to have its `dls(ctx)`.

use dabforge_config::validate::{Issue, Level};
use dabforge_config::{Config, Dls};

/// A script that does not load, or has no `dls(ctx)`, is an error of the config: said with its
/// line before the config is applied.
pub fn issues(cfg: &Config) -> Vec<Issue> {
    let mut out: Vec<Issue> = Vec::new();
    let mut look = |place: String, dls: Option<&Dls>| {
        let Some(source) = dls.and_then(|d| d.script.as_deref()).filter(|s| !s.trim().is_empty()) else { return };
        if let Err(e) = dabforge_script::check(source, "dls") {
            out.push(Issue { level: Level::Error, place, message: format!("its text script: {e}") });
        }
    };
    for st in &cfg.stations {
        look(format!("station {}", st.label), st.dls.as_ref());
    }
    for src in &cfg.sources {
        for o in &src.outputs {
            look(format!("source {} output {}", src.id, o.id), o.dls.as_ref());
        }
    }
    for m in &cfg.muxes {
        for s in &m.services {
            look(format!("mux {} service {}", m.id, if s.id.is_empty() { s.station.as_deref().unwrap_or("") } else { &s.id }), s.dls.as_ref());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_that_does_not_load_is_an_error_of_the_config() {
        let cfg = Config::from_toml(
            r#"
[[station]]
id = "one"
label = "Radio One"
short_label = "One"
sid = "0x4001"
inputs = ["https://stream.example/one"]
[station.dls]
script = "function dls(ctx) {\n  return [\n}"

[[station]]
id = "two"
label = "Radio Two"
short_label = "Two"
sid = "0x4002"
inputs = ["https://stream.example/two"]
[station.dls]
script = "function dls(ctx) { return 'fine' }"
"#,
        )
        .unwrap();
        let found = issues(&cfg);
        assert_eq!(found.len(), 1, "{:?}", found.iter().map(|i| &i.message).collect::<Vec<_>>());
        assert_eq!(found[0].place, "station Radio One");
        assert!(found[0].message.starts_with("its text script: SyntaxError") && found[0].message.contains("(line "), "{}", found[0].message);
    }
}
