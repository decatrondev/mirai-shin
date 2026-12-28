import { useTranslation } from 'react-i18next'
import { useStore } from '../store'
import { codeText, titleOf } from '../text'
import { useThumbnailOf } from '../thumbnails'
import type { Output, Place } from '../types'
import { arrange } from './arrange'
import { FitImage } from './FitImage'

/** Lo más que mide el dibujo, en `rem`: el monitor más alto, y todos juntos de alto y de ancho. */
const [ONE, TALL, WIDE] = [14, 21, 60]

type Props = { outputs: Output[]; aimed: Output | null | undefined; onAim: (output: string) => void }

/** Los monitores en su lugar y a escala, cada uno con su fondo. */
export function Stage({ outputs, aimed, onAim }: Props) {
  const { boxes, width, height } = arrange(outputs)
  const unit = Math.min(ONE / Math.max(...boxes.map(b => b.height)), TALL / height, WIDE / width)
  return (
    // El alto sale del relleno y no de `aspect-ratio`, que WebKitGTK calcula mal.
    <div className="stage" style={{ width: `${width * unit}rem` }}>
      <div style={{ paddingTop: `${100 * height / width}%` }}>
        {outputs.map((o, i) => (
          <Monitor
            key={o.name} output={o} number={i + 1} place={boxes[i]} width={width} height={height}
            chosen={aimed === null || aimed?.name === o.name} onAim={() => onAim(o.name)}
          />
        ))}
      </div>
    </div>
  )
}

type MonitorProps = { output: Output; number: number; place: Place; width: number; height: number; chosen: boolean; onAim: () => void }

function Monitor({ output: o, number, place, width, height, chosen, onAim }: MonitorProps) {
  const { t } = useTranslation()
  const { library, thumbnails } = useStore()
  const usable = library.data?.some(i => i.valid && i.folder === o.wallpaper)
  const thumb = useThumbnailOf(thumbnails, usable ? o.wallpaper : null)
  const label = `${t('monitors.number', { number })}: ${titleOf(library.data, o.wallpaper) ?? t('monitors.none')}`
  return (
    <button
      type="button" className="stage-screen" aria-pressed={chosen} aria-label={label} title={label} onClick={onAim}
      style={{ left: `${100 * place.x / width}%`, top: `${100 * place.y / height}%`, width: `${100 * place.width / width}%`, height: `${100 * place.height / height}%` }}
    >
      <span data-paused={o.paused ? true : undefined}>
        <FitImage thumb={thumb} output={o} mode={o.mode} shown />
        {thumb?.state === 'failed' && <small>{codeText(t, 'thumbnail', thumb.problem ?? '')}</small>}
        {!o.wallpaper && <small>{t('monitors.none')}</small>}
        <b>{number}</b>
      </span>
    </button>
  )
}
