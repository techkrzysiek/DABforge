// The radio text written by a script of the station (dls.script): its code, trying it out on what
// the station has now, and what it does on air (docs/SCRIPTS.md).
import { useEffect, useRef, useState } from 'react'
import { getAt, useEd, type J, type Path } from '../cfgkit'
import type { CodeEditor } from '../code'
import type { OutputView } from '../types'
import { Row } from './ui'

export const SCRIPT_DOCS = 'https://github.com/techkrzysiek/DABforge/blob/main/docs/SCRIPTS.md'

export const SCRIPT_STARTER = `// dls(ctx) makes the radio text: a text, or a list of texts that take turns.
// It is called on every new song, at every turn of the texts, and when asked:
//   schedule.every(30)                      every 30 seconds
//   schedule.cron('0 * * * *', 'hourly')    at every full hour
// What ctx holds: press Try, then open "What the script is told".
function dls(ctx) {
  if (!ctx.song) return ctx.station.text || ctx.station.name
  return \`\${ctx.song.artist} - \${ctx.song.title}\`
}
`

const EXAMPLES: { id: string; title: string; code: string }[] = [
  {
    id: 'next',
    title: 'Song, the next one and the time',
    code: `function dls(ctx) {
  if (!ctx.song) return ctx.station.text || ctx.station.name
  const out = [\`\${ctx.song.artist} - \${ctx.song.title}\`]
  if (ctx.next) out.push(\`Next: \${ctx.next.artist} - \${ctx.next.title}\`)
  out.push({ text: \`\${ctx.station.name}, \${ctx.time.clock}\`, tags: { station: ctx.station.name } })
  return out
}
`,
  },
  {
    id: 'shows',
    title: 'Programmes by the hour',
    code: `function dls(ctx) {
  const h = ctx.time.hour
  const show = h >= 6 && h < 10 ? 'Morning show' : h >= 18 && h < 22 ? 'Evening mix' : null
  const out = ctx.song ? [\`\${ctx.song.artist} - \${ctx.song.title}\`] : [ctx.station.name]
  // tagged as the programme for radios that show it apart
  if (show) out.push({ text: \`Now: \${show}\`, tags: { programme: show } })
  return out
}
`,
  },
  {
    id: 'weather',
    title: 'Weather from a web address (JSON)',
    code: `// The address is read in the background every 10 minutes; http.get gives its last answer
// (null until the first one came), and the script is called again when the answer changes.
const WEATHER = 'https://api.open-meteo.com/v1/forecast?latitude=52.23&longitude=21.01&current=temperature_2m'
function dls(ctx) {
  const out = ctx.song ? [\`\${ctx.song.artist} - \${ctx.song.title}\`] : [ctx.station.name]
  const w = http.get(WEATHER, { every_s: 600 })
  if (w && w.ok) out.push(\`Warsaw now: \${Math.round(w.json().current.temperature_2m)} °C\`)
  return out
}
`,
  },
  {
    id: 'cron',
    title: 'News at the full hour (cron)',
    code: `let news = 0 // until when the line about the news takes its turns
schedule.cron('55 * * * *', 'news soon')
function dls(ctx) {
  if (ctx.event === 'cron') news = Date.now() + 5 * 60 * 1000
  const out = ctx.song ? [\`\${ctx.song.artist} - \${ctx.song.title}\`] : [ctx.station.name]
  if (Date.now() < news) out.push('News at the full hour')
  return out
}
`,
  },
  {
    id: 'action',
    title: 'A text sent by an action',
    code: `// POST /api/nowplaying/<station>/action with {"text": "...", "minutes": 10}
let note = ''
let until = 0
function dls(ctx) {
  if (ctx.event === 'action') {
    note = ctx.action.text || ''
    until = Date.now() + (ctx.action.minutes || 10) * 60 * 1000
  }
  const out = ctx.song ? [\`\${ctx.song.artist} - \${ctx.song.title}\`] : [ctx.station.name]
  if (note && Date.now() < until) out.push({ text: note, hold_s: 8 })
  return out
}
`,
  },
]

const EVENTS: [string, string][] = [
  ['song', 'a new song'],
  ['item', 'a title without an artist'],
  ['next', 'the next song named'],
  ['rotate', 'a turn of the texts'],
  ['every', 'its every-so-often'],
  ['cron', 'a cron job'],
  ['action', 'an action'],
  ['start', 'the start'],
]

