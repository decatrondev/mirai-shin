import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { Backend } from './backend'
import type { DaemonState, FolderLook, Import, ImportFailure, LookResult } from './types'

/** Cuánto queda a la vista «ya está en tu biblioteca». Los problemas quedan hasta cerrarlos. */
const DONE_MS = 8_000

/** Lo que no se pudo importar. `more`: cuántos más quedaron sin importar por lo mismo. */
export type Failure = ImportFailure & { more?: number }

/** Una carpeta que se quiere importar, todavía sin copiar nada. */
export type FolderAsk = { id: number; path: string; look?: FolderLook }

export type Imports = {
  list: Import[]
  failures: Failure[]
  /** Se está viendo qué fue lo que se soltó. */
  looking: boolean
  /** La carpeta por la que hay que preguntar ahora. */
  folder?: FolderAsk
  add: (paths: string[]) => void
  /** Archivos y carpetas mezclados, como se sueltan en la ventana. */
  drop: (paths: string[]) => void
  askFolder: (path: string) => void
  closeFolder: () => void
  addFolder: (path: string, subfolders: boolean, tag: string | null) => Promise<void>
  cancel: () => void
  /** Ya se pidió cancelar todo lo que queda. Si entra otra importación, se puede volver a pedir. */
  cancelling: boolean
  dismiss: (job: Import['job']) => void
  clearFailures: () => void
}

const fileName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() || path
export const running = (i: Import) => i.state === 'waiting' || i.state === 'copying'

/** Lo que se está importando. El trabajo lo hace el daemon: sigue aunque se cierre la ventana. */
export function useImports(backend: Backend, daemon: DaemonState): Imports {
  const [list, setList] = useState<Import[]>([])
  const [failures, setFailures] = useState<Failure[]>([])
  const [looking, setLooking] = useState(0)
  const [folders, setFolders] = useState<FolderAsk[]>([])
  /** Las importaciones que se pidió cancelar. */
  const [stopping, setStopping] = useState<Import['job'][]>([])
  const asks = useRef(0)
  const now = useRef(list)
  useEffect(() => { now.current = list }, [list])

  const put = useCallback((item: Import) => {
    setList(l => l.some(i => i.job === item.job) ? l.map(i => i.job === item.job ? item : i) : [...l, item])
  }, [])
  const dismiss = useCallback((job: Import['job']) => setList(l => l.filter(i => i.job !== job)), [])
  const fail = useCallback((more: Failure[]) => setFailures(l => [...l, ...more]), [])
  /** Lo que respondió el servicio al pedirlo. El primer aviso puede llegar antes: no se vuelve atrás. */
  const start = useCallback((item: Import) => setList(l => l.some(i => i.job === item.job) ? l : [...l, item]), [])

  useEffect(() => backend.onEvent((name, data) => {
    if (name !== 'import_changed') return
    const item = data as Import
    if (running(item)) return put(item)
    // Un servicio anterior no manda `failures`: su motivo viene suelto.
    fail(item.failures ?? (item.state === 'failed' ? [{ title: item.title, problem: item.problem ?? '' }] : []))
    if (item.state === 'failed') return dismiss(item.job)
    put(item)
    window.setTimeout(dismiss, DONE_MS, item.job)
  }), [backend, put, dismiss, fail])

  // Si el servicio se apaga a mitad de una copia, no queda nada a medias: se dice y se puede repetir.
  // Al conectarse se pregunta por lo que ya venía andando: la ventana pudo estar cerrada.
  useEffect(() => {
    if (daemon.state === 'on') {
      backend.call<{ items: Import[] }>('library.imports').then(r => r.items.forEach(start), () => {})
    }
    if (daemon.state !== 'off') return
    const cut = now.current.filter(running)
    setList(l => l.filter(i => !running(i)))
    // Al volver a encenderse, el servicio numera otra vez desde el principio.
    setStopping([])
    fail(cut.map(i => ({ title: i.title, problem: 'daemon_off', more: (i.total ?? 1) - (i.finished ?? 0) - 1 })))
  }, [backend, daemon.state, start, fail])

  const add = useCallback((paths: string[]) => {
    if (paths.length === 0) return
    backend.call<Import>('library.import', paths.length === 1 ? { path: paths[0] } : { paths }).then(start,
      e => fail([{ title: fileName(paths[0]), problem: String(e), more: paths.length - 1 }]))
  }, [backend, start, fail])

  const askFolder = useCallback((path: string) => setFolders(l => [...l, { id: ++asks.current, path }]), [])
  const closeFolder = useCallback(() => setFolders(l => l.slice(1)), [])
  const drop = useCallback((paths: string[]) => {
    if (paths.length === 0) return
    setLooking(n => n + 1)
    backend.call<LookResult>('library.look', { paths }).then(r => {
      add(r.files)
      setFolders(l => [...l, ...r.folders.map((path, n) => ({ id: ++asks.current, path, look: n === 0 ? r.first ?? undefined : undefined }))])
    }, e => String(e) === 'unknown_method' ? paths.forEach(p => add([p])) : fail([{ title: fileName(paths[0]), problem: String(e), more: paths.length - 1 }]))
      .finally(() => setLooking(n => n - 1))
  }, [backend, add, fail])
  const addFolder = useCallback(async (folder: string, subfolders: boolean, tag: string | null) => {
    start(await backend.call<Import>('library.import', { folder, subfolders, tag }))
  }, [backend, start])
  const cancel = useCallback(() => {
    setStopping(now.current.filter(running).map(i => i.job))
    // Si el pedido no llegó, el botón vuelve a encenderse.
    backend.call('library.cancel').catch(() => setStopping([]))
  }, [backend])
  const cancelling = list.filter(running).every(i => stopping.includes(i.job))
  const clearFailures = useCallback(() => setFailures([]), [])

  return useMemo(
    () => ({ list, failures, looking: looking > 0, folder: folders[0], add, drop, askFolder, closeFolder, addFolder, cancel, cancelling, dismiss, clearFailures }),
    [list, failures, looking, folders, add, drop, askFolder, closeFolder, addFolder, cancel, cancelling, dismiss, clearFailures],
  )
}
