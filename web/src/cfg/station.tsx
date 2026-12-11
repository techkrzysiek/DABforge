// The parts of a station's page that have their own shape: where the song titles come from, the
// radio text (its source first, then only what that source uses), and the frequencies: the muxes
// of this DABforge by a tick, muxes of other operators, FM and streams.
import { ArrowDown, ArrowUp, Plus, Trash2, X } from 'lucide-react'
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { CUS } from '../CuMap'
import { getAt, slug, useEd, type J, type Path } from '../cfgkit'
import { Detail } from '../layout'
import type { Data } from '../pages'
import type { OutputView } from '../types'
import { CHANNELS, FILTERS, cuOf, nextSubch, planOf } from './model'
import { SCRIPT_STARTER, ScriptRows } from './script'
import { Card, ChipsF, ColorF, NumF, OptToggle, ProtSel, RatePad, Row, Seg, TextF, TogF, Toggle, VarsRow, putPad, riskyCarriage } from './ui'

type Go = (page: string) => void

const hexText = (v: J) => (v == null || v === '' ? '' : typeof v === 'number' ? v.toString(16).toUpperCase() : String(v).replace(/^0x/i, '').toUpperCase())

/* ---------- song titles ---------- */

const NP_KINDS: [string, string][] = [
  ['icy', 'From the stream'],
  ['text', 'From the radio text'],
  ['http', 'From a web address'],
  ['push', 'Playout sends it'],
  ['file', 'From a file'],
  ['', 'None'],
]
const NP_MAKE: Record<string, J> = {
  icy: {},
  text: {},
  file: { path: '' },
  http: { url: '', interval_s: 5, artist: 'artist', title: 'title' },
  push: {},
}
const NP_ABOUT: Record<string, string> = {
  icy: 'The title sent inside the stream (ICY, or the comments of a FLAC stream), shown in time with the sound, after the delay.',
  text: "The song the station's own generator names in the radio text below (\"Artist - Title\"). One address feeds the text and the slides.",
  http: 'DABforge asks this address and reads the song from its answer: JSON, or plain text "Artist - Title".',
  push: 'Your playout tells DABforge each song when it starts.',
  file: 'A text file on this server with one line, "Artist - Title". For setups that already write such a file.',
  '': 'No song titles: the radio text shows your texts only and the slides show the logo.',
}

export function TitlesCard({ p, st, d }: { p: Path; st: J; d: Data }) {
  const { cfg, set } = useEd()
  const np = getAt(cfg, p)
  const kind: string = np?.kind ?? ''
  const src = d.sources.find((s) => s.id === st.id)
  const out = d.outputs.find((o) => o.source === st.id)
  const now = src?.title || (out && (out.artist || out.title) ? [out.artist, out.title].filter(Boolean).join(' - ') : '')
  return (
    <Card id="titles" title="Song titles" note="Where DABforge learns what is playing. Used for the radio text and the song slide.">
      <div className="set-row wide">
        <Seg value={kind} options={NP_KINDS} onChange={(k) => set(p, k === '' ? undefined : { kind: k, ...NP_MAKE[k] })} />
        <div className="hint">{NP_ABOUT[kind]}</div>
        {kind !== '' && (
          <div className={'live-line' + (now ? '' : ' idle')}>
            {now ? (
              <>
                <span>Now</span>
                <b>{now}</b>
              </>
            ) : src || out ? (
              'Nothing read yet.'
            ) : (
              'Shown here once the station runs with this setting.'
            )}
          </div>
        )}
      </div>
      {kind === 'text' && st.dls?.url == null && st.dls?.file == null && (
        <Row label={<span className="warn-text">The radio text is not from a generator.</span>} hint='Choose "Station&apos;s generator" or "A file" under Radio text, or another source here.' />
      )}
      {kind === 'http' && (
        <>
          <Row label="Address" hint="answers with JSON or plain text">
            <TextF p={[...p, 'url']} ph="https://playout.example/now.json" />
          </Row>
          <Row label="Artist and title" hint='for JSON: where they are, like data.0.artist; "a|b" takes b when a is empty'>
            <span className="set-inline">
              <TextF p={[...p, 'artist']} mono />
              <TextF p={[...p, 'title']} mono />
            </span>
          </Row>
          <Detail>
            <Row label="Cover and duration" hint="where they are in the JSON, if it has them">
              <span className="set-inline">
                <TextF p={[...p, 'cover']} opt mono ph="cover" />
                <TextF p={[...p, 'duration']} opt mono ph="duration" />
              </span>
            </Row>
            <Row label="Ask every">
              <NumF p={[...p, 'interval_s']} unit="s" min={1} />
            </Row>
          </Detail>
        </>
      )}
      {kind === 'push' && (
        <Row label="What the playout sends" hint="a token with the push role from Settings, Logins">
          <code className="code-line">
            POST /api/nowplaying/{st.id} {'{"artist": "…", "title": "…"}'}
          </code>
        </Row>
      )}
      <Detail>
        <Row
          label="Slides ready when the song starts"
          hint="A slide takes 15 to 40 s to reach the radios. When the playout says which song comes next and in how many seconds, its slide goes ahead and shows as the song starts; with another song it never shows."
        >
          <code className="code-line">
            POST /api/nowplaying/{st.id}/next {'{"artist": "…", "title": "…", "in_s": 95}'}
          </code>
        </Row>
      </Detail>
      {kind === 'file' && (
        <Row label="File" hint="read again when it changes">
          <TextF p={[...p, 'path']} ph="/data/nowplaying.txt" />
        </Row>
      )}
    </Card>
  )
}

