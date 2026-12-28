import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { CheckField } from '@mirai-shin/ui'
import { useStore } from '../store'
import { codeText } from '../text'
import type { LibraryItem, Playlist } from '../types'
import { Dialog } from './Dialog'
import { NAME_MAX } from './NameDialog'

/** En qué listas está un fondo. Marcar y desmarcar vale en el momento. */
export function AddToList({ item, onClose }: { item: LibraryItem; onClose: () => void }) {
  const { t } = useTranslation()
  const { backend, playlists, reloadPlaylists } = useStore()
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()

  const run = async (method: string, params: unknown) => {
    if (busy) return false
    setBusy(true)
    setError(undefined)
    let ok = true
    try { await backend.call(method, params) } catch (e) { setError(String(e)); ok = false }
    await reloadPlaylists()
    setBusy(false)
    return ok
  }
  const toggle = (l: Playlist, on: boolean) => on
    ? run('playlists.add', { id: l.id, folder: item.folder })
    : run('playlists.update', { id: l.id, folders: l.folders.filter(f => f !== item.folder) })
  const create = async () => {
    if (await run('playlists.create', { name: name.trim(), folders: [item.folder] })) setName('')
  }
  const code = error ?? (playlists.data ? undefined : playlists.error)

  return (
    <Dialog title={t('lists.addTitle', { title: item.title || item.folder })} onClose={onClose}>
      {playlists.data?.length === 0 && <p>{t('lists.addNone')}</p>}
      {playlists.data && playlists.data.length > 0 && (
        <div className="list-checks">
          {playlists.data.map(l => (
            <CheckField
              key={l.id} label={l.name} hint={t('lists.count', { count: l.folders.length })}
              checked={l.folders.includes(item.folder)} onChange={on => void toggle(l, on)}
            />
          ))}
        </div>
      )}
      {playlists.data && (
        <form className="list-new" onSubmit={e => { e.preventDefault(); void create() }}>
          <input type="text" aria-label={t('lists.newName')} placeholder={t('lists.newName')} maxLength={NAME_MAX} value={name} onChange={e => setName(e.target.value)} />
          <button type="submit" className="ms-ghost" disabled={busy || !name.trim()}>{t('lists.create')}</button>
        </form>
      )}
      {code && <p className="is-bad" role="alert">{codeText(t, 'error', code)}</p>}
      <div className="dialog-actions"><button type="button" className="ms-action" onClick={onClose}>{t('lists.done')}</button></div>
    </Dialog>
  )
}
