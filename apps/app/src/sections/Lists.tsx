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
import type { Playlist } from '../types'

type Props = { list?: Playlist; onPick: (id: number) => void; onLibrary: () => void }

export function Lists(props: Props) {
  const { t } = useTranslation()
  return (
    <>
      <h1>{t('lists.title')}</h1>
      <DaemonGate><Loaded {...props} /></DaemonGate>
    </>
  )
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
  const { outputs } = useStore()
  const { value, set, error } = useSetting<Playlist>('playlists.update', saved, saved.id)
  const list = value ?? saved
  const [picking, setPicking] = useState(false)
  const grid = useRef<HTMLUListElement>(null)
  /** El botón que se usó para mover: al cambiar de lugar perdería el foco. */
  const focus = useRef<string>(undefined)

  const move = (from: number, to: number) => void set({ folders: moved(list.folders, from, to) })
  const { drag, start } = useSort(move)
  useEffect(() => {
    if (!focus.current) return
    grid.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(focus.current)}"]`)?.focus()
    focus.current = undefined
  })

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
  const screens = outputs.data?.items ?? []
  return (
    <>
      <div className="list-head"><p className="muted">{t(list.shuffle ? 'lists.gridShuffle' : 'lists.gridOrdered')}</p>{add}</div>
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      <ul className="grid" ref={grid} aria-label={list.name} data-sorting={drag ? true : undefined}>
        {list.folders.map((folder, i) => (
          <Item
            key={folder} folder={folder} index={i} count={list.folders.length} ordered={!list.shuffle}
            screens={screens.flatMap((o, n) => o.playlist === list.id && o.wallpaper === folder ? [n + 1] : [])}
            drop={drag && drag.over === i && drag.from !== i ? (drag.from > i ? 'before' : 'after') : undefined} held={drag?.from === i}
            onHold={list.shuffle ? undefined : start(i)}
            onMove={(to, key) => { focus.current = key; move(i, to) }}
            onRemove={() => void set({ folders: list.folders.filter(f => f !== folder) })}
          />
        ))}
      </ul>
      {dialog}
    </>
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
