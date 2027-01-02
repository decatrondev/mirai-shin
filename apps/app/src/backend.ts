import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { DaemonState, DraggedFiles } from './types'

/** Lo único que la interfaz sabe del mundo de afuera. Los errores son códigos (`error.*` en las traducciones). */
export interface Backend {
  state(): Promise<DaemonState>
  onState(fn: (s: DaemonState) => void): () => void
  /** Avisos del daemon: `library_changed`, `outputs_changed`, `import_changed`, `thumbnail_ready`, `settings_changed`, `playlists_changed`. */
  onEvent(fn: (name: string, data: unknown) => void): () => void
  call<T>(method: string, params?: unknown): Promise<T>
  start(): Promise<void>
  /** Todavía no hay biblioteca: nadie usó la app en este equipo. Solo mira si existe. */
  firstTime(): Promise<boolean>
  retry(): Promise<void>
  /** El selector de archivos del sistema. Vacío si se cierra sin elegir. */
  pickFiles(label: string): Promise<string[]>
  /** El selector de carpetas del sistema. `null` si se cierra sin elegir. */
  pickFolder(): Promise<string | null>
  /** El selector, para elegir un `.exe` (solo Windows). `null` si se cierra sin elegir. */
  pickProgram(label: string): Promise<string | null>
  onFiles(fn: (files: DraggedFiles) => void): () => void
  /** Abre en el navegador la documentación de una sección (`docs.json`). */
  openDocs(section: string, language: string): Promise<void>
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
  onEvent: fn => until(listen<{ event: string; data: unknown }>('daemon-event', e => fn(e.payload.event, e.payload.data))),
  call: (method, params) => invoke('daemon_call', { method, params }),
  start: () => invoke('daemon_start'),
  firstTime: () => invoke('first_time'),
  retry: () => invoke('daemon_retry'),
  pickFiles: label => invoke('pick_files', { label }),
  pickFolder: () => invoke('pick_folder'),
  pickProgram: label => invoke('pick_program', { label }),
  onFiles: fn => until(listen<DraggedFiles>('files-dragged', e => fn(e.payload))),
  openDocs: (section, language) => invoke('open_docs', { section, language }),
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
