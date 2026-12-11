// Next to a station's settings: what listeners see (the slide and the text as a radio shows them,
// decoded from the mux on air, or as the encoder sends them) and the stream coming in.
import { useState } from 'react'
import { HearIt } from '../HearIt'
import { tuneListen, useListen } from '../listen'
import { Thumb } from '../Lightbox'
import type { Data } from '../pages'
import type { LiveService, MuxView } from '../types'
import { ago, hex, HLS_WARNING, inputName, isHls, Meter } from '../ui'
import { useEd, type J } from '../cfgkit'
import { liveOf } from './live'
import { Seg } from './ui'

const STATE_TEXT: Record<string, string> = { starting: 'starting', ok: 'OK', unstable: 'errors', silence: 'silence', no_data: 'no data' }
const STATE_PILL: Record<string, string> = { starting: 'off', ok: 'ok', unstable: 'warn', silence: 'warn', no_data: 'bad' }

interface View {
  key: string
  name: string
  from: string
  image: string | null
  text: string | null
  label: string
  meta: string
  /** the station's SId on this mux, in hex */
  sid?: string
  mon?: MuxView
  ls?: LiveService
}

/** How a station is doing on one mux, as a pill. */
export function CarrierPill({ name, mon, ls }: { name: string; mon?: MuxView; ls?: LiveService }) {
  if (!mon) return <span className="pill off">{name}, not watched</span>
  if (!mon.onAir) return <span className="pill bad">{name} off air</span>
  if (!ls) return <span className="pill warn">not on {name}</span>
  return <span className={'pill ' + STATE_PILL[ls.state]}>{ls.state === 'ok' ? `On air, ${name}` : `${name}: ${STATE_TEXT[ls.state]}`}</span>
}

const NEXT_STATE: Record<string, [string, string]> = {
  waiting: ['wait', 'its slide waits for its time'],
  sending: ['wait', 'its slide is on its way'],
  ready: ['ok', 'its slide is on the radios, shown when it starts'],
}

/** The song playing and the one the playout says comes next, with how far its slide is. */
function SongsCard({ st, d }: { st: J; d: Data }) {
  const outs = d.outputs.filter((o) => o.source === st.id)
  const o = outs.find((x) => x.nextSlide) ?? outs[0]
  if (!o) return null
  const [pill, state] = NEXT_STATE[o.nextSlide ?? ''] ?? ['', '']
  return (
    <div className="aside-card">
      <h3>Songs</h3>
      <div className="aside-rows">
        <div className="aside-row">
          <span className="k">Now</span>
          <span className="song-name">{o.artist ? `${o.artist} - ${o.title}` : o.title || '—'}</span>
        </div>
        <div className="aside-row">
          <span className="k">
            Next
            <span className="hint">{o.nextSlide ? state : 'the playout names none (POST …/next)'}</span>
          </span>
          {o.nextSlide ? <span className={'song-name' + (pill === 'ok' ? ' ready' : '')}>{`${o.nextArtist} - ${o.nextTitle}`}</span> : <span className="hint">—</span>}
        </div>
        {o.aheadS != null && (
          <div className="aside-row">
            <span className="k">
              Last slide sent ahead
              {o.airAfterS != null && <span className="hint">songs start on air {o.airAfterS.toFixed(1)} s after the playout</span>}
            </span>
            <span className={'pill ' + (o.aheadS >= 0 ? 'ok' : 'warn')}>{o.aheadS >= 0 ? `ready ${o.aheadS.toFixed(1)} s early` : `${(-o.aheadS).toFixed(1)} s late`}</span>
          </div>
        )}
      </div>
    </div>
  )
}

