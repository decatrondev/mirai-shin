import { useEffect, useRef, useState, type PointerEvent } from 'react'
import { follow } from './pointer'

/** Mueve un elemento a otro lugar. */
export function moved<T>(list: readonly T[], from: number, to: number): T[] {
  const next = [...list]
  next.splice(to, 0, ...next.splice(from, 1))
  return next
}

/** Ordenar arrastrando con el ratón (`follow`). Con el dedo, están los botones. No sale de su grilla. */
export function useSort(onMove: (from: number, to: number) => void) {
  const [drag, setDrag] = useState<{ from: number; over: number }>()
  const move = useRef(onMove)
  const stop = useRef<() => void>(undefined)
  useEffect(() => { move.current = onMove })
  useEffect(() => () => stop.current?.(), [])

  const start = (from: number) => (e: PointerEvent) => {
    if ((e.target as Element).closest('button')) return
    const home = e.currentTarget.parentElement
    let over = from
    stop.current = follow(e, {
      move: m => {
        const spot = document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>('[data-index]')
        if (spot && spot.parentElement === home) over = Number(spot.dataset.index)
        setDrag({ from, over })
      },
      drop: () => { if (over !== from) move.current(from, over) },
      end: () => { stop.current = undefined; setDrag(undefined) },
    })
  }
  return { drag, start }
}
