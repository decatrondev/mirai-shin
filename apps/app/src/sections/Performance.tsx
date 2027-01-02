import { useEffect, useSyncExternalStore, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { DaemonGate, SurfaceNote } from '../DaemonGate'
import { Chart } from '../performance/Chart'
import { drawer, ENOUGH_MS, GAP_MS, KEEP_MS, videosOf, type Sample, type UsageHistory } from '../performance/history'
import { useStore } from '../store'
import { codeText, duration, nameOf, shownText, stateText, usageText } from '../text'
import type { Output, Outputs, Usage } from '../types'

const MB = 1048576

export function Performance() {
  return <DaemonGate><Loaded /></DaemonGate>
}

function Loaded() {
  const { usage, outputs, reloadOutputs } = useStore()
  useSyncExternalStore(usage.subscribe, usage.snapshot)
  // Al abrir, y al volver después de un rato sin medir (minimizada, equipo suspendido), los tiempos se piden de nuevo.
  const [before, last] = usage.samples.slice(-2)
  const back = last && before && last.at - before.at > GAP_MS ? last.at : 0
  useEffect(() => { void reloadOutputs() }, [reloadOutputs, back])
  return (
    <>
      <SurfaceNote />
      <Now history={usage} />
      {outputs.data && <Screens outputs={outputs.data} />}
      {outputs.data && <Saved outputs={outputs.data} history={usage} />}
    </>
  )
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return <section className="group"><h2>{title}</h2>{children}</section>
}

/** Lo que gasta ahora y los últimos minutos, con lo que cuenta cada cifra. */
function Now({ history }: { history: UsageHistory }) {
  const { t, i18n } = useTranslation()
  const { now, samples } = history
  if (now === 'unavailable') return <Group title={t('performance.now')}><p className="muted">{t('usage.old')}</p></Group>
  const stats = typeof now === 'object' ? now : samples.at(-1)?.stats
  if (!stats) return <Group title={t('performance.now')}><p className="muted" role="status">{t('usage.waiting')}</p></Group>
  const { service, desktop } = stats
  const noGpu = service.gpu === null || (desktop && !desktop.problem && desktop.usage.gpu === null)
  const passed = samples.length ? samples[samples.length - 1].at - samples[0].at : 0
  const gaps = samples.some((s, i) => i > 0 && s.at - samples[i - 1].at > GAP_MS)
  return (
    <Group title={t('performance.now')}>
      <Figures name={desktop ? t('usage.service') : undefined} usage={service} samples={samples} of={s => s.stats.service} />
      {desktop && !desktop.problem && <Figures name={t('usage.plasma')} usage={desktop.usage} samples={samples} of={s => s.stats.desktop?.usage ?? null} />}
      {desktop?.problem && <p className="muted">{t([`usage.problem.${desktop.problem}`, 'usage.problem.other'], { code: desktop.problem })}</p>}
      <div className="usage-notes">
        {passed < KEEP_MS - 10_000 && <p className="muted">{t('performance.measuring', { time: duration(i18n.language, passed) })}</p>}
        {gaps && <p className="muted">{t('performance.gap')}</p>}
        <p className="muted">{t('usage.what')}</p>
        {desktop && !desktop.problem && <p className="muted">{t('usage.plasmaWhat')}</p>}
        {noGpu && <p className="muted">{t('usage.noGpu')}</p>}
        <p className="muted">{t('usage.when')}</p>
      </div>
    </Group>
  )
}

const KINDS = ['cpu', 'gpu', 'memory'] as const

function Figures({ name, usage, samples, of }: { name?: string; usage: Usage; samples: Sample[]; of: (s: Sample) => Usage | null }) {
  const { t, i18n } = useTranslation()
  const now = usageText(t, i18n.language, usage)
  return (
    <div className="usage-set">
      {name && <h3>{name}</h3>}
      <div className="usage-figures">
        {KINDS.map(k => {
          const values = samples.map(s => of(s)?.[k] ?? null).filter(v => v !== null)
          const read = (n: number) => usageText(t, i18n.language, { cpu: null, gpu: null, memory: null, [k]: n })[k]
          const summary = values.length ? t('performance.summary', { average: read(values.reduce((a, b) => a + b, 0) / values.length), most: read(Math.max(...values)) }) : ''
          return (
            <div key={k}>
              <p className="usage-figure"><span>{t(`usage.${k}`)}</span> <b>{now[k]}</b></p>
              {values.length > 0 && <>
                <Chart samples={samples} pick={s => of(s)?.[k] ?? null} floor={k === 'memory' ? 50 * MB : 5} label={`${t(`usage.${k}`)}. ${summary}`} />
                <p className="muted">{summary}</p>
              </>}
            </div>
          )
        })}
      </div>
    </div>
  )
}

/** Cuánto pasó desde que llegó lo de los monitores. */
const sinceLoad = (outputs: Outputs) => Math.max(0, Date.now() - (outputs.at ?? Date.now()))

function Screens({ outputs }: { outputs: Outputs }) {
  const { t, i18n } = useTranslation()
  const { library } = useStore()
  if (!outputs.items.length) return null
  const state = (o: Output) => {
    if (!o.wallpaper) return null
    if (o.copy_progress != null) return t('monitors.copying', { percent: o.copy_progress })
    if (o.problem) return codeText(t, 'problem', o.problem)
    if (o.paused) {
      const ms = outputs.pauses?.items.find(p => p.output === o.name)?.now_ms
      if (ms == null) return stateText(t, o)
      const reason = o.paused === 'app' && o.paused_app ? t('pause.app', { app: o.paused_app }) : codeText(t, 'pause', o.paused)
      return t('performance.pausedFor', { time: duration(i18n.language, ms + sinceLoad(outputs)), reason })
    }
    if (o.pause_unsupported) return t('performance.unsupported')
    return stateText(t, o) ?? (o.video === undefined ? null : t(o.video ? 'performance.playing' : 'performance.still'))
  }
  const problem = outputs.items.map(o => o.pause_time_problem).find(Boolean)
  return (
    <Group title={t('performance.screens')}>
      <ul className="usage-screens">
        {outputs.items.map((o, i) => (
          <li key={o.name}>
            <b>{t('monitors.number', { number: i + 1 })}<small>{o.description || nameOf(o)}</small></b>
            <span>{shownText(t, library.data, o)}</span>
            <span className={o.problem ? 'is-bad' : o.paused ? 'is-warn' : undefined}>{state(o)}</span>
          </li>
        ))}
      </ul>
      {problem && <p className="muted">{t([`performance.problem.${problem}`, 'performance.problem.other'], { code: problem })}</p>}
    </Group>
  )
}

/** Cuánto estuvo en pausa cada monitor, y qué se midió en marcha y en pausa. */
function Saved({ outputs, history }: { outputs: Outputs; history: UsageHistory }) {
  const { t, i18n } = useTranslation()
  const { pauses, items } = outputs
  const time = (ms: number) => duration(i18n.language, ms)
  const later = sinceLoad(outputs)
  const rows = (pauses?.items ?? []).map(p => {
    const index = items.findIndex(o => o.name === p.output)
    // La de ahora siguió sumando desde que llegó el dato.
    const now = p.now_ms != null ? items[index]?.paused : null
    const reasons = p.reasons.map(r => ({ ...r, ms: r.ms + (r.reason === now ? later : 0) })).sort((a, b) => b.ms - a.ms)
    return { name: index < 0 ? t('performance.gone', { name: nameOf({ name: p.output }) }) : t('monitors.number', { number: index + 1 }), index, reasons, total: reasons.reduce((n, r) => n + r.ms, 0) }
  }).filter(r => r.total >= 1000).sort((a, b) => (a.index < 0 ? 99 : a.index) - (b.index < 0 ? 99 : b.index))
  const reason = (code: string) => code === 'app' ? t('performance.byRule') : codeText(t, 'pause', code)
  return (
    <Group title={t('performance.saved')}>
      {!pauses ? <p className="muted">{t('performance.old')}</p> : <>
        <p className="muted">{t('performance.since', { time: time(pauses.since_ms + later) })}</p>
        {rows.length === 0 ? <p>{t('performance.noPauses')}</p> : (
          <ul className="usage-saved">
            {rows.map(r => (
              <li key={r.name}>
                <b>{r.name}</b> <b>{time(r.total)}</b>
                <span>{r.reasons.filter(x => x.ms >= 1000).map(x => t('performance.reason', { reason: reason(x.reason), time: time(x.ms) })).join('; ')}</span>
              </li>
            ))}
          </ul>
        )}
      </>}
      <Compare outputs={outputs} history={history} />
    </Group>
  )
}

function Compare({ outputs, history }: { outputs: Outputs; history: UsageHistory }) {
  const { t, i18n } = useTranslation()
  const last = history.samples.at(-1)?.stats
  const kde = !!last?.desktop
  const videos = videosOf(outputs.items)
  const playing = history.average('playing'), paused = history.average('paused')
  const told = () => {
    if (!last) return [t(history.now === 'unavailable' ? 'usage.old' : 'usage.waiting')]
    if (!drawer(last)) return [t('performance.noCompare')]
    if (!videos.length) return [t('performance.noVideos')]
    if (videos.some(o => o.pause_time_problem)) return [t('performance.noCompareYet')]
    const texts = []
    // Lo que falta va con lo que hay que hacer: con un solo monitor no se junta sin ayuda.
    if (paused.ms < ENOUGH_MS) texts.push(t('performance.needPaused'))
    if (playing.ms < ENOUGH_MS) texts.push(t('performance.needPlaying'))
    return texts
  }
  const missing = told()
  const row = (name: string, a: typeof playing) => {
    const text = usageText(t, i18n.language, { ...a, memory: null })
    return <tr><th scope="row">{name}</th><td>{text.cpu}</td><td>{text.gpu}</td></tr>
  }
  return (
    <div className="usage-compare">
      <h3>{t('performance.compare')}</h3>
      {missing.length ? missing.map(m => <p key={m}>{m}</p>) : <>
        <table className="usage-table">
          <thead><tr><td /><th scope="col">{t('usage.cpu')}</th><th scope="col">{t('usage.gpu')}</th></tr></thead>
          <tbody>{row(t('performance.rowPlaying'), playing)}{row(t('performance.rowPaused'), paused)}</tbody>
        </table>
        <p className="muted">{t(kde ? 'performance.compareKde' : 'performance.compareWhat')}</p>
      </>}
    </div>
  )
}
