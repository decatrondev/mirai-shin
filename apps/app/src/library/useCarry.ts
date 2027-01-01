import { useEffect, useRef, type PointerEvent } from 'react'
import { follow } from '../lists/pointer'

/** La imagen va arriba y a la izquierda del ratón, a esta distancia: no tapa los monitores ni se sale. */
const BESIDE = 10

/**
 * Llevar una miniatura hasta un monitor de «Aplicar en». La imagen y las marcas se ponen directo en
 * la página: dibujar toda la grilla en cada movimiento trabaría con muchos fondos.
 */
export function useCarry(onDrop: (folder: string, output: string) => void) {
  const dropped = useRef(onDrop)
  const stop = useRef<() => void>(undefined)
  useEffect(() => { dropped.current = onDrop })
  useEffect(() => () => stop.current?.(), [])

  return (folder: string) => (e: PointerEvent<HTMLElement>) => {
    const thumb = e.currentTarget.querySelector<HTMLElement>('.thumb')
    let ghost: HTMLElement | undefined
    let over: HTMLElement | undefined
    const mark = (to?: HTMLElement) => {
      if (to === over) return
      over?.removeAttribute('data-over')
      to?.setAttribute('data-over', '')
      over = to
    }
    const begin = () => {
      const box = thumb?.getBoundingClientRect()
      ghost = document.createElement('div')
      ghost.className = 'carried'
      const image = thumb?.querySelector('img')
      if (image) ghost.append(image.cloneNode())
      if (box) ghost.style.aspectRatio = `${box.width} / ${box.height}`
      document.body.append(ghost)
      document.body.dataset.carrying = ''
      // Soltar en la misma miniatura, o cortar con Escape, no es un clic.
      const released = () => {
        const skip = (c: Event) => { c.preventDefault(); c.stopPropagation() }
        window.addEventListener('click', skip, { capture: true, once: true })
        window.setTimeout(() => window.removeEventListener('click', skip, { capture: true }), 0)
      }
      window.addEventListener('pointerup', released, { once: true })
      // Se soltó fuera de la ventana: el próximo clic ya es otro.
      window.addEventListener('pointerdown', () => window.removeEventListener('pointerup', released), { once: true })
    }
    stop.current = follow(e, {
      move: m => {
        if (!ghost) begin()
        if (ghost) {
          const [x, y] = [m.clientX - ghost.offsetWidth - BESIDE, m.clientY - ghost.offsetHeight - BESIDE]
          ghost.style.transform = `translate(${Math.max(0, x)}px, ${Math.max(0, y)}px)`
        }
        mark(document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>('[data-output]') ?? undefined)
      },
      drop: m => {
        const to = document.elementFromPoint(m.clientX, m.clientY)?.closest<HTMLElement>('[data-output]')?.dataset.output
        if (to !== undefined) dropped.current(folder, to)
      },
      end: () => {
        stop.current = undefined
        mark()
        ghost?.remove()
        delete document.body.dataset.carrying
      },
    })
  }
}
