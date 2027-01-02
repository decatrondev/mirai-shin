import { useCallback, useLayoutEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import type { Backend } from './backend'
import { StoreContext, useDaemon } from './store'
import { ListPanel } from './lists/ListPanel'
import { Panel } from './panel/Panel'
import { useSelection } from './panel/selection'
import { useApply } from './panel/useApply'
import { MonitorPanel } from './monitors/MonitorPanel'
import { DropFiles } from './DropFiles'
import { FolderDialog } from './library/FolderDialog'
import { Guide } from './Guide'
import { TitleBar } from './TitleBar'
import { useLanguage } from './useLanguage'
import { StatusBar } from './StatusBar'
import { Explore } from './sections/Explore'
import { Library } from './sections/Library'
import { Lists } from './sections/Lists'
import { Monitors } from './sections/Monitors'
import { Performance } from './sections/Performance'
import { Settings } from './sections/Settings'
import { useWelcome } from './welcome/useWelcome'
import { Welcome } from './welcome/Welcome'
import type { Section } from './types'

const SECTIONS: Section[] = ['explore', 'library', 'lists', 'monitors', 'performance', 'settings']

export function App({ backend }: { backend: Backend }) {
  const { t } = useTranslation()
  const store = useDaemon(backend)
  const language = useLanguage(store)
  const welcome = useWelcome(store)
  const [section, setSection] = useState<Section>('library')
  const [guide, setGuide] = useState(false)
  const main = useRef<HTMLElement>(null)
  /** Hasta dónde se había bajado antes de abrir la guía: al cerrarla en la misma sección se sigue ahí. */
  const scrolled = useRef(0)
  const [search, setSearch] = useState('')
  const { selection, pick, aim, aimed } = useSelection(store)
  const applying = useApply(store)
  // Soltar una miniatura en un monitor: el panel pasa a mostrar eso, con su avance o su error.
  const drop = (folder: string, output: string) => { pick(folder); aim(output); void applying.apply(folder, output) }
  // Al buscar se ve la biblioteca; al borrar lo buscado, sigue la bienvenida.
  const welcoming = section === 'library' && welcome.open && !search
  const waiting = section === 'library' && welcome.deciding
  const detail = section === 'library' && !guide && !welcoming && !waiting ? selection : undefined
  const [listId, pickList] = useState<number>()
  // Sin elegir: la que se está usando, o la primera.
  const lists = store.daemon.state === 'on' ? store.playlists.data ?? [] : []
  const list = lists.find(l => l.id === listId) ?? lists.find(l => l.uses.length > 0) ?? lists[0]
  const listPanel = section === 'lists' && !guide ? list : undefined
  const monitors = section === 'monitors' && !guide && store.daemon.state === 'on' && aimed !== undefined
  const go = useCallback((s: Section) => { setSection(s); setGuide(false) }, [])
  const toLibrary = useCallback(() => go('library'), [go])
  // Soltar archivos es no querer más vueltas: se importan y se ven en la biblioteca.
  const { finish, show } = welcome
  const on = store.daemon.state === 'on'
  const dropped = useCallback(() => { toLibrary(); if (on) finish() }, [toLibrary, finish, on])
  const toWelcome = useCallback(() => { setSearch(''); show(); toLibrary() }, [show, toLibrary])
  const toPerformance = useCallback(() => go('performance'), [go])
  const toggleGuide = () => {
    if (!guide) scrolled.current = main.current?.scrollTop ?? 0
    setGuide(!guide)
  }
  // Otra sección empieza arriba, se llegue como se llegue. Va antes que el de abajo, que ya usa el valor.
  useLayoutEffect(() => { scrolled.current = 0 }, [section])
  useLayoutEffect(() => { main.current?.scrollTo(0, guide ? 0 : scrolled.current) }, [guide])

  // Buscar siempre muestra la biblioteca, que es donde se busca.
  const onSearch = (text: string) => { setSearch(text); if (text) go('library') }

  return (
    <StoreContext value={store}>
      <div className="app" data-panel={detail || listPanel || monitors ? true : undefined}>
        <TitleBar search={search} onSearch={onSearch} />
        <nav className="nav" aria-label={t('nav.label')}>
          {SECTIONS.map(s => (
            <button key={s} type="button" aria-current={s === section ? 'page' : undefined} onClick={() => go(s)}>
              {t(`nav.${s}`)}
            </button>
          ))}
        </nav>
        <main className="main" key={section} ref={main}>
          {!welcoming && <header className="section-head">
            <h1>{t(`${section}.title`)}</h1>
            {/* El mismo botón abre y vuelve: así el foco no se pierde. */}
            <button type="button" className="ms-ghost" onClick={toggleGuide}>{t(guide ? 'guide.close' : 'guide.open')}</button>
          </header>}
          {welcoming && <Welcome {...welcome} />}
          {guide && !welcoming && <Guide section={section} />}
          {/* Con la guía abierta la sección sigue ahí, escondida: al volver está como se dejó. */}
          <div className="section" hidden={guide || welcoming}>
            {section === 'explore' && <Explore onGo={go} />}
            {section === 'library' && !welcoming && !waiting && <Library search={search} onClear={() => setSearch('')} selection={selection} onPick={pick} onDrop={drop} />}
            {section === 'lists' && <Lists list={list} onPick={pickList} onLibrary={toLibrary} />}
            {section === 'monitors' && <Monitors aimed={aimed} onAim={aim} />}
            {section === 'performance' && <Performance />}
            {section === 'settings' && <Settings {...language} onWelcome={toWelcome} />}
          </div>
        </main>
        {detail && <Panel selection={detail} onAim={aim} applying={applying} />}
        {listPanel && <ListPanel key={listPanel.id} list={listPanel} />}
        {monitors && <MonitorPanel aimed={aimed} onChange={toLibrary} />}
        <StatusBar onUsage={toPerformance} />
        <DropFiles onDrop={dropped} />
        {store.imports.folder && store.daemon.state === 'on' && (
          <FolderDialog key={store.imports.folder.id} ask={store.imports.folder} onClose={store.imports.closeFolder} onAdded={store.imports.closeFolder} />
        )}
      </div>
    </StoreContext>
  )
}
