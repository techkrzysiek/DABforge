# Configuration

One TOML file. `dabforge check FILE` validates it, `dabforge run FILE` runs it.
`dabforge import --mux-conf mux.conf --compose docker-compose.yml` writes one from an ODR setup.

The web UI (Config) edits every part of it as forms or as TOML text; each change is checked as you
type. Saving keeps the previous file in `<name>.history/` (last 50); "Apply now" in the UI (or
`POST /api/apply`) moves to it while everything runs, see below.
Secrets come back as `***` and keep their saved value; a password typed in the UI is stored as bcrypt.
API: `GET/PUT /api/config` (JSON), `GET/PUT /api/config/toml`, `POST /api/config/check`,
`GET /api/config/status` (saved config differs from the running one), `POST /api/token/new`.

### Applying a change

A saved config is applied without stopping anything it leaves as it is:

- A station you did not touch plays on without a gap, on every mux, also while other stations
  come onto its mux or go off it.
- A mux whose stations or sub-channels change tells radios about it six seconds ahead and then
  moves to the new configuration (a multiplex reconfiguration, EN 300 401 clause 6.5). A
  sub-channel that did not change stays where it is in the mux; new ones take the room that is
  free. Only when that room is in pieces too small is the mux packed anew: every station has a
  gap of about half a second then, and the answer says so.
- Names, programme types, linking, announcements, the programme guide, text and slides, alerts,
  users: at once, nothing is heard.
- A station whose bitrate, protection or codec changed goes on in its new form from the start of
  one of its superframes: no silence, the sound may jump ahead by less than a second. One whose
  stream or delay changed starts anew (a few seconds).
- Every change counts in FIG 0/7 (EN 300 401 clause 6.4.2): radios that find the count they
  stored know that nothing else changed. The count of each mux is kept in `dabforge.fig07` beside
  the config, so the same config keeps its count when DABforge starts again.
- Outputs that are added or removed do not touch the others.
- The sub-channel number of every station on a mux is written into the config when it is saved,
  so that taking one station off does not renumber (and interrupt) the others.

`POST /api/apply` answers with what happens on air (`lines`), what could not be started
(`problems`) and the seconds until the muxes have moved (`in_s`); until then another apply is
refused (409). `POST /api/restart` starts the whole program again instead: every mux is silent for
a few seconds. Only the address of the web UI (`[web] listen`) needs that.

A modulator follows a change of the sub-channels frame by frame from the ETI or EDI it gets.
Some set their chain up anew when the sub-channel organisation changes, which is a gap of a
fraction of a second on every station at that instant; when only services change (a name, a
station taken off the list), nothing changes in the frames.

## Web

```toml
# looks_dir = "/data/looks"  # the folder of the looks made of a web page (docs/LOOKS.md);
                             # default: "looks" beside the config file. Comes before [web].
[web]
listen = "127.0.0.1:9090"   # default; no logins configured = no login asked, keep it local then

[[web.user]]
name = "admin"
password = "$2b$12$..."      # dabforge passwd
role = "admin"               # admin | editor | viewer
sources = []                 # editor: sources it may change (empty: all)

[[web.token]]                # API tokens, e.g. for a playout pushing now playing
name = "playout"
sha256 = "..."               # dabforge token
role = "push"
sources = ["station"]
```

`basic_auth = true` under `[web]` makes the browser ask for the login itself (HTTP Basic) and
serves nothing without it, the pages included: for a panel reached straight from the internet.
Put TLS in front of it where you can: without it the password crosses the network as it is.

What a login may do is read from the running config at every request: a user taken out, another
role or a new password count from the moment the config is applied, for sessions that are open too.

Secrets never go to the browser as they are (password and token hashes, alert keys, the secret
shared with the receiver): they show as `***` and keep their saved value when the config is saved.
A login that is no admin also gets every address without the login inside it
(`http://***@stream.example/one`).

A request that changes something, and every WebSocket, is refused when a page of another site sent
it (its `Origin` is not the address the panel was asked at). Scripts and playouts send no `Origin`
and are not held back. A proxy in front has to pass the `Host` it was asked for, or name it in
`X-Forwarded-Host`.

## Stations

A station is written once; a mux carries it with a service that names it and sets the bitrate.

```toml
[[mux.service]]              # in [[mux]] (below): the station, as this mux carries it
station = "one"
bitrate = 128
protection = "3-A"
# codec = "aac_lc"           # default auto: HE-AAC v2 up to 48 kbps, HE-AAC v1 up to 80, AAC-LC above
pad_kbps = 8                 # text and slides (PAD): 4, 8 or 16 kbps, made into bytes per audio
                             # frame for the codec (AAC-LC 50 frames a second, HE-AAC 25)
# pad_len = 24               # or bytes per frame (default 40: 16 kbps with AAC-LC, 8 with HE-AAC)
```

