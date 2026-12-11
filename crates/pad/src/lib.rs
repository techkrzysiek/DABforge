//! Programme Associated Data for DAB+ / DAB: dynamic labels with DL Plus, MOT slideshow, the X-PAD
//! packetizer and the PAD socket of odr-audioenc (a drop-in for odr-padenc).

pub mod charset;
pub mod crc;
pub mod dls;
pub mod mot;
pub mod packetizer;
#[cfg(unix)]
pub mod socket;

use std::time::{Duration, Instant};

pub use dls::{Label, Tag};
pub use mot::SlideParams;
pub use packetizer::{pad_len_ok, DataGroup, Packetizer};

/// A slide ready to send (JPEG or PNG, 320x240 for the simple profile).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slide {
    pub data: Vec<u8>,
    pub png: bool,
    pub params: SlideParams,
}

impl Slide {
    /// Type from the first bytes; None for anything but JPEG / PNG.
    pub fn new(data: Vec<u8>, params: SlideParams) -> Option<Self> {
        let png = data.starts_with(b"\x89PNG\r\n\x1a\n");
        (png || data.starts_with(&[0xFF, 0xD8, 0xFF])).then_some(Self { data, png, params })
    }
}

/// Scheduler of one PAD stream: the label is re-inserted every `label_every` (sooner when it changes);
/// the current slide is repeated every `slide_every` (start to start) so receivers tuning in get it soon.
/// A new slide drops what is queued of the old one; only the data group on air is finished.
///
/// A slide can also be sent ahead of its time (`hold_slide`): all of it but a short last segment,
/// which `release_held` sends when it may show, so that it shows at that moment however long the
/// rest took. `abandon_held` drops it: receivers never show a slide they did not get whole.
pub struct PadEncoder {
    packetizer: Packetizer,
    dls: dls::DlsEncoder,
    mot: mot::MotEncoder,
    label: Option<Label>,
    remove_label: bool,
    pub label_every: Duration,
    next_label: Option<Instant>,
    slide: Option<(Slide, u16)>,
    pub slide_every: Duration,
    next_slide: Option<Instant>,
    next_tid: u16,
    pub slides_sent: u64,
    /// a slide sent ahead but for its last segment
    held: Option<Held>,
    /// when the slide data going out now was queued and how many bytes it has
    pass: Option<(Instant, usize)>,
    /// bytes a second slides go out at, as measured
    slide_rate: Option<f32>,
}

struct Held {
    slide: Slide,
    tid: u16,
    tail: Vec<DataGroup>,
}

impl PadEncoder {
    pub fn new(pad_len: usize) -> Result<Self, String> {
        Ok(Self {
            packetizer: Packetizer::new(pad_len)?,
            dls: dls::DlsEncoder::default(),
            mot: mot::MotEncoder::default(),
            label: None,
            remove_label: false,
            label_every: Duration::from_millis(1200),
            next_label: None,
            slide: None,
            slide_every: Duration::from_secs(1),
            next_slide: None,
            // not 0 after every restart: receivers may keep a slide of a TID they already have
            next_tid: (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 60000) as u16,
            slides_sent: 0,
            held: None,
            pass: None,
            slide_rate: None,
        })
    }

    pub fn pad_len(&self) -> usize {
        self.packetizer.pad_len()
    }

    /// The label to show; a different one goes out at the next frame.
    pub fn set_label(&mut self, label: Label) {
        if self.label.as_ref() != Some(&label) {
            self.next_label = None;
        }
        self.label = Some(label);
    }

    /// Stop the label and tell receivers to clear it.
    pub fn clear_label(&mut self) {
        if self.label.take().is_some() {
            self.remove_label = true;
        }
    }

    pub fn label(&self) -> Option<&Label> {
        self.label.as_ref()
    }

    /// The slide to show (None: no slides). A different one starts at once, with a new transport id.
    /// A slide held back is dropped.
    pub fn set_slide(&mut self, slide: Option<Slide>) {
        self.abandon_held();
        if self.slide.as_ref().map(|(s, _)| s) == slide.as_ref() {
            return;
        }
        self.packetizer.drop_pending(&[mot::APPTYPE_START, packetizer::APPTYPE_DGLI]);
        // what was cut short tells nothing of the rate
        self.pass = None;
        self.next_slide = None;
        self.slide = slide.map(|s| {
            let tid = self.next_tid;
            self.next_tid = self.next_tid.wrapping_add(1);
            (s, tid)
        });
    }