/* ---------- radio text ---------- */

/** A list of texts: one field each, moved up and down, taken out, added. */
function TextRows({ p, ph }: { p: Path; ph: string }) {
  const { cfg, set } = useEd()
  const v: string[] = getAt(cfg, p) ?? []
  const put = (a: string[]) => set(p, a.length ? a : undefined)
  const swap = (i: number, j: number) => {
    const a = [...v]
    ;[a[i], a[j]] = [a[j], a[i]]
    put(a)
  }
  return (
    <div className="text-rows">
      {v.map((t, i) => (
        <div key={i} className="text-row">
          <input type="text" value={t} maxLength={128} placeholder={ph} onChange={(e) => put(v.map((x, k) => (k === i ? e.target.value : x)))} />
          <button type="button" className="icon" title="Earlier" disabled={i === 0} onClick={() => swap(i, i - 1)}>
            <ArrowUp size={15} />
          </button>
          <button type="button" className="icon" title="Later" disabled={i === v.length - 1} onClick={() => swap(i, i + 1)}>
            <ArrowDown size={15} />
          </button>
          <button type="button" className="icon bad" title="Remove" onClick={() => put(v.filter((_, k) => k !== i))}>
            <X size={15} />
          </button>
        </div>
      ))}
      <button type="button" className="btn" onClick={() => set(p, [...v, ''])}>
        <Plus size={15} /> Add a text
      </button>
    </div>
  )
}

export function OptionCards({ value, options, onChange }: { value: string; options: [string, string, string][]; onChange: (v: string) => void }) {
  return (
    <div className="opt-cards" role="radiogroup">
      {options.map(([k, title, about]) => (
        <button key={k} type="button" role="radio" aria-checked={k === value} className={'opt-card' + (k === value ? ' on' : '')} onClick={() => onChange(k)}>
          <b>{title}</b>
          <span>{about}</span>
        </button>
      ))}
    </div>
  )
}

const TEXT_SOURCES: [string, string, string][] = [
  ['song', 'Song and my texts', 'DABforge writes it from the song playing and the texts below'],
  ['url', "Station's generator", 'ready text fetched from a web address, sent as it is'],
  ['file', 'A file', 'ready text read from a file on this server, sent as it is'],
  ['script', 'A script', 'JavaScript writes it: from the song, the time, the web, actions'],
]

/** In what order the texts go out, drawn to scale. */
function TextTimeline({ d, source }: { d: J; source: string }) {
  const texts: string[] = (d.texts ?? []).filter((t: string) => t.trim() !== '')
  const rotate = Math.max(2, d.rotate_s ?? 12)
  const parts: { label: string; s: number; kind: string }[] = []
  const lead = source === 'song' ? { label: 'Song', s: Math.max(rotate, d.song_hold_s ?? 30), kind: 'song' } : { label: source === 'url' ? "Station's text" : 'Text of the file', s: rotate, kind: 'song' }
  parts.push(lead)
  texts.slice(0, 4).forEach((_, i) => parts.push({ label: `Text ${i + 1}`, s: rotate, kind: 'text' }))
  if (texts.length > 4) parts.push({ label: `${texts.length - 4} more`, s: rotate, kind: 'text' })
  if (texts.length) parts.push({ ...lead, s: lead.kind === 'song' && source === 'song' ? rotate : lead.s, label: lead.label })
  if ((d.silence_text ?? '') !== '') parts.push({ label: 'Silence: break text', s: Math.max(rotate, 14), kind: 'silence' })
  return (
    <div className="timeline" aria-hidden>
      {parts.map((x, i) => (
        <div key={i} className={'tl-' + x.kind} style={{ flexGrow: x.s }} title={`${x.label}, ${x.s} s`}>
          <span>{x.label}</span>
          {x.kind !== 'silence' && <small>{x.s} s</small>}
        </div>
      ))}
    </div>
  )
}

