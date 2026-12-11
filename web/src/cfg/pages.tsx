// The pages of the config: a station, a mux with the stations it carries, a station in a mux, data
// services, linking and announcements, and DABforge itself.
import { ChevronLeft, Plus, Trash2 } from "lucide-react";
import { Fragment, useState, type ReactNode } from "react";
import { CUS } from "../CuMap";
import {
  autoShort,
  freshId,
  getAt,
  newMux,
  slug,
  useEd,
  type J,
  type Path,
} from "../cfgkit";
import {
  ANN_TYPES,
  CODECS,
  DATA_KINDS,
  PROTECTIONS,
  PTYS,
  USER_APPS,
  cuOf,
  host,
  nextSid,
  nextSubch,
  planOf,
  stationOf,
  svcLabel,
} from "./model";
import {
  AudioLeft,
  BitrateSel,
  Card,
  ChipsF,
  Danger,
  HexF,
  LinesF,
  NumF,
  OptToggle,
  PadSel,
  ProtSel,
  Row,
  SecretF,
  SegF,
  SelF,
  StreamRows,
  TextF,
  TogF,
  padBytes,
  putPad,
} from "./ui";
import { liveOf } from "./live";
import { HlsPill, isHls, Meter } from "../ui";
import { Thumb } from "../Lightbox";
import { CarrierPill, StationAside } from "./aside";
import {
  FrequenciesCard,
  LogoRows,
  TextCard,
  TextRowsOf,
  TitlesCard,
} from "./station";
import { NoticeRows, SlideRows } from "./slides";
import { PageLayout } from "../layout";
import type { Data } from "../pages";
import type { SourceStats } from "../types";

export type Go = (page: string) => void;

export function Head({
  title,
  pills,
  sub,
  right,
  back,
}: {
  title: ReactNode;
  pills?: ReactNode;
  sub?: ReactNode;
  right?: ReactNode;
  back?: [string, () => void];
}) {
  return (
    <div className="set-head">
      <div>
        {back && (
          <button className="crumb" onClick={back[1]}>
            <ChevronLeft size={14} />
            {back[0]}
          </button>
        )}
        <div className="set-title">
          <h2>{title}</h2>
          {pills}
        </div>
        {sub && <div className="hint">{sub}</div>}
      </div>
      {right && <div className="set-head-right">{right}</div>}
    </div>
  );
}

export function Gone({ go }: { go: Go }) {
  return (
    <Card title="Not here any more">
      <Row
        label="This part was removed."
        hint="Undo brings it back until you save."
      >
        <button className="btn" onClick={() => go("stations")}>
          Back
        </button>
      </Row>
    </Card>
  );
}

/** Name and short name: the short one follows the name until it is changed by hand. */
export function NameRows({
  p,
  what = "Name on radios",
  ph,
}: {
  p: Path;
  what?: string;
  ph?: { label?: string; short?: string };
}) {
  const { cfg, apply } = useEd();
  const o = getAt(cfg, p) ?? {};
  const key = JSON.stringify(p);
  return (
    <>
      <Row label={what} hint="up to 16 characters">
        <input
          type="text"
          value={o.label ?? ""}
          maxLength={16}
          placeholder={ph?.label}
          onChange={(e) => {
            const v = e.target.value;
            apply((c) => {
              const x = getAt(c, p);
              const follows =
                !x.short_label || x.short_label === autoShort(x.label ?? "");
              if (v === "" && ph) delete x.label;
              else x.label = v;
              if (follows) {
                if (v === "" && ph) delete x.short_label;
                else x.short_label = autoShort(v);
              }
            }, key + "label");
          }}
        />
      </Row>
      <Row label="Short name" hint="up to 8, letters of the name in order">
        <input
          type="text"
          value={o.short_label ?? ""}
          maxLength={8}
          placeholder={ph?.short}
          onChange={(e) =>
            apply((c) => {
              const x = getAt(c, p);
              if (e.target.value === "" && ph) delete x.short_label;
              else x.short_label = e.target.value;
            }, key + "short")
          }
        />
      </Row>
    </>
  );
}

/* ---------- text and slides, of a station or of a station in one mux ---------- */

/* ---------- a station ---------- */

/** What the loudness normalisation of a station does now, in words. */
const AUTO_STATES: Record<string, string> = {
  learning: "measuring (half a minute of sound first)",
  moving: "on its way to the target",
  at_target: "at the target",
  at_limit: "at the end of its range",
  no_headroom: "louder would put the peaks over -1 dBTP",
  off: "off",
};

/** The slow loudness normalisation of a station: its switch, the target of every station that
 * has it, and what it does now. */
function LoudnessRows({ p, src }: { p: Path; src?: SourceStats }) {
  const { cfg } = useEd();
  const on = !!getAt(cfg, [...p, "loudness_auto"]);
  const l = cfg.loudness ?? {};
  const rate = l.rate_db_per_min ?? 0.5;
  const gain = src?.autoGainDb ?? 0;
  const shown = src && (on || Math.abs(gain) >= 0.05);
  return (
    <>
      <Row
        label="Automatic loudness"
        hint={`brought slowly to the target: one gain, at most ${rate} dB a minute and ${l.max_db ?? 6} dB either way; the sound itself is not touched`}
      >
        <TogF p={[...p, "loudness_auto"]} />
      </Row>
      {on && (
        <Row label="Target" hint="the loudness on air, with the volume above; the same for every station with automatic loudness">
          <NumF p={["loudness", "target_lufs"]} unit="LUFS" ph="-14" step={0.5} min={-40} max={-5} />
        </Row>
      )}
      {shown && (
        <Row label="Now">
          <span className="num-steady">
            {src.lufsWindow != null ? `${src.lufsWindow.toFixed(1)} LUFS on air over ${Math.round((l.window_s ?? 300) / 60)} min` : "no reading yet"},
            gain {gain >= 0 ? "+" : ""}
            {gain.toFixed(1)} dB, {AUTO_STATES[src.autoState ?? "off"] ?? src.autoState}
          </span>
        </Row>
      )}
    </>
  );
}

