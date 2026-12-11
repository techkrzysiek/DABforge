//! Round trips through the MagicDAB receiver's PAD, DLS and MOT decoders.

use std::time::{Duration, Instant};

use magicdab_dab::dls::{DlsDecoder, DynamicLabel};
use magicdab_dab::mot::{MotDecoder, MotObject};
use magicdab_dab::pad::{PadDecoder, PadEvent};

use super::*;
use crate::dls::content;

struct Rx {
    pad: PadDecoder,
    dls: DlsDecoder,
    mot: MotDecoder,
    labels: Vec<DynamicLabel>,
    objects: Vec<MotObject>,
}

impl Rx {
    fn new() -> Self {
        let mut pad = PadDecoder::new();
        pad.register_app(12);
        Self { pad, dls: DlsDecoder::new(), mot: MotDecoder::new(), labels: Vec::new(), objects: Vec::new() }
    }

    /// One frame as odr-audioenc puts it into the AU: the last `used` bytes of the PAD buffer.
    fn frame(&mut self, odr_pad: &[u8]) {
        let n = odr_pad.len() - 1;
        let used = usize::from(odr_pad[n]);
        assert!(used >= 2 && used <= n, "used {used} of {n}");
        let pad = &odr_pad[n - used..n];
        let mut ev = Vec::new();
        self.pad.process(&pad[..used - 2], true, [pad[used - 2], pad[used - 1]], &mut ev);
        for e in ev {
            match e {
                PadEvent::Dls(dg) => {
                    if let Some(l) = self.dls.process(&dg) {
                        self.labels.push(l);
                    }
                }
                PadEvent::DataGroup { data, .. } => self.mot.process(&data, &mut self.objects),
            }
        }
    }
}

fn run(enc: &mut PadEncoder, rx: &mut Rx, frames: usize) {
    let mut t = Instant::now();
    for _ in 0..frames {
        rx.frame(&enc.next_pad(t));
        t += Duration::from_millis(40);
    }
}

fn song() -> Label {
    Label::from_parts(&[("Now on air: ", None), ("Zażółć Gęślą", Some(content::ITEM_ARTIST)), (" - ", None), ("Jaźń", Some(content::ITEM_TITLE))], true, true)
}

#[test]
fn label_with_dl_plus() {
    for pad_len in [6, 8, 16, 40, 58, 196] {
        let mut enc = PadEncoder::new(pad_len).unwrap();
        let mut rx = Rx::new();
        enc.set_label(song());
        run(&mut enc, &mut rx, 400);
        let l = rx.labels.last().unwrap_or_else(|| panic!("no label with PAD {pad_len}"));
        assert_eq!(l.text, "Now on air: Zażółć Gęślą - Jaźń", "PAD {pad_len}");
        let tags: Vec<(&str, &str)> = l.tags.iter().map(|t| (t.name, t.text.as_str())).collect();
        assert_eq!(tags, [("ITEM.ARTIST", "Zażółć Gęślą"), ("ITEM.TITLE", "Jaźń")], "PAD {pad_len}");
        assert!(l.item_running && l.item_toggle);
    }
}

#[test]
fn stop_for_texts_without_item() {
    let mut enc = PadEncoder::new(40).unwrap();
    let mut rx = Rx::new();
    enc.set_label(Label::from_parts(&[("Test broadcast DAB+", None)], false, false));
    run(&mut enc, &mut rx, 200);
    let l = rx.labels.last().unwrap();
    assert_eq!(l.text, "Test broadcast DAB+");
    assert!(!l.item_running);
}

#[test]
fn slide_round_trip() {
    // (PAD, body bytes, with a label, frames): 9 kB through ~36 bytes per frame is ~250 frames
    for (pad_len, size, label, frames) in [(196, 30000, true, 600), (40, 9000, true, 1500), (16, 3000, true, 1500), (8, 1000, false, 1500), (6, 1000, false, 2000)] {
        let mut body = vec![0xFF, 0xD8, 0xFF, 0xE0];
        body.extend((0..size as u32).map(|i| (i * 7 + i / 13) as u8));
        body.extend_from_slice(&[0xFF, 0xD9]); // end of image: the receiver drops cut images
        let mut enc = PadEncoder::new(pad_len).unwrap();
        let mut rx = Rx::new();
        if label {
            enc.set_label(song());
        }
        enc.send_slide(Slide::new(body.clone(), SlideParams::default()).unwrap());
        run(&mut enc, &mut rx, frames);
        let o = rx.objects.first().unwrap_or_else(|| panic!("no slide with PAD {pad_len}"));
        assert_eq!(o.body, body, "PAD {pad_len}");
        assert!(o.content_name.ends_with(".jpg"));
        assert_eq!(rx.labels.is_empty(), !label, "label with PAD {pad_len}");
    }
}

