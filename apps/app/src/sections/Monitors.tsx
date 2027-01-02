import { useTranslation } from 'react-i18next'
import { Notice } from '@mirai-shin/ui'
import { DaemonGate, LoadError, SurfaceNote } from '../DaemonGate'
import { arrange } from '../monitors/arrange'
import { Stage } from '../monitors/Stage'
import { useStore } from '../store'
import { CodecHelp } from '../welcome/system'
import { codeText, nameOf, shownText, stateText, titleOf } from '../text'
import type { Output } from '../types'

/** `aimed`: el monitor elegido; `null` = todos. */
type Props = { aimed: Output | null | undefined; onAim: (output: string | null) => void }

export function Monitors(props: Props) {
  return <DaemonGate><Loaded {...props} /></DaemonGate>
}

function Loaded({ aimed, onAim }: Props) {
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
          <CodecHelp problem={o.problem} />
        </div>
      ))}
      {items.map((o, i) => o.copy_problem && !o.problem && (
        <div className="note" role="status" key={o.name}>
          <b>{t('monitors.originalTitle', { number: i + 1, title: titleOf(library.data, o.wallpaper) })}</b>
          <p>{codeText(t, 'original', o.copy_problem)}</p>
          <CodecHelp problem={o.copy_problem} />
        </div>
      ))}
      {items.length > 0 && <Stage outputs={items} aimed={aimed} onAim={onAim} />}
      {!arrange(items).real && <p className="muted stage-note">{t('monitors.inRow')}</p>}
      {items.length > 0 && (
        <div className="screen-list" role="radiogroup" aria-label={t('monitors.title')}>
          {items.length > 1 && <All items={items} chosen={aimed === null} onAim={() => onAim(null)} />}
          {items.map((o, i) => <Row key={o.name} output={o} number={i + 1} chosen={aimed?.name === o.name} onAim={() => onAim(o.name)} />)}
        </div>
      )}
    </>
  )
}

function All({ items, chosen, onAim }: { items: Output[]; chosen: boolean; onAim: () => void }) {
  const { t } = useTranslation()
  const { library, playlists } = useStore()
  const [first] = items
  const same = items.every(o => o.wallpaper === first.wallpaper && !o.released === !first.released)
  const list = items.every(o => o.playlist === first.playlist) ? playlists.data?.find(l => l.id === first.playlist) : undefined
  const shows = !same ? t('monitors.different') : shownText(t, library.data, first)
  return (
    <label>
      <input type="radio" name="monitor" checked={chosen} onChange={onAim} />
      <b>{t('monitors.all')}</b>
      <span>{same && first.wallpaper ? t('monitors.same', { title: shows }) : shows}</span>
      <span>{list && t('lists.inMonitor', { name: list.name })}</span>
    </label>
  )
}

function Row({ output: o, number, chosen, onAim }: { output: Output; number: number; chosen: boolean; onAim: () => void }) {
  const { t } = useTranslation()
  const { library, playlists } = useStore()
  const list = playlists.data?.find(l => l.id === o.playlist)
  const note = o.copy_progress != null ? t('monitors.copying', { percent: o.copy_progress })
    : o.problem ? t('monitors.problem')
    : stateText(t, o)
  return (
    <label>
      <input type="radio" name="monitor" checked={chosen} onChange={onAim} />
      <b>{t('monitors.number', { number })}<small>{o.description || nameOf(o)}</small></b>
      <span>{shownText(t, library.data, o)}</span>
      {note ? <span className={o.problem ? 'is-bad' : 'is-warn'}>{note}</span> : <span>{list && t('lists.inMonitor', { name: list.name })}</span>}
    </label>
  )
}