export function StationPage({ i, go, d }: { i: number; go: Go; d: Data }) {
  const { cfg, apply } = useEd();
  const st = cfg.station?.[i];
  if (!st) return <Gone go={go} />;
  const p: Path = ["station", i];
  const carriers = (cfg.mux ?? []).flatMap((m: J, mi: number) =>
    (m.service ?? [])
      .map((s: J, si: number) => ({ m, mi, s, si }))
      .filter((x: J) => x.s.station === st.id),
  );
  const remove = () => {
    if (
      !confirm(
        `Remove the station "${st.label}"? It goes off ${carriers.length} mux(es) too.`,
      )
    )
      return;
    apply((c) => {
      c.station.splice(i, 1);
      for (const m of c.mux ?? []) {
        m.service = (m.service ?? []).filter((s: J) => s.station !== st.id);
        if (m.silence_guard)
          m.silence_guard.sources = (m.silence_guard.sources ?? []).filter(
            (x: string) => x !== st.id,
          );
      }
    });
    go("stations");
  };
  const sections: [string, string][] = [
    ["identity", "Identity"],
    ["sound", "Sound"],
    ["titles", "Song titles"],
    ["text", "Radio text"],
    ["slides", "Slides"],
    ...(st.sls ? ([["notices", "Notices"]] as [string, string][]) : []),
    ["frequencies", "Frequencies"],
  ];
  return (
    <>
      <Head
        title={st.label || st.id}
        pills={
          <>
            {carriers.map(({ m, s }: J) => (
              <CarrierPill
                key={m.id}
                name={m.label || m.id}
                {...liveOf(cfg, d, m, s)}
              />
            ))}
            {!carriers.length && (
              <span className="pill off plain">on no mux yet</span>
            )}
            {st.sid && (
              <span className="pill off plain mono">
                SId {String(st.sid).replace(/^0x/i, "").toUpperCase()}
              </span>
            )}
          </>
        }
        back={["Stations", () => go("stations")]}
      />
      <PageLayout sections={sections} aside={<StationAside st={st} d={d} />}>
      <Card id="identity" title="Identity" note="How radios list the station.">
        <NameRows p={p} />
        <Row
          label="Service id (SId)"
          hint="4 hex digits, the same on every mux; the RDS PI when the station is also on FM"
        >
          <HexF p={[...p, "sid"]} opt ph="0000" />
        </Row>
        <Row
          label="Country code (ECC)"
          hint="empty: the country of the mux; set only for a station of another country (Poland E2, Germany E0, United Kingdom E1). The country is this code with the first digit of the SId"
        >
          <HexF p={[...p, "ecc"]} digits={2} opt />
        </Row>
        <Row label="Genre (PTY)">
          <SelF p={[...p, "pty"]} options={PTYS} none="none" num />
        </Row>
        <Row
          label="Description"
          hint="a sentence about the station, for radios that show the programme guide"
          wide
        >
          <TextF p={[...p, "description"]} opt max={180} ph="Music and news for the city, all day" wide />
        </Row>
        <LogoRows i={i} st={st} />
      </Card>
      <Card
        id="sound"
        title="Sound"
        note="The stream DABforge takes and encodes for DAB+."
      >
        <StreamRows p={[...p, "inputs"]} src={d.sources.find((s) => s.id === st.id)} />
        <Row label="Delay" hint="behind the live stream, e.g. to match FM">
          <NumF p={[...p, "delay_ms"]} unit="ms" ph="0" min={0} />
        </Row>
        <Row label="Volume">
          <NumF p={[...p, "gain_db"]} unit="dB" ph="0" step={0.5} />
        </Row>
        <LoudnessRows p={p} src={d.sources.find((s) => s.id === st.id)} />
      </Card>
      <TitlesCard p={[...p, "now_playing"]} st={st} d={d} />
      <TextCard p={[...p, "dls"]} st={st} d={d} />
      <Card
        id="slides"
        title="Slides"
        note="Pictures on radios with a screen: the song with its cover."
        right={<OptToggle p={[...p, "sls"]} make={() => ({ style: "split" })} />}
      >
        {st.sls ? (
          <SlideRows p={[...p, "sls"]} station={st.id} name={st.label} />
        ) : (
          <Row
            label="No slides are sent."
            hint="Switch them on to send the song with its cover, and notices."
          />
        )}
      </Card>
      {st.sls && (
        <Card
          id="notices"
          title="Notices"
          note="Slides with your own words between the song slides: how to reach the studio, where to hear the station."
        >
          <NoticeRows p={[...p, "sls"]} station={st.id} name={st.label} />
        </Card>
      )}
      <FrequenciesCard i={i} st={st} go={go} />
      <Danger
        label="Remove the station"
        hint="it goes off every mux"
        button="Remove"
        onClick={remove}
      />
      </PageLayout>
    </>
  );
}

export function AddStationPage({ go }: { go: Go }) {
  const { cfg, apply } = useEd();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const add = () => {
    const i = (cfg.station ?? []).length;
    apply((c) => {
      const id = freshId(slug(name) || "station", [
        ...(c.station ?? []),
        ...(c.source ?? []),
      ]);
      c.station = [
        ...(c.station ?? []),
        {
          id,
          label: name.trim().slice(0, 16),
          short_label: autoShort(name),
          sid: nextSid(c),
          inputs: url.trim() ? [url.trim()] : [],
          now_playing: { kind: "icy" },
          dls: { dl_plus: true },
        },
      ];
    });
    go(`stations/${i}`);
  };
  return (
    <>
      <Head
        title="New station"
        sub="Name and stream now, the rest on its page; muxes take it with their own bitrate."
        back={["Stations", () => go("stations")]}
      />
      <Card title="Station">
        <Row label="Name on radios" hint="up to 16 characters">
          <input
            type="text"
            autoFocus
            value={name}
            maxLength={16}
            placeholder="Radio Example"
            onChange={(e) => setName(e.target.value)}
          />
        </Row>
        <Row label="Stream" hint="Icecast or Shoutcast, MP3 or AAC">
          <input
            type="text"
            value={url}
            placeholder="http://stream.example:8000/radio"
            onChange={(e) => setUrl(e.target.value)}
          />
        </Row>
        <Row label="">
          <button className="btn primary" disabled={!name.trim()} onClick={add}>
            Make the station
          </button>
        </Row>
      </Card>
    </>
  );
}

/* ---------- a mux ---------- */

