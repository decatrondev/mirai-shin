import { running, type Imports } from '../imports'
import type { Output, Outputs, Playback, Stats, Usage } from '../types'
import type { StatsState } from '../useStats'

/** Lo que se guarda de consumo, solo en la memoria de esta ventana. */
export const KEEP_MS = 10 * 60_000
/** Más que esto entre dos cifras: en el medio no se midió (llegan cada 2 segundos). */
export const GAP_MS = 5000
/** Lo que hace falta de cada lado para comparar. */
export const ENOUGH_MS = 60_000
/** Las primeras cifras después de un cambio todavía traen algo de lo de antes. */
const SETTLE = 2

export type Sample = { at: number; stats: Stats }
type Side = { ms: number; cpu: number[]; gpu: number[] }
export type Average = { ms: number; cpu: number | null; gpu: number | null }
/** Cómo están los videos: `null` si no todos están igual, o si se está haciendo otra cosa a la vez. */
export type Videos = { key: string; side: 'playing' | 'paused' | null }

const empty = (): Side => ({ ms: 0, cpu: [], gpu: [] })
const mean = (n: number[]) => n.length ? n.reduce((a, b) => a + b, 0) / n.length : null

/** Los monitores con un video nuestro que se ve. */
export const videosOf = (items: Output[]) => items.filter(o => o.video && !o.released && !o.problem)

/** `key` cambia con lo que cambia el gasto: entonces la comparación empieza de nuevo. */
export function videosNow(outputs: Outputs | undefined, playback: Playback | null | undefined, imports: Imports): Videos | null {
  if (!outputs) return null
  const videos = videosOf(outputs.items)
  const busy = imports.list.some(running) || outputs.items.some(o => o.copy_progress != null || o.light_app || o.problem)
  // Sin saber bien qué está en pausa (KDE con el complemento anterior) no se puede separar.
  if (!videos.length || busy || videos.some(o => o.pause_time_problem)) return null
  const key = JSON.stringify([outputs.items.map(o => [o.name, o.wallpaper, o.mode, o.copy, o.pixel_width, o.pixel_height]), playback?.speed, playback?.brightness, playback?.fps_limit])
  const paused = videos.filter(o => o.paused).length
  return { key, side: paused === 0 ? 'playing' : paused === videos.length ? 'paused' : null }
}

/** Lo que gasta quien dibuja los videos: en KDE, Plasma. `null` si no se pudo leer. */
export const drawer = (stats: Stats): Usage | null => !stats.desktop ? stats.service : stats.desktop.problem ? null : stats.desktop.usage

/** Las cifras de los últimos minutos y la comparación. Las anota la barra de estado; el panel solo las mira. */
export class UsageHistory {
  now: StatsState = 'waiting'
  samples: Sample[] = []
  private sides = { playing: empty(), paused: empty() }
  private key = ''
  private side: Videos['side'] = null
  private since = 0
  private version = 0
  private listeners = new Set<() => void>()

  subscribe = (fn: () => void) => { this.listeners.add(fn); return () => { this.listeners.delete(fn) } }
  snapshot = () => this.version

  put(now: StatsState, videos: Videos | null, at = Date.now()) {
    if (now === this.now) return
    this.now = now
    if (typeof now === 'object') this.add(now, videos, at)
    this.version++
    this.listeners.forEach(f => f())
  }

  average(side: 'playing' | 'paused'): Average {
    const s = this.sides[side]
    return { ms: s.ms, cpu: mean(s.cpu), gpu: mean(s.gpu) }
  }

  private add(stats: Stats, videos: Videos | null, at: number) {
    const before = this.samples.at(-1)
    this.samples.push({ at, stats })
    while (this.samples.length && (this.samples[0].at < at - KEEP_MS || this.samples[0].at > at)) this.samples.shift()
    if (videos && videos.key !== this.key) {
      this.key = videos.key
      this.sides = { playing: empty(), paused: empty() }
      this.side = null
    }
    const side = videos?.side ?? null
    this.since = side === this.side ? this.since + 1 : 1
    this.side = side
    const passed = before ? at - before.at : 0
    const used = drawer(stats)
    if (!side || !used || this.since <= SETTLE || passed <= 0 || passed > GAP_MS) return
    const sum = this.sides[side]
    sum.ms += passed
    if (used.cpu !== null) sum.cpu.push(used.cpu)
    if (used.gpu !== null) sum.gpu.push(used.gpu)
    // Alcanza de sobra con los últimos diez minutos de cada lado.
    for (const list of [sum.cpu, sum.gpu]) if (list.length > 300) list.shift()
  }
}
