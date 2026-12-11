export type ServiceState = 'starting' | 'ok' | 'unstable' | 'silence' | 'no_data'

export interface SlideInfo {
  name: string
  mime: string
  bytes: number
  at: number
}

export interface LiveSubchannel {
  id: number
  start: number
  size: number
  bitrate: number
  protection: string
  audio: boolean
  services: string[]
}

export interface LiveService {
  sid: number
  label: string
  shortLabel: string
  pty: number | null
  kind: 'DAB+' | 'DAB' | 'data'
  subch: number | null
  bitrate: number
  protection: string
  audioFormat: string | null
  state: ServiceState
  dls: string | null
  dlPlus: [string, string][]
  itemRunning: boolean
  itemToggle: boolean
  dlsAt: number | null
  slide: SlideInfo | null
  slides: number
  dataObjects: number
  levelDb: number | null
  peakDb: number | null
  silentS: number
  auOk: number
  auErrors: number
  rsUncorrectable: number
  superframes: number
}

export interface MuxView {
  id: string
  edi: string
  connected: boolean
  connectedSince: number | null
  lastError: string | null
  bytes: number
  frames: number
  droppedFrames: number
  lastFrame: number | null
  synced: boolean
  fibErrorRate: number
  eid: number | null
  ecc: number | null
  label: string
  shortLabel: string
  usedCu: number
  subchannels: LiveSubchannel[]
  services: LiveService[]
  onAir: boolean
  diff: string[]
  configMux: string | null
  plannedCu: number | null
  previewUrl: string | null
  /** watched because it runs here, not because the config names it */
  own: boolean
}

export interface StateView {
  version: string
  muxes: MuxView[]
}

export interface OutputView {
  source: string
  output: string
  padSocket: string
  artist: string
  title: string
  label: string
  labelRunning: boolean
  slideKind: string
  slideBytes: number
  coverFound: boolean
  /** why the station's own text does not come */
  textError?: string | null
  /** the texts read from the texts file now */
  fileTexts?: string[]
  /** the song the playout says comes next, and how far its slide is */
  nextArtist?: string
  nextTitle?: string
  /** "waiting" (to be sent), "sending", "ready" (it shows when the song starts), or "" */
  nextSlide?: string
  /** seconds from the start of a song at the playout to its start on air (measured) */
  airAfterS?: number | null
  /** the last slide sent ahead was whole so many seconds before its song (negative: after) */
  aheadS?: number | null
  /** why the station's script gives no text now (the text made from the song goes out then) */
  scriptError?: string | null
  /** what the script wrote with console.log, newest last */
  scriptLog?: string[]
  /** the addresses the script reads: [address, HTTP status or 0, error] */
  scriptReads?: [string, number, string | null][]
  /** when the script asked to be called besides the changes ("every 5 s", "cron 0 * * * *") */
  scriptPlan?: string[]
}

export interface SubView {
  id: string
  subchId: number
  frames: number
  underruns: number
  buffered: number
  level: [number, number]
}

export interface ServiceView {
  id: string
  sid: number
  label: string
  enabled: boolean
  signalled: boolean
  reason: string | null
  noAudioS: number | null
  hideWhenSilentS: number | null
}

export interface MuxStats {
  id: string
  services: ServiceView[]
  frames: number
  late: number
  subs: SubView[]
  /** who takes a TCP output now */
  clients: { addr: string; output: string; forS: number; bytes: number }[]
  /** the silence guard holds the outputs since then (seconds since 1970), waiting for these stations */
  held?: { since: number; sources: string[]; startAfterS: number }
  /** announcements on air now: one type of one cluster each */
  announcing?: { cluster: number; type: string; service: string; leftS: number }[]
  /** what makes the multiplex: "odr" (ODR-DabMux) or "builtin" */
  engine?: string
}

export interface InputView {
  url: string
  playing: boolean
  /** the last thing seen of it while another one played ("silent for 20 s", "failed: …", "has sound") */
  note: string | null
  at: number
}

export interface SourceStats {
  id: string
  connected: boolean
  url: string
  codec: string
  error: string | null
  fillMs: number
  levelDb: number | null
  peakDb: number | null
  silentS: number
  noiseS: number
  lufsM: number | null
  lufsS: number | null
  lufsI: number | null
  truePeakDb: number | null
  /** slow loudness normalisation: "off", "learning", "moving", "at_target", "at_limit", "no_headroom" */
  autoState?: string
  /** loudness over the window of the normalisation (LUFS, gated) */
  lufsWindow?: number | null
  /** the gain of the normalisation now (dB) */
  autoGainDb?: number
  autoTargetLufs?: number | null
  title: string | null
  superframes: number
  reconnects: number
  /** the delay behind the live edge that is kept, and how often it ran dry */
  delayMs?: number
  underruns?: number
  /** which backup plays and why, while one does */
  backup?: string | null
  /** the main stream and the backups, in order */
  inputs?: InputView[]
}
