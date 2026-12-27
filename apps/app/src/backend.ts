import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { DaemonState } from './types'

/** Lo único que la interfaz sabe del mundo de afuera. Los errores son códigos (`error.*` en las traducciones). */
export interface Backend {
  state(): Promise<DaemonState>
  onState(fn: (s: DaemonState) => void): () => void
  /** Avisos del daemon: `library_changed`, `outputs_changed`. */
  onEvent(fn: (name: string) => void): () => void
  call<T>(method: string, params?: unknown): Promise<T>
  start(): Promise<void>
  retry(): Promise<void>
  window: {
    minimize(): void
    toggleMaximize(): void
    close(): void
    onMaximized(fn: (maximized: boolean) => void): () => void
  }
}

/** `listen` devuelve su cancelación en una promesa: si se cancela antes, se cancela al llegar. */
const until = (off: Promise<() => void>) => () => { void off.then(f => f()) }

const tauri: Backend = {
  state: () => invoke('daemon_state'),
  onState: fn => until(listen<DaemonState>('daemon-state', e => fn(e.payload))),
  onEvent: fn => until(listen<string>('daemon-event', e => fn(e.payload))),
  call: (method, params) => invoke('daemon_call', { method, params }),
  start: () => invoke('daemon_start'),
  retry: () => invoke('daemon_retry'),
  window: {
    minimize: () => void getCurrentWindow().minimize(),
    toggleMaximize: () => void getCurrentWindow().toggleMaximize(),
    close: () => void getCurrentWindow().close(),
    onMaximized: fn => {
      const win = getCurrentWindow()
      const read = () => void win.isMaximized().then(fn)
      read()
      return until(win.onResized(read))
    },
  },
}

/** Fuera de Tauri solo existe en desarrollo, con datos de ejemplo, para ver la interfaz en un navegador. */
export async function openBackend(): Promise<Backend> {
  if (import.meta.env.DEV && !isTauri()) return (await import('./demo')).demo()
  return tauri
}
