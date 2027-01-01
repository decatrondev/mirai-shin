import { useTranslation } from 'react-i18next'
import { useStore } from '../store'
import type { LibraryItem } from '../types'

/** La estrella de favorito. Con un servicio anterior no aparece. */
export function Star({ item, className, onError }: { item: LibraryItem; className: string; onError: (code?: string) => void }) {
  const { t } = useTranslation()
  const { backend } = useStore()
  if (item.favorite === undefined) return null
  const on = item.favorite
  const toggle = () => {
    onError()
    backend.call('library.mark', { folder: item.folder, favorite: !on }).catch(e => onError(String(e)))
  }
  return (
    <button
      type="button" className={className} aria-pressed={on} onClick={toggle}
      aria-label={t('marks.favoriteLabel', { title: item.title || item.folder })} title={t(on ? 'marks.favoriteOff' : 'marks.favoriteOn')}
    >
      <StarIcon />
    </button>
  )
}

export const StarIcon = () => (
  <svg viewBox="0 0 16 16" aria-hidden="true">
    <path d="M8 1.9l1.85 3.85 4.2.55-3.1 2.9.8 4.2L8 11.35 4.25 13.4l.8-4.2-3.1-2.9 4.2-.55z" fill="none" stroke="currentColor" strokeWidth="1.2" strokeLinejoin="round" />
  </svg>
)
