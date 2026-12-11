use super::*;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;

fn call(source: &str, ctx: Value) -> Reply {
    Sandbox::load(source).expect("the script loads").call("dls", &ctx, &json!({}))
}

#[test]
fn a_script_gives_a_text_a_list_or_nothing() {
    let r = call("function dls(ctx) { return `${ctx.song.artist} - ${ctx.song.title}` }", json!({"song": {"artist": "An Artist", "title": "A Song"}}));
    assert_eq!((r.out, r.error), (json!("An Artist - A Song"), None));
    // a function written as a constant is found too
    assert_eq!(call("const dls = (ctx) => ['one', { text: 'two', hold_s: 5 }]", json!({})).out, json!(["one", {"text": "two", "hold_s": 5}]));
    assert_eq!(call("function dls() {}", json!({})).out, Value::Null);
    let r = call("let x = 1", json!({}));
    assert!(r.error.unwrap().contains("no function dls"));
}

#[test]
fn an_error_says_its_line() {
    let e = Sandbox::load("function dls(ctx) {\n  return [\n}").err().expect("a syntax error");
    assert!(e.starts_with("SyntaxError: ") && e.contains("(line "), "{e}");
    let r = call("function dls(ctx) {\n  const a = 1\n  return ctx.song.artist\n}", json!({"song": null}));
    let e = r.error.expect("an error");
    assert!(e.starts_with("TypeError: ") && e.ends_with("(line 3)"), "{e}");
    let e = Sandbox::load("throw new Error('no')").err().expect("an error at load");
    assert_eq!(e, "Error: no (line 1)");
}

#[test]
fn a_script_that_never_ends_is_stopped_and_called_again() {
    let e = Sandbox::load("while (true) {}").err().expect("stopped at load");
    assert!(e.contains("longer than"), "{e}");
    let s = Sandbox::load("let n = 0\nfunction dls(ctx) { n += 1\n if (ctx.forever) for (;;) {}\n return n }").unwrap();
    let t = Instant::now();
    let r = s.call("dls", &json!({"forever": true}), &json!({}));
    assert!(t.elapsed() < CALL_BUDGET * 10, "{:?}", t.elapsed());
    assert!(r.error.unwrap().contains("longer than"));
    // what it keeps lives on
    assert_eq!(s.call("dls", &json!({}), &json!({})).out, json!(2));
}

#[test]
fn a_script_that_grows_without_end_is_stopped() {
    let s = Sandbox::load("function dls(ctx) { if (!ctx.grow) return 'fine'; const a = []; for (;;) a.push('x'.repeat(100000) + a.length) }").unwrap();
    assert!(s.call("dls", &json!({"grow": true}), &json!({})).error.is_some());
    assert_eq!(s.call("dls", &json!({}), &json!({})).out, json!("fine"));
}

#[test]
fn a_script_has_no_files_no_processes_and_no_modules() {
    let r = call("function dls() { return [typeof require, typeof std, typeof os, typeof process, typeof fetch, typeof XMLHttpRequest].join(' ') }", json!({}));
    assert_eq!(r.out, json!("undefined undefined undefined undefined undefined undefined"));
}

#[test]
fn console_log_is_kept_also_when_the_script_fails() {
    let r = call("function dls(ctx) {\n  console.log('song', ctx.n, { a: 1 })\n  throw new Error('oops')\n}", json!({"n": 7}));
    assert_eq!(r.log, ["song 7 {\"a\":1}"]);
    assert_eq!(r.error.as_deref(), Some("Error: oops (line 3)"));
}

#[test]
fn http_get_names_the_address_and_gives_its_last_answer() {
    let s = Sandbox::load("function dls() {\n  const a = http.get('https://api.example/now', { every_s: 30, headers: { 'X-Key': 'k' } })\n  return a ? a.json().now : 'waiting'\n}").unwrap();
    let r = s.call("dls", &json!({}), &json!({}));
    assert_eq!(r.out, json!("waiting"));
    assert_eq!(r.wanted, [Want { url: "https://api.example/now".into(), every_s: 30, headers: vec![("X-Key".into(), "k".into())] }]);
    let answers = json!({"https://api.example/now": {"status": 200, "ok": true, "text": "{\"now\": \"News\"}", "error": null, "age_s": 3}});
    assert_eq!(s.call("dls", &json!({}), &answers).out, json!("News"));
}

