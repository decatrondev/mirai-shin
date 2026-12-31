import { useEffect, useRef, useState, type PointerEvent } from 'react'

/** Cuánto hay que mover el ratón para que cuente como arrastrar, en píxeles. */
const START = 6

/** Mueve un elemento a otro lugar. */
export function moved<T>(list: readonly T[], from: number, to: number): T[] {
  const next = [...list]
  next.splice(to, 0, ...next.splice(from, 1))
  return next
}

/**
 * Ordenar arrastrando con el ratón. Es propio y no el arrastre del navegador, que en Windows no
 * funciona porque la ventana lo usa para recibir archivos. Con el dedo no se arrastra: ahí se
 * desplaza la lista, y para ordenar están los botones. No sale de su grilla.
 */
export function useSort(onMove: (from: number, to: number) => void) {
  const [drag, setDrag] = useState<{ from: number; over: number }>()
  const move = useRef(onMove)
  const stop = useRef<() => void>(undefined)
  useEffect(() => { move.current = onMove })
  useEffect(() => () => stop.current?.(), [])

  const start = (from: number) => (e: PointerEvent) => {
    if (e.button !== 0 || e.pointerType === 'touch' || (e.target as Element).closest('button')) return
    const [x, y] = [e.clientX, e.clientY]
    const home = e.currentTarget.parentElement
    let over = from
    let active = false
    const go = (m: globalThis.PointerEvent) => {
      if (!active && Math.hypot(m.clientX - x, m.clientY - y) < START) return
      active = true
      const spot = document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>('[data-index]')
      if (spot && spot.parentElement === home) over = Number(spot.dataset.index)
      setDrag({ from, over })
    }
    const end = () => {
      window.removeEventListener('pointermove', go)
      window.removeEventListener('pointerup', drop)
      window.removeEventListener('pointercancel', end)
      window.removeEventListener('keydown', key)
      stop.current = undefined
      setDrag(undefined)
    }
    const drop = () => { end(); if (active && over !== from) move.current(from, over) }
    const key = (k: KeyboardEvent) => { if (k.key === 'Escape') end() }
    window.addEventListener('pointermove', go)
    window.addEventListener('pointerup', drop)
    window.addEventListener('pointercancel', end)
    window.addEventListener('keydown', key)
    stop.current = end
  }
  return { drag, start }
}
