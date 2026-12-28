import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { Backend } from './backend'
import type { DaemonState, Import } from './types'

/** Cuánto queda a la vista «ya está en tu biblioteca». Los problemas quedan hasta cerrarlos. */
const DONE_MS = 8_000

export type Imports = {
  list: Import[]
  add: (paths: string[]) => void
  dismiss: (job: Import['job']) => void
}

const fileName = (path: string) => path.split(/[\\/]/).pop() || path
const running = (i: Import) => i.state === 'waiting' || i.state === 'copying'

/** Lo que se está importando. El trabajo lo hace el daemon: sigue aunque se cierre la ventana. */
export function useImports(backend: Backend, daemon: DaemonState): Imports {
  const [list, setList] = useState<Import[]>([])
  const refused = useRef(0)

  const put = useCallback((item: Import) => {
    setList(l => l.some(i => i.job === item.job) ? l.map(i => i.job === item.job ? item : i) : [...l, item])
  }, [])
  const dismiss = useCallback((job: Import['job']) => setList(l => l.filter(i => i.job !== job)), [])

  useEffect(() => backend.onEvent((name, data) => {
    if (name !== 'import_changed') return
    const item = data as Import
    put(item)
    if (item.state === 'done') window.setTimeout(dismiss, DONE_MS, item.job)
  }), [backend, put, dismiss])

  // Si el servicio se apaga a mitad de una copia, no queda nada a medias: se dice y se puede repetir.
  useEffect(() => {
    if (daemon.state === 'off') setList(l => l.map(i => running(i) ? { ...i, state: 'failed', problem: 'daemon_off' } : i))
  }, [daemon.state])

  const add = useCallback((paths: string[]) => {
    for (const path of paths) {
      backend.call<Import>('library.import', { path }).then(
        // El primer aviso puede llegar antes que esta respuesta: no se vuelve atrás.
        item => setList(l => l.some(i => i.job === item.job) ? l : [...l, item]),
        e => put({ job: `no-${++refused.current}`, title: fileName(path), state: 'failed', percent: 0, folder: null, problem: String(e) }),
      )
    }
  }, [backend, put])

  return useMemo(() => ({ list, add, dismiss }), [list, add, dismiss])
}