#[test]
fn label_change_flips_toggle_and_goes_first() {
    let mut enc = PadEncoder::new(40).unwrap();
    let mut rx = Rx::new();
    enc.set_label(Label::text("one"));
    run(&mut enc, &mut rx, 50);
    enc.set_label(Label::text("two"));
    run(&mut enc, &mut rx, 10);
    assert_eq!(rx.labels.last().unwrap().text, "two");
}

fn jpeg_body(size: usize, seed: u32) -> Vec<u8> {
    let mut body = vec![0xFF, 0xD8, 0xFF, 0xE0];
    body.extend((0..size as u32).map(|i| (i * 7 + i / 13 + seed) as u8));
    body.extend_from_slice(&[0xFF, 0xD9]);
    body
}

fn run_from(enc: &mut PadEncoder, rx: &mut Rx, t: &mut Instant, frames: usize) {
    for _ in 0..frames {
        rx.frame(&enc.next_pad(*t));
        *t += Duration::from_millis(40);
    }
}

#[test]
fn a_held_slide_shows_only_once_released() {
    for pad_len in [16, 40, 196] {
        let (old, new) = (jpeg_body(3000, 1), jpeg_body(6000, 2));
        let mut enc = PadEncoder::new(pad_len).unwrap();
        let mut rx = Rx::new();
        let mut t = Instant::now();
        enc.set_label(song());
        enc.send_slide(Slide::new(old.clone(), SlideParams::default()).unwrap());
        run_from(&mut enc, &mut rx, &mut t, 3000);
        assert!(rx.objects.iter().any(|o| o.body == old), "PAD {pad_len}: the first slide");
        enc.hold_slide(Slide::new(new.clone(), SlideParams::default()).unwrap(), t);
        assert_eq!(enc.held(), Some(false));
        run_from(&mut enc, &mut rx, &mut t, 4000);
        assert_eq!(enc.held(), Some(true), "PAD {pad_len}: all but the last segment went out");
        assert!(!rx.objects.iter().any(|o| o.body == new), "PAD {pad_len}: shown before its time");
        assert!(enc.slide_rate().is_some_and(|r| r > 0.0));
        enc.release_held();
        assert_eq!(enc.held(), None);
        // the short last segment goes out in a few frames
        run_from(&mut enc, &mut rx, &mut t, 30);
        assert!(rx.objects.iter().any(|o| o.body == new), "PAD {pad_len}: not shown once released");
    }
}

#[test]
fn an_abandoned_slide_never_shows_and_the_one_on_air_goes_on() {
    let (old, new) = (jpeg_body(3000, 1), jpeg_body(6000, 2));
    let mut enc = PadEncoder::new(40).unwrap();
    let mut rx = Rx::new();
    let mut t = Instant::now();
    enc.send_slide(Slide::new(old.clone(), SlideParams::default()).unwrap());
    run_from(&mut enc, &mut rx, &mut t, 1000);
    enc.hold_slide(Slide::new(new.clone(), SlideParams::default()).unwrap(), t);
    run_from(&mut enc, &mut rx, &mut t, 100);
    assert!(enc.abandon_held());
    // a receiver tuned in now gets the slide on air, never the abandoned one
    let mut late = Rx::new();
    for _ in 0..3000 {
        let pad = enc.next_pad(t);
        rx.frame(&pad);
        late.frame(&pad);
        t += Duration::from_millis(40);
    }
    assert!(!rx.objects.iter().chain(late.objects.iter()).any(|o| o.body == new));
    assert!(late.objects.iter().any(|o| o.body == old));
}

#[test]
fn a_new_slide_drops_the_held_one() {
    let (held, other) = (jpeg_body(6000, 2), jpeg_body(2000, 3));
    let mut enc = PadEncoder::new(40).unwrap();
    let mut rx = Rx::new();
    let mut t = Instant::now();
    enc.hold_slide(Slide::new(held.clone(), SlideParams::default()).unwrap(), t);
    run_from(&mut enc, &mut rx, &mut t, 50);
    enc.set_slide(Slide::new(other.clone(), SlideParams::default()));
    assert_eq!(enc.held(), None);
    assert!(!enc.release_held());
    run_from(&mut enc, &mut rx, &mut t, 2000);
    assert!(rx.objects.iter().any(|o| o.body == other));
    assert!(!rx.objects.iter().any(|o| o.body == held));
}

#[test]
fn a_slide_cut_short_does_not_count_as_fast() {
    // a PAD of 40 bytes: 38 of X-PAD a frame, 25 frames a second here
    let mut enc = PadEncoder::new(40).unwrap();
    let mut rx = Rx::new();
    let mut t = Instant::now();
    for seed in 0..6 {
        enc.set_slide(Slide::new(jpeg_body(15000, seed), SlideParams::default()));
        run_from(&mut enc, &mut rx, &mut t, 60);
    }
    run_from(&mut enc, &mut rx, &mut t, 1500);
    let r = enc.slide_rate().unwrap();
    assert!(r > 300.0 && r <= 38.0 * 25.0, "{r} bytes a second");
}
