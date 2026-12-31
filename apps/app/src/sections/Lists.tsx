import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Notice } from '@mirai-shin/ui'
import { DaemonGate, LoadError, SurfaceNote } from '../DaemonGate'
import { NameDialog } from '../lists/NameDialog'
import { PickDialog } from '../lists/PickDialog'
import { moved, useSort } from '../lists/useSort'
import { useSetting } from '../panel/useSetting'
import { useStore } from '../store'
import { codeText } from '../text'
import { useThumbnail } from '../thumbnails'
import type { Playlist, Slot } from '../types'
import { slotName, spanText } from '../lists/slots'

type Props = { list?: Playlist; onPick: (id: number) => void; onLibrary: () => void }

export function Lists(props: Props) {
  return <DaemonGate><Loaded {...props} /></DaemonGate>
}

function Loaded({ list, onPick, onLibrary }: Props) {
  const { t } = useTranslation()
  const { backend, playlists, library, reload, reloadPlaylists } = useStore()
  const [naming, setNaming] = useState(false)
  if (!playlists.data) return playlists.error ? <LoadError code={playlists.error} onRetry={reload} /> : null

  const dialog = naming && (
    <NameDialog
      title={t('lists.new')} confirm={t('lists.create')} onClose={() => setNaming(false)}
      onSave={async name => {
        const made = await backend.call<Playlist>('playlists.create', { name })
        await reloadPlaylists()
        onPick(made.id)
      }}
    />
  )
  if (!list) {
    const empty = library.data?.length === 0
    return (
      <>
        <Notice
          title={t('lists.noneTitle')}
          actions={empty
            ? <button type="button" className="ms-action" onClick={onLibrary}>{t('explore.go')}</button>
            : <button type="button" className="ms-action" onClick={() => setNaming(true)}>{t('lists.new')}</button>}
        >
          <p>{t('lists.noneText')}</p>
          {empty && <p>{t('lists.noneLibrary')}</p>}
        </Notice>
        {dialog}
      </>
    )
  }
  return (
    <>
      <SurfaceNote />
      <div className="library-bar">
        <div className="filters" role="group" aria-label={t('lists.title')}>
          {playlists.data.map(l => (
            <button key={l.id} type="button" title={l.name} aria-pressed={l.id === list.id} data-used={l.uses.length > 0 || undefined} onClick={() => onPick(l.id)}>
              <span>{l.name}</span> <small>{l.folders.length}</small>
            </button>
          ))}
        </div>
        <button type="button" className="ms-ghost" onClick={() => setNaming(true)}>{t('lists.new')}</button>
      </div>
      <Items key={list.id} list={list} />
      {dialog}
    </>
  )
}

function Items({ list: saved }: { list: Playlist }) {
  const { t } = useTranslation()
  const { value, set, error } = useSetting<Playlist>('playlists.update', saved, saved.id)
  const list = value ?? saved
  const [picking, setPicking] = useState(false)

  if (list.by_hour && list.slots) return <Slots list={list} slots={list.slots} error={error} onChange={slots => void set({ slots })} />
  const add = <button type="button" className="ms-ghost" onClick={() => setPicking(true)}>{t('lists.pick')}</button>
  const dialog = picking && <PickDialog list={list} onClose={() => setPicking(false)} />
  if (list.folders.length === 0) {
    return (
      <>
        <Notice title={t('lists.emptyTitle')} actions={<button type="button" className="ms-action" onClick={() => setPicking(true)}>{t('lists.pick')}</button>}>
          <p>{t('lists.emptyText')}</p>
        </Notice>
        {dialog}
      </>
    )
  }
  return (
    <>
      <div className="list-head"><p className="muted">{t(list.shuffle ? 'lists.gridShuffle' : 'lists.gridOrdered')}</p>{add}</div>
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      <Grid list={list} label={list.name} folders={list.folders} marked onChange={folders => void set({ folders })} />
      {dialog}
    </>
  )
}

/** Los fondos agrupados por franja del día. */
function Slots({ list, slots, error, onChange }: { list: Playlist; slots: Slot[]; error?: string; onChange: (slots: Slot[]) => void }) {
  const { t, i18n } = useTranslation()
  const { library, reloadPlaylists } = useStore()
  const [picking, setPicking] = useState<number>()
  // Al llegar la hora, «Ahora» pasa a la otra: el servicio solo avisa de las listas en uso.
  const end = list.slot_ends_at
  useEffect(() => {
    if (!end) return
    const timer = setTimeout(() => void reloadPlaylists(), Math.max(Date.parse(end) - Date.now(), 0) + 500)
    return () => clearTimeout(timer)
  }, [end, reloadPlaylists])

  const running = slots.find(s => s.id === list.slot_now)
  const picked = slots.find(s => s.id === picking)
  return (
    <>
      <p className="muted slots-lead">{t(list.shuffle ? 'lists.slotsShuffle' : 'lists.slotsOrdered')}</p>
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      {slots.map(s => {
        const name = slotName(s, i18n.language)
        const usable = !library.data || s.folders.some(f => library.data?.some(i => i.valid && i.folder === f))
        return (
          <section key={s.id || `new-${s.start}`} className="slot" aria-label={name}>
            <div className="list-head">
              <h2>{name}{s.name && <small>{spanText(slots, s, i18n.language)}</small>}{s === running && <span className="slot-now">{t('lists.slotNow')}</span>}</h2>
              <button type="button" className="ms-ghost" disabled={!s.id} aria-label={t('lists.slotPick', { name })} onClick={() => setPicking(s.id)}>{t('lists.pick')}</button>
            </div>
            {!usable && <p className="muted">{t(s.folders.length ? 'lists.slotBroken' : 'lists.slotEmpty')}</p>}
            {s.folders.length > 0 && (
              <Grid
                list={list} label={name} folders={s.folders} marked={s === running}
                onChange={folders => onChange(slots.map(o => o === s ? { ...s, folders } : o))}
              />
            )}
          </section>
        )
      })}
      {picked && <PickDialog list={list} slot={picked} onClose={() => setPicking(undefined)} />}
    </>
  )
}