export function AddStationToMux({ mi, go }: { mi: number; go: Go }) {
  const { cfg, apply } = useEd();
  const m = cfg.mux[mi];
  const free: J[] = (cfg.station ?? []).filter(
    (st: J) => !(m.service ?? []).some((s: J) => s.station === st.id),
  );
  const [id, setId] = useState("");
  const [bitrate, setBitrate] = useState(96);
  const [prot, setProt] = useState("3-A");
  if (!(cfg.station ?? []).length)
    return (
      <button className="btn" onClick={() => go("stations/new")}>
        Make a station first
      </button>
    );
  if (!free.length)
    return <span className="hint">every station is on this mux</span>;
  const pick = free.some((s) => s.id === id) ? id : free[0].id;
  return (
    <span className="set-inline">
      <select value={pick} onChange={(e) => setId(e.target.value)}>
        {free.map((s) => (
          <option key={s.id} value={s.id}>
            {s.label || s.id}
          </option>
        ))}
      </select>
      <BitrateSel value={bitrate} onChange={setBitrate} />
      <ProtSel value={prot} onChange={setProt} />
      <button
        className="btn primary"
        onClick={() =>
          apply((c) => {
            const mm = c.mux[mi];
            mm.service = [
              ...(mm.service ?? []),
              {
                station: pick,
                bitrate,
                protection: prot,
                subch_id: nextSubch(mm, c),
              },
            ];
          })
        }
      >
        <Plus size={15} /> Add
      </button>
    </span>
  );
}

export function addData(
  apply: (f: (c: J) => void) => void,
  mi: number,
  kind: "file" | "journaline",
  go: Go,
) {
  let xi = 0;
  apply((c) => {
    const m = c.mux[mi];
    const subs: J[] = m.subchannel ?? [];
    const id = freshId(kind === "file" ? "epg" : "news", [
      ...subs,
      ...(m.service ?? []),
    ]);
    const input =
      kind === "file"
        ? { kind: "file", path: "/data/spi.dat" }
        : {
            kind: "journaline",
            title: "News",
            feeds: [],
            refresh_s: 600,
            address: 1,
            packet_len: 96,
          };
    m.subchannel = [
      ...subs,
      {
        id,
        subch_id: nextSubch(m, c),
        kind: kind === "file" ? "enhanced_packet" : "packet",
        bitrate: kind === "file" ? 64 : 16,
        protection: "3-A",
        input,
      },
    ];
    xi = m.subchannel.length - 1;
    m.service = [
      ...(m.service ?? []),
      {
        id,
        sid: nextSid(c),
        label: kind === "file" ? "Programme Guide" : "News",
        short_label: kind === "file" ? "Guide" : "News",
        component: [
          {
            subchannel: id,
            user_apps: [kind === "file" ? "spi" : "journaline"],
            data_type: 60,
            packet_address: 1,
          },
        ],
      },
    ];
  });
  go(`muxes/${mi}/data/${xi}`);
}

/* ---------- a station on a mux ---------- */

export function ServicePage({
  mi,
  si,
  go,
}: {
  mi: number;
  si: number;
  go: Go;
}) {
  const { cfg, apply } = useEd();
  const m = cfg.mux?.[mi];
  const s = m?.service?.[si];
  if (!m || !s || !s.station) return <Gone go={go} />;
  const st = stationOf(cfg, s.station);
  const p: Path = ["mux", mi, "service", si];
  const e = planOf(m, cfg).find((x) => x.si === si);
  const cu = e ? cuOf(e) : 0;
  const sti = (cfg.station ?? []).findIndex((x: J) => x.id === s.station);
  const takeOff = () => {
    if (
      !confirm(`Take "${svcLabel(cfg, s)}" off ${m.label}? The station stays.`)
    )
      return;
    apply((c) => {
      const mm = c.mux[mi];
      mm.service.splice(si, 1);
      if (mm.silence_guard)
        mm.silence_guard.sources = (mm.silence_guard.sources ?? []).filter(
          (x: string) => x !== s.station,
        );
    });
    go(`muxes/${mi}`);
  };
  return (
    <>
      <Head
        title={svcLabel(cfg, s)}
        sub={`on ${m.label || m.id}`}
        back={[m.label || m.id, () => go(`muxes/${mi}`)]}
        right={
          sti >= 0 && (
            <button className="btn" onClick={() => go(`stations/${sti}`)}>
              The station
            </button>
          )
        }
      />
      <Card title="On this mux">
        <Row label="Bitrate">
          <BitrateSel
            value={s.bitrate ?? 96}
            mp2={s.codec === "mp2"}
            onChange={(n) =>
              apply((c) => void (c.mux[mi].service[si].bitrate = n))
            }
          />
          <AudioLeft
            bitrate={s.bitrate ?? 96}
            codec={s.codec}
            pad={padBytes(s)}
            sampleRate={s.sample_rate}
          />
        </Row>
        <Row
          label="Bytes for text and slides (PAD)"
          hint="in every audio frame, taken from the sound: AAC-LC has 50 frames a second, HE-AAC 25; fewer bytes send slides slower"
        >
          <PadSel
            s={s}
            onChange={(v) => apply((c) => putPad(c.mux[mi].service[si], v))}
          />
        </Row>
        <Row
          label="Protection"
          hint="stronger reaches further and takes more room"
        >
          <SelF p={[...p, "protection"]} options={PROTECTIONS} def="3-A" />
        </Row>
        <Row label="Codec">
          <SelF p={[...p, "codec"]} options={CODECS} def="auto" opt />
        </Row>
        <Row label="Room in the mux">
          <span className="set-value">
            {cu} CU, {((cu / CUS) * 100).toFixed(1)} %
          </span>
        </Row>
        <Row label="On the radio list">
          <TogF p={[...p, "enabled"]} def />
        </Row>
        <Row
          label="Hide when silent"
          hint="off the radio list after this long without sound, back with the sound"
        >
          <NumF p={[...p, "hide_when_silent_s"]} unit="s" ph="never" min={1} />
        </Row>
        <Row label="Sub-channel number" hint="0..63, unique on the mux">
          <NumF
            p={[...p, "subch_id"]}
            ph={String(e?.subch ?? "")}
            min={0}
            max={63}
          />
        </Row>
      </Card>
      <Card title="Different on this mux" note="Empty: as the station has it.">
        <NameRows
          p={p}
          what="Own name here"
          ph={{ label: st?.label, short: st?.short_label }}
        />
        <Row label="Own SId here">
          <HexF p={[...p, "sid"]} opt ph={st?.sid} />
        </Row>
        <Row label="Own text here" hint="instead of the station's text">
          <OptToggle
            p={[...p, "dls"]}
            make={() => structuredClone(st?.dls ?? { dl_plus: true })}
          />
        </Row>
        {s.dls && <TextRowsOf p={[...p, "dls"]} station={svcLabel(cfg, s)} />}
        <Row label="Own slides here" hint="instead of the station's slides">
          <OptToggle
            p={[...p, "sls"]}
            make={() => structuredClone(st?.sls ?? { style: "split" })}
          />
        </Row>
        {s.sls && (
          <>
            <SlideRows
              p={[...p, "sls"]}
              station={s.station}
              name={svcLabel(cfg, s)}
            />
            <NoticeRows
              p={[...p, "sls"]}
              station={s.station}
              name={svcLabel(cfg, s)}
            />
          </>
        )}
      </Card>
      <Card title="Encoding">
        <Row
          label="Bytes for text and slides (PAD), any size"
          hint="6 to 196; the usual sizes are beside the bitrate above"
        >
          <NumF p={[...p, "pad_len"]} unit="bytes" ph="40" min={0} max={196} />
        </Row>
        <Row label="Sample rate" hint="of the sound on air">
          <SelF
            p={[...p, "sample_rate"]}
            options={[
              [48000, "48 kHz"],
              [32000, "32 kHz"],
              [24000, "24 kHz (MP2 only)"],
            ]}
            none="from the codec"
            num
          />
        </Row>
        <Row
          label="Audio bandwidth"
          hint="the highest tone kept; less leaves more bits for the rest"
        >
          <SelF
            p={[...p, "bandwidth_hz"]}
            options={[20000, 18000, 17000, 16000, 15000, 14000, 13000, 12000, 11000, 10000, 9000, 8000, 7000].map(
              (n) => [n, `${n / 1000} kHz`] as [number, string],
            )}
            none="from the bitrate"
            num
          />
        </Row>
        <Row
          label="Data with the sound"
          hint="signalled to radios; slides are on when the station sends them"
        >
          <ChipsF p={[...p, "user_apps"]} options={USER_APPS} />
        </Row>
      </Card>
      <Card
        title="Old encoder"
        note="Only while odr-audioenc still encodes this station outside DABforge."
      >
        <Row
          label="ZMQ from odr-audioenc"
          hint="odr-audioenc ... -o tcp://<this host>:<port>"
        >
          <TextF p={[...p, "external_zmq"]} mono opt ph="tcp://*:9001" />
        </Row>
        <Row
          label="Its PAD socket"
          hint="DABforge answers its PAD requests there"
        >
          <TextF p={[...p, "pad_socket"]} mono opt ph="/padenc/dab" />
        </Row>
      </Card>
      <Danger
        label="Take it off this mux"
        hint="the station stays"
        button="Take off"
        onClick={takeOff}
      />
    </>
  );
}

