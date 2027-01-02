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
  /** `locked`, `unlocked` o `unavailable`. */
  lock?: string
  /** `null` o ausente con un servicio anterior, igual que `pause`. */
  playback?: Playback | null
  pause?: Pauses | null
  settings?: General | null
}

/** Los ajustes que no son de un fondo. */
export type General = {
  language: string
  video_saver: string
  log_level: string
  /** `RUST_LOG` manda sobre el nivel elegido. */
  log_level_forced: boolean
  logs_dir: string
  /** Se usa la carpeta de fondos de siempre. */
  default_folder: boolean
  autostart: { state: 'on' | 'off' | 'asking' | 'unavailable'; problem: string | null; command: string | null }
  /** El icono de la bandeja. `null` o ausente con un servicio anterior. */
  tray?: { on: boolean; problem: string | null } | null
  /** Falta mostrar la bienvenida. Ausente con un servicio anterior. */
  welcome?: boolean
  not_saved?: boolean
}

/** Qué tiene el equipo para los videos. Lo que se instale después cuenta al reiniciar el servicio. */
export type SystemLook = {
  /** Tarjeta gráfica virtual o ninguna. */
  no_real_gpu: boolean
  flatpak: boolean
  mpv: boolean
  ffmpeg: boolean
  /** Si `ffmpeg` lee HEVC. `null`: no se sabe. */
  hevc: boolean | null
  distro: 'nobara' | 'fedora' | 'opensuse' | 'arch' | 'other'
  /** El fondo de ejemplo vino con la app. */
  example: boolean
}

/** Velocidad y brillo de los videos de todos los monitores. */
export type Playback = {
  speed: number
  brightness: number
  /** 0 = sin límite. */
  fps_limit: number
  /** El límite se hace con una copia del video (KDE). */
  fps_by_copy: boolean
  supported: boolean
  not_saved?: boolean
}

/** Cuándo se pausa el video solo, en todos los monitores. */
export type Pauses = {
  on_fullscreen: boolean
  on_maximized: boolean
  on_battery: boolean
  on_lock: boolean
  on_screen_off: boolean
  /** Lo que sigue falta con un servicio anterior. */
  on_covering?: boolean
  on_active_window?: boolean
  rules?: AppRule[]
  windows?: Windows | null
  not_saved?: boolean
}

export type AppRule = {
  /** El `.exe` en Windows; en Linux, el identificador que da el escritorio. */
  app: string
  name: string
  when: 'open' | 'front'
  action: 'pause' | 'light'
  place: 'all' | 'app'
  on: boolean
}

/** Qué sabe este escritorio de las ventanas. */
export type Windows = {
  /** Por qué no puede haber reglas por app. */
  rules_problem: string | null
  active: boolean
  covering: boolean
  /** Una ventana en otro espacio de trabajo cuenta como si se viera (Sway, Hyprland). */
  hidden_counts: boolean
  /** La copia liviana de las reglas: `making`, `waiting`, o el código de por qué no se pudo hacer. */
  light: string | null
}

/** El consumo de un programa. `null`: no se pudo leer (nunca es un cero). */
export type Usage = {
  /** Porcentajes de todo el equipo. */
  cpu: number | null
  gpu: number | null
  /** Bytes. */
  memory: number | null
}

export type Stats = {
  service: Usage
  /** En KDE, el programa del escritorio que dibuja el video. */
  desktop?: { usage: Usage; problem: string | null } | null
}

export type LibraryItem = {
  folder: string
  title: string | null
  kind: string | null
  valid: boolean
  newer_schema: boolean
  /** Qué le pasa si no es válido: `código` o `código:campo`. */
  issues: string[]
  /** Faltan con un servicio anterior. */
  favorite?: boolean
  tags?: string[]
}

export type Thumbnail = {
  state: 'ready' | 'pending' | 'failed'
  /** Base64. */
  jpeg: string | null
  width: number | null
  height: number | null
  /** Lo que pesa el archivo del fondo. */
  bytes?: number | null
  problem: string | null
}

export type Import = {
  job: number | string
  title: string
  state: 'waiting' | 'copying' | 'done' | 'cancelled' | 'failed'
  percent: number
  folder: string | null
  problem: string | null
  /** Lo que sigue falta con un servicio anterior, que importa de a uno. */
  total?: number
  finished?: number
  /** Los que no se copiaron porque ya estaban. */
  known?: number
  /** Al terminar: los fondos nuevos. */
  folders?: string[]
  failures?: ImportFailure[]
}

