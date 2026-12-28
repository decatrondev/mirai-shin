import { useTranslation } from 'react-i18next'
import { Notice, Screen } from '@mirai-shin/ui'
import { DaemonGate, LoadError, SurfaceNote } from '../DaemonGate'
import { useStore } from '../store'
import { codeText, titleOf } from '../text'
import type { Output } from '../types'

export function Monitors() {
  const { t } = useTranslation()
  return (
    <>
      <h1>{t('monitors.title')}</h1>
      <DaemonGate><Loaded /></DaemonGate>
    </>
  )
}

function Loaded() {
  const { t } = useTranslation()
  const { outputs, library, reload } = useStore()
  if (!outputs.data) return outputs.error ? <LoadError code={outputs.error} onRetry={reload} /> : null
  const { items, surface_available } = outputs.data
  return (
    <>
      <SurfaceNote />
      {items.length === 0 && surface_available && <Notice title={t('monitors.noneTitle')} live><p>{t('monitors.noneText')}</p></Notice>}
      {items.map((o, i) => o.problem && (
        <div className="note" role="status" key={o.name}>
          <b>{t('monitors.problemTitle', { number: i + 1, title: titleOf(library.data, o.wallpaper) })}</b>
          <p>{codeText(t, 'problem', o.problem)}</p>
        </div>
      ))}
      <ul className="screens">{items.map((o, i) => <Monitor key={o.name} output={o} number={i + 1} />)}</ul>
    </>
  )
}

function Monitor({ output: o, number }: { output: Output; number: number }) {
  const { t } = useTranslation()
  const { library, playlists } = useStore()
  const list = playlists.data?.find(l => l.id === o.playlist)
  const title = titleOf(library.data, o.wallpaper)
  const note = o.copy_progress != null ? t('monitors.copying', { percent: o.copy_progress })
    : o.problem ? t('monitors.problem')
    : o.paused ? t('monitors.paused', { reason: codeText(t, 'pause', o.paused) }) : null
  return (
    <li>
      <Screen width={o.width} height={o.height} off={!o.wallpaper}>{title ?? t('monitors.none')}</Screen>
      <b>{t('monitors.number', { number })}</b>
      {/* Windows los llama «\\.\DISPLAY1». */}
      <span>{o.description || o.name.replace('\\\\.\\', '')}</span>
      <span>{t('monitors.size', { width: o.pixel_width || o.width, height: o.pixel_height || o.height, scale: o.scale_percent })}</span>
      {list && <span>{t('lists.inMonitor', { name: list.name })}</span>}
      {/* El renglón está siempre: así los monitores quedan parados a la misma altura. */}
      <span className={o.problem ? 'is-bad' : 'is-warn'}>{note ?? '\u00a0'}</span>
    </li>
  )
}
