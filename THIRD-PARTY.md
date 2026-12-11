# Third-party material

- **Montserrat**, **Anton**, **Jost**, **Oswald**, **Playfair Display** and **Poppins** (SIL Open Font
  License 1.1, the licence texts next to them in `crates/sls/fonts/`): the fonts of the slides, built
  into the program. The logo wordmark is generated from the outlines of Montserrat
  (`tools/make-logo.py`).
- **Figtree** and **JetBrains Mono** (SIL Open Font License 1.1): the fonts of the web UI, built into it
  from the `@fontsource-variable` packages.
- **DABcast** (github.com/DABodr/DABcast-diffusion-software, AGPL-3.0): feature ideas (monitoring states,
  failover, loudness, SPI sources). No code taken so far; any code ported later is credited here.
- **ETSI EN 300 401**: the UEP sub-channel table (`crates/config/src/cu.rs`).
- **claxon** (github.com/ruuda/claxon, Apache-2.0): the FLAC decoder for lossless input streams, linked
  as a library.
- **QuickJS-ng** (github.com/quickjs-ng/quickjs, MIT) through **rquickjs** (github.com/DelSkayn/rquickjs,
  MIT): the JavaScript engine of the station scripts (`crates/script`), linked as a library.

## FDK AAC (`third_party/fdk-aac-dab/`)

The audio encoder built into DABforge: the Fraunhofer FDK AAC Codec Library with DAB+ superframes,
the encoder parts of the copy in ODR-AudioEnc (github.com/Opendigitalradio/ODR-AudioEnc, `fdk-aac/`,
commit 20d3b59). It has a licence of its own, the Software License for The Fraunhofer FDK AAC Codec
Library for Android: `third_party/fdk-aac-dab/NOTICE`. That licence is not the AGPL; the authors of
DABforge permit the combination with it in `LICENSE-EXCEPTION.txt`. It grants no patent licence
(its clause 3).

## toolame-dab (`third_party/toolame-dab/`)

The DAB (MPEG-1 Layer II, "MP2") encoder built into DABforge: libtoolame-dab of ODR-AudioEnc
(github.com/Opendigitalradio/ODR-AudioEnc, `libtoolame-dab/`, commit 20d3b59), based on tooLAME,
with the PAD and the ScF-CRC placed as DAB wants them. LGPL-2.1-or-later, see
`third_party/toolame-dab/LGPL.txt`. It runs in a process of its own for each MP2 encoder
(`dabforge mp2-encode`).

## ODR-DabMux (`odr-dabmux/`)

A program of its own that DABforge runs beside it (it makes the muxes) and does not link to: ODR-DabMux 5.5.1 by the
Opendigitalradio project (and the Communications Research Centre Canada before it), with multiplex
reconfiguration without a restart added. GPL-3.0-or-later, see `odr-dabmux/COPYING`,
`odr-dabmux/LICENCE` and `odr-dabmux/AUTHORS`. Upstream: https://github.com/Opendigitalradio/ODR-DabMux

## ODR-PadEnc (parts of `crates/pad`)

The dynamic label, the slideshow objects and the X-PAD packetizer (`crates/pad/src/dls.rs`, `mot.rs`,
`packetizer.rs`) are ported from ODR-PadEnc (https://github.com/Opendigitalradio/ODR-PadEnc: `dls.cpp`,
`sls.cpp`, `pad_common.cpp`). GPL-3.0-or-later. Copyright (C) 2014 CSP Innovazione nelle ICT s.c.a r.l.,
(C) 2014, 2015 Matthias P. Braendli, (C) 2015-2019 Stefan Pöschel.

## MagicDAB (`magicdab-dab`, `magicdab-codecs`)

The receiver core of MagicDAB (https://github.com/techkrzysiek/MagicDAB, AGPL-3.0-or-later), linked as
libraries: it decodes what DABforge sends (monitoring, the levels of stations that arrive encoded) and
decodes and resamples the sound of the streams. With `magicdab-codecs` come:

- **faad2** (GPL-2.0-or-later): the AAC decoder. The container images take it from the system; the
  release programs have it linked in.
- **minimp3** (CC0 1.0): the MPEG audio decoder, built in.
- **libopus** (BSD 3-Clause): linked by `magicdab-codecs`; DABforge itself calls nothing of it.

## Other libraries

The Rust and JavaScript libraries the program is built with are named in `Cargo.lock` and
`web/package-lock.json`, each under its own licence (MIT, Apache-2.0, BSD and the like).
