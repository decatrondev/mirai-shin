import { useState, type CSSProperties } from 'react'
import { useTranslation } from 'react-i18next'
import { Notice } from '@mirai-shin/ui'
import { DaemonGate, LoadError, SurfaceNote } from '../DaemonGate'
import { useStore } from '../store'
import { codeText, issueText, plain } from '../text'
import { useThumbnail } from '../thumbnails'
import type { Selection } from '../panel/selection'
import { running } from '../imports'
import { ImportRows } from '../library/ImportRows'
import { Star, StarIcon } from '../library/Star'
import { TagBar } from '../library/TagBar'
import { tagsInUse } from '../library/tags'
import { useCarry } from '../library/useCarry'
import type { LibraryItem } from '../types'
import { RemoveDialog } from './RemoveDialog'

const FILTERS = ['all', 'video', 'image'] as const
type Filter = typeof FILTERS[number]

type Props = { search: string; onClear: () => void; selection?: Selection; onPick: (folder: string) => void; onDrop: (folder: string, output: string) => void }

export function Library(props: Props) {
  return <DaemonGate><Loaded {...props} /></DaemonGate>
}

function Loaded({ search, onClear, selection, onPick, onDrop }: Props) {
  const { t } = useTranslation()
  const { backend, status, library, outputs, playlists, imports, reload } = useStore()
  const [filter, setFilter] = useState<Filter>('all')
  const [favorites, setFavorites] = useState(false)
  const [tagged, setTagged] = useState<string[]>([])
  const [markError, setMarkError] = useState<string>()
  const [reading, setReading] = useState(false)
  const [error, setError] = useState<string>()
  const [removing, setRemoving] = useState<LibraryItem>()
  const carry = useCarry(onDrop)

  const rescan = async () => {
    setReading(true)
    setError(undefined)
    try { await backend.call('library.rescan') } catch (e) { setError(String(e)) }
    setReading(false)
    reload()
  }
  const pick = async () => imports.add(await backend.pickFiles(t('import.files')))
  const pickFolder = async () => {
    const path = await backend.pickFolder()
    if (path) imports.askFolder(path)
  }
  const importButtons = (main: string) => (
    <>
      <button type="button" className={main} onClick={() => void pick()}>{t('import.button')}</button>
      <button type="button" className="ms-ghost" onClick={() => void pickFolder()}>{t('import.folder')}</button>
    </>
  )

  if (!library.data) return library.error ? <LoadError code={library.error} onRetry={reload} /> : null
  const folder = status.data?.wallpapers_dir ?? ''
  const rescanButton = (
    <button type="button" className="ms-ghost" disabled={reading} onClick={() => void rescan()}>
      {t(reading ? 'library.rescanning' : 'library.rescan')}
    </button>
  )

  if (status.data && !status.data.wallpapers_dir_exists) {
    return <Notice title={t('library.noFolderTitle')} actions={rescanButton} live><p className="wrap">{t('library.noFolderText', { folder })}</p></Notice>
  }
  if (library.data.length === 0) {
    return (
      <>
        <SurfaceNote />
        <ImportRows />
        <Notice
          title={t('library.emptyTitle')}
          actions={<>{importButtons('ms-action')}{rescanButton}</>}
        >
          <p>{t('library.emptyText')}</p>
          <p className="wrap">{t('library.emptyFolder', { folder })}</p>
        </Notice>
      </>
    )
  }

  const text = plain(search.trim())
  const tags = tagsInUse(library.data)
  // Una etiqueta que ya no tiene nadie deja de filtrar sola.
  const chosen = tagged.filter(tag => tags.some(([t]) => t === tag))
  const narrowed = favorites || chosen.length > 0
  const found = library.data.filter(i => plain(`${i.title ?? ''} ${i.folder}`).includes(text) || i.tags?.some(tag => plain(tag).includes(text)))
  const good = found.filter(i => i.valid)
  const bad = filter === 'all' && !narrowed ? found.filter(i => !i.valid) : []
  const marked = good.filter(i => (!favorites || i.favorite) && chosen.every(tag => i.tags?.includes(tag)))
  const items = filter === 'all' ? marked : marked.filter(i => i.kind === filter)
  const fresh = new Set(imports.list.filter(i => !running(i)).flatMap(i => i.folders ?? [i.folder]))
  const showAll = () => { setFilter('all'); setFavorites(false); setTagged([]) }
  const screensOf = (i: LibraryItem) => (outputs.data?.items ?? []).flatMap((o, n) => o.wallpaper === i.folder ? [n + 1] : [])

  // Los que se quedarían sin fondo al quitarlo: con una lista, pasan al siguiente.
  const losing = (i: LibraryItem) => screensOf(i).filter(n => {
    const list = playlists.data?.find(l => l.id === outputs.data?.items[n - 1].playlist)
    return !list?.folders.some(f => f !== i.folder && library.data?.some(w => w.valid && w.folder === f))
  })

  // Las miniaturas toman la forma del monitor elegido: se recortan como va a quedar.
  const { width, height } = selection?.output ?? { width: 16, height: 9 }

  return (
    <>
      <SurfaceNote />
      <div className="library-bar">
        <div className="filters" role="group" aria-label={t('library.filters')}>
          {FILTERS.map(f => (
            <button key={f} type="button" aria-pressed={f === filter} onClick={() => setFilter(f)}>
              {t(`library.filter_${f}`)} <small>{f === 'all' ? marked.length : marked.filter(i => i.kind === f).length}</small>
            </button>
          ))}
          {library.data.some(i => i.favorite !== undefined) && (
            <button type="button" className="only-favorites" aria-pressed={favorites} onClick={() => setFavorites(!favorites)}>
              <StarIcon />{t('marks.favorites')} <small>{good.filter(i => i.favorite).length}</small>
            </button>
          )}
        </div>
        <div className="library-actions">{importButtons('ms-ghost')}</div>
      </div>
      {tags.length > 0 && <TagBar tags={tags} picked={chosen} onPick={setTagged} />}
      <ImportRows />
      {markError && <p className="is-bad" role="alert">{codeText(t, 'error', markError)}</p>}
      {error && <LoadError code={error} onRetry={() => void rescan()} />}

      {items.length > 0 && (
        <ul
          className="grid" aria-label={t('library.listLabel')} data-tall={height > width || undefined}
          style={{ '--shape': `${100 * height / width}%` } as CSSProperties}
        >
          {items.map(i => (
            <Tile
              key={i.folder} item={i} screens={screensOf(i)} fresh={fresh.has(i.folder)} picked={i.folder === selection?.item.folder}
              onPick={() => onPick(i.folder)} onRemove={() => setRemoving(i)} onError={setMarkError} carry={carry}
            />
          ))}
        </ul>
      )}
      {items.length === 0 && bad.length === 0 && (text
        ? (
          <Notice title={t('library.noMatchTitle', { text: search.trim() })} actions={<button type="button" className="ms-ghost" onClick={onClear}>{t('library.clearSearch')}</button>} live>
            <p>{t('library.noMatchText')}</p>
          </Notice>
        )
        : favorites && chosen.length === 0 && filter === 'all' ? <Notice title={t('marks.noneTitle')} live><p>{t('marks.noneText')}</p></Notice>
        : narrowed ? (
          <Notice title={t('marks.noMatchTitle')} actions={<button type="button" className="ms-ghost" onClick={showAll}>{t('marks.showAll')}</button>} live>
            <p>{t('marks.noMatchText')}</p>
          </Notice>
        )
        : <Notice title={t(`library.none_${filter}`)} live><p>{t('library.noneText')}</p></Notice>)}

      {bad.length > 0 && <Problems items={bad} onRemove={setRemoving} />}
      <div className="tools"><span className="wrap">{t('library.folder', { folder })}</span>{rescanButton}</div>
      {removing && <RemoveDialog item={removing} screens={losing(removing)} onClose={() => setRemoving(undefined)} />}
    </>
  )
}

