import { useEffect, useRef, useState, useSyncExternalStore, type RefObject } from 'react'
import type { Backend } from './backend'
import type { Thumbnail } from './types'

/** Cuántas se guardan aunque ya no estén a la vista. */
const KEEP = 200

/** Miniaturas que da el daemon. Solo se piden las que están a la vista. */
export class Thumbnails {
  private found = new Map<string, Thumbnail>()
  private turns = new Map<string, number>()
  /** Cuántas veces está a la vista cada una. */
  private wanted = new Map<string, number>()
  private listeners = new Set<() => void>()
  private backend: Backend

  constructor(backend: Backend) { this.backend = backend }

  subscribe = (fn: () => void) => { this.listeners.add(fn); return () => { this.listeners.delete(fn) } }
  get = (folder: string) => this.found.get(folder)

  want(folder: string) {
    this.wanted.set(folder, (this.wanted.get(folder) ?? 0) + 1)
    if (!this.found.has(folder)) void this.load(folder)
    return () => {
      const left = (this.wanted.get(folder) ?? 1) - 1
      if (left > 0) this.wanted.set(folder, left)
      else {
        this.wanted.delete(folder)
        if (this.found.size > KEEP) this.found.delete(folder)
      }
    }
  }

  /** El daemon terminó una. */
  ready(folder: string) {
    if (this.wanted.has(folder)) void this.load(folder)
    else this.found.delete(folder)
  }

  /** La biblioteca pudo cambiar: se vuelven a pedir; mientras tanto se ven las de antes. */
  refresh() {
    for (const folder of [...this.found.keys()]) if (!this.wanted.has(folder)) this.found.delete(folder)
    for (const folder of this.wanted.keys()) void this.load(folder)
  }

  private async load(folder: string) {
    const turn = (this.turns.get(folder) ?? 0) + 1
    this.turns.set(folder, turn)
    let value: Thumbnail
    try {
      value = await this.backend.call<Thumbnail>('library.thumbnail', { folder })
    } catch (e) {
      // Sin servicio se vuelve a pedir al reconectarse.
      if (String(e) === 'daemon_off' || String(e) === 'daemon_timeout') return
      value = { state: 'failed', jpeg: null, width: null, height: null, problem: String(e) }
    }
    // Una respuesta vieja no pisa a la nueva; `pending` espera el aviso.
    if (this.turns.get(folder) !== turn || value.state === 'pending') return
    this.found.set(folder, value)
    this.listeners.forEach(f => f())
  }
}

/** La miniatura de un fondo, pedida recién cuando su lugar (`ref`) está por verse (`null` = ninguno). */
export function useThumbnail<T extends HTMLElement>(thumbnails: Thumbnails, folder: string | null): [RefObject<T | null>, Thumbnail | undefined] {
  const ref = useRef<T>(null)
  const [near, setNear] = useState(false)
  useEffect(() => {
    if (!ref.current) return
    const watch = new IntersectionObserver(e => setNear(e[e.length - 1].isIntersecting), { rootMargin: '400px' })
    watch.observe(ref.current)
    return () => watch.disconnect()
  }, [])
  return [ref, useThumbnailOf(thumbnails, near ? folder : null) ?? (folder === null ? undefined : thumbnails.get(folder))]
}

/** La miniatura de un fondo que está siempre a la vista (`null` = ninguno). */
export function useThumbnailOf(thumbnails: Thumbnails, folder: string | null): Thumbnail | undefined {
  useEffect(() => folder === null ? undefined : thumbnails.want(folder), [thumbnails, folder])
  return useSyncExternalStore(thumbnails.subscribe, () => folder === null ? undefined : thumbnails.get(folder))
}
