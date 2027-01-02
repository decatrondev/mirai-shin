/* Datos de ejemplo para ver la interfaz en un navegador (`npm run dev`), sin ventana ni daemon.
   No entra en la app: solo se carga en desarrollo. Escenas: ?demo=on|folder|folderknown|folderbig|foldermany|ended|cancelled|failed|notags|manytags|off|connecting|incompatible|empty|nofolder|nosurface|problem|many|import|drop|dropoff|old|copy|bad|tall|nolists|lists|one|mirror|stack|same|small|sway|asking|denied|noauto|moved|gone|forced|original|notray|windows|sandbox|novm|oldstats|idle|released|releasedlist|releasedgone|hours|minutes|measured|oldaddon */
import type { Backend } from './backend'
import { drawThumb } from './demo-thumbs'
import { UsageHistory } from './performance/history'
import type { DaemonState, DraggedFiles, FolderLook, General, Import, LibraryItem, LookGroup, LookResult, Output, Outputs, Pauses, Playback, Playlist, Stats, Status, SystemLook, Thumbnail } from './types'

const item = (folder: string, title: string | null, kind: string | null, extra: Partial<LibraryItem> = {}): LibraryItem =>
  ({ folder, title, kind, valid: true, newer_schema: false, issues: [], favorite: false, tags: [], ...extra })
const output = (name: string, width: number, height: number, extra: Partial<Output> = {}): Output => ({
  name, width, height, description: '', scale_percent: 100, pixel_width: width, pixel_height: height,
  wallpaper: null, problem: null, copy_progress: null, paused: null, ...extra,
})

const library = [
  item('aurora', 'Aurora nocturna', 'video', { favorite: true, tags: ['calma', 'noche'] }), item('lluvia', 'Lluvia en la ciudad', 'video', { tags: ['ciudad', 'noche'] }),
  item('atardecer', 'Atardecer pixel art', 'image'), item('bosque', 'Bosque con niebla', 'video', { tags: ['calma', 'naturaleza'] }),
  item('orbita', 'Órbita lunar', 'video'), item('mar', 'Mar de invierno', 'image', { favorite: true, tags: ['naturaleza'] }),
  item('largo', 'Un nombre larguísimo que alguien puso sin pensar en cuánto espacio iba a ocupar en la lista', 'image'),
  item('cortado', 'Video cortado', 'video'),
  item('roto', null, null, { valid: false, issues: ['missing_field:title', 'file_not_found:file'] }),
  item('fotos-del-viaje', null, null, { valid: false, issues: ['missing_manifest'] }),
]
const TAGS = ['anime', 'atardecer', 'azul', 'bosque', 'calma', 'ciudad', 'espacio', 'invierno', 'Japón', 'lluvia', 'mar', 'minimalista', 'montaña', 'naturaleza', 'neón', 'noche', 'nubes', 'otoño', 'pixel art', 'primavera', 'retro', 'río', 'rojo', 'tren', 'una etiqueta de treinta letras', 'verano', 'viento', 'viaje']
const SIZES = [[3840, 2160], [2560, 1440], [1920, 1080], [1080, 1920], [3440, 1440], [5120, 2880]]
const outputs: Output[] = [
  output('DP-1', 2560, 1440, { place: { x: 1080, y: 240, width: 2560, height: 1440 }, wallpaper: 'aurora', mode: 'fill', description: 'Dell U2723QE' }),
  output('HDMI-A-1', 3440, 1440, { place: { x: 3640, y: 240, width: 3440, height: 1440 }, wallpaper: 'lluvia', mode: 'fit', paused: 'fullscreen' }),
  output('DP-2', 1080, 1920, { place: { x: 0, y: 0, width: 1080, height: 1920 }, scale_percent: 125, pixel_width: 1350, pixel_height: 2400 }),
]