The PAD comes out of the sound: of 128 kbps, about 12 go to error protection and headers, and
16 kbps of PAD leave AAC-LC some 100 kbps of sound. The web UI shows that sum beside the bitrate.
A slide gets the JPEG quality and size its PAD carries well, after the clearest broadcasters
(colour at full resolution, quality 80 to 85, about 17 kB at 9 to 11 kbps of PAD): 4 kbps 75 and
12 kB, 8 kbps 85 and 17 kB, 16 kbps and more 90 and 30 kB. A slide larger than that comes down in
quality, not below 65 (it is then larger and slower rather than broken); never larger than the
station's `max_bytes` (50 kB without one).

```toml
[[station]]
id = "one"
label = "Radio One"
short_label = "One"
sid = "0x4001"
# ecc = "0xE0"               # a station of another country than its muxes: its Extended Country
                             # Code (FIG 0/9 and the guide name it; the country is this with the
                             # first digit of the SId). FIG 0/9 has room for 6 to 9 such stations
                             # per mux (`dabforge check` names those beyond)
pty = 10
inputs = ["https://stream.example/one"]   # main stream first, then backups: MP3, AAC (ADTS) or
                                          # FLAC (bare or in Ogg, e.g. a lossless feed from Icecast)
# inputs = ["${STREAMS}/one"]             # ${NAME}: taken from the environment DABforge runs in,
                                          # so that a password stays out of the config
streams = ["https://stream.example/one.mp3"]   # public streams, for the programme guide
# fm_aligned = true          # FM (below) and DAB sound at the same time, the delay is tuned for it:
                             # radios may change over without a jump (the continuity flag)
# gain_db = -2.0             # a fixed volume change (the encoder starts anew when it changes)
# loudness_auto = true       # brought slowly to the loudness of [loudness] (below)

[station.now_playing]
kind = "icy"                 # icy (from the stream: ICY titles, or the comments of a FLAC stream)
                             # | http (url, artist, title) | push | file (path)

[station.dls]
prefix = "Now playing:"
texts = ["Text us: 123 456 789"]
song_hold_s = 30             # a new song stays this long, then the texts take turns
rotate_s = 12
# url = "https://titler.example/dls"   # ready text from the station's own generator, sent as it is;
                                       # while it does not answer the last text stays (none yet: no text)
# file = "/data/dls.txt"               # or from a file (one line)
silence_text = "Back soon"   # sent instead of everything else after silence_after_s of silence
silence_after_s = 60
dl_plus = true               # tags artist and title; texts that are no song go out as "no item"
# script = "..."            # JavaScript that writes the text (docs/SCRIPTS.md)

[station.sls]
style = "split"              # the look of the song slide, built in or a web page (docs/LOOKS.md)
logo = "/data/one.png"       # a file that is not there is named by `dabforge check` and in the web UI
silence_title = "A break in the programme"   # a slide of its own while the station is silent,
silence_text = "We are back soon"            # in place of the song and the notices
silence_after_s = 60         # default: silence_after_s of the text, else 60

[[station.fm]]               # the same programme on FM: radios are told to follow it there
mhz = 101.4
# pi = "0x4001"              # RDS PI, the SId when left out

[[station.also_on]]          # a mux of another operator that carries the station too
mux = "city"

[[other_mux]]                # such muxes are named once
id = "city"
label = "City MUX"
eid = "0x4ABC"
channel = "10D"
```

From the frequencies each mux gets its linking: a hard link to the FM programme with its frequency
list (FIG 0/6, 0/21), the station on other ensembles and their frequencies (FIG 0/24, 0/21). A mux
tells its own `channel = "11C"` for that. `manual_linking = true` on a mux keeps only what the mux
writes out itself (`linkage_set`, `frequency_info`, `other_service`). `hidden_from_linking = true`
on a mux (a test mux) keeps the others from naming it. Linking tables of an imported setup that
only say what a station can say of itself are moved to the stations when the config is opened;
a table that says more, or that another mux of the config does not agree with, stays at its mux.

### Variables in the texts

The radio texts and the notices of a station may name what stands for the mux the station is on:

| written | on air |
| --- | --- |
| `{channel}` | the channel of the mux (`11C`) |
| `{frequency}` | the frequency of that channel in MHz (`220.352`) |
| `{mux}`, `{mux_short}` | the name and the short name of the mux |
| `{eid}` | the ensemble id of the mux (`4ABC`) |
| `{station}`, `{station_short}` | the names of the station on that mux |
| `{sid}` | the service id of the station (`4001`) |
| `{bitrate}` | kbps of the station on that mux |