/** The text settings of a station, or of a station in one mux. */
export function TextRowsOf({ p, station, problem, fileTexts, sourceId = '', live }: { p: Path; station: string; problem?: string | null; fileTexts?: string[]; sourceId?: string; live?: OutputView }) {
  const { cfg, apply } = useEd()
  const d = getAt(cfg, p) ?? {}
  const source = d.script != null ? 'script' : d.url != null ? 'url' : d.file != null ? 'file' : 'song'
  const choose = (k: string) => {
    const written = (d.script ?? '').trim() !== '' && d.script !== SCRIPT_STARTER
    if (source === 'script' && k !== 'script' && written && !confirm('Leave the script? It is dropped (Undo brings it back).')) return
    apply((c) => {
      const x = getAt(c, p)
      if (k !== 'url') {
        delete x.url
        delete x.url_every_s
      } else if (x.url == null) x.url = ''
      if (k !== 'file') delete x.file
      else if (x.file == null) x.file = ''
      if (k !== 'script') delete x.script
      else if (x.script == null) x.script = SCRIPT_STARTER
    })
  }
  const silence = d.silence_text != null
  return (
    <>
      <div className="set-row wide">
        <OptionCards value={source} options={TEXT_SOURCES} onChange={choose} />
      </div>
      {source === 'url' && (
        <Row label="Address of the text" hint={problem ? <span className="bad-text">{problem}: the last text stays; nothing is sent when none has come yet</span> : 'plain text; DABforge sends what it gets'}>
          <TextF p={[...p, 'url']} ph="https://titler.example/dls" />
        </Row>
      )}
      {source === 'file' && (
        <Row label="File with the text" hint="one line, read again when it changes">
          <TextF p={[...p, 'file']} ph="/data/dls.txt" />
        </Row>
      )}
      {source === 'script' && <ScriptRows p={p} source={sourceId} live={live} />}
      {source === 'song' && (
        <>
          <Row label="Before the song" hint='e.g. "Now playing:"'>
            <TextF p={[...p, 'prefix']} opt />
          </Row>
          <Row label="When no song plays" hint="also for jingles and ads without an artist">
            <TextF p={[...p, 'station_text']} opt ph={station} />
          </Row>
        </>
      )}
      <Row
        label={source === 'song' ? 'My texts' : source === 'script' ? 'Texts for the script' : 'More texts'}
        hint={source === 'song' ? 'shown in turn after the song' : source === 'script' ? 'the script gets them in ctx.texts' : 'optional, shown in turn after that text'}
        wide
      >
        <TextRows p={[...p, 'texts']} ph="Text us: 123 456 789" />
      </Row>
      {d.texts_file != null && (
        <Row label="Texts from a file" hint="they take turns with the texts above; one per line, read again when the file changes. Change the file, or empty the field to stop them" wide>
          <div className="file-texts">
            <TextF p={[...p, 'texts_file']} opt mono wide ph="/data/texts.txt" />
            {(fileTexts ?? []).map((t, i) => (
              <div key={i} className="file-text">
                {t}
              </div>
            ))}
            {fileTexts && !fileTexts.length && <div className="hint">nothing read from it now</div>}
          </div>
        </Row>
      )}
      <div className="set-row wide">
        <div className="sentence">
          {source === 'song' || source === 'script' ? (
            <>
              A new song stays for <NumF p={[...p, 'song_hold_s']} ph="30" min={0} /> s, then the texts take turns, a new one every <NumF p={[...p, 'rotate_s']} ph="12" min={2} /> s.
            </>
          ) : (
            <>
              {source === 'url' ? (
                <>
                  The text is fetched every <NumF p={[...p, 'url_every_s']} ph="10" min={2} /> s.{' '}
                </>
              ) : null}
              With more texts, a new one comes every <NumF p={[...p, 'rotate_s']} ph="12" min={2} /> s.
            </>
          )}
        </div>
        {source !== 'script' && <TextTimeline d={d} source={source} />}
      </div>
      <div className="set-row">
        <div className="set-label">
          <div className="set-name">Break text when the station goes silent</div>
          {silence ? (
            <div className="sentence">
              After <NumF p={[...p, 'silence_after_s']} ph="60" min={1} /> s of silence send{' '}
              <span className="grow-input">
                <TextF p={[...p, 'silence_text']} ph="Back soon" />
              </span>{' '}
              instead of everything else. The normal text comes back with the sound.
            </div>
          ) : (
            <div className="hint">Off: silence changes nothing in the text.</div>
          )}
        </div>
        <div className="set-control at-top">
          <Toggle
            on={silence}
            label="Break text"
            onChange={(b) =>
              apply((c) => {
                const x = getAt(c, p)
                if (b) {
                  x.silence_text = 'Back soon'
                  x.silence_after_s ??= 60
                } else {
                  delete x.silence_text
                  delete x.silence_after_s
                }
              })
            }
          />
        </div>
      </div>
      <Row
        label="DL Plus"
        hint={
          source === 'song'
            ? 'marks artist and title for radios that show them apart, and tells them when no song plays (jingles, texts)'
            : 'when the text names the song from Song titles, artist and title are marked for radios; other texts are sent as "no song"'
        }
      >
        <TogF p={[...p, 'dl_plus']} def />
      </Row>
      <VarsRow into="the texts" />
      <Detail>
        {d.texts_file == null && (
          <Row label="Texts from a file" hint="more texts for the turns, one per line, read again when the file changes">
            <TextF p={[...p, 'texts_file']} opt ph="/data/texts.txt" />
          </Row>
        )}
        {(source === 'song' || source === 'script') && (
          <Row label="Clean-ups" hint="taken out of artist and title">
            <ChipsF p={[...p, 'filters']} options={FILTERS} />
          </Row>
        )}
      </Detail>
    </>
  )
}