/** `marked`: dice en qué monitores se ve cada uno. */
type GridProps = { list: Playlist; label: string; folders: string[]; marked: boolean; onChange: (folders: string[]) => void }

function Grid({ list, label, folders, marked, onChange }: GridProps) {
  const { outputs } = useStore()
  const grid = useRef<HTMLUListElement>(null)
  /** El botón que se usó para mover: al cambiar de lugar perdería el foco. */
  const focus = useRef<string>(undefined)

  const move = (from: number, to: number) => onChange(moved(folders, from, to))
  const { drag, start } = useSort(move)
  useEffect(() => {
    if (!focus.current) return
    grid.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(focus.current)}"]`)?.focus()
    focus.current = undefined
  })
  const screens = marked ? outputs.data?.items ?? [] : []
  return (
    <ul className="grid" ref={grid} aria-label={label} data-sorting={drag ? true : undefined}>
      {folders.map((folder, i) => (
        <Item
          key={folder} folder={folder} index={i} count={folders.length} ordered={!list.shuffle}
          screens={screens.flatMap((o, n) => o.playlist === list.id && o.wallpaper === folder ? [n + 1] : [])}
          drop={drag && drag.over === i && drag.from !== i ? (drag.from > i ? 'before' : 'after') : undefined} held={drag?.from === i}
          onHold={list.shuffle ? undefined : start(i)}
          onMove={(to, key) => { focus.current = key; move(i, to) }}
          onRemove={() => onChange(folders.filter(f => f !== folder))}
        />
      ))}
    </ul>
  )
}

type ItemProps = {
  folder: string; index: number; count: number; ordered: boolean; screens: number[]
  drop?: 'before' | 'after'; held: boolean
  onHold?: (e: React.PointerEvent) => void
  onMove: (to: number, key: string) => void
  onRemove: () => void
}

function Item({ folder, index, count, ordered, screens, drop, held, onHold, onMove, onRemove }: ItemProps) {
  const { t } = useTranslation()
  const { library, thumbnails } = useStore()
  const item = library.data?.find(i => i.folder === folder)
  const usable = item?.valid
  const [ref, thumb] = useThumbnail<HTMLLIElement>(thumbnails, usable ? folder : null)
  const title = item?.title || folder
  const note = library.data && !item ? t('lists.gone') : item && !item.valid ? t('lists.broken')
    : thumb?.state === 'failed' ? codeText(t, 'thumbnail', thumb.problem ?? '') : undefined
  const arrow = (to: number, side: 'before' | 'after') => {
    const key = `${side} ${folder}`
    // En la punta no desaparece: así el foco no se pierde al llegar.
    const end = to < 0 || to >= count
    return (
      <button type="button" data-key={key} aria-disabled={end} aria-label={t(`lists.${side}`, { title })} title={t(`lists.${side}`, { title })} onClick={() => { if (!end) onMove(to, key) }}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d={side === 'before' ? 'M10 3.5L5.5 8l4.5 4.5' : 'M6 3.5L10.5 8 6 12.5'} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" /></svg>
      </button>
    )
  }
  return (
    <li ref={ref} className="tile list-item" data-index={index} data-held={held || undefined} data-drop={drop} data-sortable={onHold ? true : undefined} onPointerDown={onHold}>
      <span className="thumb">
        {usable && thumb?.jpeg && <img src={`data:image/jpeg;base64,${thumb.jpeg}`} alt="" draggable={false} />}
        {note && <span className="thumb-note">{note}</span>}
        {ordered && <span className="fresh">{index + 1}</span>}
        {screens.length > 0 && <span className="used">{t('library.inUse', { count: screens.length, screens: screens.join(', ') })}</span>}
      </span>
      <b title={title}>{title}</b>
      <span className="tile-tools">
        {ordered && arrow(index - 1, 'before')}
        {ordered && arrow(index + 1, 'after')}
        <button type="button" aria-label={t('lists.takeOut', { title })} title={t('lists.takeOut', { title })} onClick={onRemove}>
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" /></svg>
        </button>
      </span>
    </li>
  )
}