interface Tried {
  texts?: { text: string; onAir: string; bytes: number; cut: boolean; holdS: number | null; song: boolean; tags: { kind: string; text: string }[] }[] | null
  error?: string | null
  log?: string[]
  plan?: string[]
  reads?: { url: string; status: number; error: string | null }[]
  ctx?: J
}

const lineOf = (error?: string | null) => Number(/\(line (\d+)\)$/.exec(error ?? '')?.[1] ?? 0)

/** The code of the script, trying it out, and what it does on air. */
export function ScriptRows({ p, source, live }: { p: Path; source: string; live?: OutputView }) {
  const { cfg, apply } = useEd()
  const script: string = getAt(cfg, p)?.script ?? ''
  // other logins than admins get the script as "***"
  const hidden = script === '***'
  const host = useRef<HTMLDivElement>(null)
  const ed = useRef<CodeEditor | null>(null)
  const latest = useRef({ script, hidden, write: (_: string) => {} })
  const write = (text: string) =>
    apply((c) => {
      getAt(c, p).script = text
    }, 'script:' + p.join('/'))
  latest.current = { script, hidden, write }

  // the code editor, loaded with this card only
  useEffect(() => {
    let gone = false
    import('../code').then(({ CodeEditor }) => {
      if (gone || !host.current) return
      ed.current = new CodeEditor(
        host.current,
        (_, text) => {
          if (text !== latest.current.script) latest.current.write(text)
        },
        () => {},
      )
      ed.current.show('script.js', latest.current.script, latest.current.hidden)
    })
    return () => {
      gone = true
      ed.current?.destroy()
      ed.current = null
    }
  }, [])
  // a change from elsewhere (undo, an example) into the editor
  useEffect(() => {
    if (ed.current && ed.current.text() !== script) ed.current.show('script.js', script, hidden)
  }, [script, hidden])

  const [event, setEvent] = useState('song')
  const [job, setJob] = useState('hourly')
  const [action, setAction] = useState('{"text": "Hello"}')
  const [tried, setTried] = useState<Tried | null>(null)
  const [busy, setBusy] = useState(false)
  const run = async () => {
    setBusy(true)
    try {
      const body: J = { source, script, event }
      if (event === 'cron') body.job = job
      if (event === 'action') body.action = JSON.parse(action)
      const r = await fetch('./api/script/try', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      setTried(r.ok ? await r.json() : { error: (await r.text()) || `HTTP ${r.status}` })
    } catch (e) {
      setTried({ error: e instanceof SyntaxError ? `the action is no JSON: ${e.message}` : String(e) })
    }
    setBusy(false)
  }
  const example = (id: string) => {
    const x = EXAMPLES.find((e) => e.id === id)
    if (!x) return
    if (script.trim() === '' || script === SCRIPT_STARTER || confirm('Put the example in place of the script? (Undo brings it back.)')) write(x.code)
  }
  const goTo = (error?: string | null) => {
    const line = lineOf(error)
    if (line) ed.current?.goto(line)
  }

  return (
    <>
      <div className="set-row wide">
        <div className="set-label">
          <div className="set-name">Script</div>
          <div className="hint">
            JavaScript: <span className="mono">dls(ctx)</span> returns a text, a list of texts that take turns (<span className="mono">{'{ text, hold_s, tags }'}</span> for more), or{' '}
            <span className="mono">null</span> for the text made from the song. It may read the web with <span className="mono">http.get</span> and ask to be called with{' '}
            <span className="mono">schedule.every</span> and <span className="mono">schedule.cron</span>. All of it in{' '}
            <a href={SCRIPT_DOCS} target="_blank" rel="noreferrer">
              docs/SCRIPTS.md
            </a>
            .
          </div>
        </div>
        <div className="script-tools">
          <select value="" onChange={(e) => example(e.target.value)} disabled={hidden}>
            <option value="">Start from an example…</option>
            {EXAMPLES.map((x) => (
              <option key={x.id} value={x.id}>
                {x.title}
              </option>
            ))}
          </select>
        </div>
        <div className="script-host" ref={host} />
        {hidden && <div className="hint">Only an admin sees the script (it may hold the keys of the addresses it reads).</div>}
      </div>

      <Row label="Try it" hint="runs the script here, on what the station has now (a made-up song when it does not run); the web addresses it reads are read once, and it is called again with their answers">
        <span className="set-inline script-try">
          <select value={event} onChange={(e) => setEvent(e.target.value)} aria-label="Called for">
            {EVENTS.map(([k, t]) => (
              <option key={k} value={k}>
                {t}
              </option>
            ))}
          </select>
          {event === 'cron' && <input className="mono" value={job} onChange={(e) => setJob(e.target.value)} aria-label="Name of the job" placeholder="name of the job" />}
          {event === 'action' && <input className="mono" value={action} onChange={(e) => setAction(e.target.value)} aria-label="The action (JSON)" placeholder='{"text": "Hello"}' />}
          <button type="button" className="btn primary" disabled={busy || hidden || !script.trim()} onClick={run}>
            {busy ? 'Trying…' : 'Try'}
          </button>
        </span>
      </Row>
      {tried && (
        <div className="set-row wide">
          <ScriptResult tried={tried} onLine={goTo} />
        </div>
      )}
      {live && <ScriptLive live={live} onLine={goTo} />}
    </>
  )
}

function ScriptResult({ tried, onLine }: { tried: Tried; onLine: (error?: string | null) => void }) {
  return (
    <div className="script-result">
      {tried.error ? (
        <div className="bad-text">
          {tried.error}{' '}
          {lineOf(tried.error) > 0 && (
            <button type="button" className="btn quiet" onClick={() => onLine(tried.error)}>
              Go to line {lineOf(tried.error)}
            </button>
          )}
        </div>
      ) : tried.texts == null ? (
        <div className="hint">It returns null: the text made from the song goes out (before the song, the texts, the text when no song plays).</div>
      ) : !tried.texts.length ? (
        <div className="hint">It returns no text: the radios show none.</div>
      ) : (
        <div className="script-texts">
          {tried.texts.map((t, i) => (
            <div key={i} className="script-text">
              <span className="mono">{t.onAir}</span>
              <small>
                {t.bytes}/128 characters{t.cut ? ', the end is cut' : ''}
                {t.holdS ? `, stays ${t.holdS} s` : ''}
                {t.song ? ', the song' : ''}
              </small>
              {t.tags.map((g, j) => (
                <span key={j} className="pill">
                  {g.kind}: {g.text}
                </span>
              ))}
            </div>
          ))}
        </div>
      )}
      {!!tried.plan?.length && (
        <div className="hint">
          Asks to be called: {tried.plan.join(', ')}
        </div>
      )}
      {tried.reads?.map((r) => (
        <div key={r.url} className="hint">
          Read <span className="mono">{r.url}</span>: {r.error ? <span className="bad-text">{r.error}</span> : `HTTP ${r.status}`}
        </div>
      ))}
      {!!tried.log?.length && <pre className="script-log">{tried.log.join('\n')}</pre>}
      {tried.ctx && (
        <details>
          <summary>What the script is told (ctx)</summary>
          <pre className="script-log">{JSON.stringify(tried.ctx, null, 2)}</pre>
        </details>
      )}
    </div>
  )
}

function ScriptLive({ live, onLine }: { live: OutputView; onLine: (error?: string | null) => void }) {
  const log = live.scriptLog ?? []
  return (
    <div className="set-row wide">
      <div className="set-label">
        <div className="set-name">On air now</div>
        <div className="hint">
          {live.scriptError ? (
            <>
              <span className="bad-text">{live.scriptError}</span>: the text made from the song goes out until the script gives texts again.{' '}
              {lineOf(live.scriptError) > 0 && (
                <button type="button" className="btn quiet" onClick={() => onLine(live.scriptError)}>
                  Go to line {lineOf(live.scriptError)}
                </button>
              )}
            </>
          ) : (
            <>The script runs{live.scriptPlan?.length ? `, called also ${live.scriptPlan.join(', ')}` : ''}. What is saved runs after Apply.</>
          )}
        </div>
        {live.scriptReads?.map(([url, status, error]) => (
          <div key={url} className="hint">
            Reads <span className="mono">{url}</span>: {error ? <span className="bad-text">{error}</span> : status ? `HTTP ${status}` : 'no answer yet'}
          </div>
        ))}
      </div>
      {!!log.length && <pre className="script-log">{log.slice(-12).join('\n')}</pre>}
    </div>
  )
}
