import type { PointerEvent } from 'react'

/** Cuánto hay que mover el ratón para que cuente como arrastrar, en píxeles. */
const START = 6

type Handlers = {
  /** Se movió, ya arrastrando. */
  move: (e: globalThis.PointerEvent) => void
  /** Se soltó después de arrastrar. */
  drop: (e: globalThis.PointerEvent) => void
  /** Terminó, se haya arrastrado o no: soltado o cancelado con Escape. */
  end: () => void
}

/**
 * Seguir un arrastre con el ratón. Es propio y no el arrastre del navegador, que en Windows no
 * funciona porque la ventana lo usa para recibir archivos. Con el dedo no se arrastra: ahí se
 * desplaza la página. Devuelve cómo cortarlo.
 */
export function follow(e: PointerEvent, { move, drop, end }: Handlers): (() => void) | undefined {
  if (e.button !== 0 || e.pointerType === 'touch') return undefined
  const [x, y] = [e.clientX, e.clientY]
  let active = false
  const go = (m: globalThis.PointerEvent) => {
    if (!active && Math.hypot(m.clientX - x, m.clientY - y) < START) return
    active = true
    move(m)
  }
  const stop = () => {
    window.removeEventListener('pointermove', go)
    window.removeEventListener('pointerup', up)
    window.removeEventListener('pointercancel', stop)
    window.removeEventListener('blur', stop)
    window.removeEventListener('keydown', key)
    end()
  }
  const up = (m: globalThis.PointerEvent) => { stop(); if (active) drop(m) }
  const key = (k: KeyboardEvent) => { if (k.key === 'Escape') stop() }
  window.addEventListener('pointermove', go)
  window.addEventListener('pointerup', up)
  window.addEventListener('pointercancel', stop)
  window.addEventListener('blur', stop)
  window.addEventListener('keydown', key)
  return stop
}