export function StationAside({ st, d }: { st: J; d: Data }) {
  const { cfg } = useEd()
  const listen = useListen()
  const [sel, setSel] = useState('')
  const src = d.sources.find((s) => s.id === st.id)
  const views: View[] = []
  for (const m of (cfg.mux ?? []) as J[]) {
    for (const s of ((m.service ?? []) as J[]).filter((x) => x.station === st.id)) {
      const { mon, ls } = liveOf(cfg, d, m, s)
      if (!mon) continue
      const name = m.label || m.id
      views.push({
        key: m.id,
        name,
        from: `Decoded from ${name}, as radios get it.`,
        image: ls?.slide ? `./api/mux/${encodeURIComponent(mon.id)}/slide/${hex(ls.sid, 4)}?t=${ls.slide.at}` : null,
        text: ls?.dls ?? null,
        label: ls?.label ?? st.label ?? st.id,
        meta: ls ? `${ls.bitrate} kbps ${ls.audioFormat ?? ls.kind}` : '',
        sid: ls ? hex(ls.sid, 4) : undefined,
        mon,
        ls,
      })
    }
  }
  if (!views.length) {
    for (const o of d.outputs.filter((x) => x.source === st.id)) {
      views.push({
        key: `out-${o.output}`,
        name: o.output,
        from: 'As the encoder sends it. No watched mux carries this station.',
        image: o.slideKind ? `./api/output/${encodeURIComponent(o.source)}/${encodeURIComponent(o.output)}/slide?t=${encodeURIComponent(o.slideKind + o.slideBytes + o.title)}` : null,
        text: o.label || null,
        label: st.label ?? st.id,
        meta: o.slideKind ? `slide: ${o.slideKind}` : '',
      })
    }
  }
  const v = views.find((x) => x.key === sel) ?? views.find((x) => x.ls) ?? views[0]
  return (
    <>
      <div className="aside-card">
        <h3>What listeners see</h3>
        {v ? (
          <>
            <div className="hint">{v.from}</div>
            {views.length > 1 && <Seg value={v.key} options={views.map((x) => [x.key, x.name])} onChange={setSel} />}
            <div className="rx">
              <div className="rx-screen">{v.image ? <Thumb className="" src={v.image} caption={v.label} /> : 'No slide'}</div>
              <div className={'rx-lcd' + (v.text ? '' : ' empty')}>{v.text || 'No text'}</div>
              <div className="rx-meta">
                <b>{v.label}</b>
                <span>{v.meta}</span>
              </div>
            </div>
            {v.mon && (
              <div className="aside-rows">
                <div className="aside-row">
                  <span className="k">
                    On air
                    {v.ls?.dlsAt != null && <span className="hint">text changed {ago(v.ls.dlsAt)}</span>}
                  </span>
                  <CarrierPill name={v.name} mon={v.mon} ls={v.ls} />
                </div>
                {v.ls && (
                  <div className="aside-row">
                    <span className="k">Level</span>
                    <Meter level={v.ls.levelDb} peak={v.ls.peakDb} />
                  </div>
                )}
                {listen?.set && (
                  <div className="aside-row">
                    <span className="k">
                      Hear it
                      <span className="hint">{listen.up ? `from the receiver${listen.channels[v.key] ? `, channel ${listen.channels[v.key]}` : ''}` : 'the receiver does not answer yet'}</span>
                    </span>
                    <span className="set-inline">
                      {listen.up && v.sid && <HearIt channel={listen.channels[v.key]} sid={v.sid} />}
                      <a className="btn" href="./listen/" target="_blank" rel="noreferrer" title="Open the receiver on this station" onClick={() => void tuneListen(listen.channels[v.key], v.sid)}>
                        Open
                      </a>
                    </span>
                  </div>
                )}
              </div>
            )}
          </>
        ) : (
          <div className="hint">Nothing yet: put the station on a mux that runs here or is watched, and its slide and text show here live.</div>
        )}
      </div>
      <SongsCard st={st} d={d} />
      {src && (
        <div className="aside-card">
          <h3>Stream coming in</h3>
          {isHls(src.url, src.codec) && <div className="hint bad-text">{HLS_WARNING}</div>}
          <div className="hint">{src.error ?? `${src.codec}, ${(src.fillMs / 1000).toFixed(1)} s buffered${src.delayMs ? ` (kept at ${(src.delayMs / 1000).toFixed(1)} s)` : ''}${src.underruns ? `, ran dry ${src.underruns} times` : ''}${src.reconnects ? `, ${src.reconnects} reconnects` : ''}`}</div>
          <div className="aside-rows">
            {(src.inputs?.length ?? 0) > 1 && (
              <div className="aside-row">
                <span className="k">
                  From
                  {src.backup && <span className="hint">{src.backup.split(': ').slice(1).join(': ')}</span>}
                </span>
                <span className={'pill ' + (src.backup ? 'warn' : 'ok')}>{inputName(Math.max(0, src.inputs?.findIndex((x) => x.playing) ?? 0))}</span>
              </div>
            )}
            <div className="aside-row">
              <span className="k">Sound</span>
              <span className="live-bits">
                <Meter level={src.levelDb} peak={src.peakDb} />
                <span className={'pill ' + (!src.connected ? 'bad' : src.silentS >= 10 || src.noiseS >= 10 ? 'warn' : 'ok')}>
                  {!src.connected ? 'down' : src.noiseS >= 10 ? 'noise' : src.silentS >= 10 ? `silent ${src.silentS} s` : 'OK'}
                </span>
              </span>
            </div>
            {src.title && (
              <div className="aside-row">
                <span className="k">
                  Playing now
                  <span className="hint">{src.title}</span>
                </span>
              </div>
            )}
            {src.lufsS !== null && (
              <div className="aside-row">
                <span className="k">Loudness</span>
                <span className="set-value">
                  {src.lufsS.toFixed(1)} LUFS{src.truePeakDb !== null ? `, ${src.truePeakDb.toFixed(1)} dBTP` : ''}
                </span>
              </div>
            )}
          </div>
        </div>
      )}
    </>
  )
}