export function TextCard({ p, st, d }: { p: Path; st: J; d: Data }) {
  // what the running station says of its text address
  const problem = d.outputs.find((o) => o.source === st.id && o.textError)?.textError
  const fileTexts = d.outputs.find((o) => o.source === st.id && o.fileTexts?.length)?.fileTexts ?? (d.outputs.some((o) => o.source === st.id) ? [] : undefined)
  return (
    <Card id="text" title="Radio text (DLS)" note="The scrolling text on the radio display." right={<OptToggle p={p} make={() => ({ dl_plus: true })} />}>
      {st.dls ? (
        <TextRowsOf p={p} station={st.label} problem={problem} fileTexts={fileTexts} sourceId={st.id} live={d.outputs.find((o) => o.source === st.id)} />
      ) : (
        <Row label="No text is sent." hint="Switch it on to send the song and your texts." />
      )}
    </Card>
  )
}

/* ---------- frequencies ---------- */

function Chip({ children, onRemove }: { children: ReactNode; onRemove: () => void }) {
  return (
    <span className="chip-x">
      {children}
      <button type="button" aria-label="Remove" onClick={onRemove}>
        <X size={13} />
      </button>
    </span>
  )
}

/** A hex id typed in a form that is not the config yet. */
function HexInput({ value, onChange, ph }: { value: string; onChange: (v: string) => void; ph?: string }) {
  return (
    <span className="hex">
      <span className="hex-pre">0x</span>
      <input type="text" className="mono" value={value} size={5} maxLength={4} placeholder={ph} spellCheck={false} onChange={(e) => onChange(e.target.value.replace(/[^0-9a-f]/gi, '').toUpperCase())} />
    </span>
  )
}

