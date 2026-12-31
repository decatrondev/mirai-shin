import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Segmented } from '@mirai-shin/ui'
import { useStore } from '../store'
import { codeText, nameOf, shownText, stateText, titleOf } from '../text'
import type { Mode, Output } from '../types'
import { NextButton } from '../lists/ListPanel'

const MODES: Mode[] = ['fill', 'fit', 'stretch', 'center']

/** El monitor elegido (`null` = todos): qué muestra, cómo se acomoda, y lo que se puede hacer. */
export function MonitorPanel({ aimed, onChange }: { aimed: Output | null; onChange: () => void }) {
  const { t, i18n } = useTranslation()
  const { backend, outputs, library, playlists, reloadPlaylists } = useStore()
  const [busy, setBusy] = useState<string>()
  // El error es de ese monitor: al elegir otro, no se muestra.
  const [failed, setFailed] = useState<{ on: string; code: string }>()
  const screens = outputs.data?.items ?? []
  const targets = aimed ? [aimed] : screens
  const key = aimed?.name ?? ''
  const number = screens.findIndex(o => o.name === aimed?.name) + 1

  const same = <T,>(of: (o: Output) => T) => targets.every(o => of(o) === of(targets[0]))
  const any = targets.some(o => o.wallpaper)
  const wallpaper = same(o => o.wallpaper) ? targets[0]?.wallpaper : null
  const list = same(o => o.playlist) ? playlists.data?.find(l => l.id === targets[0]?.playlist) : undefined
  const mode = same(o => o.mode) ? targets[0]?.mode ?? undefined : undefined
  // La lista de todos lleva un solo encuadre: en uno no se puede cambiar aparte.
  const shared = aimed != null && aimed.playlist != null && aimed.playlist === outputs.data?.all_playlist
    && !list?.uses.some(u => u.output === aimed.name)

  // La lista que cambia este monitor: la suya, o la de todos, que avanza en todos los que la siguen.
  const use = aimed && list?.uses.find(u => u.output === (shared ? null : aimed.name))
  const together = shared && screens.filter(o => o.playlist === aimed.playlist && !list?.uses.some(u => u.output === o.name)).length > 1

  const run = async (what: string, method: string, params: unknown) => {
    if (busy) return
    setBusy(what)
    setFailed(undefined)
    try { await backend.call(method, params) } catch (e) { setFailed({ on: key, code: String(e) }) }
    await reloadPlaylists()
    setBusy(undefined)
  }
  const toAll = () => list
    ? run('all', 'playlists.play', { id: list.id, mode })
    : run('all', 'wallpaper.set', { folder: aimed?.wallpaper, mode })
  // Ya es el de todos, y todos lo muestran.
  const everywhere = aimed != null && outputs.data?.all === aimed.wallpaper
    && screens.every(o => o.wallpaper === aimed.wallpaper && o.playlist === aimed.playlist && o.mode === aimed.mode)

  // Pusieron otro fondo desde el escritorio: a qué se puede volver.
  const back = aimed?.released
  const backList = playlists.data?.find(l => l.id === back?.playlist)
  const backTo = backList?.name ?? titleOf(library.data, back?.wallpaper ?? null)

  const rows: [string, string][] = [
    [t('monitors.wallpaper'), !any ? targets[0] && targets.every(o => o.released) ? shownText(t, library.data, targets[0]) : t('monitors.none') : wallpaper ? titleOf(library.data, wallpaper) ?? wallpaper : t('monitors.different')],
  ]
  if (list) rows.push([t('monitors.list'), list.name])
  if (aimed) {
    rows.push(
      [t('panel.resolution'), `${aimed.pixel_width || aimed.width}×${aimed.pixel_height || aimed.height}`],
      [t('monitors.scale'), new Intl.NumberFormat(i18n.language, { style: 'percent' }).format(aimed.scale_percent / 100)],
      [t('monitors.port'), nameOf(aimed)],
    )
  }
  return (
    <aside className="panel" aria-labelledby="monitor-title">
      <div className="panel-body">
        <h2 id="monitor-title">{aimed ? t('monitors.number', { number }) : t('monitors.all')}</h2>
        {aimed?.description && aimed.description !== nameOf(aimed) && <p className="monitor-model">{aimed.description}</p>}
        {aimed && stateText(t, aimed) && <p className="panel-state" data-calm={!aimed.paused || undefined} role="status">{stateText(t, aimed)}</p>}
        {back && <p className="panel-state" data-calm>{t('monitors.releasedText')}</p>}
        <dl className="panel-facts">{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
        {any && (
          <div className="list-actions">
            <button type="button" className="panel-reset" aria-disabled={busy !== undefined} onClick={() => void run('clear', 'wallpaper.clear', { output: aimed?.name })}>
              {t(aimed ? 'monitors.clear' : 'monitors.clearAll')}
            </button>
          </div>
        )}
        {any && (
          <section className="panel-group monitor-fit">
            <Segmented
              label={t('monitors.fit')} value={mode} onChange={m => void run('mode', 'wallpaper.mode', { mode: m, output: aimed?.name })}
              options={MODES.map(m => ({ value: m, label: t(`monitors.fit_${m}`) }))}
            />
            <p className="muted list-order">{t(mode ? `monitors.fitText_${mode}` : 'monitors.fitMixed')}</p>
            {mode === 'center' && aimed?.copy && <p className="muted list-order">{t('monitors.fitCopy', { size: aimed.copy.replace('x', '×') })}</p>}
            {shared && <p className="muted list-order">{t('monitors.fitShared')}</p>}
          </section>
        )}
      </div>
      <div className="apply">
        {failed?.on === key && <p className="is-bad" role="alert">{codeText(t, 'error', failed.code)}</p>}
        {backTo && (
          <button type="button" className="ms-action" aria-disabled={busy !== undefined} onClick={() => void run('back', 'wallpaper.restore', { output: aimed?.name })}>
            {busy === 'back' ? t('panel.applying') : t(backList ? 'monitors.backToList' : 'monitors.back', { title: backTo })}
          </button>
        )}
        <button type="button" className={backTo ? 'ms-ghost' : 'ms-action'} onClick={onChange}>{t(!any ? 'monitors.choose' : aimed ? 'monitors.change' : 'monitors.changeAll')}</button>
        {aimed && list && use && (
          <NextButton list={list} can={use.can_next ?? false} busy={busy !== undefined} all={together} onNext={() => void run('next', 'playlists.next', { output: aimed.name })} />
        )}
        {aimed && any && screens.length > 1 && !everywhere && (
          <button type="button" className="ms-ghost" aria-disabled={busy !== undefined} onClick={() => void toAll()}>
            {busy === 'all' ? t('panel.applying') : t(list ? 'monitors.listToAll' : 'monitors.toAll')}
          </button>
        )}
      </div>
    </aside>
  )
}