```toml
[station.dls]
texts = ["Test broadcast on DAB+ {channel}"]

[[station.sls.notice]]
headline = "{mux}"
footer = "DAB+ {channel}, {frequency} MHz"
```

A station on two muxes says the channel of each; where both take it at the same bitrate and codec,
texts that name the channel or the mux make DABforge encode it once for each. Texts that come
while the station runs are looked at too: the lines of `texts_file`, and the text fetched from an
address or read from a file (`url`, `file`), so a playout can write `{channel}` into what it sends.
There the variables stand for the first mux that takes the station that way. A name in braces that
is no variable goes on air as it is written, and `dabforge check` says so. For a station given to
a partner the variables of the mux are empty.

### The text from a script

`script` is JavaScript that writes the text: its `dls(ctx)` is told the song, the next one, the
time, the station, and returns a text or texts that take turns. It is called when the song
changes, at every turn of the texts, when it asks (`schedule.every(10)`, `schedule.cron("0 * * * *",
"hourly")`), when a web address it reads answers anew (`http.get`) and when an action is pushed for
the station (`POST /api/nowplaying/<station>/action`). In the web UI: Radio text, A script, with a
**Try** button.

```toml
[station.dls]
script = '''
function dls(ctx) {
  if (!ctx.song) return ctx.station.name
  const out = [`${ctx.song.artist} - ${ctx.song.title}`]
  if (ctx.next) out.push(`Next: ${ctx.next.artist} - ${ctx.next.title}`)
  return out
}
'''
```

All of it, with examples: [SCRIPTS.md](SCRIPTS.md).

## Mux

```toml
[[mux]]
id = "main"
active = true                # DABforge runs it (else it only describes / is monitored)
eid = "0x3001"
ecc = "0xE2"
label = "My Mux"             # 16 characters
short_label = "MyMux"        # 8, made of characters of the label, in order
local_time_offset = "auto"   # or "+1"
alarm = false                # alarm announcements possible (FIG 0/0 flag, cluster 0xFF)
# fig0_9_carousel = true     # experimental, not in EN 300 401: the countries (ECC) of all stations of
                             # other countries in FIG 0/9 sent in turn, not only the 6 to 9 that fit
                             # one. Not tested on radios: checked only with MagicDAB and libdabsdr
                             # (the library of AbracaDABra), which gather the parts
tist = false                 # time stamps (TIST) for a single-frequency network
tist_offset_ms = 0           # time stamp = frame time + this
tai_utc_s = 37               # TAI - UTC for the time stamps: given, so the mux starts without the
                             # leap second list from the internet; one more after a leap second

[[mux.service]]
id = "one"
sid = "0x3101"
label = "Station One"
short_label = "One"
pty = 10
[[mux.service.component]]
subchannel = "one"
user_apps = ["slideshow"]    # slideshow | spi | journaline | website | tpeg

[[mux.subchannel]]
id = "one"
subch_id = 1
kind = "dabplus"             # dabplus | dab | packet | enhanced_packet | data
bitrate = 96
protection = "3-A"           # 1-A..4-A, 1-B..4-B, UEP-1..UEP-5
input = { kind = "encoder", output = "one/main" }
# other inputs:
#   { kind = "zmq", uri = "tcp://*:9001", buffer = 42, prebuffer = 21 }   # odr-audioenc
#   { kind = "file", path = "/spi/output.dat" }                          # packet data
#   { kind = "edi", uri = "tcp://0.0.0.0:9001" }                         # odr-audioenc -e
#   { kind = "take", take = "city-one" }                                 # a station of a partner

[[mux.output]]
kind = "edi_tcp"
listen = "0.0.0.0:13000"
# other outputs:
#   { kind = "zmq", bind = "tcp://*:9100" }       # ETI over ZMQ as ODR-DabMux zmq+tcp: odr-dabmod, EasyDAB
#                                                 # metadata = true: ODR's TIST metadata (SFN, needs tist)
#   { kind = "eti_tcp", listen = "0.0.0.0:9201" } # raw ETI over TCP
#   { kind = "edi_udp", destination = "239.1.2.3:9000", pft = true }
#   { kind = "file", path = "/data/mux.eti" }     # ETI recording

[[mux.linkage_set]]          # FIG 0/6
lsn = "0x2B1"
hard = true
active = true
key_service = "one"
[[mux.linkage_set.link]]
kind = "fm"                  # fm (RDS PI) | dab (SId) | drm | amss
id = "0x3101"

[[mux.frequency_info]]       # FIG 0/21
id = "one-fm"
modulation = "fm"            # fm | dab
ident = "0x3101"             # PI or EId
continuity = true
frequencies = ["98.1"]       # MHz

[[mux.other_service]]        # FIG 0/24
sid = "0x3101"
ensembles = ["0x3002"]

[[mux.announcement]]         # FIG 0/18; switched in the web UI (mux, Linking) or the API below
cluster = 1
types = ["traffic", "news"]
services = ["one"]

[mux.silence_guard]          # hold the output while the watched sources are silent
sources = ["one", "two"]     # `source = "one"` works too
when = "all"                 # all (default): every one silent; any: one of them silent
stop_after_s = 300
start_after_s = 10
```

