import { useCallback, useState } from 'react'
import { useTranslation } from 'react-i18next'
import type { Backend } from './backend'
import { StoreContext, useDaemon } from './store'
import { ListPanel } from './lists/ListPanel'
import { Panel } from './panel/Panel'
import { useSelection } from './panel/selection'
import { MonitorPanel } from './monitors/MonitorPanel'
import { DropFiles } from './DropFiles'
import { TitleBar } from './TitleBar'
import { useLanguage } from './useLanguage'
import { StatusBar } from './StatusBar'
import { Explore } from './sections/Explore'
import { Library } from './sections/Library'
import { Lists } from './sections/Lists'
import { Monitors } from './sections/Monitors'
import { Settings } from './sections/Settings'
import type { Section } from './types'

const SECTIONS: Section[] = ['explore', 'library', 'lists', 'monitors', 'settings']

export function App({ backend }: { backend: Backend }) {
  const { t } = useTranslation()
  const store = useDaemon(backend)
  const language = useLanguage(store)
  const [section, setSection] = useState<Section>('library')
  const [search, setSearch] = useState('')
  const { selection, pick, aim, aimed } = useSelection(store)
  const detail = section === 'library' ? selection : undefined
  const [listId, pickList] = useState<number>()
  // Sin elegir: la que se está usando, o la primera.
  const lists = store.daemon.state === 'on' ? store.playlists.data ?? [] : []
  const list = lists.find(l => l.id === listId) ?? lists.find(l => l.uses.length > 0) ?? lists[0]
  const monitors = section === 'monitors' && store.daemon.state === 'on' && aimed !== undefined
  const toLibrary = useCallback(() => setSection('library'), [])

  // Buscar siempre muestra la biblioteca, que es donde se busca.
  const onSearch = (text: string) => { setSearch(text); if (text) setSection('library') }

  return (
    <StoreContext value={store}>
      <div className="app" data-panel={detail || (section === 'lists' && list) || monitors ? true : undefined}>
        <TitleBar search={search} onSearch={onSearch} />
        <nav className="nav" aria-label={t('nav.label')}>
          {SECTIONS.map(s => (
            <button key={s} type="button" aria-current={s === section ? 'page' : undefined} onClick={() => setSection(s)}>
              {t(`nav.${s}`)}
            </button>
          ))}
        </nav>
        <main className="main" key={section}>
          {section === 'explore' && <Explore onGo={setSection} />}
          {section === 'library' && <Library search={search} onClear={() => setSearch('')} selection={selection} onPick={pick} />}
          {section === 'lists' && <Lists list={list} onPick={pickList} onLibrary={toLibrary} />}
          {section === 'monitors' && <Monitors aimed={aimed} onAim={aim} />}
          {section === 'settings' && <Settings {...language} />}
        </main>
        {detail && <Panel selection={detail} onAim={aim} />}
        {section === 'lists' && list && <ListPanel key={list.id} list={list} />}
        {monitors && <MonitorPanel aimed={aimed} onChange={toLibrary} />}
        <StatusBar />
        <DropFiles onDrop={toLibrary} />
      </div>
    </StoreContext>
  )
}