function OtherMuxes({ i, st }: { i: number; st: J }) {
  const { cfg, apply } = useEd()
  const all: J[] = cfg.other_mux ?? []
  const on: J[] = st.also_on ?? []
  const free = all.filter((o) => !on.some((a) => a.mux === o.id))
  const [pick, setPick] = useState('')
  const [form, setForm] = useState<{ label: string; channel: string; eid: string } | null>(null)
  const cur = pick === 'new' || free.some((o) => o.id === pick) ? pick : (free[0]?.id ?? 'new')
  const add = () => {
    if (cur !== 'new') {
      apply((c) => void (c.station[i].also_on = [...(c.station[i].also_on ?? []), { mux: cur }]))
      setPick('')
      return
    }
    if (!form) return setForm({ label: '', channel: '', eid: '' })
    if (!form.label.trim() || form.eid.length !== 4) return
    apply((c) => {
      const ids = new Set((c.other_mux ?? []).map((o: J) => o.id))
      let id = slug(form.label) || 'mux'
      for (let n = 2; ids.has(id); n++) id = `${slug(form.label) || 'mux'}-${n}`
      c.other_mux = [...(c.other_mux ?? []), { id, label: form.label.trim(), eid: `0x${form.eid}`, ...(form.channel ? { channel: form.channel } : {}) }]
      c.station[i].also_on = [...(c.station[i].also_on ?? []), { mux: id }]
    })
    setForm(null)
    setPick('')
  }
  return (
    <div className="set-row wide">
      <div className="set-label">
        <div className="set-name">Muxes of other operators</div>
        <div className="hint">not run or described here; named once, then offered to every station</div>
      </div>
      <div className="chips-edit">
        {on.map((a, k) => {
          const o = all.find((x) => x.id === a.mux)
          return (
            <Chip key={k} onRemove={() => apply((c) => void c.station[i].also_on.splice(k, 1))}>
              {o ? (
                <>
                  <b>{o.label}</b>
                  {o.channel && <span>{o.channel}</span>}
                  <span className="mono">EId {hexText(o.eid)}</span>
                </>
              ) : (
                <span className="bad">{a.mux}: no such mux</span>
              )}
            </Chip>
          )
        })}
        <span className="set-inline start">
          {!form && (
            <select value={cur} onChange={(e) => setPick(e.target.value)}>
              {free.map((o) => (
                <option key={o.id} value={o.id}>
                  {o.label}
                  {o.channel ? `, ${o.channel}` : ''}
                </option>
              ))}
              <option value="new">A mux not listed yet…</option>
            </select>
          )}
          {form && (
            <>
              <input type="text" value={form.label} placeholder="Name of the mux" maxLength={32} onChange={(e) => setForm({ ...form, label: e.target.value })} />
              <select value={form.channel} onChange={(e) => setForm({ ...form, channel: e.target.value })}>
                <option value="">channel</option>
                {CHANNELS.map((ch) => (
                  <option key={ch} value={ch}>
                    {ch}
                  </option>
                ))}
              </select>
              <HexInput value={form.eid} ph="EId" onChange={(eid) => setForm({ ...form, eid })} />
              <button type="button" className="btn quiet" onClick={() => setForm(null)}>
                Cancel
              </button>
            </>
          )}
          <button type="button" className="btn" disabled={!!form && (!form.label.trim() || form.eid.length !== 4)} onClick={add}>
            <Plus size={15} /> Add
          </button>
        </span>
      </div>
    </div>
  )
}

function FmList({ i, st }: { i: number; st: J }) {
  const { apply } = useEd()
  const fm: J[] = st.fm ?? []
  const [mhz, setMhz] = useState('')
  const [pi, setPi] = useState('')
  const n = Number(mhz.replace(',', '.'))
  const ok = mhz !== '' && n >= 87.5 && n <= 108 && (pi === '' || pi.length === 4)
  const add = () => {
    apply((c) => void (c.station[i].fm = [...(c.station[i].fm ?? []), { mhz: Math.round(n * 10) / 10, ...(pi ? { pi: `0x${pi}` } : {}) }]))
    setMhz('')
  }
  return (
    <div className="set-row wide">
      <div className="set-label">
        <div className="set-name">FM</div>
        <div className="hint">the same programme on FM; the PI code is the station's SId unless you type another</div>
      </div>
      <div className="chips-edit">
        {fm.map((f, k) => (
          <Chip key={k} onRemove={() => apply((c) => void c.station[i].fm.splice(k, 1))}>
            <b>{Number(f.mhz).toFixed(1)} MHz</b>
            <span className="mono">PI {hexText(f.pi ?? st.sid)}</span>
          </Chip>
        ))}
        <span className="set-inline start">
          <span className="set-inline">
            <input type="text" inputMode="decimal" className="num" value={mhz} placeholder="101.4" onChange={(e) => setMhz(e.target.value.replace(/[^0-9.,]/g, ''))} onKeyDown={(e) => e.key === 'Enter' && ok && add()} />
            <span className="unit">MHz</span>
          </span>
          <HexInput value={pi} ph={hexText(st.sid) || 'PI'} onChange={setPi} />
          <button type="button" className="btn" disabled={!ok} onClick={add}>
            <Plus size={15} /> Add
          </button>
        </span>
        {fm.length > 0 && (
          <label className="tick fm-aligned" title="Sets the continuity flag of the frequency list: a radio may change between DAB and FM without a jump. Only when the delay of the station is tuned so that both sound at the same time.">
            <input type="checkbox" checked={!!st.fm_aligned} onChange={(e) => apply((c) => void (e.target.checked ? (c.station[i].fm_aligned = true) : delete c.station[i].fm_aligned))} />
            <span>FM and DAB sound at the same time (radios may change over without a jump)</span>
          </label>
        )}
      </div>
    </div>
  )
}

