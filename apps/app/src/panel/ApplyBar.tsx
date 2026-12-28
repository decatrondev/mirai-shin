import { useId, useRef, useState, type RefObject } from 'react'
import { useTranslation } from 'react-i18next'
import { useStore } from '../store'
import { codeText, titleOf } from '../text'
import { useThumbnailOf } from '../thumbnails'
import { FitImage } from '../monitors/FitImage'
import { modeOf } from '../monitors/arrange'
import type { Output } from '../types'
import type { Selection } from './selection'
import { AddToList } from '../lists/AddToList'

/** Alto en `rem` del monitor más alto; los demás salen a escala. */
const TALL = 3.4

type Props = { selection: Selection; onAim: (output: string | null) => void; preview: RefObject<HTMLDivElement | null> }

/** A qué monitor va, y el botón. Siempre a la vista. */
export function ApplyBar({ selection: { item, output, all, number }, onAim, preview }: Props) {
  const { t } = useTranslation()
  const { backend, outputs, thumbnails, reloadOutputs } = useStore()
  const [busy, setBusy] = useState(false)
  // El error es de ese fondo en ese monitor: al elegir otro, no se muestra.
  const [failed, setFailed] = useState<{ key: string; code: string }>()
  const [adding, setAdding] = useState(false)
  const row = useRef<HTMLDivElement>(null)
  const screens = outputs.data?.items ?? []
  const key = `${item.folder}\n${all ? '' : output?.name ?? ''}`

  // Los monitores que cambiarían.
  const targets = all ? screens : output ? [output] : []
  const everywhere = all || !output
  const here = targets.every(o => o.wallpaper === item.folder) && (!everywhere || outputs.data?.all === item.folder)
  const copying = here ? targets.find(o => o.copy_progress != null)?.copy_progress : undefined
  // Si lo puso una lista, aplicarlo lo deja fijo.
  const listed = targets.some(o => o.playlist != null) || (everywhere && outputs.data?.all_playlist != null)
  const done = here && !targets.some(o => o.problem) && !listed
  const idle = !busy && !done && outputs.data !== undefined
  const text = busy ? t('panel.applying')
    : copying != null ? t('monitors.copying', { percent: copying })
    : done ? t(all ? 'panel.appliedAll' : output ? 'panel.applied' : 'panel.appliedNone', { number })
    : here && !listed ? t('error.retry') : t(all ? 'panel.applyAll' : 'panel.apply')

  const apply = async () => {
    if (!idle) return
    setBusy(true)
    setFailed(undefined)
    try {
      await backend.call('wallpaper.set', { folder: item.folder, output: everywhere ? undefined : output.name, mode: modeOf(targets) })
      const target = row.current?.querySelector('input:checked + *')
      if (preview.current && target) fly(preview.current, target, thumbnails.get(item.folder)?.jpeg)
    } catch (e) {
      setFailed({ key, code: String(e) })
    }
    // Sin escritorio donde mostrarlo no hay aviso: se pide. El botón espera a saber cómo quedó.
    await reloadOutputs()
    setBusy(false)
  }

  return (
    <div className="apply">
      <div className="apply-head">
        <b id="apply-in">{t('panel.applyIn')}</b>
        {output && !all && <span>{t('monitors.number', { number })}{output.description && `, ${output.description}`}</span>}
      </div>
      {screens.length > 0
        ? <Screens labelledBy="apply-in" aimed={all ? null : output?.name} onAim={onAim} all={screens.length > 1} ref={row} />
        : outputs.data && <p className="muted">{t('panel.noScreens')}</p>}
      {failed?.key === key && <p className="is-bad" role="alert">{codeText(t, 'error', failed.code)}</p>}
      {/* `aria-disabled` y no `disabled`: así el foco no se pierde al aplicar. */}
      <button type="button" className="ms-action" aria-disabled={!idle} onClick={() => void apply()}><span role="status">{text}</span></button>
      <button type="button" className="ms-ghost" onClick={() => setAdding(true)}>{t('lists.addTo')}</button>
      {adding && <AddToList item={item} onClose={() => setAdding(false)} />}
    </div>
  )
}

type ScreensProps = {
  labelledBy: string
  /** El monitor elegido; `null` = todos. */
  aimed: string | null | undefined
  onAim: (output: string | null) => void
  /** Se puede elegir «todos». */
  all?: boolean
  ref?: RefObject<HTMLDivElement | null>
}

/** Los monitores, dibujados a escala, para elegir uno. */
export function Screens({ labelledBy, aimed, onAim, all, ref }: ScreensProps) {
  const { t } = useTranslation()
  const { outputs } = useStore()
  const name = useId()
  const screens = outputs.data?.items ?? []
  const tallest = Math.max(...screens.map(o => o.height), 1)
  return (
    <div className="apply-screens" role="radiogroup" aria-labelledby={labelledBy} ref={ref}>
      {all && (
        <label>
          <input type="radio" name={name} checked={aimed === null} onChange={() => onAim(null)} />
          <span className="mini-all">{t('lists.all')}</span>
        </label>
      )}
      {screens.map((o, i) => (
        <Mini key={o.name} name={name} output={o} number={i + 1} height={TALL * o.height / tallest} checked={o.name === aimed} onAim={() => onAim(o.name)} />
      ))}
    </div>
  )
}

function Mini({ name, output: o, number, height, checked, onAim }: { name: string; output: Output; number: number; height: number; checked: boolean; onAim: () => void }) {
  const { t } = useTranslation()
  const { library, thumbnails } = useStore()
  const usable = library.data?.some(i => i.valid && i.folder === o.wallpaper)
  const thumb = useThumbnailOf(thumbnails, usable ? o.wallpaper : null)
  const title = titleOf(library.data, o.wallpaper) ?? t('monitors.none')
  const label = `${t('monitors.number', { number })}: ${title}${o.paused ? `. ${t('monitors.paused', { reason: codeText(t, 'pause', o.paused) })}` : ''}`
  return (
    <label title={label}>
      <input type="radio" name={name} checked={checked} onChange={onAim} aria-label={label} />
      <span className="mini" data-paused={o.paused ? true : undefined} style={{ width: `${height * o.width / o.height}rem`, height: `${height}rem` }}>
        <FitImage thumb={thumb} output={o} mode={o.mode} shown />
        <b>{number}</b>
      </span>
    </label>
  )
}

/** El fondo «viaja» de la vista previa al monitor: así se ve que pasó (DISENO.md §6). */
function fly(from: Element, to: Element, jpeg?: string | null) {
  if (!jpeg || matchMedia('(prefers-reduced-motion: reduce)').matches) return
  const [a, b] = [from.getBoundingClientRect(), to.getBoundingClientRect()]
  const img = new Image()
  img.src = `data:image/jpeg;base64,${jpeg}`
  img.alt = ''
  img.className = 'fly'
  Object.assign(img.style, { left: `${a.left}px`, top: `${a.top}px`, width: `${a.width}px`, height: `${a.height}px` })
  document.body.append(img)
  img.animate(
    [{ transform: 'none' }, { transform: `translate(${b.left - a.left}px, ${b.top - a.top}px) scale(${b.width / a.width}, ${b.height / a.height})`, opacity: .7 }],
    { duration: 480, easing: 'cubic-bezier(.3, .7, .2, 1)' },
  ).finished.finally(() => img.remove())
}