/* ---------- a data service ---------- */

const IN_KINDS: [string, string][] = [
  ["file", "a packet data file"],
  ["journaline", "Journaline from RSS feeds"],
  ["zmq", "odr-audioenc over ZMQ"],
  ["encoder", "an encoder output of DABforge"],
  ["take", "a station of a partner"],
  ["edi", "an encoder over EDI (odr-audioenc -e)"],
];
const IN_MAKE: Record<string, J> = {
  file: { path: "" },
  journaline: {
    title: "News",
    feeds: [],
    refresh_s: 600,
    address: 1,
    packet_len: 96,
  },
  zmq: { uri: "tcp://*:9001" },
  encoder: { output: "" },
  take: { take: "" },
  edi: { uri: "tcp://0.0.0.0:9001" },
};

export function DataPage({ mi, xi, go }: { mi: number; xi: number; go: Go }) {
  const { cfg, set, apply } = useEd();
  const m = cfg.mux?.[mi];
  const sub = m?.subchannel?.[xi];
  if (!m || !sub) return <Gone go={go} />;
  const xp: Path = ["mux", mi, "subchannel", xi];
  const si = (m.service ?? []).findIndex(
    (s: J) =>
      !s.station && (s.component ?? []).some((c: J) => c.subchannel === sub.id),
  );
  const sp: Path = ["mux", mi, "service", si];
  const svc = si >= 0 ? m.service[si] : null;
  const ci = svc
    ? svc.component.findIndex((c: J) => c.subchannel === sub.id)
    : -1;
  const cp: Path = [...sp, "component", ci];
  const input = sub.input ?? {};
  const outs: string[] = (cfg.source ?? []).flatMap((s: J) =>
    (s.output ?? []).map((o: J) => `${s.id}/${o.id}`),
  );
  const remove = () => {
    if (!confirm(`Remove "${svc?.label ?? sub.id}" from ${m.label}?`)) return;
    apply((c) => {
      const mm = c.mux[mi];
      mm.subchannel.splice(xi, 1);
      mm.service = (mm.service ?? []).filter(
        (s: J) =>
          s.station ||
          !(s.component ?? []).some((k: J) => k.subchannel === sub.id),
      );
    });
    go(`muxes/${mi}`);
  };
  return (
    <>
      <Head
        title={svc?.label ?? sub.id}
        sub={`on ${m.label || m.id}`}
        back={[m.label || m.id, () => go(`muxes/${mi}`)]}
      />
      {svc ? (
        <Card title="Service">
          <NameRows p={sp} />
          <Row label="Service id (SId)">
            <HexF p={[...sp, "sid"]} />
          </Row>
          <Row label="On the radio list">
            <TogF p={[...sp, "enabled"]} def />
          </Row>
        </Card>
      ) : (
        <Card title="Service">
          <Row
            label="No service uses this sub-channel"
            hint="radios do not see it"
          >
            <button
              className="btn"
              onClick={() =>
                apply((c) => {
                  const mm = c.mux[mi];
                  mm.service = [
                    ...(mm.service ?? []),
                    {
                      id: freshId(sub.id, mm.service ?? []),
                      sid: nextSid(c),
                      label: sub.id.slice(0, 16),
                      short_label: autoShort(sub.id),
                      component: [{ subchannel: sub.id }],
                    },
                  ];
                })
              }
            >
              Make a service
            </button>
          </Row>
        </Card>
      )}
      <Card title="Sub-channel">
        <Row label="Kind">
          <SelF p={[...xp, "kind"]} options={DATA_KINDS} />
        </Row>
        <Row label="Bitrate">
          <NumF p={[...xp, "bitrate"]} unit="kbps" min={8} step={8} />
        </Row>
        <Row label="Protection">
          <SelF p={[...xp, "protection"]} options={PROTECTIONS} />
        </Row>
        <Row label="Room in the mux">
          <span className="set-value">{cuOf(sub)} CU</span>
        </Row>
        <Row label="Sub-channel number" hint="0..63, unique on the mux">
          <NumF p={[...xp, "subch_id"]} min={0} max={63} />
        </Row>
      </Card>
      <Card title="Comes from">
        <Row label="Source">
          <select
            value={input.kind ?? ""}
            onChange={(e) =>
              set([...xp, "input"], {
                kind: e.target.value,
                ...IN_MAKE[e.target.value],
              })
            }
          >
            {IN_KINDS.map(([k, l]) => (
              <option key={k} value={k}>
                {l}
              </option>
            ))}
          </select>
        </Row>
        {input.kind === "file" && (
          <>
            <Row label="File" hint="written by the EPG / SPI generator">
              <TextF
                p={[...xp, "input", "path"]}
                mono
                ph="/data/spi.dat"
              />
            </Row>
            <Row label="Read the whole file at once">
              <TogF p={[...xp, "input", "load_entire_file"]} />
            </Row>
          </>
        )}
        {input.kind === "journaline" && <JournalineRows p={[...xp, "input"]} />}
        {(input.kind === "zmq" || input.kind === "edi") && (
          <Row
            label="Listen on"
            hint={
              input.kind === "edi"
                ? "not run yet: the sub-channel sends padding"
                : "odr-audioenc ... -o tcp://<this host>:<port>"
            }
          >
            <TextF p={[...xp, "input", "uri"]} mono ph="tcp://*:9001" />
          </Row>
        )}
        {input.kind === "encoder" && (
          <Row label="Encoder output">
            <SelF
              p={[...xp, "input", "output"]}
              options={outs.map((o) => [o, o])}
            />
          </Row>
        )}
        {input.kind === "take" && (
          <Row label="Station" hint="set up in Exchange">
            <SelF
              p={[...xp, "input", "take"]}
              options={((cfg.partner ?? []) as J[])
                .flatMap((x) => (x.take ?? []) as J[])
                .map((t) => [t.id, t.label || t.id])}
            />
          </Row>
        )}
      </Card>
      {svc && ci >= 0 && (
        <Card title="Signalling">
          <Row label="Packet address">
            <NumF p={[...cp, "packet_address"]} ph="none" min={1} max={1023} />
          </Row>
          <Row label="Data type (DSCTy)" hint="60 = MOT">
            <NumF p={[...cp, "data_type"]} ph="none" min={0} max={63} />
          </Row>
          <Row label="Data groups">
            <TogF p={[...cp, "data_groups"]} />
          </Row>
          <Row label="Applications">
            <ChipsF p={[...cp, "user_apps"]} options={USER_APPS} />
          </Row>
        </Card>
      )}
      <Danger label="Remove it from the mux" button="Remove" onClick={remove} />
    </>
  );
}