type TileProps = { item: LibraryItem; screens: number[]; fresh: boolean; picked: boolean; onPick: () => void; onRemove: () => void; onError: (code?: string) => void; carry: ReturnType<typeof useCarry> }

function Tile({ item, screens, fresh, picked, onPick, onRemove, onError, carry }: TileProps) {
  const { t } = useTranslation()
  const { thumbnails } = useStore()
  const [ref, thumb] = useThumbnail<HTMLLIElement>(thumbnails, item.folder)
  const title = item.title || item.folder
  const kind = t(`library.${item.kind === 'video' ? 'video' : 'image'}`)
  return (
    <li ref={ref} className="tile">
      <button type="button" className="tile-pick" aria-pressed={picked} onClick={onPick} onPointerDown={carry(item.folder)}>
        <span className="thumb">
          {thumb?.jpeg && <img src={`data:image/jpeg;base64,${thumb.jpeg}`} alt="" draggable={false} />}
          {thumb?.state === 'failed' && <span className="thumb-note">{codeText(t, 'thumbnail', thumb.problem ?? '')}</span>}
          {fresh && <span className="fresh">{t('library.fresh')}</span>}
          {screens.length > 0 && <span className="used">{t('library.inUse', { count: screens.length, screens: screens.join(', ') })}</span>}
        </span>
        <b title={title}>{title}</b>
        <span className="tile-meta">{thumb?.width && thumb.height ? t('library.meta', { kind, width: thumb.width, height: thumb.height }) : kind}</span>
        {item.newer_schema && <span className="tile-meta is-warn">{t('library.newer')}</span>}
      </button>
      <Star item={item} className="tile-star" onError={onError} />
      <button type="button" className="tile-remove" aria-label={t('remove.label', { title })} title={t('remove.button')} onClick={onRemove}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 4.5h11M6.5 4.5V2.8h3v1.7M4 4.5l.7 8.7h6.6l.7-8.7M6.7 7v3.8M9.3 7v3.8" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" /></svg>
      </button>
    </li>
  )
}

/** Los que no se pueden usar: qué le pasa a cada uno y cómo arreglarlo. */
function Problems({ items, onRemove }: { items: LibraryItem[]; onRemove: (i: LibraryItem) => void }) {
  const { t } = useTranslation()
  return (
    <section className="problems" aria-labelledby="problems">
      <h2 id="problems">{t('library.problems', { count: items.length })}</h2>
      <p className="muted">{t('library.problemsText')}</p>
      <ul>
        {items.map(i => (
          <li key={i.folder}>
            <div>
              <b className="wrap">{i.title || i.folder}</b>
              {i.issues.map(issue => <p key={issue} className="wrap">{issueText(t, issue)}</p>)}
            </div>
            {/* Sin manifiesto puede no ser un fondo sino archivos de la persona: no se ofrece borrarla. */}
            {!i.issues.includes('missing_manifest') && (
              <button type="button" className="ms-ghost" aria-label={t('remove.label', { title: i.title || i.folder })} onClick={() => onRemove(i)}>{t('remove.button')}</button>
            )}
          </li>
        ))}
      </ul>
    </section>
  )
}