function StreamList({ i, st }: { i: number; st: J }) {
  const { apply } = useEd()
  const streams: string[] = st.streams ?? []
  const [url, setUrl] = useState('')
  const ok = /^https?:\/\/\S+$/.test(url.trim())
  const add = () => {
    apply((c) => void (c.station[i].streams = [...(c.station[i].streams ?? []), url.trim()]))
    setUrl('')
  }
  return (
    <div className="set-row wide">
      <div className="set-label">
        <div className="set-name">Internet</div>
        <div className="hint">public streams of the station, listed in the programme guide for radios with internet</div>
      </div>
      <div className="chips-edit">
        {streams.map((u, k) => (
          <Chip key={k} onRemove={() => apply((c) => void c.station[i].streams.splice(k, 1))}>
            <span>{u}</span>
          </Chip>
        ))}
        <span className="set-inline start">
          <input type="text" value={url} placeholder="https://stream.example/radio.mp3" onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && ok && add()} />
          <button type="button" className="btn" disabled={!ok} onClick={add}>
            <Plus size={15} /> Add
          </button>
        </span>
      </div>
    </div>
  )
}

export function FrequenciesCard({ i, st, go }: { i: number; st: J; go: Go }) {
  const { cfg, set, apply } = useEd()
  const muxes: J[] = cfg.mux ?? []
  // with many muxes: the ones the station is on, the others behind a line that unfolds
  const [others, setOthers] = useState(false)
  const [find, setFind] = useState('')
  const isOn = (m: J) => (m.service ?? []).some((s: J) => s.station === st.id)
  const offCount = muxes.filter((m) => !isOn(m)).length
  const fold = offCount > 5
  const shown = (m: J) => isOn(m) || !fold || (others && (find.trim() === '' || `${m.label} ${m.id} ${m.channel ?? ''}`.toLowerCase().includes(find.trim().toLowerCase())))
  return (
    <Card
      id="frequencies"
      title="Frequencies"
      note="Where listeners find the station. From this DABforge tells radios to follow it to FM or to another mux when the signal fades, and fills the programme guide."
    >
      {fold && (
        <div className="set-row">
          <div className="set-label">
            <div className="set-name">{offCount} more muxes it is not on</div>
            {others && <div className="hint">tick one to put the station on it</div>}
          </div>
          <span className="set-inline">
            {others && <input type="search" value={find} placeholder="Find a mux" onChange={(e) => setFind(e.target.value)} />}
            <button type="button" className="btn" aria-expanded={others} onClick={() => setOthers(!others)}>
              {others ? 'Hide' : 'Show'}
            </button>
          </span>
        </div>
      )}
      {muxes.map((m, mi) => {
        if (!shown(m)) return null
        const si = (m.service ?? []).findIndex((s: J) => s.station === st.id)
        const s = si >= 0 ? m.service[si] : null
        const plan = planOf(m, cfg)
        const free = CUS - plan.reduce((n, e) => n + cuOf(e), 0)
        const e = plan.find((x) => x.si === si)
        const need = cuOf({ bitrate: 96, protection: '3-A' })
        const sp: Path = ['mux', mi, 'service', si]
        const risky = s && riskyCarriage(s.bitrate ?? 96, s.protection ?? '3-A', s.codec)
        return (
          <div key={mi} className="set-row freq-row">
            <label className="tick">
              <input
                type="checkbox"
                checked={!!s}
                onChange={(ev) =>
                  apply((c) => {
                    const x = c.mux[mi]
                    if (ev.target.checked) x.service = [...(x.service ?? []), { station: st.id, bitrate: 96, protection: '3-A', subch_id: nextSubch(x, c) }]
                    else {
                      x.service = (x.service ?? []).filter((v: J) => v.station !== st.id)
                      if (x.silence_guard) x.silence_guard.sources = (x.silence_guard.sources ?? []).filter((v: string) => v !== st.id)
                    }
                  })
                }
              />
              <span className="set-label">
                <span className="set-name">
                  {m.label || m.id}
                  {m.channel && <span className="badge">{m.channel}</span>}
                  {!m.active && <span className="badge">not run here</span>}
                  {s?.enabled === false && <span className="badge">off the radio list</span>}
                </span>
                <span className={'hint' + (risky || free < 0 ? ' warn-text' : '')}>
                  {s
                    ? risky
                      ? 'above 160 kbps with protection 1-A some radios do not play the station'
                      : `${e ? cuOf(e) : 0} CU of the mux${free < 0 ? `, ${-free} CU too many` : `, ${free} CU left free`}`
                    : free >= need
                      ? `tick to put it on: ${free} CU free`
                      : `no room at 96 kbps: ${free} CU free`}
                </span>
              </span>
            </label>
            {s && (
              <span className="set-inline">
                <RatePad s={s} bitrate={s.bitrate ?? 96} onRate={(n) => set([...sp, 'bitrate'], n)} onPad={(v) => apply((c) => putPad(c.mux[mi].service[si], v))} />
                <ProtSel value={s.protection ?? '3-A'} onChange={(v) => set([...sp, 'protection'], v)} />
                <button type="button" className="btn" onClick={() => go(`muxes/${mi}/svc/${si}`)}>
                  More
                </button>
              </span>
            )}
          </div>
        )
      })}
      {!muxes.length && <Row label="No mux yet." hint="Add one under Muxes, then tick it here." />}
      <OtherMuxes i={i} st={st} />
      <FmList i={i} st={st} />
      <StreamList i={i} st={st} />
    </Card>
  )
}