function JournalineRows({ p }: { p: Path }) {
  const { cfg, set } = useEd();
  const feeds: J[] = getAt(cfg, [...p, "feeds"]) ?? [];
  return (
    <>
      <Row label="Title">
        <TextF p={[...p, "title"]} />
      </Row>
      <Row label="Read the feeds every">
        <NumF p={[...p, "refresh_s"]} unit="s" min={30} />
      </Row>
      <Row label="Packet address and length">
        <span className="set-inline">
          <NumF p={[...p, "address"]} min={1} max={1023} />
          <NumF p={[...p, "packet_len"]} unit="bytes" />
        </span>
      </Row>
      {feeds.map((_, k) => (
        <Row key={k} label={`Menu entry ${k + 1}`}>
          <span className="set-inline">
            <TextF p={[...p, "feeds", k, "name"]} ph="name" />
            <TextF p={[...p, "feeds", k, "url"]} ph="RSS / Atom address" />
            <button
              className="icon bad"
              title="Remove"
              onClick={() =>
                set(
                  [...p, "feeds"],
                  feeds.filter((__, j) => j !== k),
                )
              }
            >
              <Trash2 size={15} />
            </button>
          </span>
        </Row>
      ))}
      <Row label="">
        <button
          className="btn"
          onClick={() =>
            set([...p, "feeds"], [...feeds, { name: "", url: "" }])
          }
        >
          <Plus size={15} /> Add a feed
        </button>
      </Row>
    </>
  );
}

/* ---------- linking and announcements of a mux ---------- */