export function demo(): Backend {
  const scene = new URLSearchParams(location.search).get('demo') ?? 'on'
  let items = scene === 'empty' || scene === 'nofolder' ? []
    : scene === 'many' ? Array.from({ length: 60 }, (_, i) => ({ ...library[i % 7], folder: `f${i}` }))
    : scene === 'old' ? library.map(i => ({ ...i, favorite: undefined, tags: undefined }))
    : scene === 'notags' ? library.map(i => ({ ...i, favorite: false, tags: [] }))
    : scene === 'manytags' ? library.map((i, n) => i.valid ? { ...i, tags: TAGS.slice(n, n + 18) } : i) : library
  // La bienvenida, encima de cualquier escena: `&welcome=off|on`, `&desk=Hyprland`, `&lack=mpv,ffmpeg,hevc,gpu,example`, `&distro=nobara`.
  const query = new URLSearchParams(location.search)
  const welcome = query.get('welcome')
  const lack = (query.get('lack') ?? '').split(',')
  let screens = scene === 'nosurface' || scene === 'relogin' ? []
    : scene === 'copy' ? [{ ...outputs[0], copy_progress: 40 }, ...outputs.slice(1)]
    : scene === 'bad' ? [{ ...outputs[0], problem: 'video_no_decoder' }, ...outputs.slice(1)]
    : scene === 'original' ? [{ ...outputs[0], copy_problem: 'copy_unavailable' }, ...outputs.slice(1)]
    : scene === 'rules' ? [{ ...outputs[0], paused: 'app', paused_app: 'Elden Ring' }, { ...outputs[1], paused: null, light_app: 'Visual Studio Code' }, outputs[2]]
    : scene.startsWith('released') ? [outputs[0], { ...outputs[1], wallpaper: null, mode: null, paused: null,
        released: scene === 'releasedgone' ? { wallpaper: null, playlist: null } : { wallpaper: 'lluvia', playlist: scene === 'releasedlist' ? 1 : null } }, outputs[2]]
    : scene === 'one' ? outputs.slice(0, 1)
    : scene === 'mirror' ? outputs.slice(0, 2).map(o => ({ ...o, place: { x: 0, y: 0, width: 1920, height: 1080 } }))
    : scene === 'stack' ? [outputs[0], { ...outputs[1], place: { x: 640, y: -1200, width: 3440, height: 1440 } }]
    : scene === 'same' ? outputs.map(o => ({ ...o, wallpaper: 'aurora', mode: 'fill' as const, paused: null }))
    : scene === 'small' ? [{ ...outputs[0], mode: 'center' as const, copy: '1280x720' }]
    : scene === 'tall' ? [{ ...outputs[2], wallpaper: 'bosque' }, outputs[0]]
    : scene === 'moved' ? [{ ...outputs[0], problem: 'wallpaper_not_found' }, { ...outputs[1], paused: null, problem: 'wallpaper_not_found' }, outputs[2]]
    : scene === 'problem' ? [{ ...outputs[0], problem: 'video_no_frames' }, { ...outputs[1], paused: null, copy_progress: 40 }] : outputs
  screens = screens.map(o => ({ ...o, video: items.find(i => i.folder === o.wallpaper)?.kind === 'video', pause_time_problem: scene === 'oldaddon' && o.wallpaper ? 'time_old_addon' : null }))
  const MIN = 60_000
  // Lo que ya llevaba en pausa al abrir, y un monitor que se desconectó.
  const pauses = () => scene === 'old' || scene === 'oldstats' ? null : {
    since_ms: 340 * MIN + performance.now(),
    items: scene === 'one' ? [] : [
      { output: 'HDMI-A-1', now_ms: screens.find(o => o.name === 'HDMI-A-1')?.paused ? 12 * MIN + performance.now() : null, reasons: [{ reason: 'fullscreen', ms: 170 * MIN + performance.now() }, { reason: 'locked', ms: 22 * MIN }] },
      { output: 'DP-1', now_ms: null, reasons: [{ reason: 'locked', ms: 22 * MIN }] },
      { output: 'DP-9', now_ms: null, reasons: [{ reason: 'app', ms: 41_000 }] },
    ],
  }
  // `minutes` y `measured`: como si la ventana llevara diez minutos abierta, con un rato minimizada.
  if (scene === 'minutes' || scene === 'measured') {
    const put = UsageHistory.prototype.put
    let first = true
    UsageHistory.prototype.put = function (now, videos, at = Date.now()) {
      if (first && typeof now === 'object') {
        first = false
        for (let i = 300; i > 0; i--) {
          if (i > 130 && i < 170) continue
          const quiet = i < 80, wave = 1 + Math.sin(i / 9) * .25 + Math.sin(i * 2.3) * .12
          const change = (u: Stats['service']): Stats['service'] => ({ cpu: u.cpu && u.cpu * (quiet ? .2 : wave), gpu: u.gpu && u.gpu * (quiet ? .05 : wave), memory: u.memory && u.memory * (1 + i / 9000) })
          put.call(this, { service: change(now.service), desktop: now.desktop && { ...now.desktop, usage: change(now.desktop.usage) } }, scene === 'measured' ? { key: 'x', side: quiet ? 'paused' : 'playing' } : null, at - i * 2000)
        }
      }
      put.call(this, now, scene === 'measured' ? { key: 'x', side: 'paused' } : videos, at)
    }
  }
  const surface = scene === 'nosurface' ? 'no_layer_shell' : scene === 'relogin' ? 'kde_plugin_needs_restart' : query.get('surface') ?? (scene === 'windows' ? 'windows_raised' : 'plasma')
  let all: string | null = scene === 'same' ? 'aurora' : null
  const soon = (min: number) => new Date(Date.now() + min * 60_000).toISOString()
  let lists: Playlist[] = scene === 'nolists' || scene === 'empty' ? [] : [
    { id: 1, name: 'Noche', every_secs: 1800, shuffle: false, folders: ['aurora', 'lluvia', 'bosque', 'orbita', 'mar', 'largo'], uses: scene === 'lists' ? [{ output: 'DP-1', next_at: soon(12), waiting: false, can_next: true }] : [] },
    { id: 2, name: 'Trabajo', every_secs: 86400, shuffle: true, folders: ['mar', 'atardecer', 'roto', 'ya-no-esta'], uses: [] },
    { id: 3, name: 'Fines de semana en la montaña', every_secs: 5400, shuffle: false, folders: [], uses: [] },
  ]
  if (scene === 'hours') {
    const at = new Date().getHours()
    const id = at < 6 || at >= 19 ? 3 : at < 12 ? 1 : 2
    lists[0] = { ...lists[0], name: 'Todo el día', by_hour: true, slot_now: id, slot_ends_at: soon(90), folders: ['aurora', 'lluvia', 'bosque', 'orbita'],
      slots: [{ id: 1, start: 360, name: 'Mañana', folders: ['aurora', 'lluvia'] }, { id: 2, start: 720, name: 'Tarde', folders: [] }, { id: 3, start: 1140, name: 'Noche', folders: ['orbita', 'bosque', 'aurora'] }],
      uses: [{ output: null, next_at: soon(90), waiting: false, can_next: id !== 2 }] }
    screens = screens.map(o => ({ ...o, playlist: 1, wallpaper: id === 3 ? 'orbita' : 'aurora' }))
  }
  if (scene !== 'old') lists = lists.map(l => ({ by_hour: false, slots: [], slot_now: null, slot_ends_at: null, ...l }))
  if (scene === 'lists') screens = screens.map((o, i) => i === 0 ? { ...o, playlist: 1 } : o)
  /** Como el servicio: número a las franjas nuevas, y los fondos de la lista son los de todas. */
  const numbered = (l: Playlist): Playlist => {
    const slots = l.slots?.map((s, i) => ({ ...s, id: s.id || Date.now() + i }))
    return { ...l, slots, slot_now: l.by_hour ? slots?.find(s => s.id === l.slot_now)?.id ?? slots?.[0]?.id : null, folders: l.by_hour && slots ? [...new Set(slots.flatMap(s => s.folders))] : l.folders }
  }
  let playback: Playback = { speed: 1, brightness: 0, fps_limit: scene === 'forced' ? 48 : 0, fps_by_copy: scene !== 'sway', supported: scene !== 'nosurface' }
  const DIR = '~/.local/share/net.decatron.MiraiShin'
  const usual = `${DIR}/wallpapers`
  let general: General = {
    language: 'system', video_saver: scene === 'forced' ? 'on' : 'auto', log_level: 'info', log_level_forced: scene === 'forced', logs_dir: `${DIR}/logs`,
    default_folder: scene !== 'moved' && scene !== 'gone',
    autostart: scene === 'sway' ? { state: 'on', problem: 'autostart_by_hand', command: '"/opt/mirai-shin/miraishin-daemon" --autostart' }
      : scene === 'asking' ? { state: 'asking', problem: null, command: null }
      : scene === 'denied' ? { state: 'off', problem: 'autostart_denied', command: null }
      : scene === 'noauto' ? { state: 'unavailable', problem: 'autostart_unavailable', command: null } : { state: 'off', problem: null, command: null },
  }
  if (welcome) general = { ...general, welcome: true }
  if (scene !== 'old') general = { ...general, tray: { on: true, problem: scene === 'notray' ? 'tray_no_host' : null } }
  let pause: Pauses = { on_fullscreen: true, on_maximized: true, on_battery: true, on_lock: true, on_screen_off: true, on_covering: false, on_active_window: false,
    rules: scene === 'rules' || scene === 'light' ? [
      { app: 'eldenring.exe', name: 'Elden Ring', when: 'open', action: 'pause', place: 'all', on: true },
      { app: 'code.exe', name: 'Visual Studio Code', when: 'front', action: 'light', place: 'app', on: scene === 'light' },
    ] : [],
    windows: { rules_problem: scene === 'gnome' ? 'rules_no_window_list' : scene === 'oldplasma' ? 'rules_old_plasma' : null, active: scene !== 'gnome', covering: scene !== 'gnome' && scene !== 'sway', hidden_counts: scene === 'sway', light: scene === 'light' ? 'copy_unavailable' : null },
  }
  const data: Record<string, unknown> = {
    status: {
      version: '0.1.0', wallpapers_dir: general.default_folder ? usual : '/run/media/ana/Disco externo/Fondos', wallpapers_dir_exists: scene !== 'nofolder' && scene !== 'gone',
      valid: items.filter(i => i.valid).length, invalid: items.filter(i => !i.valid).length,
      surface, surface_available: scene !== 'nosurface' && scene !== 'relogin', desktop: query.get('desk') ?? (scene === 'windows' ? 'Windows' : 'KDE'), session: 'wayland', power: 'ac', lock: 'unavailable',
      ...(scene === 'old' ? {} : { playback, pause, settings: general }),
    } satisfies Status,
    'library.list': { items },
    'library.rescan': {},
    'playlists.list': { items: lists },
    'system.look': { no_real_gpu: lack.includes('gpu'), flatpak: query.has('flatpak'), mpv: !lack.includes('mpv'), ffmpeg: !lack.includes('ffmpeg'), hevc: lack.includes('ffmpeg') ? null : !lack.includes('hevc'),
      distro: (query.get('distro') ?? 'other') as SystemLook['distro'], example: !lack.includes('example') } satisfies SystemLook,
    'outputs.list': { items: screens, surface, surface_available: scene !== 'nosurface' && scene !== 'relogin', all, all_playlist: scene === 'hours' ? 1 : null } satisfies Outputs,
  }
  let state: DaemonState = welcome === 'off' ? { state: 'off' } : scene === 'off' || scene === 'connecting' ? { state: scene } : scene === 'dropoff' ? { state: 'off' }
    : scene === 'incompatible' ? { state: scene, version: '2.0.0' } : { state: 'on', version: '0.1.0' }
  const listeners = new Set<(s: DaemonState) => void>()
  const onEvent = new Set<(name: string, data: unknown) => void>()
  const send = (name: string, data: unknown) => onEvent.forEach(f => f(name, data))
  const MB = 1048576
  const usage: Stats = scene === 'windows' ? { service: { cpu: 0.34, gpu: 2.1, memory: 48.2 * MB }, desktop: null }
    : scene === 'sandbox' ? { service: { cpu: 0.04, gpu: 0, memory: 22.7 * MB }, desktop: { usage: { cpu: null, gpu: null, memory: null }, problem: 'usage_sandbox' } }
    : scene === 'novm' ? { service: { cpu: 0, gpu: null, memory: 21.3 * MB }, desktop: { usage: { cpu: 18.6, gpu: null, memory: 402 * MB }, problem: null } }
    : { service: { cpu: 0.04, gpu: 0, memory: 22.7 * MB }, desktop: { usage: { cpu: 1.2, gpu: 10.4, memory: 397 * MB }, problem: null } }
  let measuring = 0
  let jobs = 0
  let stopped = 0
  let example = 0
  let maximized = false
  const batch = (i: Partial<Import>) => send('import_changed', { job: ++jobs, title: 'Calle de neón', state: 'copying', percent: 0, folder: null, problem: null, total: 1, finished: 0, known: 0, folders: [], failures: [], ...i } satisfies Import)
  const group = (g: Partial<LookGroup>): LookGroup => ({ images: 0, videos: 0, bytes: 0, known: 0, unsupported: 0, ready: 0, too_many: false, ...g })
  const japan: FolderLook = {
    name: 'Japón', tag: 'Japón', limit: 1000, free: scene === 'folderbig' ? 1.1e9 : 220e9,
    here: scene === 'folderknown' ? group({ known: 3 }) : scene === 'foldermany' ? group({ too_many: true }) : group({ images: 31, videos: 7, bytes: 4.2e9, known: 3, unsupported: 5 }),
    below: scene === 'folderbig' ? group({ too_many: true }) : scene === 'folderknown' || scene === 'foldermany' ? group({}) : group({ images: 12, bytes: 96e6, ready: 1 }),
  }
  const onMax = new Set<(m: boolean) => void>()
  const wait = (ms: number) => new Promise(r => setTimeout(r, ms))
  return {
    state: async () => state,
    firstTime: async () => welcome === 'off',
    onState: fn => { listeners.add(fn); return () => listeners.delete(fn) },
    onEvent: fn => {
      onEvent.add(fn)
      clearTimeout(example)
      if (scene === 'import') example = window.setTimeout(() => {
        batch({ state: 'copying', percent: 30, total: 38, finished: 11 }); batch({ state: 'waiting', title: 'Dunas al mediodía' }); batch({ state: 'done', title: 'Bosque con niebla', folder: 'bosque', folders: ['bosque'] })
        batch({ state: 'failed', title: 'descarga a medias', problem: 'file_damaged', failures: [{ title: 'descarga a medias', problem: 'file_damaged' }] })
      }, 50)
      if (scene === 'ended' || scene === 'cancelled' || scene === 'failed') example = window.setTimeout(() => {
        const failures = [{ title: 'descarga a medias', problem: 'file_damaged' }, { title: 'mapa enorme', problem: 'image_too_large' }, { title: 'animado.gif', problem: 'import_unsupported' }]
        batch({ state: scene === 'cancelled' ? 'cancelled' : scene === 'failed' ? 'failed' : 'done', percent: 100, total: 8, finished: 8, known: scene === 'failed' ? 0 : 2, folders: scene === 'failed' ? [] : ['aurora', 'mar', 'orbita'], failures })
      }, 50)
      return () => onEvent.delete(fn)
    },
    pickFiles: async () => ['/home/ana/Descargas/Calle de neón.mp4', '/home/ana/Descargas/animado.gif'],
    pickFolder: async () => '/home/ana/Imágenes/Fondos',
    pickProgram: async () => 'C:\\Juegos\\Elden Ring\\eldenring.exe',
    openDocs: async () => { await wait(80); if (new URLSearchParams(location.search).has('fail')) throw 'failed' },
    onFiles: fn => {
      const show = (state: DraggedFiles['state']) => () => fn({ state, paths: [] })
      if (scene === 'drop' || scene === 'dropoff') show('over')()
      if (scene.startsWith('folder')) window.setTimeout(() => fn({ state: 'drop', paths: ['/home/ana/Imágenes/Japón'] }), 50)
      return () => {}
    },
    call: async <T,>(method: string, params?: unknown) => {
      const { folder = '', path = '' } = (params ?? {}) as { folder?: string; path?: string }
      if (scene === 'old' && method.startsWith('playlists.')) throw 'unknown_method'
      if (method === 'stats.watch') {
        if (scene === 'oldstats' || scene === 'old') throw 'unknown_method'
        clearTimeout(measuring)
        if ((params as { on: boolean }).on && scene !== 'idle') measuring = window.setInterval(() => send('stats', { ...usage }), 2000, send('stats', { ...usage }))
        return params as T
      }
      if (method === 'outputs.list') return { ...(data['outputs.list'] as Outputs), pauses: pauses() } as T
      if (method.startsWith('playlists.') && method !== 'playlists.list') {
        await wait(80)
        if (new URLSearchParams(location.search).has('fail')) throw 'playlist_not_found'
        const p = params as { id: number; output?: string | null; folders?: string[] } & Partial<Playlist>
        const list = lists.find(l => l.id === p.id)
        const stop = (output: string | null | undefined) => { lists = lists.map(l => ({ ...l, uses: l.uses.filter(u => output ? u.output !== output : output === undefined && l.id !== p.id) })) }
        let made: Playlist | undefined
        if (method === 'playlists.create') lists = [...lists, made = { id: Date.now(), name: p.name ?? '', every_secs: 1800, shuffle: false, folders: p.folders ?? [], uses: [], by_hour: false, slots: [] }]
        if (method === 'playlists.update') lists = lists.map(l => l.id === p.id ? numbered({ ...l, ...p } as Playlist) : l)
        if (method === 'playlists.add') lists = lists.map(l => l.id === p.id ? { ...l, folders: [...l.folders, folder], slots: l.slots?.map(s => s.id === (params as { slot?: number }).slot ? { ...s, folders: [...s.folders, folder] } : s) } : l)
        if (method === 'playlists.delete') lists = lists.filter(l => l.id !== p.id)
        if (method === 'playlists.stop') stop(p.output ?? undefined)
        if (method === 'playlists.play' && list) {
          stop(p.output ?? null)
          lists = lists.map(l => l.id === p.id ? { ...l, uses: [...l.uses, { output: p.output ?? null, next_at: soon(l.every_secs / 60), waiting: false, can_next: l.folders.length > 1 }] } : l)
          screens = screens.map(o => !p.output || o.name === p.output ? { ...o, wallpaper: list.folders[0], paused: null, released: null } : o)
        }
        const everywhere = lists.find(l => l.uses.some(u => u.output === null))
        screens = screens.map(o => ({ ...o, playlist: (lists.find(l => l.uses.some(u => u.output === o.name)) ?? everywhere)?.id ?? null }))
        data['playlists.list'] = { items: lists }
        data['outputs.list'] = { items: screens, surface, surface_available: scene !== 'nosurface', all, all_playlist: everywhere?.id ?? null }
        send('playlists_changed', {})
        return (made ?? {}) as T
      }
      if (method === 'library.thumbnail') {
        await wait(60)
        const n = items.findIndex(i => i.folder === folder)
        if (folder === 'cortado') return { state: 'failed', jpeg: null, width: null, height: null, bytes: 412_000, problem: 'file_damaged' } satisfies Thumbnail as T
        const [width, height] = SIZES[n % SIZES.length]
        return { state: 'ready', jpeg: drawThumb(n, width, height), width, height, bytes: (n + 1) * 7_340_000, problem: null } satisfies Thumbnail as T
      }
      if (method === 'wallpaper.restore') {
        await wait(120)
        if (new URLSearchParams(location.search).has('fail')) throw 'wallpaper_not_found'
        const { output } = params as { output?: string }
        screens = screens.map(o => o.released && (!output || o.name === output) ? { ...o, wallpaper: o.released.wallpaper, playlist: o.released.playlist, mode: 'fill', released: null } : o)
        data['outputs.list'] = { items: screens, surface, surface_available: true, all }
        send('outputs_changed', {})
        return data['outputs.list'] as T
      }
      if (method === 'wallpaper.mode' || method === 'wallpaper.clear') {
        await wait(120)
        if (new URLSearchParams(location.search).has('fail')) throw 'unknown_output'
        const { output, mode } = params as { output?: string; mode?: Output['mode'] }
        const change: Partial<Output> = method === 'wallpaper.mode' ? { mode } : { wallpaper: null, mode: null, playlist: null, paused: null, problem: null }
        if (method === 'wallpaper.clear' && !output) all = null
        screens = screens.map(o => !output || o.name === output ? { ...o, ...change } : o)
        data['outputs.list'] = { items: screens, surface, surface_available: scene !== 'nosurface', all }
        send('outputs_changed', {})
        return data['outputs.list'] as T
      }
      if (method === 'wallpaper.set') {
        await wait(400)
        if (new URLSearchParams(location.search).has('fail')) throw 'unknown_output'
        const { output, mode = 'fill' } = params as { output?: string; mode?: Output['mode'] }
        if (!output) all = folder
        screens = screens.map(o => !output || o.name === output ? { ...o, wallpaper: folder, mode, playlist: null, released: null, problem: null, paused: null, copy_progress: null } : o)
        data['outputs.list'] = { items: screens, surface, surface_available: scene !== 'nosurface', all }
        send('outputs_changed', {})
        return data['outputs.list'] as T
      }
      if (method === 'apps.list') {
        await wait(300)
        if (scene === 'nowallpaper') throw 'apps_need_wallpaper'
        return { items: scene === 'noapps' ? [] : scene === 'windows' ? [{ app: 'eldenring.exe', name: 'Elden Ring' }, { app: 'explorer.exe', name: 'Explorador de Windows' }, { app: 'code.exe', name: 'Visual Studio Code' }] : [{ app: 'org.kde.kate', name: 'Kate' }, { app: 'steam_app_1245620', name: 'Elden Ring' }, { app: 'steam_proton', name: 'steam_proton' }] } as T
      }
      if (method === 'playback.set' || method === 'pause.set') {
        await wait(80)
        if (new URLSearchParams(location.search).has('fail')) throw 'daemon_timeout'
        if (method === 'playback.set') playback = { ...playback, ...(params as Partial<Playback>) }
        else pause = { ...pause, ...(params as Partial<Pauses>) }
        data.status = { ...(data.status as Status), playback, pause }
        send('settings_changed', {})
        return { ...playback, ...pause, not_saved: new URLSearchParams(location.search).has('nosave') } as T
      }
      if (method === 'settings.set' || method === 'folder.set' || method === 'autostart.set') {
        await wait(method === 'folder.set' ? 500 : 80)
        const query = new URLSearchParams(location.search)
        if (query.has('fail')) throw method === 'folder.set' ? 'folder_unreadable' : method === 'autostart.set' ? 'autostart_failed' : 'daemon_timeout'
        const { path: to, on } = params as { path?: string | null; on?: boolean }
        const before = data.status as Status
        let folder = before.wallpapers_dir
        const { tray, ...plain } = params as Partial<Omit<General, 'tray'>> & { tray?: boolean }
        if (method === 'settings.set') general = { ...general, ...plain, ...(tray === undefined ? {} : { tray: { on: tray, problem: null } }) }
        if (method === 'autostart.set') general = { ...general, autostart: { ...general.autostart, state: on ? 'on' : 'off', problem: null } }
        if (method === 'folder.set') { general = { ...general, default_folder: !to }; folder = to ? to.replace('/home/ana', '~') : usual }
        data.status = { ...before, wallpapers_dir: folder, wallpapers_dir_exists: method === 'folder.set' || before.wallpapers_dir_exists, settings: general }
        send('settings_changed', {})
        return { ...general, not_saved: query.has('nosave') } as T
      }
      if (method === 'logs.open') { await wait(80); if (new URLSearchParams(location.search).has('fail')) throw 'open_failed' }
      if (method === 'library.remove') {
        await wait(500)
        if (new URLSearchParams(location.search).has('fail')) throw 'remove_failed'
        items = items.filter(i => i.folder !== folder)
        data['library.list'] = { items }
        send('library_changed', {})
        return {} as T
      }
      if (method === 'library.imports') return { items: [] } as T
      if (method === 'library.example') {
        await wait(150)
        if (query.has('fail')) throw 'no_space'
        const added = item('brasa', (params as { title: string }).title, 'video')
        items = [...items.filter(i => i.folder !== 'brasa'), added]
        data['library.list'] = { items }
        send('library_changed', {})
        return added as T
      }
      if (method === 'library.look') {
        const { paths } = params as { paths: string[] }
        await wait(200)
        const folders = paths.filter(p => !/\.\w+$/.test(p))
        return { files: paths.filter(p => /\.\w+$/.test(p)), folders, first: folders.length ? japan : null } satisfies LookResult as T
      }
      if (method === 'library.cancel') { stopped = jobs; return {} as T }
      if (method === 'library.mark') {
        await wait(40)
        if (new URLSearchParams(location.search).has('fail')) throw 'daemon_timeout'
        const { folder: _, ...change } = params as Partial<LibraryItem>
        items = items.map(i => i.folder === folder ? { ...i, ...change, tags: [...new Set((change.tags ?? i.tags ?? []).map(x => x.trim()))].sort() } : i)
        data['library.list'] = { items }
        send('marks_changed', {})
        return {} as T
      }
      if (method === 'library.import') {
        const { paths = path ? [path] : ['/a/Kioto.jpg', '/a/Osaka.jpg', '/a/Nara.mp4'], tag } = params as { paths?: string[]; tag?: string | null }
        const titles = paths.map(p => p.split('/').pop()!.replace(/\.\w+$/, ''))
        const job: Import = { job: ++jobs, title: titles[0], state: 'waiting', percent: 0, folder: null, problem: null, total: paths.length, finished: 0, known: 0, folders: [], failures: [] }
        const mine = jobs
        void (async () => {
          const folders: string[] = []
          const failures: Import['failures'] = []
          for (const [n, title] of titles.entries()) {
            for (let percent = 0; percent < 100 && stopped < mine; percent += 20) { await wait(150); send('import_changed', { ...job, title, state: 'copying', finished: n, percent: Math.floor((n * 100 + percent) / titles.length) }) }
            if (stopped >= mine) break
            if (paths[n].endsWith('.gif')) { failures.push({ title, problem: 'import_unsupported' }); continue }
            folders.push(`nuevo-${job.job}-${n}`)
            items = [...items, item(folders[folders.length - 1], title, 'video', { tags: tag ? [tag] : [] })]
          }
          data['library.list'] = { items }
          send('library_changed', {})
          send('import_changed', { ...job, state: stopped >= mine ? 'cancelled' : folders.length ? 'done' : 'failed', percent: 100, finished: titles.length, folders, failures })
        })()
        return job as T
      }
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
