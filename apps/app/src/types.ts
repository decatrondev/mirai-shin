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
}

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