Announcements on air (admin login). Each type of a cluster starts and stops on its own; the types
of one cluster run on one station at a time. An alarm always goes in cluster 255 and needs
`alarm = true` on the mux.

```sh
# start traffic in cluster 1 on the audio of "one", for 120 s (at most 1800)
curl -u admin:… -H 'Content-Type: application/json' \
  -d '{"service":"one","cluster":1,"type":"traffic","seconds":120}' http://host:9090/api/mux/main/announce
# an alarm: every radio on the mux switches, listeners cannot cancel it
  -d '{"service":"one","type":"alarm","seconds":60,"confirm":"ALARM"}'   …/announce
# stop: one type, a cluster, or everything (no body); the alarm with {"type":"alarm"}
  -d '{"cluster":1,"type":"traffic"}'                                   …/announce/stop
# what runs now
curl -u admin:… http://host:9090/api/mux/main/announce
```

## Sources and encoder outputs

```toml
[[source]]
id = "one"
inputs = ["http://stream.example/one", "http://backup.example/one"]   # main, then backups
delay_ms = 5000              # behind the live edge of the stream
now_playing = { kind = "icy" }   # icy | file (path) | http (url, artist, title, cover, duration) | push

[[source.output]]            # several outputs = the same audio, own codec, bitrate and PAD
id = "main"
codec = "he_aac_v1"          # auto | aac_lc | he_aac_v1 | he_aac_v2
bitrate = 96
pad_len = 40
# pad_socket = "../padenc/dab"   # PAD for an external odr-audioenc instead of encoding here

[source.output.dls]
prefix = "Now playing:"
texts = ["Text us: 123 456"]
texts_file = "/padenc/texts.txt"
rotate_s = 12
song_hold_s = 30
station_text = "Station One"

[source.output.sls]
style = "split"              # the look: split | diagonal | caption | band | circle | triptych | type |
                             # duotone | lower | frame | polaroid | nownext | recent | clock | mesh | logo,
                             # or one made of a web page in the folder of looks (docs/LOOKS.md)
accent2 = "#36c2a0"
logo = "/assets/logo.png"
logo_wide = "/assets/logo-wide.png"
covers = "itunes"            # itunes | deezer | off
notice_every_s = 180         # a notice in place of the song slide, every so often
notice_hold_s = 20
notice_look = "bar"          # bar | banner | panel | frame | poster | bubble
notice_colour = "#e2501a"    # without it: the station's own colour, else a warm orange

[[source.output.sls.notice]] # several take turns
label = "STAY IN TOUCH"
headline = "How do you hear us?"
line = "Text the studio"
big = "123 456 789"
icon = "sms"                 # sms | phone | facebook | instagram | web | mail
footer = "DAB+ channel 11C"
hours = [6, 22]              # shown from 6 to 22 only; days = [1, 2] for Monday and Tuesday only
# look = "poster"            # this notice in another look than the station's

[[source.output.sls.notice.row]]   # more rows under the big line, up to four in all
icon = "facebook"
text = "facebook.com/radio.example"
note = "write to us"
```

### Slides ready when the song starts

A slide reaches the radios only as fast as the PAD carries it: about 15 s at 16 kbps of PAD, 20
to 25 s at 8 kbps, 40 s at 4 kbps. Radios show it once they have all of it, so the slide of a new
song shows that long after the song started. A playout that knows which song comes next can say
so, with the seconds until it starts there:

```
POST /api/nowplaying/<station>/next   {"artist": "...", "title": "...", "cover": "https://...", "in_s": 95}
DELETE /api/nowplaying/<station>/next     # it does not come after all
```

