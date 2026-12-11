<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/dabforge-logo-dark.svg">
    <img src="assets/logo/dabforge-logo-light.svg" alt="DABforge" height="84">
  </picture>
</p>

# DABforge

A DAB+ head-end in one program: it takes the streams of your stations, encodes them, makes their
radio text and slides, builds the multiplexes and sends them to your modulators. One binary or one
container, a web UI for everything, nothing else to install.

<p>
  <a href="#install"><img alt="Install on Linux (x64, arm64)" src="https://img.shields.io/badge/Linux_x64,_arm64-install-FCC624?style=for-the-badge&logo=linux&logoColor=black"></a>
  <a href="https://github.com/techkrzysiek/dabforge/pkgs/container/dabforge"><img alt="Docker image" src="https://img.shields.io/badge/Docker-ghcr.io-2496ED?style=for-the-badge&logo=docker&logoColor=white"></a>
  <a href="https://github.com/techkrzysiek/dabforge/releases/latest"><img alt="Releases" src="https://img.shields.io/badge/Releases-download-FF7A1A?style=for-the-badge"></a>
  <a href="docs/CONFIG.md"><img alt="The config, key by key" src="https://img.shields.io/badge/Config-reference-3B4252?style=for-the-badge"></a>
</p>

![A station: how radios list it, its stream, and next to it what listeners see, decoded from the mux as a radio gets it](docs/screenshots/station.png)