/* ---------- logos ---------- */

/** A button that sends a picture to the server and gives back where it is kept. */
export function Upload({ station, slot, label, onDone }: { station: string; slot: string; label: string; onDone: (path: string) => void }) {
  const input = useRef<HTMLInputElement>(null)
  const [err, setErr] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const send = async (f: File) => {
    setBusy(true)
    setErr(null)
    try {
      const r = await fetch(`./api/media/${encodeURIComponent(station)}/${encodeURIComponent(slot)}`, { method: 'PUT', body: f })
      const j = (await r.json()) as { path?: string; error?: string }
      if (r.ok && j.path) onDone(j.path)
      else setErr(j.error ?? `not saved (${r.status})`)
    } catch (e) {
      setErr(String(e))
    }
    setBusy(false)
  }
  return (
    <>
      <input
        ref={input}
        type="file"
        accept="image/png,image/jpeg"
        hidden
        onChange={(e) => {
          const f = e.target.files?.[0]
          if (f) send(f)
          e.target.value = ''
        }}
      />
      <button type="button" className="btn" disabled={busy} onClick={() => input.current?.click()}>
        {busy ? 'Sending…' : label}
      </button>
      {err && <span className="hint warn-text">{err}</span>}
    </>
  )
}

const logoCache = new Map<string, string>()

/** The logo of a station in one size, as the guide would send it with the settings being edited. */
function LogoImg({ station, w, h, show }: { station: J; w: number; h: number; show: number }) {
  const { cfg } = useEd()
  const body = JSON.stringify({ config: { station: [station], mux: [] }, station: station.id, width: w, height: h })
  const key = body + (cfg ? '' : '')
  const [url, setUrl] = useState<string | null>(logoCache.get(key) ?? null)
  useEffect(() => {
    const had = logoCache.get(key)
    if (had) return setUrl(had)
    let live = true
    const t = setTimeout(async () => {
      try {
        const r = await fetch('./api/spi/logo', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body })
        const u = r.ok ? URL.createObjectURL(await r.blob()) : ''
        if (logoCache.size > 200) logoCache.clear()
        logoCache.set(key, u)
        if (live) setUrl(u)
      } catch {
        /* the last picture stays */
      }
    }, 250)
    return () => {
      live = false
      clearTimeout(t)
    }
  }, [key])
  const scale = Math.min(1, show / w)
  return (
    <span className="logo-box" style={{ width: Math.round(w * scale), height: Math.round(h * scale) }}>
      {url ? <img src={url} alt="" /> : null}
    </span>
  )
}

const LOGO_SIZES: [number, number, string][] = [
  [32, 32, 'on air'],
  [320, 240, 'on air'],
  [112, 32, 'on air, when a mux sends all sizes'],
  [128, 128, 'on air, when a mux sends all sizes'],
  [600, 600, 'on the web only'],
]