/** The linking of a mux written out by hand: linkage sets, frequency lists, services on other muxes. */
export function LinkingByHand({ mi }: { mi: number }) {
  const { cfg, set } = useEd();
  const m = cfg.mux?.[mi];
  if (!m) return null;
  const p: Path = ["mux", mi];
  const svcOpts: [string, string][] = (m.service ?? []).map((s: J) => [
    s.id || s.station,
    svcLabel(cfg, s),
  ]);
  const sets: J[] = m.linkage_set ?? [];
  const freqs: J[] = m.frequency_info ?? [];
  const others: J[] = m.other_service ?? [];
  const sidOf = (id: string) => {
    const s = (m.service ?? []).find((x: J) => (x.id || x.station) === id);
    return s ? s.sid || stationOf(cfg, s.station)?.sid : undefined;
  };
  return (
    <>
      {sets.map((l, k) => {
        const lp: Path = [...p, "linkage_set", k];
        const links: J[] = l.link ?? [];
        return (
          <Card
            key={k}
            title={`Linkage set ${l.lsn}`}
            right={
              <button
                className="icon bad"
                title="Remove"
                onClick={() =>
                  set(
                    [...p, "linkage_set"],
                    sets.filter((_, j) => j !== k),
                  )
                }
              >
                <Trash2 size={15} />
              </button>
            }
          >
            <Row label="Station">
              <SelF p={[...lp, "key_service"]} options={svcOpts} />
            </Row>
            <Row
              label="Linkage set number (LSN)"
              hint="3 hex digits, unique on the mux"
            >
              <HexF p={[...lp, "lsn"]} digits={3} />
            </Row>
            <Row label="Active">
              <TogF p={[...lp, "active"]} />
            </Row>
            <Row label="Hard link" hint="the very same programme">
              <TogF p={[...lp, "hard"]} />
            </Row>
            <Row label="International">
              <TogF p={[...lp, "international"]} />
            </Row>
            {links.map((_, j) => (
              <Row key={j} label={`Link ${j + 1}`}>
                <span className="set-inline">
                  <SelF
                    p={[...lp, "link", j, "kind"]}
                    options={[
                      ["fm", "FM (PI)"],
                      ["dab", "DAB (SId)"],
                      ["drm", "DRM"],
                      ["amss", "AMSS"],
                    ]}
                  />
                  <HexF p={[...lp, "link", j, "id"]} ph="0000" />
                  <HexF p={[...lp, "link", j, "ecc"]} digits={2} opt ph="ECC" />
                  <button
                    className="icon bad"
                    title="Remove"
                    onClick={() =>
                      set(
                        [...lp, "link"],
                        links.filter((__, x) => x !== j),
                      )
                    }
                  >
                    <Trash2 size={15} />
                  </button>
                </span>
              </Row>
            ))}
            <Row label="">
              <button
                className="btn"
                onClick={() =>
                  set(
                    [...lp, "link"],
                    [
                      ...links,
                      { kind: "fm", id: sidOf(l.key_service) ?? "0x0000" },
                    ],
                  )
                }
              >
                <Plus size={15} /> Add a link
              </button>
            </Row>
          </Card>
        );
      })}
      <Card
        title="Frequencies (FIG 0/21)"
        note="Where else the stations can be heard, for radios that follow them."
      >
        {freqs.map((f, k) => {
          const fp: Path = [...p, "frequency_info", k];
          return (
            <Row
              key={k}
              label={`${f.modulation?.toUpperCase()} ${f.ident}`}
              hint="MHz (FM) or channels / MHz (DAB), comma separated"
            >
              <span className="set-inline">
                <SelF
                  p={[...fp, "modulation"]}
                  options={[
                    ["fm", "FM"],
                    ["dab", "DAB"],
                    ["drm", "DRM"],
                    ["amss", "AMSS"],
                  ]}
                />
                <HexF p={[...fp, "ident"]} ph="PI" />
                <LinesF p={[...fp, "frequencies"]} csv ph="98.1, 101.5" />
                <label className="check">
                  same programme <TogF p={[...fp, "continuity"]} />
                </label>
                <button
                  className="icon bad"
                  title="Remove"
                  onClick={() =>
                    set(
                      [...p, "frequency_info"],
                      freqs.filter((_, j) => j !== k),
                    )
                  }
                >
                  <Trash2 size={15} />
                </button>
              </span>
            </Row>
          );
        })}
        <Row label="">
          <button
            className="btn"
            onClick={() =>
              set(
                [...p, "frequency_info"],
                [
                  ...freqs,
                  {
                    id: freshId("fi", freqs),
                    modulation: "fm",
                    other_ensemble: false,
                    ident: sidOf(svcOpts[0]?.[0]) ?? "0x0000",
                    continuity: true,
                    frequencies: [],
                  },
                ],
              )
            }
          >
            <Plus size={15} /> Add frequencies
          </button>
        </Row>
      </Card>
      <Card title="On other muxes too (FIG 0/24)">
        {others.map((o, k) => (
          <Row
            key={k}
            label={`SId ${o.sid}`}
            hint="EIds of the other muxes, comma separated"
          >
            <span className="set-inline">
              <HexF p={[...p, "other_service", k, "sid"]} />
              <LinesF
                p={[...p, "other_service", k, "ensembles"]}
                csv
                ph="0x3002"
              />
              <button
                className="icon bad"
                title="Remove"
                onClick={() =>
                  set(
                    [...p, "other_service"],
                    others.filter((_, j) => j !== k),
                  )
                }
              >
                <Trash2 size={15} />
              </button>
            </span>
          </Row>
        ))}
        <Row label="">
          <button
            className="btn"
            onClick={() =>
              set(
                [...p, "other_service"],
                [
                  ...others,
                  { sid: sidOf(svcOpts[0]?.[0]) ?? "0x0000", ensembles: [] },
                ],
              )
            }
          >
            <Plus size={15} /> Add
          </button>
        </Row>
      </Card>
      <Row label="">
        <button
          className="btn primary"
          onClick={() => {
            const used = new Set(sets.map((x) => parseInt(String(x.lsn), 16)));
            let n = 1;
            while (used.has(n)) n++;
            const keys = new Set(sets.map((x) => x.key_service));
            const key =
              svcOpts.find(([id]) => !keys.has(id))?.[0] ??
              svcOpts[0]?.[0] ??
              "";
            set(
              [...p, "linkage_set"],
              [
                ...sets,
                {
                  lsn: `0x${n.toString(16).toUpperCase().padStart(3, "0")}`,
                  hard: true,
                  active: true,
                  international: false,
                  key_service: key,
                  link: [{ kind: "fm", id: sidOf(key) ?? "0x0000" }],
                },
              ],
            );
          }}
        >
          <Plus size={15} /> New linkage set
        </button>
      </Row>
    </>
  );
}

export function AnnouncementsPage({ mi, go }: { mi: number; go: Go }) {
  const { cfg, set } = useEd();
  const m = cfg.mux?.[mi];
  if (!m) return <Gone go={go} />;
  const p: Path = ["mux", mi];
  const anns: J[] = m.announcement ?? [];
  const svcOpts: [string, string][] = (m.service ?? []).map((s: J) => [
    s.id || s.station,
    svcLabel(cfg, s),
  ]);
  return (
    <>
      <Head
        title="Announcements"
        sub={`of ${m.label || m.id}: started and stopped on the mux page (Linking, On air now) or with the API`}
        right={
          <button className="btn" onClick={() => go(`muxes/${mi}/linking`)}>
            Back to the mux
          </button>
        }
      />
      {anns.map((a, k) => (
        <Card
          key={k}
          title={`Cluster ${a.cluster}`}
          right={
            <button
              className="icon bad"
              title="Remove"
              onClick={() =>
                set(
                  [...p, "announcement"],
                  anns.filter((_, j) => j !== k),
                )
              }
            >
              <Trash2 size={15} />
            </button>
          }
        >
          <Row label="Cluster number" hint="1..254">
            <NumF p={[...p, "announcement", k, "cluster"]} min={1} max={254} />
          </Row>
          <Row label="Announcements" wide>
            <ChipsF
              p={[...p, "announcement", k, "types"]}
              options={ANN_TYPES}
            />
          </Row>
          <Row label="Stations that take them" wide>
            <ChipsF
              p={[...p, "announcement", k, "services"]}
              options={svcOpts}
            />
          </Row>
        </Card>
      ))}
      <Row label="">
        <button
          className="btn primary"
          onClick={() =>
            set(
              [...p, "announcement"],
              [
                ...anns,
                {
                  cluster: Math.max(0, ...anns.map((a) => a.cluster ?? 0)) + 1,
                  types: ["traffic"],
                  services: [],
                },
              ],
            )
          }
        >
          <Plus size={15} /> New cluster
        </button>
      </Row>
    </>
  );
}

/* ---------- DABforge itself ---------- */

