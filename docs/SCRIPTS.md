# Station scripts

A station's radio text (DLS) can be written by a script of its own: a few lines of JavaScript that
DABforge calls when the song changes, when the clock says so, when a web address answers anew or
when a playout pushes an action. What the script returns goes on air at once.

```js
function dls(ctx) {
  if (!ctx.song) return ctx.station.name
  const out = [`${ctx.song.artist} - ${ctx.song.title}`]
  if (ctx.next) out.push(`Next: ${ctx.next.artist} - ${ctx.next.title}`)
  return out
}
```

This one sends the song playing, and then, in turn with it, the song that comes next.

- [Where a script is written](#where-a-script-is-written)
- [What it returns](#what-it-returns)
- [When it is called](#when-it-is-called)
- [What it is told: ctx](#what-it-is-told-ctx)
- [Reading the web: http.get](#reading-the-web-httpget)
- [DL Plus](#dl-plus)
- [Errors, console.log and what runs](#errors-consolelog-and-what-runs)
- [What a script can and cannot do](#what-a-script-can-and-cannot-do)
- [Examples](#examples)
- [API](#api)

## Where a script is written

In the web UI: the station, card **Radio text (DLS)**, **A script**. The editor starts with a
short script that sends the song; **Start from an example** puts one of the examples below in its
place. **Try** runs the script at once on what the station has now (a made-up song when the station
does not run) and shows:

- every text as radios get it, with its length of the 128 characters a text may have, how long it
  stays and its DL Plus tags;
- the error, with a button to its line;
- what it wrote with `console.log`, what it asked for (`schedule`), what the addresses it reads
  answered;
- under **What the script is told**, the whole `ctx` it got.

**Called for** picks the event of the try: a new song, a cron job (with its name), an action
(with its JSON), and so on. A try reads the web addresses of the script once and calls it again
with their answers. It does not touch the station on air: what is saved runs after **Apply**.
Below the try, **On air now** says how the script of the running station does: its error, the
calls it asked for, the addresses it reads and the last lines of its log.

In the config the script is `script` of `[station.dls]` (or of a station in one mux,
`[mux.service.dls]`), most easily as a TOML string of several lines:

```toml
[station.dls]
song_hold_s = 30
rotate_s = 12
script = '''
function dls(ctx) {
  if (!ctx.song) return ctx.station.name
  return `${ctx.song.artist} - ${ctx.song.title}`
}
'''
```

A script that does not load, or has no `dls`, is an error of the config with its line: the web UI
names it, `dabforge check` too, and such a config is not applied.

## What it returns

| `dls(ctx)` returns | on air |
| --- | --- |
| a text | that text |
| a list | the texts in turn; each a text or `{ text, hold_s, tags }` |
| `{ text, hold_s, tags }` | that text |
| `null` (or nothing) | the text DABforge makes itself: `prefix` and the song, `texts`, `station_text` |
| `[]` | no text |

- `hold_s`: how long the text stays when its turn comes (2 to 3600 s); `rotate_s` when left out.
  The first text after a new song stays `song_hold_s` (30 s when left out).
- `tags`: its [DL Plus](#dl-plus) parts.
- A text is at most 128 characters on air; what goes beyond is cut (the try says so). Spaces and
  line ends are folded into one space. Radios show the EBU Latin characters (the Latin letters of
  Europe, with Polish, Czech, German, French, ... ones); typographic quotes and dashes go out as
  their plain forms, any other character as `?`.
- What a call returns holds until the next call, at the latest the next turn of the texts. A line
  that is to stay longer is kept by the script itself: its names keep their values from call to
  call (see [News at the full hour](#news-at-the-full-hour)).

## When it is called

`ctx.event` says why it is called:

| `ctx.event` | called |
| --- | --- |
| `start` | first, when the station starts or its script changed |
| `song` | a new song from the station's titles (ICY of the stream, pushed by the playout, an HTTP API, a file) |
| `item` | a new title without an artist: a jingle, an advert, the name of a programme |
| `next` | the playout named the next song (`POST /api/nowplaying/<station>/next`), or called it off |
| `text` | the station's own text changed (`url` or `file` of `[station.dls]`) |
| `silence` | the station fell silent for `silence_after_s` (60 s when left out), or its sound came back |
| `data` | an address it reads answered anew (`http.get`) |
| `rotate` | at every turn of the texts (`rotate_s`, 12 s when left out) |
| `every` | every so many seconds, as it asked: `schedule.every(5)` |
| `cron` | at the times of a cron line it asked for: `schedule.cron('0 * * * *', 'hourly')`; the name in `ctx.job` |
| `action` | an action pushed for the station; what was sent in `ctx.action` |

After `next`, `data`, `every`, `cron` and `action` the text on air changes at once when the
script gave another one for its place in the turns.

### schedule.every and schedule.cron

Written at the top of the script (they hold from then on), or in `dls` when it should change:

```js
schedule.every(10)                         // dls(ctx) also every 10 s (1 at least; 0 stops it)
schedule.cron('*/15 * * * *', 'quarter')   // ... and every quarter of an hour, ctx.job = 'quarter'
schedule.cron('0 7 * * 1-5', 'morning')    // ... and at 7:00 from Monday to Friday
schedule.clear()                           // neither any more
```

A cron line is five fields in the local time of the server: minute (0-59), hour (0-23), day
(1-31), month (1-12) and weekday (0-7, 0 and 7 Sunday). A field is `*`, a value, a list (`1,15`),
a range (`7-9`) or a step (`*/15`, `0-30/10`, `5/20`); with both a day and a weekday given, either
one will do (as cron has it). A job runs once in its minute, and not in the minute the script
started. Twenty lines at most; a line that does not read is named in the log.

### Actions

An action is a call of the script from outside, at once: a playout, a button in a studio, a script
of the station's own. It is any JSON, posted for the station:

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"text": "Live from the stadium", "minutes": 20}' \
  https://dabforge.example/api/nowplaying/one/action
```

The script gets `ctx.event` "action" and the JSON in `ctx.action`. The token is one with the role
push or editor for that station (Settings, Logins), as for the titles a playout pushes; an admin
login does too. DABforge answers 202 when the action is taken, 404 for a station that does not run
here, 409 for a station without a script, 413 for more than 16 kB. Every encoder output of the
station takes the action once.

## What it is told: ctx

| `ctx.` | |
| --- | --- |
| `event` | why it is called (above) |
| `song` | the song playing: `{ artist, title, duration_s, playing_s, cover_url }`; `null` for a jingle or nothing |
| `item` | the same for whatever plays, a title without an artist too; `null` for nothing |
| `next` | the next song when the playout names it: `{ artist, title, in_s }`, `in_s` seconds until it starts on air (`null` when not known) |
| `recent` | the songs before, the latest first, ten at most: `[{ artist, title }]` |
| `station` | `{ name, short, text }`: the names of the station, and its `station_text` |
| `vars` | the variables of the texts: `channel`, `frequency`, `mux`, `mux_short`, `eid`, `station`, `station_short`, `sid`, `bitrate` (those of the first mux that carries the station) |
| `texts` | `texts` of `[station.dls]` and the lines of its `texts_file` |
| `url_text` | the text of `url` or `file` of `[station.dls]`, `null` without one |
| `silent_s` | seconds of silence of the station now |
| `time` | the local time: `{ hour, minute, second, weekday, day, month, year, clock, date }`, weekday 1 Monday to 7 Sunday, `clock` "14:27", `date` "30.11.2026" |
| `job` | for `cron`: the name of the job |
| `action` | for `action`: what was pushed |

`artist` and `title` come with the clean-ups of the station done (`filters`). `ctx` is a copy:
what the script changes in it is gone at the next call. JavaScript's own `Date` works too.

## Reading the web: http.get

```js
const w = http.get('https://api.example/now.json', { every_s: 60, headers: { 'X-Key': '...' } })
if (w && w.ok) out.push(w.json().now)
```

`http.get(address, options)` gives the last answer of the address, or `null` until the first one
came. DABforge fetches the address in the background, the first time at once and then every
`every_s` seconds (60 when left out, 5 at least), and calls the script again (`ctx.event` "data")
when the answer changes. So a call never waits for the network, and a slow or broken address never
stops the text.

| the answer | |
| --- | --- |
| `ok` | HTTP 200 to 299 came |
| `status` | the HTTP status, 0 when none came |
| `text` | the body, 1 MB at most |
| `json()` | the body read as JSON (throws when it is none) |
| `error` | why it failed: "HTTP 404", a timeout, a refused connection; `null` when it did not |
| `age_s` | seconds since it came |

- GET only, `http://` and `https://` only, 10 s to answer, eight addresses a script; an address the
  script has not read for ten minutes is no longer fetched.
- `headers` go with the request (a key of an API). The address and the headers are the script's:
  they are seen by whoever sees the script, the admins.
- Every encoder output of the station reads its addresses itself.

## DL Plus

With `dl_plus` on (the default) radios learn which part of a text is what. The artist and the title
of the song playing are tagged where a text names them. `tags` names more parts, by the text they
are (its first place in the text), four a text at most:

```js
{ text: 'Morning show with Anna', tags: { programme: 'Morning show', host: 'Anna' } }
```

The names: `artist`, `title`, `album`, `station`, `station_short`, `programme`, `host`, `url`,
`phone`, `studio_phone`, `sms`, `email`. `tags: false` tags nothing, not even the song. A text with
the artist, the title or the album tagged is "the song running" for radios; any other is not.

## Errors, console.log and what runs

- An error in the script (it throws, it is stopped, it returns what is no text) leaves the text
  DABforge makes itself on air, until a call gives texts again. The error is named with its line:
  `TypeError: cannot read property 'artist' of null (line 3)`. Mostly that is `ctx.song` of a
  jingle: test it first (`if (!ctx.song) ...`).
- `console.log(...)` (and `console.warn`, `console.error`) writes a line to the log of the script,
  50 lines a call at most.
- The web UI shows them under **On air now**; the API in `/api/outputs`, for every output of the
  station: `scriptError`, `scriptLog` (the last 50 lines with their time), `scriptPlan` (what it
  asked for), `scriptReads` (its addresses: address, HTTP status, error). The log of DABforge says
  when a script fails and when it works again.

## What a script can and cannot do

- It is JavaScript of 2023 (QuickJS): `let`, `const`, arrow functions, template strings, classes,
  regular expressions, `JSON`, `Math`, `Date`, `Map`, `Set`, ... What it does not have: modules
  (`import`, `require`), files, processes, timers (`setTimeout`), and nothing asynchronous comes
  back (a promise never settles: `async` functions are no use).
- One call may take 100 ms, the script 16 MB of memory. A script that takes longer or grows beyond
  is stopped; the text made by DABforge goes out, and the script is called again at its next time.
- Its names keep their values from call to call (counters, what an action said, until when a line
  shows). They start anew when the station starts or its script changes.
- Every encoder output of the station runs a copy of its own.
- A changed script does not stop the sound: after Apply the text and the slides of the station start
  anew.
- Only an admin sees a script and can change it (it may hold keys of the addresses it reads); the
  other logins see `***`. A try (**Try**) is for admins too.

## Examples

All of them are in the web UI under **Start from an example**.

### The song, the next one and the time

```js
function dls(ctx) {
  if (!ctx.song) return ctx.station.text || ctx.station.name
  const out = [`${ctx.song.artist} - ${ctx.song.title}`]
  if (ctx.next) out.push(`Next: ${ctx.next.artist} - ${ctx.next.title}`)
  out.push({ text: `${ctx.station.name}, ${ctx.time.clock}`, tags: { station: ctx.station.name } })
  return out
}
```

The time is written anew at every turn of the texts.

### Programmes by the hour

```js
function dls(ctx) {
  const h = ctx.time.hour
  const show = h >= 6 && h < 10 ? 'Morning show' : h >= 18 && h < 22 ? 'Evening mix' : null
  const out = ctx.song ? [`${ctx.song.artist} - ${ctx.song.title}`] : [ctx.station.name]
  if (show) out.push({ text: `Now: ${show}`, tags: { programme: show } })
  return out
}
```

### Weather from a web address

```js
const WEATHER = 'https://api.open-meteo.com/v1/forecast?latitude=52.23&longitude=21.01&current=temperature_2m'
function dls(ctx) {
  const out = ctx.song ? [`${ctx.song.artist} - ${ctx.song.title}`] : [ctx.station.name]
  const w = http.get(WEATHER, { every_s: 600 })
  if (w && w.ok) out.push(`Warsaw now: ${Math.round(w.json().current.temperature_2m)} °C`)
  return out
}
```

### News at the full hour

```js
let news = 0 // until when the line about the news takes its turns
schedule.cron('55 * * * *', 'news soon')
function dls(ctx) {
  if (ctx.event === 'cron') news = Date.now() + 5 * 60 * 1000
  const out = ctx.song ? [`${ctx.song.artist} - ${ctx.song.title}`] : [ctx.station.name]
  if (Date.now() < news) out.push('News at the full hour')
  return out
}
```

From five to the hour until the hour the line takes its turns with the song.

### A text sent by an action

```js
// POST /api/nowplaying/<station>/action with {"text": "...", "minutes": 10}
let note = ''
let until = 0
function dls(ctx) {
  if (ctx.event === 'action') {
    note = ctx.action.text || ''
    until = Date.now() + (ctx.action.minutes || 10) * 60 * 1000
  }
  const out = ctx.song ? [`${ctx.song.artist} - ${ctx.song.title}`] : [ctx.station.name]
  if (note && Date.now() < until) out.push({ text: note, hold_s: 8 })
  return out
}
```

### Every few seconds: the last seconds of a song

```js
schedule.every(5)
function dls(ctx) {
  if (!ctx.song) return ctx.station.name
  const left = (ctx.song.duration_s || 0) - ctx.song.playing_s
  if (ctx.next && left > 0 && left <= 30) return `In ${left} s: ${ctx.next.artist} - ${ctx.next.title}`
  return `${ctx.song.artist} - ${ctx.song.title}`
}
```

`duration_s` comes when the station's titles tell it (a playout pushing it, an HTTP API).

## API

| | |
| --- | --- |
| `POST /api/nowplaying/<station>/action` | an action for the script ([Actions](#actions)); a token with the role push or editor for the station, or an admin |
| `POST /api/script/try` | a try, for admins: `{ "source": "<station>", "script": "...", "event": "song", "job": "...", "action": {...} }`; answers `{ texts, error, log, plan, reads, ctx }`, each text `{ text, onAir, bytes, cut, holdS, song, tags }` |
| `GET /api/outputs` | per output `scriptError`, `scriptLog`, `scriptPlan`, `scriptReads` |