#[test]
fn an_engine_runs_its_script_in_a_thread_of_its_own() {
    fn sendable<T: Send>(_: &T) {}
    let mut e = Engine::start("function dls(ctx) { return ctx.n * 2 }".into()).unwrap();
    sendable(&e);
    let r = std::thread::spawn(move || e.call("dls", json!({"n": 21}), json!({}))).join().unwrap();
    assert_eq!(r.out, json!(42));
    assert!(Engine::start("function dls( {".into()).err().expect("a syntax error").starts_with("SyntaxError"));
}

#[test]
fn the_check_says_what_does_not_load_or_has_no_function() {
    assert_eq!(check("function dls(ctx) { return 'x' }", "dls"), Ok(()));
    assert!(check("function other() {}", "dls").unwrap_err().contains("no function dls"));
    assert!(check("function dls( {", "dls").unwrap_err().starts_with("SyntaxError"));
}

#[test]
fn the_fetcher_reads_an_address_with_its_headers_and_says_when_it_changed() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut b = [0u8; 2048];
            let n = s.read(&mut b).unwrap_or(0);
            let asked = String::from_utf8_lossy(&b[..n]).to_lowercase();
            let body = format!("{{\"key\": {}}}", asked.contains("x-key: k"));
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    let f = Fetcher::new();
    let url = format!("http://{addr}/now");
    assert!(f.want(&[Want { url: url.clone(), every_s: 30, headers: vec![("X-Key".into(), "k".into())] }], Instant::now()).is_empty());
    let t = Instant::now();
    while !f.take_changed() {
        assert!(t.elapsed() < Duration::from_secs(5), "no answer");
        std::thread::sleep(Duration::from_millis(50));
    }
    let a = &f.answers(Instant::now())[&url];
    assert_eq!((a["status"].as_u64(), a["ok"].as_bool(), a["text"].as_str()), (Some(200), Some(true), Some("{\"key\": true}")));
    assert_eq!(f.report(), [(url, 200, None)]);
}

#[test]
fn the_fetcher_refuses_other_schemes_and_too_many_addresses() {
    let f = Fetcher::new();
    let now = Instant::now();
    let want = |url: String| Want { url, every_s: 60, headers: vec![] };
    assert_eq!(f.want(&[want("file:///etc/hostname".into())], now).len(), 1);
    let many: Vec<Want> = (0..MAX_ADDRESSES + 2).map(|i| want(format!("http://127.0.0.1:9/{i}"))).collect();
    assert_eq!(f.want(&many, now).len(), 2);
}

#[test]
fn a_script_says_when_it_wants_to_be_called() {
    let s = Sandbox::load("schedule.every(5)\nschedule.cron('*/15 * * * *', 'quarter')\nfunction dls(ctx) { if (ctx.stop) schedule.clear(); return 'x' }").unwrap();
    let r = s.call("dls", &json!({}), &json!({}));
    assert_eq!(r.schedule, Some(Schedule { every_s: 5.0, cron: vec![("*/15 * * * *".into(), "quarter".into())] }));
    assert_eq!(s.call("dls", &json!({"stop": true}), &json!({})).schedule, Some(Schedule::default()));
    // a call that was stopped says nothing of it
    let s = Sandbox::load("schedule.every(5)\nfunction dls() { for (;;) {} }").unwrap();
    assert_eq!(s.call("dls", &json!({}), &json!({})).schedule, None);
}

#[test]
fn a_try_reads_its_addresses_at_once() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut b = [0u8; 1024];
            let _ = s.read(&mut b);
            let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\ngone");
        }
    });
    let url = format!("http://{addr}/x");
    let (answers, report) = fetch_now(&[Want { url: url.clone(), every_s: 60, headers: vec![] }, Want { url: "ftp://example/x".into(), every_s: 60, headers: vec![] }]);
    assert_eq!(report, [(url.clone(), 404, Some("HTTP 404".to_string()))]);
    assert_eq!((answers[&url]["ok"].as_bool(), answers[&url]["text"].as_str()), (Some(false), Some("gone")));
}