/** The logo of a station: uploaded here, fitted by eye, with a file of its own for a size. */
export function LogoRows({ i, st }: { i: number; st: J }) {
  const { set, apply } = useEd()
  const p: Path = ['station', i]
  const own: Record<string, string> = st.logo_sizes ?? {}
  const has = !!(st.logo || st.sls?.logo || st.sls?.logo_wide || Object.keys(own).length)
  // a new file under the same name: the pictures are asked for again
  const [round, setRound] = useState(0)
  const [open, setOpen] = useState(false)
  const station = { ...st, _round: undefined, logo_zoom: st.logo_zoom, id: st.id }
  return (
    <>
      <Row label="Logo" hint="a square picture, PNG or JPEG; for the programme guide, and for the slides when they have none of their own">
        <span className="set-inline">
          {has && <LogoImg station={station} w={128} h={128} show={40} />}
          {has && (
            <button type="button" className="btn quiet" aria-expanded={open} onClick={() => setOpen(!open)}>
              {open ? 'Hide sizes' : 'Sizes and fit'}
            </button>
          )}
          <Upload
            station={st.id}
            slot="logo"
            label={st.logo ? 'Replace' : 'Upload a logo'}
            onDone={(path) => {
              logoCache.clear()
              set([...p, 'logo'], path)
              setRound(round + 1)
            }}
          />
          {st.logo && (
            <button type="button" className="icon bad" title="Remove the logo" onClick={() => set([...p, 'logo'], undefined)}>
              <Trash2 size={15} />
            </button>
          )}
        </span>
      </Row>
      {has && open && (
        <>
          <Row label="Fit" hint="how large the logo sits in each size, and what is behind it">
            <span className="set-inline">
              <input
                type="range"
                min={0.5}
                max={2}
                step={0.05}
                value={st.logo_zoom ?? 1}
                onChange={(e) => set([...p, 'logo_zoom'], Number(e.target.value) === 1 ? undefined : Number(e.target.value))}
                aria-label="Size of the logo"
              />
              <span className="unit">{Math.round((st.logo_zoom ?? 1) * 100)} %</span>
              <Seg
                value={st.logo_background ? 'colour' : 'none'}
                options={[
                  ['none', 'Transparent'],
                  ['colour', 'On a colour'],
                ]}
                onChange={(v) => set([...p, 'logo_background'], v === 'colour' ? '#101820' : undefined)}
              />
              {st.logo_background && <ColorF p={[...p, 'logo_background']} />}
            </span>
          </Row>
          <div className="set-row wide">
            <div className="set-label">
              <div className="set-name">Sizes</div>
              <div className="hint">Made from the logo above. A size can have a picture of its own, drawn for exactly that size: it is sent as it is.</div>
            </div>
            <div className="logo-sizes" key={round}>
              {LOGO_SIZES.map(([w, h, where]) => {
                const k = `${w}x${h}`
                // a wide size without a picture of its own is made from the wide logo of the slides
                const fromWide = !own[k] && w > h * 2 && !!st.sls?.logo_wide
                return (
                  <div key={k} className="logo-size">
                    <LogoImg station={station} w={w} h={h} show={160} />
                    <div className="logo-size-name">
                      <b>{k}</b>
                      <span className="hint">{where}</span>
                      {fromWide && <span className="hint">made from the wide logo of the slides</span>}
                    </div>
                    <div className="set-inline start">
                      <Upload
                        station={st.id}
                        slot={k}
                        label={own[k] ? 'Replace' : `Upload ${k}`}
                        onDone={(path) => {
                          logoCache.clear()
                          apply((c) => void (c.station[i].logo_sizes = { ...(c.station[i].logo_sizes ?? {}), [k]: path }))
                          setRound(round + 1)
                        }}
                      />
                      {own[k] ? (
                        <button
                          type="button"
                          className="icon bad"
                          title="Remove this picture: the size is made from the logo again"
                          onClick={() =>
                            apply((c) => {
                              const x = c.station[i]
                              delete x.logo_sizes[k]
                              if (!Object.keys(x.logo_sizes).length) delete x.logo_sizes
                            })
                          }
                        >
                          <Trash2 size={15} />
                        </button>
                      ) : null}
                      {fromWide && (
                        <button
                          type="button"
                          className="icon bad"
                          title="Remove the wide logo (from the slides too)"
                          onClick={() => {
                            if (!confirm('This is the wide logo of the slides: removed, it is gone from the slides too. Remove it?')) return
                            logoCache.clear()
                            apply((c) => void delete c.station[i].sls.logo_wide)
                            setRound(round + 1)
                          }}
                        >
                          <Trash2 size={15} />
                        </button>
                      )}
                    </div>
                  </div>
                )
              })}
            </div>
          </div>
        </>
      )}
    </>
  )
}
