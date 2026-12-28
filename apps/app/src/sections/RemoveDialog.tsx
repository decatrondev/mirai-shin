import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useStore } from '../store'
import { codeText } from '../text'
import type { LibraryItem } from '../types'

/** Quitar borra archivos: siempre se pregunta, y se dice exactamente qué se borra y qué no. */
export function RemoveDialog({ item, screens, onClose }: { item: LibraryItem; screens: number[]; onClose: () => void }) {
  const { t } = useTranslation()
  const { backend, thumbnails, playlists } = useStore()
  const ref = useRef<HTMLDialogElement>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  useEffect(() => { ref.current?.showModal() }, [])

  const remove = async () => {
    setBusy(true)
    setError(undefined)
    try {
      await backend.call('library.remove', { folder: item.folder })
      onClose()
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }
  const lists = (playlists.data ?? []).filter(l => l.folders.includes(item.folder)).map(l => `«${l.name}»`)
  const jpeg = thumbnails.get(item.folder)?.jpeg

  return (
    <dialog ref={ref} className="dialog" aria-labelledby="remove-title" onClose={onClose} onCancel={e => { if (busy) e.preventDefault() }}>
      {jpeg && <div className="thumb"><img src={`data:image/jpeg;base64,${jpeg}`} alt="" /></div>}
      <h2 id="remove-title" className="wrap">{t('remove.title', { title: item.title || item.folder })}</h2>
      {screens.length > 0 && <p className="is-warn">{t('remove.used', { count: screens.length, screens: screens.join(', ') })}</p>}
      {lists.length > 0 && <p>{t('remove.lists', { count: lists.length, lists: lists.join(', ') })}</p>}
      <p>{t('remove.text')}</p>
      <p>{t('remove.original')}</p>
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
      <div className="dialog-actions">
        <button type="button" className="ms-ghost" autoFocus disabled={busy} onClick={onClose}>{t('remove.cancel')}</button>
        <button type="button" className="ms-danger" disabled={busy} onClick={() => void remove()}>{t(busy ? 'remove.busy' : 'remove.confirm')}</button>
      </div>
    </dialog>
  )
}
