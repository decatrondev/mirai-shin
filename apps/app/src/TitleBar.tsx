import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { Logo } from '@mirai-shin/ui'
import brand from '@brand'
import { useStore } from './store'

const Icon = ({ d }: { d: string }) => (
  <svg viewBox="0 0 12 12" aria-hidden="true"><path d={d} fill="none" stroke="currentColor" strokeWidth="1.1" /></svg>
)

/** Barra propia: logo, buscador y botones de la ventana. Se arrastra desde cualquier parte vacía. */
export function TitleBar({ search, onSearch }: { search: string; onSearch: (text: string) => void }) {
  const { t } = useTranslation()
  const { window: win } = useStore().backend
  const [maximized, setMaximized] = useState(false)
  useEffect(() => win.onMaximized(setMaximized), [win])

  return (
    <header className="title" data-tauri-drag-region>
      <div className="title-brand" data-tauri-drag-region>
        <Logo size="1.75rem" />
        <span data-tauri-drag-region>{brand.name}</span>
      </div>
      <input
        className="search" type="search" value={search} onChange={e => onSearch(e.target.value)}
        placeholder={t('window.search')} aria-label={t('window.search')} spellCheck={false}
      />
      <div className="title-buttons">
        <button type="button" aria-label={t('window.minimize')} title={t('window.minimize')} onClick={win.minimize}><Icon d="M1.5 6h9" /></button>
        <button
          type="button" aria-label={t(maximized ? 'window.restore' : 'window.maximize')} title={t(maximized ? 'window.restore' : 'window.maximize')}
          onClick={win.toggleMaximize}
        >
          <Icon d={maximized ? 'M3.5 3.5v-2h7v7h-2M1.5 3.5h7v7h-7z' : 'M1.5 1.5h9v9h-9z'} />
        </button>
        <button type="button" className="is-close" aria-label={t('window.close')} title={t('window.close')} onClick={win.close}><Icon d="M1.5 1.5l9 9M10.5 1.5l-9 9" /></button>
      </div>
    </header>
  )
}