The slide of that song is then drawn and sent ahead, all of it but a short last segment, so that it
is on the radios a few seconds before the song. That last segment goes out when the song starts
here (its title comes with the sound, or from the playout), and the slide shows at that moment.
If another song starts, the slide sent ahead never shows (radios show no slide they did not get
whole) and the slide of the song that came goes out as before. Pushed again with other seconds,
the time moves; pushed with another song, that one takes its place. It works with any source of
"now playing" (`icy`, `push`, `http`, `file`), and the same login as `push` may send it.

The time from the start of a song at the playout to its start on air (the delay here, the way of
the stream) is guessed from `delay_ms` at first and measured on every song that comes as said. The
slide on air does not repeat while the next one goes ahead, so a radio tuned in during those
seconds gets its first slide when the song starts.

## Loudness

Stations with `loudness_auto = true` are brought to one loudness, slowly: one gain per station,
set from its loudness over the last minutes (EBU R128, pauses and silence left out) and moved by
a fraction of a dB a minute, so the change is not heard. Nothing else is done to the sound: no
compression, no limiter. A boost is only taken as far as the peaks stay under -1 dBTP; a cut is
always taken. When another stream takes over (a backup, a reconnection) its level is measured
anew and met a little faster for two minutes. Switching it on or off restarts nothing.

```toml
[loudness]
target_lufs = -14.0          # where every station with loudness_auto is brought: the loudness on
                             # air, with the station's own gain_db
max_db = 6.0                 # the gain stays within +- this
rate_db_per_min = 0.5        # the most it moves in a minute
window_s = 300               # the loudness is taken over this many seconds
```

## Monitors, alerts, preview

```toml
[[monitor]]
id = "main"
edi = "127.0.0.1:13000"
mux = "main"                 # differences to this mux of the config are reported

[alerts]
telegram_token = "..."
telegram_chat = "..."
silence_s = 60
disconnect_s = 30

[preview]                    # listening: MagicDAB beside DABforge, under /listen/ with DABforge's login
magicdab = "/usr/local/bin/magicdab"   # started and kept running by DABforge
listen = "127.0.0.1:9091"
data_dir = "/data/magicdab"
# a MagicDAB that runs by itself instead (its own container, started with MAGICDAB_EMBEDDED=1):
# url = "http://magicdab:3222"
# token = "..."              # 32 characters or more, the same as its MAGICDAB_PROXY_TOKEN
# edi_host = "dabforge"      # the host it reaches the EDI outputs of DABforge at
```

Every mux run or watched here is fed to the receiver over EDI, on the channel the mux names
(`channel`), else on a free one from 5A up. The pages and the sound of the receiver are reached only
through DABforge (`/listen/`): admins and editors of DABforge are its admin, others listen.

## Stations to and from other operators

A station goes to a partner's mux, and a partner's station comes into ours, already encoded: the
frames of its sub-channel over EDI (STI-D, as `odr-audioenc -e` sends it) or ZeroMQ (as
`odr-audioenc -o`). The other side needs no DABforge: an ODR-DabMux input takes what is given, an
ODR-AudioEnc can send what is taken. A third way takes one service out of the EDI of their whole
mux. The Exchange page shows each link and the config the partner needs, filled in.

```toml
[[partner]]
id = "city"
name = "City DAB"
allow = ["203.0.113.7"]      # who may connect to what listens here for them; none: anybody

[[partner.give]]             # a station of ours for their mux: an encoder output of its own
station = "one"
bitrate = 64                 # what they asked for
codec = "he_aac_v2"
to = "mux.city.example:9210" # their mux listens (an ODR-DabMux input), DABforge connects
# listen = "0.0.0.0:9310"    # or they connect here (a DABforge with `connect`)
# protocol = "zmq"           # ZeroMQ instead of EDI (only with `to`)
# [partner.give.dls] / [partner.give.sls]: text and slides for their mux, the station's when left out

[[partner.take]]             # a station of theirs for our muxes, as they encoded it
id = "city-one"
label = "City One"
short_label = "CityOne"
sid = "0x4101"
bitrate = 96                 # as they send it
listen = "0.0.0.0:9201"      # their encoder connects here: odr-audioenc -b 96 -e tcp://us:9201
# protocol = "zmq"           # the same over ZeroMQ: odr-audioenc -o tcp://us:9201
# connect = "city.example:9310"   # or DABforge connects to their DABforge that gives it

[[partner.take]]             # cut out of the EDI of their whole mux, sound and PAD untouched
id = "city-two"
label = "City Two"
short_label = "CityTwo"
sid = "0x4102"
bitrate = 96
protocol = "mux"
connect = "mux.city.example:9000"   # the EDI output of their mux over TCP
# their_sid = "0x4002"       # when the service has another SId there

[[mux.service]]              # in a mux of ours: a taken station by its id, with our protection
take = "city-one"
protection = "3-A"
```
