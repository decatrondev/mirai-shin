import { useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Screen } from '@mirai-shin/ui'
import { useStore } from '../store'
import { codeText, stateText, weight } from '../text'
import { CodecHelp } from '../welcome/system'
import { Star } from '../library/Star'
import { TagField } from '../library/TagField'
import { useThumbnailOf } from '../thumbnails'
import { ApplyBar } from './ApplyBar'
import { PauseFields, PlaybackFields, usePlayback } from './Fields'
import type { Selection } from './selection'
import type { Apply } from './useApply'
import { FitImage } from '../monitors/FitImage'
import { modeOf } from '../monitors/arrange'

/** Lo más ancho que entra en la ventana angosta, y lo más alto sin comerse el panel. En `rem`. */
export const PREVIEW: [number, number] = [16.8, 12.6]

/** El fondo elegido: cómo queda en el monitor, sus datos y sus controles. «Aplicar» queda fijo al pie. */
export function Panel({ selection, onAim, applying }: { selection: Selection; onAim: (output: string | null) => void; applying: Apply }) {
  const { t } = useTranslation()
  const { item, output, number } = selection
  const playback = usePlayback()
  const preview = useRef<HTMLDivElement>(null)
  const title = item.title || item.folder
  const [error, setError] = useState<string>()

  return (
    <aside className="panel" aria-labelledby="panel-title">
      <div className="panel-body">
        <Preview selection={selection} brightness={item.kind === 'video' ? playback.value?.brightness ?? 0 : 0} ref={preview} />
        <p className="panel-caption">
          {output
            ? t('panel.preview', { number, width: output.pixel_width || output.width, height: output.pixel_height || output.height })
            : t('panel.previewNone')}
        </p>
        <State selection={selection} />
        <div className="panel-title">
          <h2 id="panel-title" className="wrap">{title}</h2>
          <Star item={item} className="star" onError={setError} />
        </div>
        {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
        <TagField key={item.folder} item={item} />
        <Facts selection={selection} />
        <PlaybackFields playback={playback} />
        <PauseFields />
      </div>
      <ApplyBar selection={selection} onAim={onAim} applying={applying} preview={preview} />
    </aside>
  )
}

function Preview({ selection: { item, output, all }, brightness, ref }: { selection: Selection; brightness: number; ref: React.Ref<HTMLDivElement> }) {
  const { t } = useTranslation()
  const { thumbnails, outputs } = useStore()
  const thumb = useThumbnailOf(thumbnails, item.folder)
  const mode = modeOf(all ? outputs.data?.items ?? [] : output ? [output] : [])
  return (
    <Screen width={output?.width || 16} height={output?.height || 9} within={PREVIEW}>
      <div className="preview" ref={ref}>
        <FitImage thumb={thumb} output={output} mode={mode} shown={output?.wallpaper === item.folder} />
        {thumb?.jpeg && brightness !== 0 && <i style={{ background: brightness < 0 ? '#000' : '#fff', opacity: Math.abs(brightness) / 100 }} />}
        {thumb?.state === 'failed' && <p>{codeText(t, 'thumbnail', thumb.problem ?? '')}</p>}
      </div>
    </Screen>
  )
}

/** Si ese fondo ya está en ese monitor y algo pasa con él, se dice aquí. */
function State({ selection: { item, output, all } }: { selection: Selection }) {
  const { t } = useTranslation()
  const { outputs, playlists } = useStore()
  const list = playlists.data?.find(l => l.id === output?.playlist)
  if (!output) return null
  if (all) return outputs.data?.items.some(o => o.playlist != null) ? <p className="panel-state" data-calm>{t('lists.willStopAll')}</p> : null
  // Aplicar otro corta la lista: se dice antes.
  const listed = list && <p className="panel-state" data-calm>{t('lists.willStop', { name: list.name })}</p>
  if (output.wallpaper !== item.folder) return listed
  if (output.copy_progress != null) return <p className="panel-state" role="status">{t('panel.copying')}</p>
  if (output.problem) return <p className="panel-state" data-bad role="status">{codeText(t, 'problem', output.problem)} <CodecHelp problem={output.problem} /></p>
  if (output.copy_problem) return <p className="panel-state" role="status">{codeText(t, 'original', output.copy_problem)} <CodecHelp problem={output.copy_problem} /></p>
  if (stateText(t, output)) return <p className="panel-state" data-calm={!output.paused || undefined} role="status">{stateText(t, output)}</p>
  return listed
}

function Facts({ selection: { item } }: { selection: Selection }) {
  const { t, i18n } = useTranslation()
  const { thumbnails, outputs, playlists } = useStore()
  const thumb = useThumbnailOf(thumbnails, item.folder)
  const screens = (outputs.data?.items ?? []).flatMap((o, n) => o.wallpaper === item.folder ? [n + 1] : [])
  // Mientras se lee el archivo no se dice «no se sabe».
  const unknown = thumb ? t('settings.unknown') : '…'
  const rows: [string, string][] = [
    [t('panel.kind'), t(`library.${item.kind === 'video' ? 'video' : 'image'}`)],
    [t('panel.resolution'), thumb?.width && thumb.height ? `${thumb.width}×${thumb.height}` : unknown],
    [t('panel.weight'), thumb?.bytes != null ? weight(thumb.bytes, i18n.language) : unknown],
    [t('panel.usedIn'), screens.length ? t('panel.usedScreens', { count: screens.length, screens: screens.join(', ') }) : t('panel.usedNone')],
  ]
  const lists = (playlists.data ?? []).filter(l => l.folders.includes(item.folder)).map(l => l.name)
  if (lists.length) rows.push([t('lists.title'), lists.join(', ')])
  return <dl className="panel-facts">{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
}
