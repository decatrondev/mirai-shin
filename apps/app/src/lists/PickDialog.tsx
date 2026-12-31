import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useStore } from '../store'
import { codeText, plain } from '../text'
import { useThumbnail } from '../thumbnails'
import type { LibraryItem, Playlist, Slot } from '../types'
import { Dialog } from './Dialog'
import { slotName } from './slots'

/** Elegir de la biblioteca qué fondos van en la lista, o en una de sus franjas. Los nuevos se suman al final. */
export function PickDialog({ list, slot, onClose }: { list: Playlist; slot?: Slot; onClose: () => void }) {
  const { t, i18n } = useTranslation()
  const before = (slot ?? list).folders
  const { backend, library, reloadPlaylists } = useStore()
  const [chosen, setChosen] = useState(() => new Set(before))
  const [search, setSearch] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const good = (library.data ?? []).filter(i => i.valid)
  const items = good.filter(i => plain(`${i.title ?? ''} ${i.folder}`).includes(plain(search.trim())))

  const toggle = (folder: string) => setChosen(was => {
    const next = new Set(was)
    if (!next.delete(folder)) next.add(folder)
    return next
  })
  const save = async () => {
    setBusy(true)
    setError(undefined)
    const fresh = good.map(i => i.folder).filter(f => chosen.has(f) && !before.includes(f))
    const folders = [...before.filter(f => chosen.has(f)), ...fresh]
    try {
      await backend.call('playlists.update', slot
        ? { id: list.id, slots: list.slots?.map(s => s.id === slot.id ? { ...s, folders } : s) }
        : { id: list.id, folders })
      await reloadPlaylists()
      onClose()
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }

  return (
    <Dialog title={t('lists.pickTitle', { name: slot ? slotName(slot, i18n.language) : list.name })} wide busy={busy} onClose={onClose}>
      <input className="search" type="search" aria-label={t('window.search')} placeholder={t('window.search')} value={search} onChange={e => setSearch(e.target.value)} />
      {items.length > 0
        ? <ul className="grid pick-grid">{items.map(i => <Pick key={i.folder} item={i} checked={chosen.has(i.folder)} onToggle={() => toggle(i.folder)} />)}</ul>
        : <p className="pick-grid">{search ? t('library.noMatchText') : t('library.none_all')}</p>}
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      <div className="dialog-actions">
        <span role="status">{t('lists.chosen', { count: chosen.size })}</span>
        <button type="button" className="ms-ghost" disabled={busy} onClick={onClose}>{t('remove.cancel')}</button>
        <button type="button" className="ms-action" disabled={busy} onClick={() => void save()}>{t('lists.save')}</button>
      </div>
    </Dialog>
  )
}

function Pick({ item, checked, onToggle }: { item: LibraryItem; checked: boolean; onToggle: () => void }) {
  const { t } = useTranslation()
  const [ref, thumb] = useThumbnail<HTMLLIElement>(useStore().thumbnails, item.folder)
  const title = item.title || item.folder
  return (
    <li ref={ref} className="tile">
      <label className="pick">
        <input type="checkbox" checked={checked} onChange={onToggle} />
        <span className="thumb">
          {thumb?.jpeg && <img src={`data:image/jpeg;base64,${thumb.jpeg}`} alt="" draggable={false} />}
          {thumb?.state === 'failed' && <span className="thumb-note">{codeText(t, 'thumbnail', thumb.problem ?? '')}</span>}
          <svg className="pick-mark" viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></svg>
        </span>
        <b title={title}>{title}</b>
      </label>
    </li>
  )
}
