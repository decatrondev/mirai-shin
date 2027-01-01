import { useState, type FormEvent } from 'react'
import { useTranslation } from 'react-i18next'
import { useStore } from '../store'
import { codeText, plain } from '../text'
import type { LibraryItem } from '../types'
import { TAG_MAX, TAGS_MAX, tagsInUse } from './tags'

/** Las etiquetas de un fondo: verlas, sumar (con las que ya se usan a mano) y quitar. */
export function TagField({ item }: { item: LibraryItem }) {
  const { t } = useTranslation()
  const { backend, library } = useStore()
  const [text, setText] = useState('')
  const [here, setHere] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string>()
  const tags = item.tags
  if (!tags) return null

  const save = async (next: string[]) => {
    if (busy) return
    setBusy(true)
    setError(undefined)
    try {
      await backend.call('library.mark', { folder: item.folder, tags: next })
      setText('')
    } catch (e) { setError(String(e)) }
    setBusy(false)
  }
  const add = (e?: FormEvent) => {
    e?.preventDefault()
    if (text.trim()) void save([...tags, text])
  }
  const typed = plain(text.trim())
  const ideas = here ? tagsInUse(library.data ?? []).map(([tag]) => tag).filter(tag => !tags.includes(tag) && plain(tag).includes(typed)).slice(0, 6) : []

  return (
    <div
      className="tag-field" role="group" aria-label={t('marks.tags')}
      onFocus={() => setHere(true)} onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) setHere(false) }}
    >
      {tags.length > 0 && (
        <ul>
          {tags.map(tag => (
            <li key={tag} className="tag">
              <span>{tag}</span>
              <button type="button" aria-label={t('marks.remove', { tag })} title={t('marks.remove', { tag })} onClick={() => void save(tags.filter(x => x !== tag))}>
                <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7" fill="none" stroke="currentColor" strokeWidth="1.3" strokeLinecap="round" /></svg>
              </button>
            </li>
          ))}
        </ul>
      )}
      {tags.length >= TAGS_MAX ? <p className="muted">{t('marks.full', { count: TAGS_MAX })}</p> : (
        <form onSubmit={add}>
          <input
            value={text} maxLength={TAG_MAX} placeholder={t('marks.placeholder')} aria-label={t('marks.placeholder')}
            onChange={e => setText(e.target.value)} onKeyDown={e => { if (e.key === ',') { e.preventDefault(); add() } }}
          />
          <button type="submit" className="ms-ghost" disabled={busy || !text.trim()}>{t('marks.add')}</button>
        </form>
      )}
      {ideas.length > 0 && tags.length < TAGS_MAX && (
        <div className="tag-ideas" role="group" aria-label={t('marks.ideas')}>
          {/* Sin quitarle el foco al campo: así se pueden sumar varias seguidas. */}
          {ideas.map(tag => <button key={tag} type="button" className="tag" onMouseDown={e => e.preventDefault()} onClick={() => void save([...tags, tag])}>{tag}</button>)}
        </div>
      )}
      {error && <p className="is-bad" role="alert">{codeText(t, 'error', error)}</p>}
    </div>
  )
}