export function LoginsPage() {
  const { cfg, set } = useEd();
  const users: J[] = cfg.web?.user ?? [];
  const tokens: J[] = cfg.web?.token ?? [];
  const stations: [string, string][] = [
    ...(cfg.station ?? []).map((s: J) => [s.id, s.label] as [string, string]),
    ...(cfg.source ?? []).map((s: J) => [s.id, s.id] as [string, string]),
  ];
  const [shown, setShown] = useState<{ name: string; token: string } | null>(
    null,
  );
  return (
    <>
      <div className="set-note-line hint">
        Without logins and tokens nobody is asked to log in: keep the page on
        127.0.0.1 then.
      </div>
      <Card title="This page">
        <Row
          label="Listens on"
          hint="address and port of the web page and the API"
        >
          <TextF p={["web", "listen"]} mono ph="127.0.0.1:9090" />
        </Row>
        <Row
          label="The browser asks for the login"
          hint="HTTP Basic: nothing is served without a login, this page included. For a panel reached straight from the internet; put TLS in front where you can, without it the password crosses the network as it is."
        >
          <TogF p={["web", "basic_auth"]} />
        </Row>
      </Card>
      {users.map((u, k) => {
        const p: Path = ["web", "user", k];
        return (
          <Card
            key={k}
            title={u.name || "login"}
            right={
              <button
                className="icon bad"
                title="Remove"
                onClick={() =>
                  set(
                    ["web", "user"],
                    users.filter((_, j) => j !== k),
                  )
                }
              >
                <Trash2 size={15} />
              </button>
            }
          >
            <Row label="Name">
              <TextF p={[...p, "name"]} />
            </Row>
            <Row label="Password" hint="kept as a bcrypt hash">
              <SecretF p={[...p, "password"]} ph="new password" />
            </Row>
            <Row label="May">
              <SegF
                p={[...p, "role"]}
                options={[
                  ["admin", "everything"],
                  ["editor", "texts of stations"],
                  ["viewer", "only look"],
                ]}
                def="viewer"
              />
            </Row>
            {u.role === "editor" && (
              <Row label="Stations it may change" hint="none: all" wide>
                <ChipsF p={[...p, "sources"]} options={stations} />
              </Row>
            )}
          </Card>
        );
      })}
      <Row label="">
        <button
          className="btn primary"
          onClick={() =>
            set(
              ["web", "user"],
              [
                ...users,
                {
                  name: freshId("user", users, "name"),
                  password: "",
                  role: "viewer",
                },
              ],
            )
          }
        >
          <Plus size={15} /> New login
        </button>
      </Row>
      <Card
        title="API tokens"
        note="For a playout that pushes now playing, or scripts. Only the SHA-256 is kept: the token is shown once."
      >
        {shown && (
          <div className="set-row wide">
            <div className="banner ok">
              Token for <b>{shown.name}</b>, copy it now:{" "}
              <code className="mono">{shown.token}</code>
            </div>
          </div>
        )}
        {tokens.map((t, k) => {
          const p: Path = ["web", "token", k];
          return (
            <Row key={k} label={<TextF p={[...p, "name"]} />}>
              <span className="set-inline">
                {/* beside the controls, not under the name: the row keeps one height */}
                <span className="hint">
                  {t.sha256 === "***"
                    ? "saved"
                    : t.sha256
                      ? "new, saved with the config"
                      : "no token yet"}
                </span>
                <SelF
                  p={[...p, "role"]}
                  options={[
                    ["push", "push titles"],
                    ["viewer", "look"],
                    ["editor", "texts"],
                    ["admin", "everything"],
                  ]}
                />
                <button
                  className="btn"
                  onClick={async () => {
                    const r = await fetch("./api/token/new", {
                      method: "POST",
                    });
                    if (!r.ok) return;
                    const v = (await r.json()) as {
                      token: string;
                      sha256: string;
                    };
                    set([...p, "sha256"], v.sha256);
                    setShown({ name: t.name, token: v.token });
                  }}
                >
                  New token
                </button>
                <button
                  className="icon bad"
                  title="Remove"
                  onClick={() =>
                    set(
                      ["web", "token"],
                      tokens.filter((_, j) => j !== k),
                    )
                  }
                >
                  <Trash2 size={15} />
                </button>
              </span>
            </Row>
          );
        })}
        <Row label="">
          <button
            className="btn"
            onClick={() =>
              set(
                ["web", "token"],
                [
                  ...tokens,
                  {
                    name: freshId("token", tokens, "name"),
                    sha256: "",
                    role: "push",
                    sources: [],
                  },
                ],
              )
            }
          >
            <Plus size={15} /> Add a token
          </button>
        </Row>
      </Card>
    </>
  );
}

export function AddMux({ go }: { go: Go }) {
  const { cfg, apply } = useEd();
  return (
    <button
      className="settings-nav-item add"
      onClick={() => {
        const mi = (cfg.mux ?? []).length;
        apply((c) => void (c.mux = [...(c.mux ?? []), newMux(c.mux ?? [])]));
        go(`muxes/${mi}`);
      }}
    >
      <Plus size={14} /> Add a mux
    </button>
  );
}

/* ---------- the list of stations ---------- */

