import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Notice } from '@mirai-shin/ui'
import { DaemonGate, LoadError, SurfaceNote } from '../DaemonGate'
import { useStore } from '../store'
import type { LibraryItem } from '../types'

/** Sin tildes ni mayúsculas: «orbita» encuentra «Órbita». */
const plain = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase()

export function Library(props: { search: string; onClear: () => void }) {
  const { t } = useTranslation()
  return (
    <>
      <h1>{t('library.title')}</h1>
      <DaemonGate><Loaded {...props} /></DaemonGate>
    </>
  )
}

/** En el 4.1 es una lista con lo que hay de verdad; las miniaturas y los filtros llegan en el 4.2. */
function Loaded({ search, onClear }: { search: string; onClear: () => void }) {
  const { t } = useTranslation()
  const { backend, status, library, outputs, reload } = useStore()
  const [reading, setReading] = useState(false)
  const [error, setError] = useState<string>()

  const rescan = async () => {
    setReading(true)
    setError(undefined)
    try { await backend.call('library.rescan') } catch (e) { setError(String(e)) }
    setReading(false)
    reload()
  }

  if (!library.data) return library.error ? <LoadError code={library.error} onRetry={reload} /> : null
  const folder = status.data?.wallpapers_dir ?? ''
  const button = (
    <button type="button" className="ms-ghost" disabled={reading} onClick={() => void rescan()}>
      {t(reading ? 'library.rescanning' : 'library.rescan')}
    </button>
  )

  if (status.data && !status.data.wallpapers_dir_exists) {
    return <Notice title={t('library.noFolderTitle')} actions={button} live><p className="wrap">{t('library.noFolderText', { folder })}</p></Notice>
  }
  if (library.data.length === 0) {
    return <><SurfaceNote /><Notice title={t('library.emptyTitle')} actions={button}><p className="wrap">{t('library.emptyText', { folder })}</p></Notice></>
  }

  const text = plain(search.trim())
  const items = library.data.filter(i => plain(`${i.title ?? ''} ${i.folder}`).includes(text))
  const used = new Set(outputs.data?.items.map(o => o.wallpaper))
  return (
    <>
      <SurfaceNote />
      <div className="tools"><span className="wrap">{t('library.folder', { folder })}</span>{button}</div>
      {error && <LoadError code={error} onRetry={() => void rescan()} />}
      {items.length === 0
        ? (
          <Notice title={t('library.noMatchTitle', { text: search.trim() })} actions={<button type="button" className="ms-ghost" onClick={onClear}>{t('library.clearSearch')}</button>} live>
            <p>{t('library.noMatchText')}</p>
          </Notice>
        )
        : <ul className="rows" aria-label={t('library.listLabel')}>{items.map(i => <Row key={i.folder} item={i} used={used.has(i.folder)} />)}</ul>}
    </>
  )
}

function Row({ item, used }: { item: LibraryItem; used: boolean }) {
  const { t } = useTranslation()
  const kind = item.kind === 'image' || item.kind === 'video' ? t(`library.${item.kind}`) : t('library.unknownKind')
  const bad = item.newer_schema ? t('library.newer') : !item.valid ? t('library.invalid') : null
  return (
    <li>
      <b title={item.title ?? item.folder}>{item.title || item.folder}</b>
      <span>{bad ? <em className="is-warn">{bad}</em> : kind}</span>
      {used && <span className="used">{t('library.inUse')}</span>}
    </li>
  )
}
