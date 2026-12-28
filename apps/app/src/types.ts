/** Lo que responde el daemon (crates/ipc/src/protocol.rs). Un daemon más viejo puede no mandar todos los campos. */
export type DaemonState =
  | { state: 'connecting' }
  | { state: 'on'; version: string }
  | { state: 'off' }
  | { state: 'incompatible'; version: string }

export type Status = {
  version: string
  wallpapers_dir: string
  wallpapers_dir_exists: boolean
  valid: number
  invalid: number
  surface: string
  surface_available: boolean
  desktop: string
  session: string
  power: string
}

export type LibraryItem = {
  folder: string
  title: string | null
  kind: string | null
  valid: boolean
  newer_schema: boolean
  /** Qué le pasa si no es válido: `código` o `código:campo`. */
  issues: string[]
}

export type Thumbnail = {
  state: 'ready' | 'pending' | 'failed'
  /** Base64. */
  jpeg: string | null
  width: number | null
  height: number | null
  problem: string | null
}

export type Import = {
  job: number | string
  title: string
  state: 'waiting' | 'copying' | 'done' | 'failed'
  percent: number
  folder: string | null
  problem: string | null
}

/** Archivos que se arrastran sobre la ventana; `paths` solo viene al soltar. */
export type DraggedFiles = { state: 'over' | 'drop' | 'leave'; paths: string[] }

export type Output = {
  name: string
  description: string
  width: number
  height: number
  scale_percent: number
  pixel_width: number
  pixel_height: number
  wallpaper: string | null
  problem: string | null
  copy_progress: number | null
  paused: string | null
}

export type Outputs = { items: Output[]; surface: string; surface_available: boolean }

export type Section = 'explore' | 'library' | 'lists' | 'monitors' | 'settings'
