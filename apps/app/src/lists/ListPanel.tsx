import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Screen, Segmented } from '@mirai-shin/ui'
import { Screens } from '../panel/ApplyBar'
import { PREVIEW } from '../panel/Panel'
import { useSetting } from '../panel/useSetting'
import { useStore } from '../store'
import { codeText, titleOf } from '../text'
import { useThumbnailOf } from '../thumbnails'
import type { Playlist } from '../types'
import { Dialog } from './Dialog'
import { IntervalField } from './IntervalField'
import { NameDialog } from './NameDialog'
import { SlotsField } from './SlotsField'
import { startsWith } from './slots'

/** La lista elegida: qué se ve ahora, cada cuánto cambia, en qué orden, y dónde se usa (fijo al pie). */
export function ListPanel({ list: saved }: { list: Playlist }) {
  const { t } = useTranslation()
  const { backend, library, outputs, reloadPlaylists } = useStore()
  const { value, set, error } = useSetting<Playlist>('playlists.update', saved, saved.id)
  const list = value ?? saved
  const [dialog, setDialog] = useState<'rename' | 'delete'>()
  const [aimed, aim] = useState<string | null>()

  const screens = outputs.data?.items ?? []
  const everywhere = outputs.data?.all_playlist === list.id
  // Sin elegir: donde ya se usa; si no, en todos.
  const guess = everywhere ? null : screens.find(o => o.playlist === list.id)?.name ?? (screens.length === 1 ? screens[0].name : null)
  const target = aimed === undefined || (aimed !== null && !screens.some(o => o.name === aimed)) ? guess : aimed
  const index = Math.max(0, target === null ? screens.findIndex(o => o.playlist === list.id) : screens.findIndex(o => o.name === target))
  const output = screens[index]
  const inUse = target === null ? everywhere : output?.playlist === list.id
  const usable = (folder: string) => library.data?.some(i => i.valid && i.folder === folder) ?? false
  const playable = startsWith(list, usable)
  const setMode = (mode: 'time' | 'hours') => {
    if (mode === 'time') void set({ by_hour: false })
    // La primera vez van con nombre, y todos los fondos en la primera.
    else if (list.slots?.length) void set({ by_hour: true })
    else void set({ by_hour: true, slots: [
      { id: 0, start: 6 * 60, name: t('lists.slotMorning'), folders: list.folders },
      { id: 0, start: 12 * 60, name: t('lists.slotAfternoon'), folders: [] },
      { id: 0, start: 19 * 60, name: t('lists.slotNight'), folders: [] },
    ] })
  }
  const shown = inUse ? output?.wallpaper ?? outputs.data?.all ?? null : list.shuffle ? null : playable[0] ?? null

  return (
    <aside className="panel" aria-labelledby="list-title">
      <div className="panel-body">
        <Preview folder={shown ?? playable[0] ?? null} width={output?.width} height={output?.height} />
        <p className="panel-caption">
          {inUse && shown ? t(target === null ? 'lists.nowAll' : 'lists.nowOn', { number: index + 1, title: titleOf(library.data, shown) })
            : shown ? t('lists.startsWith', { title: titleOf(library.data, shown) })
            : playable.length ? t('lists.startsAny') : t('lists.emptyTitle')}
        </p>
        <h2 id="list-title" className="wrap">{list.name}</h2>
        <Facts list={list} />
        <div className="list-actions">
          <button type="button" className="panel-reset" onClick={() => setDialog('rename')}>{t('lists.rename')}</button>
          <button type="button" className="panel-reset" onClick={() => setDialog('delete')}>{t('lists.delete')}</button>
        </div>
        {list.slots && (
          <section className="panel-group list-mode">
            <Segmented
              label={t('lists.mode')} value={list.by_hour ? 'hours' : 'time'} onChange={setMode}
              options={[{ value: 'time', label: t('lists.modeTime') }, { value: 'hours', label: t('lists.modeHours') }]}
            />
          </section>
        )}
        {list.by_hour && list.slots && <SlotsField slots={list.slots} now={list.slot_now} onChange={slots => void set({ slots })} />}
        <IntervalField inSlot={list.by_hour} value={list.every_secs} onChange={every_secs => void set({ every_secs })} />
        <section className="panel-group">
          <Segmented
            label={t('lists.order')} value={list.shuffle ? 'shuffle' : 'ordered'} onChange={v => void set({ shuffle: v === 'shuffle' })}
            options={[{ value: 'ordered', label: t('lists.ordered') }, { value: 'shuffle', label: t('lists.shuffle') }]}
          />
          <p className="muted list-order">{t(list.shuffle ? 'lists.shuffleText' : 'lists.orderedText')}</p>
        </section>
        {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      </div>
      <UseBar list={list} target={target} number={index + 1} inUse={inUse} playable={list.folders.filter(usable).length} onAim={aim} />
      {dialog === 'rename' && (
        <NameDialog
          title={t('lists.rename')} name={list.name} confirm={t('lists.save')} onClose={() => setDialog(undefined)}
          onSave={async name => { await backend.call('playlists.update', { id: list.id, name }); await reloadPlaylists() }}
        />
      )}
      {dialog === 'delete' && <DeleteDialog list={list} onClose={() => setDialog(undefined)} />}
    </aside>
  )
}

function Preview({ folder, width, height }: { folder: string | null; width?: number; height?: number }) {
  const { t } = useTranslation()
  const thumb = useThumbnailOf(useStore().thumbnails, folder)
  return (
    <Screen width={width || 16} height={height || 9} within={PREVIEW}>
      <div className="preview">
        {thumb?.jpeg && <img src={`data:image/jpeg;base64,${thumb.jpeg}`} alt="" draggable={false} />}
        {thumb?.state === 'failed' && <p>{codeText(t, 'thumbnail', thumb.problem ?? '')}</p>}
      </div>
    </Screen>
  )
}

function Facts({ list }: { list: Playlist }) {
  const { t, i18n } = useTranslation()
  const { outputs } = useStore()
  const numberOf = (name: string) => (outputs.data?.items ?? []).findIndex(o => o.name === name) + 1
  const where = list.uses.map(u => u.output === null ? t('lists.allScreens')
    : numberOf(u.output) ? t('panel.usedScreens', { count: 1, screens: numberOf(u.output) }) : t('lists.unplugged'))
  // Con varios monitores, cada uno lleva su cuenta: va el que cambia antes.
  const next = list.uses.flatMap(u => u.next_at ?? []).sort()[0]
  const rows: [string, string][] = [
    [t('settings.wallpapers'), String(list.folders.length)],
    [t('lists.usedIn'), where.length ? where.join(', ') : t('panel.usedNone')],
  ]
  if (list.uses.length) rows.push([t('lists.next'), next ? clock(next, i18n.language) : t(list.uses.some(u => u.waiting) ? 'lists.nextWaiting' : 'lists.nextNever')])
  return <dl className="panel-facts">{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
}

/** La hora; si no es hoy, también el día. */
function clock(at: string, language: string) {
  const date = new Date(at)
  const today = date.toDateString() === new Date().toDateString()
  return new Intl.DateTimeFormat(language, { hour: 'numeric', minute: '2-digit', ...(today ? {} : { weekday: 'short', day: 'numeric', month: 'short' }) }).format(date)
}

type UseBarProps = { list: Playlist; target: string | null; number: number; inUse: boolean; playable: number; onAim: (output: string | null) => void }

/** Dónde se usa. Siempre a la vista. */
function UseBar({ list, target, number, inUse, playable, onAim }: UseBarProps) {
  const { t } = useTranslation()
  const { backend, outputs, playlists, reloadPlaylists } = useStore()
  const [busy, setBusy] = useState<'use' | 'next'>()
  const [error, setError] = useState<string>()
  const screens = outputs.data?.items ?? []
  const other = target === null ? undefined : playlists.data?.find(l => l.id !== list.id && l.id === screens.find(o => o.name === target)?.playlist)
  const idle = !busy && outputs.data !== undefined && (inUse || playable > 0)

  const run = async (what: 'use' | 'next', method: string, params: unknown) => {
    if (busy) return
    setBusy(what)
    setError(undefined)
    try { await backend.call(method, params) } catch (e) { setError(String(e)) }
    await reloadPlaylists()
    setBusy(undefined)
  }
  const act = async () => {
    if (!idle) return
    if (!inUse) await run('use', 'playlists.play', { id: list.id, output: target })
    else await run('use', 'playlists.stop', target === null ? { id: list.id } : { output: target })
  }
  const canNext = list.uses.some(u => u.can_next)
  const note = playable === 0 ? t('lists.needOne') : playable === 1 ? t('lists.needTwo') : other && t('lists.otherUsed', { name: other.name })
  const text = busy === 'use' ? t('panel.applying')
    : target === null ? t(inUse ? 'lists.stopAll' : 'lists.useAll')
    : t(inUse ? 'lists.stopOn' : 'lists.useOn', { number })

  return (
    <div className="apply">
      <div className="apply-head"><b id="use-in">{t('lists.useIn')}</b></div>
      {screens.length > 0
        ? <Screens labelledBy="use-in" aimed={target} onAim={onAim} all={screens.length > 1} />
        : outputs.data && <p className="muted">{t('panel.noScreens')}</p>}
      {note && <p className="muted">{note}</p>}
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      <button type="button" className={inUse ? 'ms-ghost' : 'ms-action'} aria-disabled={!idle} onClick={() => void act()}><span role="status">{text}</span></button>
      {list.uses.length > 0 && <NextButton list={list} can={canNext} busy={busy !== undefined} onNext={() => void run('next', 'playlists.next', { id: list.id })} />}
    </div>
  )
}

/** Pasa ya al fondo siguiente. Si no hay otro, sale gris y dice por qué. `all`: el monitor sigue la lista de todos. */
export function NextButton({ list, can, busy, all, onNext }: { list: Playlist; can: boolean; busy: boolean; all?: boolean; onNext: () => void }) {
  const { t } = useTranslation()
  return (
    <>
      <button type="button" className="ms-ghost" aria-disabled={busy || !can} aria-describedby={can ? undefined : 'no-next'} onClick={() => { if (can && !busy) onNext() }}>
        {t(all ? 'lists.nextNowAll' : 'lists.nextNow')}
      </button>
      {!can && <p id="no-next" className="muted">{t(list.by_hour ? 'lists.noNextSlot' : 'lists.noNext')}</p>}
    </>
  )
}

function DeleteDialog({ list, onClose }: { list: Playlist; onClose: () => void }) {
  const { t } = useTranslation()
  const { backend, reloadPlaylists } = useStore()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const remove = async () => {
    setBusy(true)
    setError(undefined)
    try {
      await backend.call('playlists.delete', { id: list.id })
      onClose()
      await reloadPlaylists()
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }
  return (
    <Dialog title={t('lists.deleteTitle', { name: list.name })} busy={busy} onClose={onClose}>
      <p>{t('lists.deleteText')}</p>
      {list.uses.length > 0 && <p>{t('lists.deleteUsed')}</p>}
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      <div className="dialog-actions">
        <button type="button" className="ms-ghost" autoFocus disabled={busy} onClick={onClose}>{t('remove.cancel')}</button>
        <button type="button" className="ms-danger" disabled={busy} onClick={() => void remove()}>{t('lists.delete')}</button>
      </div>
    </Dialog>
  )
}