export type ImportFailure = { title: string; problem: string }

/** Lo que se importaría de una carpeta, sin copiar nada todavía. */
export type FolderLook = {
  name: string
  /** El nombre de la carpeta, como etiqueta. `null` si no sirve para eso. */
  tag: string | null
  here: LookGroup
  /** Lo que suman las subcarpetas. */
  below: LookGroup
  /** Cuántos archivos se importan por vez, como mucho. */
  limit: number
  /** Bytes libres donde se guardan los fondos, si se sabe. */
  free: number | null
}

export type LookGroup = {
  images: number
  videos: number
  bytes: number
  /** Ya están en la biblioteca, o se repiten en la carpeta. */
  known: number
  unsupported: number
  /** Carpetas que ya son un fondo armado. */
  ready: number
  too_many: boolean
}

export type LookResult = { files: string[]; folders: string[]; first: FolderLook | null }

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
  /** Cómo se acomoda en la pantalla. */
  mode?: Mode | null
  problem: string | null
  /** Tiene un video puesto. Falta con un servicio anterior, igual que lo del 4.14. */
  video?: boolean
  pause_unsupported?: boolean
  /** Por qué no se sabe cuánto duran sus pausas por ventana (KDE). */
  pause_time_problem?: string | null
  /** Si el video se ve con una copia, lo más que mide (`1280x720`). */
  copy?: string | null
  /** Se ve el original porque no se pudo hacer la copia liviana: el código. */
  copy_problem?: string | null
  copy_progress: number | null
  paused: string | null
  /** Con `paused` = `app`, la app de la regla. */
  paused_app?: string | null
  /** Se ve la copia liviana por una regla: su app. */
  light_app?: string | null
  /** La lista que cambia su fondo: la suya o la de todos. */
  playlist?: number | null
  /** Alguien puso ahí otro fondo desde el escritorio: a qué se puede volver, si todavía está. */
  released?: { wallpaper: string | null; playlist: number | null } | null
  /** Dónde está respecto de los demás; `null` si el sistema no lo dice. */
  place?: Place | null
}

export type Mode = 'fill' | 'fit' | 'stretch' | 'center'
export type Place = { x: number; y: number; width: number; height: number }

export type Outputs = { items: Output[]; surface: string; surface_available: boolean; all?: string | null; all_playlist?: number | null; pauses?: PauseTimes | null
  /** Cuándo llegó a esta ventana. */
  at?: number }

/** Cuánto estuvieron en pausa los videos desde que arrancó el servicio, sin contar el equipo suspendido. */
export type PauseTimes = {
  since_ms: number
  /** También los monitores que ya no están. `now_ms`: lo que lleva la pausa de ahora. */
  items: { output: string; now_ms: number | null; reasons: { reason: string; ms: number }[] }[]
}

/** Una lista de fondos que cambian solos. */
export type Playlist = {
  id: number
  name: string
  every_secs: number
  shuffle: boolean
  /** Carpetas, en orden. Alguna puede no estar ya en la biblioteca. */
  folders: string[]
  uses: PlaylistUse[]
  /** Cambia por hora del día; `folders` trae entonces los de todas las franjas. Lo que sigue falta con un servicio anterior. */
  by_hour?: boolean
  /** También las recordadas, si ahora cambia cada cierto tiempo. */
  slots?: Slot[]
  slot_now?: number | null
  /** Cuándo empieza otra franja; `null` si hay una sola. */
  slot_ends_at?: string | null
}

/** Una franja del día. Termina donde empieza la siguiente. */
export type Slot = {
  /** 0 = todavía sin guardar. */
  id: number
  /** Minuto del día en que empieza. */
  start: number
  name: string
  folders: string[]
}

export type PlaylistUse = {
  /** `null` = en todos los monitores. */
  output: string | null
  /** Cuándo es el próximo cambio; `null` si por ahora no cambia. */
  next_at: string | null
  /** Espera porque nadie ve la pantalla. */
  waiting: boolean
  /** Hay otro fondo al que pasar; por hora, en la franja de ahora. */
  can_next?: boolean
}

export type Section = 'explore' | 'library' | 'lists' | 'monitors' | 'performance' | 'settings'