    /// Send `slide` ahead of its time: all of it at once but a short last segment, which
    /// `release_held` sends. The slide on air stops repeating meanwhile (a receiver drops what it
    /// got of an object when another one starts); `abandon_held` brings it back.
    pub fn hold_slide(&mut self, slide: Slide, now: Instant) {
        self.abandon_held();
        self.packetizer.drop_pending(&[mot::APPTYPE_START, packetizer::APPTYPE_DGLI]);
        let tid = self.next_tid;
        self.next_tid = self.next_tid.wrapping_add(1);
        let name = format!("{:04}.{}", tid % 10000, if slide.png { "png" } else { "jpg" });
        let (body, tail) = self.mot.slide_held(&slide.data, tid, &name, slide.png, &slide.params);
        self.pass = Some((now, body.iter().map(|d| d.data.len()).sum()));
        for dg in body {
            self.packetizer.push(dg);
        }
        self.held = Some(Held { slide, tid, tail });
    }

    /// The held slide may show: its last segment goes out, and it becomes the slide on air.
    pub fn release_held(&mut self) -> bool {
        let Some(h) = self.held.take() else { return false };
        for dg in h.tail {
            self.packetizer.push(dg);
        }
        self.slide = Some((h.slide, h.tid));
        self.next_slide = None;
        self.slides_sent += 1;
        true
    }

    /// Drop the held slide (what is left of it in the queue too): the slide on air goes on.
    pub fn abandon_held(&mut self) -> bool {
        if self.held.take().is_none() {
            return false;
        }
        self.packetizer.drop_pending(&[mot::APPTYPE_START, packetizer::APPTYPE_DGLI]);
        self.pass = None;
        self.next_slide = None;
        true
    }

    /// A slide is held: Some(true) once all of it but its last segment went out.
    pub fn held(&self) -> Option<bool> {
        self.held.as_ref().map(|_| !self.slide_busy())
    }

    /// Bytes queued and not sent yet (labels and slides).
    pub fn queued_bytes(&self) -> usize {
        self.packetizer.queued_bytes()
    }

    /// Bytes a second slides went out at lately (None before the first went out whole).
    pub fn slide_rate(&self) -> Option<f32> {
        self.slide_rate
    }

    pub fn send_slide(&mut self, slide: Slide) {
        self.set_slide(Some(slide));
    }

    /// A slide is still going out.
    pub fn slide_busy(&self) -> bool {
        self.packetizer.has(mot::APPTYPE_START)
    }

    /// PAD of the next audio frame (odr-audioenc layout, see `Packetizer::next_pad`).
    pub fn next_pad(&mut self, now: Instant) -> Vec<u8> {
        // how fast the slide data that just went out did
        if let Some((t0, bytes)) = self.pass.filter(|_| !self.slide_busy()) {
            self.pass = None;
            let s = now.duration_since(t0).as_secs_f32();
            if s >= 0.5 {
                let r = bytes as f32 / s;
                self.slide_rate = Some(self.slide_rate.map_or(r, |old| 0.7 * old + 0.3 * r));
            }
        }
        if let Some((s, tid)) = self.slide.as_ref().filter(|_| self.held.is_none()) {
            if !self.slide_busy() && self.next_slide.is_none_or(|t| now >= t) {
                let name = format!("{:04}.{}", tid % 10000, if s.png { "png" } else { "jpg" });
                let dgs = self.mot.slide(&s.data, *tid, &name, s.png, &s.params);
                self.pass = Some((now, dgs.iter().map(|d| d.data.len()).sum()));
                for dg in dgs {
                    self.packetizer.push(dg);
                }
                self.next_slide = Some(now + self.slide_every);
                self.slides_sent += 1;
            }
        }
        if self.remove_label {
            self.remove_label = false;
            self.packetizer.push_front_all(vec![self.dls.remove_label()]);
        }
        if let Some(label) = &self.label {
            let due = self.next_label.is_none_or(|t| now >= t);
            if due && !self.packetizer.has(dls::APPTYPE_START) {
                let dgs = self.dls.data_groups(label);
                self.packetizer.push_front_all(dgs);
                self.next_label = Some(now + self.label_every);
            }
        }
        self.packetizer.next_pad(true)
    }
}

#[cfg(test)]
mod tests;