| A mux | The looks of the song slide |
|---|---|
| ![A mux: its capacity units and the stations it carries, each with its bitrate and protection](docs/screenshots/mux.png) | ![Sixteen looks of the song slide, drawn with the station's logo and the cover of the song on air](docs/screenshots/looks.png) |

![All stations with their level, the text on air, the slide on air and the muxes that carry them](docs/screenshots/stations.png)

## What it does

- **Stations**: a stream (MP3, AAC or lossless FLAC; HLS works too, though it is not a good input
  for DAB), encoded for DAB+ (AAC) or DAB (MP2), with backup streams that take over when it fails, song titles from the stream or your playout, radio text with DL Plus, slides in sixteen
  looks drawn with your logo and the cover of the song, or in looks of your own made of a web page
  ([docs/LOOKS.md](docs/LOOKS.md)), notices in six looks, a slide for silence, a logo for the
  programme guide.
- **Muxes**: made by ODR-DabMux (`odr-dabmux/`, see [below](#the-multiplexer-odr-dabmux)),
  which DABforge writes the config of, starts, feeds and steers; any number of them, a station on
  several with its own bitrate and protection, a capacity map,
  linking (FM and other muxes) made from what you enter once at the station, announcements, the
  programme guide (SPI) with logos made by itself or looked up through RadioDNS, Journaline news.
- **Variables in the texts**: `{channel}`, `{mux}`, `{bitrate}` and others in a radio text or on
  a notice stand for the mux the station is on, so one station says the right channel on each of
  its muxes.
- **Scripts for the radio text**: a few lines of JavaScript write a station's text from the song,
  the next one, the time and the web, called on every song, every few seconds, at cron times or
  on an action pushed by the playout; tried out in the web UI before they go on air
  ([docs/SCRIPTS.md](docs/SCRIPTS.md)).
- **Changes while it runs**: a saved change is applied without a restart. What you did not touch
  plays on without a gap; a mux that gets or loses a station tells radios six seconds ahead and
  moves to it (multiplex reconfiguration, EN 300 401 clause 6.5).
- **Outputs**: EDI over TCP and UDP (in fragments with Reed-Solomon for links that lose packets),
  ETI over ZeroMQ and TCP, time stamps for a single-frequency network.
- **Exchange**: your stations on other operators' muxes and theirs on yours, over EDI or ZeroMQ as
  every multiplexer reads them; a station can be cut out of the EDI of a partner's whole mux.
- **Monitoring**: every mux is decoded as a radio does it; alerts to Telegram, Slack and Discord;
  a receiver in the browser ([MagicDAB](https://github.com/techkrzysiek/MagicDAB)) to hear and see
  what is on air.
- **Bridge** for a transmitter site: EDI in over a link that loses packets, ETI over ZeroMQ out.
- **Import** of an existing ODR-DabMux setup.


## One program in place of many

A DAB+ head-end is usually an audio encoder and a PAD encoder for every station, a multiplexer, and
scripts around them for the song titles, the slides and the programme guide. DABforge is all of
that in one process with one config. It speaks what the others speak (EDI, ETI, ZeroMQ), so it
stands in front of the same modulators (ODR-DabMod, EasyDAB) and next to the tools you have: an
encoder of yours can still feed a mux, and `dabforge import` reads an ODR-DabMux setup with the
compose file of its encoders.

## Install

On a Linux machine with systemd (x86_64 or aarch64; Debian 12, Ubuntu 24.04 or later):

```sh
curl -fsSL https://raw.githubusercontent.com/techkrzysiek/dabforge/main/install.sh | sudo sh
```

It puts the program in `/opt/dabforge`, writes a first config with an administrator's password
(shown once) into `/var/lib/dabforge` and starts the service; the web UI is on port 9090. Run it
again to update or repair; `--uninstall` and `--purge` remove it. Only the bridge for a transmitter
site: add `--bridge` (see [docs/BRIDGE.md](docs/BRIDGE.md)). The release is signed: the script and
the program check the signature before anything is installed, and the web UI says when a newer
version is out.

Or the container, with Docker Compose ([docker-compose.yml](docker-compose.yml)):

```sh
sudo mkdir -p /opt/dabforge && cd /opt/dabforge
sudo curl -fsSLO https://raw.githubusercontent.com/techkrzysiek/dabforge/main/docker-compose.yml
sudo docker compose run --rm dabforge init /data/dabforge.toml
sudo docker compose up -d
```

The third line writes the first config into `/opt/dabforge/data` and shows the administrator's
password once. The container uses the network of the host: the web UI is on port 9090 and the
outputs listen on the ports the config names. A new version:
`sudo docker compose pull && sudo docker compose up -d` (the muxes are interrupted for a few seconds).

The clock: a mux stamps every frame with the time of the system clock (single-frequency networks
send each frame at that time), so the clock has to be in time and must not jump while the mux runs.
The install keeps it with chrony (other time services off, a step only while chrony starts at boot,
slewing after that) and starts DABforge once it is in time. On a host that runs the container, the
same for the host alone: `curl -fsSL .../install.sh | sudo sh -s -- --clock`. Check it any time with
`sh install.sh --check-clock` (offset under 10 ms, no step since chrony started). Your own NTP
servers: `... | sudo DABFORGE_NTP="ntp1.example ntp2.example" sh -s -- --clock`.

## First steps

1. Open `http://<the machine>:9090` and log in with the password from the install.
2. **Stations** > *Add a station*: its name and its stream. The page shows the level of the stream
   and, once the station is on a mux, what listeners see of it.
3. **Muxes** > *Add a mux*: its name, its ids and its channel; add the stations with their
   bitrates, and an output for the modulator (EDI over TCP: the modulator connects to
   `tcp://<the machine>:13000`).
4. *Save*, then *Apply*: the mux is on air. Later changes go the same way, while everything plays.

## Commands

```sh
dabforge run dabforge.toml       # the muxes, the encoders, the web UI
dabforge init dabforge.toml      # a first config with an administrator
dabforge check dabforge.toml     # validate a config, show the capacity used per mux
dabforge import --mux-conf mux.conf --compose docker-compose.yml -o dabforge.toml
                                 # an ODR-DabMux config (with the compose file of its encoders)
dabforge slide --style split --logo logo.png --cover cover.jpg -o slide.jpg
                                 # one slide, to try looks (--looks DIR: those made of a web page)
dabforge bridge --edi udp://:9000 --zmq 0.0.0.0:9100   # the bridge at a transmitter
```

The config is one TOML file, edited in the web UI or by hand: [docs/CONFIG.md](docs/CONFIG.md).

## Layout

| Path | What |
|---|---|
| `crates/config` | the config (TOML), capacity units, validation, stations lowered to what runs |
| `crates/audio`, `crates/fdk`, `crates/mp2` | stream input, loudness, the AAC and the MP2 encoder |
| `crates/pad`, `crates/sls`, `crates/content` | radio text, slides, song titles, the programme guide, Journaline |
| `crates/script` | the scripts of the radio text: JavaScript (QuickJS) in a sandbox, the web addresses they read, cron lines |
| `crates/mux` | DABforge's own multiplexer (`engine = "builtin"`): FIC, sub-channels, EDI, ETI, ZeroMQ, fragments with Reed-Solomon |
| `crates/exchange` | stations to and from partners: STI-D over EDI, ZeroMQ, a service cut out of a mux |
| `crates/monitor` | a mux decoded from its EDI: services, text, slides, levels |
| `crates/bridge` | the bridge at a transmitter, also a program of its own |
| `crates/odr` | the ODR-DabMux config of a mux, import of ODR-DabMux setups |
| `crates/dabforge` | the program: runs it all, the web server |
| `web/` | the web UI (React, TypeScript, Vite), built into the program |
| `docker/` | build, runtime and bridge images |
| `odr-dabmux/` | ODR-DabMux 5.5.1 with reconfiguration without a restart (GPL-3.0-or-later, its own program) |
| `odr-dabmod/` | ODR-DabMod 3.2.1 that follows a reconfiguration (GPL-3.0-or-later, its own program) |

## The multiplexer: ODR-DabMux

The muxes are made by ODR-DabMux, the multiplexer of the Opendigitalradio project that runs many
DAB muxes on air. DABforge runs one for every mux it runs: it writes its config from the mux, hands
it the audio of its encoders and of the stations taken from partners (EDI, as ODR-AudioEnc `-e`
sends it) and the data it makes (the programme guide, Journaline), reads its statistics and tells
it over its remote control what changes while it runs: stations off the list and back,
announcements, a changed config. Encoders of yours (ODR-AudioEnc over ZeroMQ or EDI) connect to it
straight. It comes with the image and with `install.sh`; DABforge looks for it as `odr-dabmux`
beside its own program, in /usr/local/bin or in /usr/bin, or at `$DABFORGE_ODR_DABMUX`.
`engine = "builtin"` in a mux takes DABforge's own multiplexer for it instead; so does every mux
when ODR-DabMux is not there.

`odr-dabmux/` holds ODR-DabMux 5.5.1 with three additions: the multiplex moves to a changed
configuration file while it runs (`set mux reconfigure 1` on the remote control, or `kill -HUP`),
as EN 300 401 clause 6.5 describes it; one service can be taken off the service list and put
back (`set <service> active 0|1`) with its capacity kept; service linking, frequencies and the
services of other ensembles (FIG 0/6, 0/21, 0/24) go every 4 s instead of every 2 minutes. What
the reconfiguration does, what receivers and modulators make of it:
[odr-dabmux/doc/RECONFIGURATION.md](odr-dabmux/doc/RECONFIGURATION.md).

```sh
docker build -f docker/Dockerfile.odr-dabmux -t odr-dabmux odr-dabmux
docker run --rm --network host -v "$PWD/mux.conf:/mux.conf:ro" odr-dabmux /mux.conf
```

It is a program of its own with its own licence (GPL-3.0-or-later, `odr-dabmux/COPYING`);
DABforge runs it as a program beside it and does not link to it.

## The modulator: ODR-DabMod

A transmitter that modulates a DABforge mux itself (an SDR such as a PlutoSDR, HackRF, LimeSDR or
bladeRF) needs a modulator that follows the mux when it changes while it runs. Stock ODR-DabMod
3.2.1 with an EDI input stops at such a change and transmits nothing until it is started again.
`odr-dabmod/` holds ODR-DabMod 3.2.1 that follows it: the sub-channels that stay keep their time
interleaving, so radios do not lose them, and one that changed goes on in its new form
([odr-dabmod/doc/RECONFIGURATION.md](odr-dabmod/doc/RECONFIGURATION.md)).

It comes as an image with SoapySDR and the modules of those SDRs
(`ghcr.io/techkrzysiek/dabforge-odr-dabmod`) and as a program for Linux with every release
(`odr-dabmod-linux-x86_64.gz`, `odr-dabmod-linux-aarch64.gz`; it takes `libfftw3-single3`,
`libzmq5`, `libsoapysdr0.8` and the SoapySDR module of the SDR from the system). The PlutoSDR
module in the image takes `PLUTO_TX_KERNEL_BUFFERS` from the environment: how many buffers the
Pluto queues ahead of its DAC (libiio's 4 are about 130 ms at 2.048 MS/s; 32 are about a second
and ride out a stall on the USB path).

```sh
docker run --rm --privileged -v /dev/bus/usb:/dev/bus/usb -e PLUTO_TX_KERNEL_BUFFERS=32 \
  -v "$PWD/mod.ini:/etc/dab/mod.ini:ro" ghcr.io/techkrzysiek/dabforge-odr-dabmod
```

`odr-dabmod/doc/example.ini` shows the settings; for a DABforge mux take `[input] transport=edi`
and `source=tcp://<host>:<port of its edi_tcp output>`. Its licence is GPL-3.0-or-later
(`odr-dabmod/COPYING`).

## Building

CI (GitHub Actions) builds, tests and publishes the images; a tag `v*` makes a release with signed
programs. Locally: `docker build -f docker/Dockerfile -t dabforge .`

Licence: see [LICENSE](LICENSE) and [LICENSE-EXCEPTION.txt](LICENSE-EXCEPTION.txt); what is built in
from others: [THIRD-PARTY.md](THIRD-PARTY.md).
