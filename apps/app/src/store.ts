import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import type { Backend } from './backend'
import { useImports, type Imports } from './imports'
import { UsageHistory } from './performance/history'
import { rememberTitles } from './text'
import { Thumbnails } from './thumbnails'
import type { DaemonState, LibraryItem, Outputs, Playlist, Status } from './types'

/** Lo que tarda el escritorio en decidir la pausa después de mover una ventana. */
const LOOK_MS = 800

/** Un dato del daemon: `undefined` mientras llega la primera vez. */
export type Loaded<T> = { data?: T; error?: string }

export type Store = {
  backend: Backend
  daemon: DaemonState
  status: Loaded<Status>
  library: Loaded<LibraryItem[]>
  outputs: Loaded<Outputs>
  playlists: Loaded<Playlist[]>
  thumbnails: Thumbnails
  imports: Imports
  /** El consumo de los últimos minutos. */
  usage: UsageHistory
  /** Vuelve a pedir todo. */
  reload: () => void
  /** Vuelve a pedir solo los monitores. */
  reloadOutputs: () => Promise<void>
  /** Vuelve a pedir las listas y dónde se usan. */
  reloadPlaylists: () => Promise<void>
}

export const StoreContext = createContext<Store | null>(null)

export function useStore(): Store {
  const s = useContext(StoreContext)
  if (!s) throw new Error('fuera de StoreContext')
  return s
}

/** Pide un dato al conectarse y cada vez que `load` se llama (por un aviso del daemon). Nunca por reloj. */
function useData<T>(backend: Backend, method: string, pick: (v: never) => T) {
  const [value, setValue] = useState<Loaded<T>>({})
  const turn = useRef(0)
  const pickRef = useRef(pick)
  const load = useCallback(async () => {
    const mine = ++turn.current
    try {
      const data = pickRef.current(await backend.call<never>(method))
      if (mine === turn.current) setValue({ data })
    } catch (e) {
      // Lo último que se sabía sigue a la vista; el error se muestra aparte.
      if (mine === turn.current) setValue(v => ({ data: v.data, error: String(e) }))
    }
  }, [backend, method])
  return [value, load] as const
}

export function useDaemon(backend: Backend): Store {
  const [daemon, setDaemon] = useState<DaemonState>({ state: 'connecting' })
  const [status, loadStatus] = useData<Status>(backend, 'status', v => v)
  const [library, loadLibrary] = useData<LibraryItem[]>(backend, 'library.list', (v: { items: LibraryItem[] }) => rememberTitles(v.items))
  const [outputs, loadOutputs] = useData<Outputs>(backend, 'outputs.list', (v: Outputs) => ({ ...v, at: Date.now() }))
  const [playlists, loadPlaylists] = useData<Playlist[]>(backend, 'playlists.list', (v: { items: Playlist[] }) => v.items)

  const thumbnails = useMemo(() => new Thumbnails(backend), [backend])
  const imports = useImports(backend, daemon)
  const [usage] = useState(() => new UsageHistory())

  useEffect(() => {
    // Primero escuchar y después preguntar: así no se pierde un cambio entre las dos cosas.
    let heard = false
    const off = backend.onState(s => { heard = true; setDaemon(s) })
    void backend.state().then(s => { if (!heard) setDaemon(s) })
    return off
  }, [backend])

  const reload = useCallback(() => {
    void loadStatus(); void loadLibrary(); void loadOutputs(); void loadPlaylists()
  }, [loadStatus, loadLibrary, loadOutputs, loadPlaylists])
  const reloadPlaylists = useCallback(async () => { await Promise.all([loadPlaylists(), loadOutputs()]) }, [loadPlaylists, loadOutputs])

  const on = daemon.state === 'on'
  useEffect(() => { if (on) { reload(); thumbnails.refresh() } }, [on, reload, thumbnails])

  useEffect(() => backend.onEvent((name, data) => {
    if (name === 'library_changed') { void loadLibrary(); void loadStatus(); thumbnails.refresh() }
    if (name === 'marks_changed') void loadLibrary()
    if (name === 'thumbnail_ready') thumbnails.ready((data as { folder: string }).folder)
    if (name === 'outputs_changed') { void loadOutputs(); void loadStatus() }
    if (name === 'settings_changed') void loadStatus()
    if (name === 'playlists_changed') void reloadPlaylists()
  }), [backend, loadLibrary, loadOutputs, loadStatus, reloadPlaylists, thumbnails])

  // En KDE la pausa por una ventana encima la decide el escritorio, y no siempre puede avisar: se mira al volver
  // a esta ventana y cuando cambia de tamaño (maximizada, también tapa el fondo).
  useEffect(() => {
    if (!on) return
    let timer = 0
    const look = () => { clearTimeout(timer); timer = window.setTimeout(() => void reloadPlaylists(), LOOK_MS) }
    window.addEventListener('focus', look)
    window.addEventListener('resize', look)
    return () => {
      clearTimeout(timer)
      window.removeEventListener('focus', look)
      window.removeEventListener('resize', look)
    }
  }, [on, reloadPlaylists])

  // Al volver a la ventana se intenta en el momento, sin esperar el turno del puente.
  useEffect(() => {
    if (daemon.state === 'on') return
    const retry = () => void backend.retry()
    window.addEventListener('focus', retry)
    return () => window.removeEventListener('focus', retry)
  }, [backend, daemon.state])

  return { backend, daemon, status, library, outputs, playlists, thumbnails, imports, usage, reload, reloadOutputs: loadOutputs, reloadPlaylists }
}