export function StationsListPage({ go, d }: { go: Go; d: Data }) {
  const { cfg, orig } = useEd();
  const [q, setQ] = useState("");
  const [where, setWhere] = useState("all");
  const own: J[] = cfg.station ?? [];
  // stations taken from partners are stations of the muxes too: listed with the others, set up
  // in Exchange (`from`: the partner; no place among the stations of the config)
  const taken: J[] = ((cfg.partner ?? []) as J[]).flatMap((p) =>
    ((p.take ?? []) as J[]).map((t) => ({ ...t, from: p.name || p.id })),
  );
  const stations: J[] = [...own, ...taken];
  const muxes: J[] = cfg.mux ?? [];
  const on = (st: J) =>
    muxes.flatMap((m, mi) =>
      (m.service ?? [])
        .filter((s: J) => (st.from ? s.take === st.id : s.station === st.id))
        .map((s: J) => ({
          m,
          mi,
          s: st.from ? { ...s, bitrate: st.bitrate } : s,
        })),
    );
  const needle = q.trim().toLowerCase();
  const rows = stations
    .map((st, i) => ({ st, i: st.from ? -1 : i, on: on(st) }))
    .filter(({ st, on }) => {
      if (
        needle &&
        ![
          st.label,
          st.short_label,
          st.id,
          st.from,
          String(st.sid ?? ""),
          ...(st.inputs ?? []),
        ].some((x) =>
          String(x ?? "")
            .toLowerCase()
            .includes(needle),
        )
      )
        return false;
      if (where === "none") return on.length === 0;
      if (where !== "all") return on.some((x) => String(x.mi) === where);
      return true;
    })
    .sort((a, b) =>
      String(a.st.label || a.st.id).localeCompare(
        String(b.st.label || b.st.id),
        undefined,
        { sensitivity: "base" },
      ),
    );
  const changed = (i: number) =>
    i >= 0 &&
    JSON.stringify(cfg.station?.[i]) !== JSON.stringify(orig?.station?.[i]);
  return (
    <>
      <Head
        title="Stations"
        sub={`${stations.length} stations${taken.length ? `, ${taken.length} of them from partners` : ""}; a mux carries a station with its own bitrate`}
        right={
          <button className="btn primary" onClick={() => go("stations/new")}>
            <Plus size={15} /> Add a station
          </button>
        }
      />
      <div className="set-filter">
        <input
          type="search"
          placeholder="Search by name, SId or stream"
          value={q}
          onChange={(e) => setQ(e.target.value)}
        />
        <select value={where} onChange={(e) => setWhere(e.target.value)}>
          <option value="all">on any mux or none</option>
          {muxes.map((m, mi) => (
            <option key={mi} value={String(mi)}>
              on {m.label || m.id}
            </option>
          ))}
          <option value="none">on no mux</option>
        </select>
      </div>
      <Card
        title={
          needle || where !== "all"
            ? `${rows.length} of ${stations.length}`
            : "All stations"
        }
      >
        {rows.length > 0 && (
          <div className="set-row wide">
            <div className="tbl-wrap">
              <table className="tbl stations-tbl">
                <thead>
                  <tr>
                    <th>Station</th>
                    <th>Level</th>
                    <th>State</th>
                    <th>Slide</th>
                    <th>On muxes</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map(({ st, i, on }) => {
                    // each mux with what it shows of the station; the level from one that has it on air
                    const live = on.map((x) => ({
                      ...x,
                      ...liveOf(cfg, d, x.m, x.s),
                    }));
                    const best =
                      live.find((x) => x.mon?.onAir && x.ls) ??
                      live.find((x) => x.mon) ??
                      live[0];
                    const ls = best?.mon?.onAir ? best.ls : undefined;
                    return (
                      <Fragment key={st.id + i}>
                      <tr
                        className={"click" + (ls?.dls ? " has-text" : "")}
                        onClick={() =>
                          go(st.from ? `exchange/${st.id}` : `stations/${i}`)
                        }
                      >
                        <td rowSpan={ls?.dls ? 2 : 1}>
                          <div className="set-name">
                            {st.label || st.id}
                            {(st.inputs ?? []).some((u: string) => isHls(u)) && (
                              <HlsPill />
                            )}
                            {st.from && (
                              <span
                                className="pill off plain"
                                title="Sent by a partner, already encoded. Set up in Exchange."
                              >
                                from {st.from}
                              </span>
                            )}
                            {changed(i) && (
                              <span className="set-dot" title="changed" />
                            )}
                          </div>
                          <div className="hint">
                            {(st.from
                              ? [
                                  st.sid,
                                  st.protocol === "mux"
                                    ? `cut from their mux at ${st.connect ?? "?"}`
                                    : st.listen
                                      ? `their encoder sends it to ${st.listen}`
                                      : `from their DABforge at ${st.connect ?? "?"}`,
                                ]
                              : [
                                  st.sid,
                                  host(st.inputs?.[0]) ?? "no stream",
                                  st.dls ? "text" : null,
                                  st.sls ? "slides" : null,
                                ]
                            )
                              .filter(Boolean)
                              .join(", ")}
                          </div>
                        </td>
                        <td>
                          {ls && <Meter level={ls.levelDb} peak={ls.peakDb} />}
                        </td>
                        <td>
                          {on.length === 0 ? (
                            <span className="hint">on no mux</span>
                          ) : !best?.mon ? (
                            <span className="hint">not watched</span>
                          ) : !best.mon.onAir ? (
                            <span className="pill bad">mux off air</span>
                          ) : !ls ? (
                            <span className="pill warn">not on air</span>
                          ) : (
                            <span
                              className={
                                "pill " +
                                (ls.state === "ok"
                                  ? "ok"
                                  : ls.state === "no_data"
                                    ? "bad"
                                    : "warn")
                              }
                            >
                              {ls.state === "ok"
                                ? "OK"
                                : ls.state === "silence"
                                  ? "silent"
                                  : ls.state === "no_data"
                                    ? "no data"
                                    : ls.state === "unstable"
                                      ? "errors"
                                      : ls.state}
                            </span>
                          )}
                        </td>
                        <td>
                          {ls?.slide && best?.mon && (
                            <Thumb
                              src={`./api/mux/${encodeURIComponent(best.mon.id)}/slide/${ls.sid.toString(16).toUpperCase().padStart(4, "0")}?t=${ls.slide.at}`}
                              caption={ls.label}
                            />
                          )}
                        </td>
                        <td>
                          {/* any number of muxes: the first few by name, the rest counted */}
                          <span className="mux-badges">
                            {live.slice(0, 4).map((x) => {
                              const tone = !x.mon
                                ? ""
                                : !x.mon.onAir || !x.ls
                                  ? " bad"
                                  : x.ls.state === "ok"
                                    ? " ok"
                                    : " warn";
                              return (
                                <span
                                  key={x.mi}
                                  className={
                                    "badge" +
                                    tone +
                                    (x.s.enabled === false ? " off" : "")
                                  }
                                  title={`${x.m.label || x.m.id}: ${x.s.bitrate ?? 96} kbps, ${x.s.protection ?? "3-A"}`}
                                >
                                  {x.m.short_label || x.m.label || x.m.id}{" "}
                                  {x.s.bitrate ?? 96}k
                                </span>
                              );
                            })}
                            {live.length > 4 && (
                              <span
                                className="badge"
                                title={live
                                  .slice(4)
                                  .map((x) => x.m.label || x.m.id)
                                  .join(", ")}
                              >
                                +{live.length - 4}
                              </span>
                            )}
                          </span>
                        </td>
                      </tr>
                      {ls?.dls && (
                        <tr
                          className="click text-line"
                          onClick={() =>
                          go(st.from ? `exchange/${st.id}` : `stations/${i}`)
                        }
                        >
                          <td colSpan={4} title={ls.dls}>
                            {ls.dls}
                          </td>
                        </tr>
                      )}
                      </Fragment>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </div>
        )}
        {rows.length === 0 && <Row label="No station matches." />}
      </Card>
    </>
  );
}
