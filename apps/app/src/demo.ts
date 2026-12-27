/* Datos de ejemplo para ver la interfaz en un navegador (`npm run dev`), sin ventana ni daemon.
   No entra en la app: solo se carga en desarrollo. Escenas: ?demo=on|off|connecting|incompatible|empty|nofolder|nosurface|problem|many */
import type { Backend } from './backend'
import type { DaemonState, LibraryItem, Output, Outputs, Status } from './types'

const item = (folder: string, title: string | null, kind: string | null, extra: Partial<LibraryItem> = {}): LibraryItem =>
  ({ folder, title, kind, valid: true, newer_schema: false, ...extra })
const output = (name: string, width: number, height: number, extra: Partial<Output> = {}): Output => ({
  name, width, height, description: '', scale_percent: 100, pixel_width: width, pixel_height: height,
  wallpaper: null, problem: null, copy_progress: null, paused: null, ...extra,
})

const library = [
  item('aurora', 'Aurora nocturna', 'video'), item('lluvia', 'Lluvia en la ciudad', 'video'),
  item('atardecer', 'Atardecer pixel art', 'image'), item('bosque', 'Bosque con niebla', 'video'),
  item('orbita', 'Órbita lunar', 'video'), item('mar', 'Mar de invierno', 'image'),
  item('largo', 'Un nombre larguísimo que alguien puso sin pensar en cuánto espacio iba a ocupar en la lista', 'image'),
  item('roto', null, 'video', { valid: false }), item('nuevo', 'Partículas', 'shader', { valid: false, newer_schema: true }),
]
const outputs: Output[] = [
  output('DP-1', 2560, 1440, { wallpaper: 'aurora', description: 'Dell U2723QE' }),
  output('HDMI-A-1', 3440, 1440, { wallpaper: 'lluvia', paused: 'fullscreen' }),
  output('DP-2', 1080, 1920, { scale_percent: 125, pixel_width: 1350, pixel_height: 2400 }),
]

export function demo(): Backend {
  const scene = new URLSearchParams(location.search).get('demo') ?? 'on'
  const items = scene === 'empty' || scene === 'nofolder' ? []
    : scene === 'many' ? Array.from({ length: 60 }, (_, i) => ({ ...library[i % 7], folder: `f${i}` })) : library
  const screens = scene === 'nosurface' ? []
    : scene === 'problem' ? [{ ...outputs[0], problem: 'video_no_frames' }, { ...outputs[1], paused: null, copy_progress: 40 }] : outputs
  const surface = scene === 'nosurface' ? 'no_layer_shell' : 'plasma'
  const data: Record<string, unknown> = {
    status: {
      version: '0.1.0', wallpapers_dir: '~/.local/share/net.decatron.MiraiShin/wallpapers', wallpapers_dir_exists: scene !== 'nofolder',
      valid: items.filter(i => i.valid).length, invalid: items.filter(i => !i.valid).length,
      surface, surface_available: scene !== 'nosurface', desktop: 'KDE', session: 'wayland', power: 'ac',
    } satisfies Status,
    'library.list': { items },
    'library.rescan': {},
    'outputs.list': { items: screens, surface, surface_available: scene !== 'nosurface' } satisfies Outputs,
  }
  let state: DaemonState = scene === 'off' || scene === 'connecting' ? { state: scene }
    : scene === 'incompatible' ? { state: scene, version: '2.0.0' } : { state: 'on', version: '0.1.0' }
  const listeners = new Set<(s: DaemonState) => void>()
  let maximized = false
  const onMax = new Set<(m: boolean) => void>()
  const wait = (ms: number) => new Promise(r => setTimeout(r, ms))
  return {
    state: async () => state,
    onState: fn => { listeners.add(fn); return () => listeners.delete(fn) },
    onEvent: () => () => {},
    call: async <T,>(method: string) => {
      if (method === 'library.rescan') await wait(400)
      if (method === 'library.rescan' && scene === 'nofolder') throw 'wallpapers_dir_missing'
      return data[method] as T
    },
    start: async () => {
      await wait(600)
      if (new URLSearchParams(location.search).has('fail')) throw 'daemon_missing'
      state = { state: 'on', version: '0.1.0' }
      listeners.forEach(f => f(state))
    },
    retry: async () => {},
    window: {
      minimize: () => {}, close: () => {},
      toggleMaximize: () => { maximized = !maximized; onMax.forEach(f => f(maximized)) },
      onMaximized: fn => { onMax.add(fn); return () => onMax.delete(fn) },
    },
  }
}
